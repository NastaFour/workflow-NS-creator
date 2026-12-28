use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::schema::{PreviewLease, PreviewProfile};
use crate::state::{is_valid_run_id, now_ms, run_dir, StateError};

#[derive(Debug, Error)]
pub enum PreviewError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("state error: {0}")]
    State(#[from] StateError),
    #[error("invalid preview profile: {0}")]
    InvalidProfile(String),
    #[error("invalid launch command: {0}")]
    InvalidCommand(String),
    #[error("advisory mutex `{mutex_name}` is busy (held by pid {owner_pid})")]
    MutexBusy { mutex_name: String, owner_pid: u32 },
    #[error("ready probe `{probe_kind}` timed out: {detail}")]
    ProbeTimeout { probe_kind: String, detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogWatermark {
    pub byte_offset: u64,
    pub mtime_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PreviewLifecycleState {
    Validated,
    AwaitingHumanObservation,
    Captured,
    CleanedUp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewStateRecord {
    pub run_id: String,
    pub state: PreviewLifecycleState,
    pub log_watermarks: BTreeMap<String, LogWatermark>,
    pub artifacts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MutexLockRecord {
    mutex_name: String,
    run_id: String,
    pid: u32,
    process_creation_time: String,
    acquired_at_ms: i64,
    ttl_ms: u64,
}

/// Removes sensitive API/cloud credential variables while keeping OS runtime
/// variables (`PATH`, `SystemRoot`, `LOCALAPPDATA`, `NODE_PATH`, `HOME`) intact.
pub fn scrub_secret_env_vars<I>(vars: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (String, String)>,
{
    vars.into_iter()
        .filter(|(key, _)| !is_secret_env_key(key))
        .collect()
}

fn is_secret_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "GEMINI_API_KEY"
            | "OPENAI_API_KEY"
            | "ANTHROPIC_API_KEY"
            | "GITHUB_TOKEN"
            | "GH_TOKEN"
            | "GOOGLE_APPLICATION_CREDENTIALS"
    ) {
        return true;
    }
    if upper.starts_with("AWS_") || upper.starts_with("AZURE_") || upper.starts_with("GCP_") {
        return true;
    }
    upper.ends_with("_API_KEY")
        || upper.ends_with("_SECRET")
        || upper.ends_with("_TOKEN")
        || upper.ends_with("_PASSWORD")
}

pub fn allocate_ephemeral_port() -> Result<u16, PreviewError> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

pub fn parse_launch_cmd(cmd: &str, port: u16) -> Result<(String, Vec<String>), PreviewError> {
    let expanded = cmd.replace("{port}", &port.to_string());
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in expanded.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    parts.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if in_quotes {
        return Err(PreviewError::InvalidCommand(
            "unclosed quote in launch_cmd".to_string(),
        ));
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    let Some(exe) = parts.first().cloned() else {
        return Err(PreviewError::InvalidCommand(
            "launch_cmd is empty".to_string(),
        ));
    };
    Ok((exe, parts.into_iter().skip(1).collect()))
}

#[cfg(windows)]
fn query_win32_process_times(pid: u32) -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: OpenProcess returns a handle owned by this function or null on failure.
    // All FILETIME out-pointers are valid stack allocations and the handle is always closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut creation = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut exit = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut user = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let c = ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64);
        let e = ((exit.dwHighDateTime as u64) << 32) | (exit.dwLowDateTime as u64);
        Some((c, e))
    }
}

pub fn process_creation_time(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        query_win32_process_times(pid).map(|(created, _)| created.to_string())
    }
    #[cfg(target_os = "linux")]
    {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after_comm = stat.rsplit_once(')')?.1;
        let fields: Vec<&str> = after_comm.split_whitespace().collect();
        // Field 22 in /proc/<pid>/stat is index 19 after field 2 `(comm)`.
        fields.get(19).map(|s| s.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "lstart="])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let trimmed = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = pid;
        None
    }
}

pub fn is_process_alive_with_creation_time(pid: u32, expected_creation_time: &str) -> bool {
    #[cfg(windows)]
    {
        match query_win32_process_times(pid) {
            Some((created, exit)) => exit == 0 && created.to_string() == expected_creation_time,
            None => false,
        }
    }
    #[cfg(not(windows))]
    {
        match process_creation_time(pid) {
            Some(actual) => actual == expected_creation_time,
            None => false,
        }
    }
}

#[cfg(windows)]
fn terminate_pid_best_effort(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    if pid == std::process::id() {
        return;
    }
    // SAFETY: Valid handle checked against 0 before calling TerminateProcess and CloseHandle.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            let _ = TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

#[cfg(unix)]
fn terminate_pid_best_effort(pid: u32) {
    if pid == std::process::id() {
        return;
    }
    // SAFETY: Standard POSIX kill signaling a verified PID.
    unsafe {
        let _ = libc::kill(pid as i32, libc::SIGTERM);
        std::thread::sleep(Duration::from_millis(100));
        let _ = libc::kill(pid as i32, libc::SIGKILL);
    }
}

pub struct ContainedChild {
    child: Child,
    kill_on_cleanup: bool,
    terminated: bool,
    #[cfg(windows)]
    job_handle: isize,
}

impl ContainedChild {
    pub fn spawn(
        exe: &str,
        args: &[String],
        workdir: &Path,
        kill_on_cleanup: bool,
    ) -> Result<Self, PreviewError> {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(workdir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear()
            .envs(scrub_secret_env_vars(std::env::vars()));

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        let child = cmd.spawn()?;

        #[cfg(windows)]
        let job_handle = if kill_on_cleanup {
            create_kill_on_close_job(&child)?
        } else {
            0
        };

        Ok(Self {
            child,
            kill_on_cleanup,
            terminated: false,
            #[cfg(windows)]
            job_handle,
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn creation_time(&self) -> Option<String> {
        process_creation_time(self.child.id())
    }

    pub fn child_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    pub fn terminate(&mut self) {
        if self.terminated {
            return;
        }
        self.terminated = true;
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            if self.job_handle != 0 {
                // SAFETY: job_handle was returned by CreateJobObjectW and is closed exactly once here.
                unsafe {
                    let h = self.job_handle as HANDLE;
                    let _ = TerminateJobObject(h, 1);
                    CloseHandle(h);
                }
                self.job_handle = 0;
            }
        }
        #[cfg(unix)]
        {
            let pgid = -(self.child.id() as i32);
            // SAFETY: Child was spawned in its own process group (`process_group(0)`).
            unsafe {
                let _ = libc::kill(pgid, libc::SIGTERM);
                std::thread::sleep(Duration::from_millis(100));
                let _ = libc::kill(pgid, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ContainedChild {
    fn drop(&mut self) {
        if self.kill_on_cleanup {
            self.terminate();
        } else {
            #[cfg(windows)]
            if self.job_handle != 0 {
                // SAFETY: Defensive close if handle was ever populated.
                unsafe {
                    windows_sys::Win32::Foundation::CloseHandle(
                        self.job_handle as windows_sys::Win32::Foundation::HANDLE,
                    );
                }
                self.job_handle = 0;
            }
        }
    }
}

#[cfg(windows)]
fn create_kill_on_close_job(child: &Child) -> Result<isize, PreviewError> {
    use std::mem::size_of;
    use std::os::windows::io::AsRawHandle;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    // SAFETY: Standard Win32 Job Object setup with zeroed struct and validated handles.
    unsafe {
        let job = CreateJobObjectW(null(), null_mut());
        if job.is_null() {
            return Err(PreviewError::Io(std::io::Error::last_os_error()));
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set_ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const std::ffi::c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if set_ok == 0 {
            let err = std::io::Error::last_os_error();
            CloseHandle(job);
            return Err(PreviewError::Io(err));
        }
        let assign_ok = AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE);
        if assign_ok == 0 {
            let err = std::io::Error::last_os_error();
            CloseHandle(job);
            return Err(PreviewError::Io(err));
        }
        Ok(job as isize)
    }
}

pub fn write_lease(appdata_dir: &Path, lease: &PreviewLease) -> Result<PathBuf, PreviewError> {
    if !is_valid_run_id(&lease.run_id) {
        return Err(PreviewError::State(StateError::InvalidRunId(
            lease.run_id.clone(),
        )));
    }
    let dir = run_dir(appdata_dir, &lease.run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join(".preview-lease.json");
    let tmp = dir.join(format!(".preview-lease.{}.tmp", now_ms()));
    fs::write(&tmp, serde_json::to_string_pretty(lease)? + "\n")?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn reap_stale_lease(appdata_dir: &Path, run_id: &str) -> Result<bool, PreviewError> {
    if !is_valid_run_id(run_id) {
        return Err(PreviewError::State(StateError::InvalidRunId(
            run_id.to_string(),
        )));
    }
    let path = run_dir(appdata_dir, run_id).join(".preview-lease.json");
    if !path.exists() {
        return Ok(false);
    }
    let raw = fs::read_to_string(&path)?;
    let mut reaped = false;
    if let Ok(lease) = serde_json::from_str::<PreviewLease>(&raw) {
        if is_process_alive_with_creation_time(lease.pid, &lease.process_creation_time) {
            terminate_pid_best_effort(lease.pid);
            reaped = true;
        }
    }
    let _ = fs::remove_file(&path);
    Ok(reaped)
}

fn build_globset(globs: &[String]) -> Result<GlobSet, PreviewError> {
    let mut builder = GlobSetBuilder::new();
    for g in globs {
        let compiled = Glob::new(g)
            .map_err(|err| PreviewError::InvalidProfile(format!("invalid glob `{g}`: {err}")))?;
        builder.add(compiled);
    }
    builder
        .build()
        .map_err(|err| PreviewError::InvalidProfile(format!("invalid globset: {err}")))
}

fn collect_matching_files(
    root: &Path,
    dir: &Path,
    matcher: &GlobSet,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), std::io::Error> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.file_type()?.is_dir() {
            if matches!(name.as_str(), ".git" | "target" | "node_modules") {
                continue;
            }
            collect_matching_files(root, &path, matcher, out)?;
        } else if entry.file_type()?.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if matcher.is_match(&rel) {
                out.push((rel, path));
            }
        }
    }
    Ok(())
}

fn file_mtime_ms(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn capture_log_watermarks(
    workdir: &Path,
    globs: &[String],
) -> Result<BTreeMap<String, LogWatermark>, PreviewError> {
    let mut map = BTreeMap::new();
    if globs.is_empty() {
        return Ok(map);
    }
    let matcher = build_globset(globs)?;
    let mut matched = Vec::new();
    collect_matching_files(workdir, workdir, &matcher, &mut matched)?;
    for (rel, path) in matched {
        if let Ok(meta) = fs::metadata(&path) {
            map.insert(
                rel,
                LogWatermark {
                    byte_offset: meta.len(),
                    mtime_ms: file_mtime_ms(&meta),
                },
            );
        }
    }
    Ok(map)
}

pub fn read_log_deltas(
    workdir: &Path,
    globs: &[String],
    watermarks: &BTreeMap<String, LogWatermark>,
) -> Result<BTreeMap<String, String>, PreviewError> {
    let mut deltas = BTreeMap::new();
    if globs.is_empty() {
        return Ok(deltas);
    }
    let matcher = build_globset(globs)?;
    let mut matched = Vec::new();
    collect_matching_files(workdir, workdir, &matcher, &mut matched)?;
    for (rel, path) in matched {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let len = meta.len();
        let start = match watermarks.get(&rel) {
            Some(wm) if len >= wm.byte_offset => wm.byte_offset,
            Some(_) => 0, // File rotated or truncated.
            None => 0,    // Newly created matching log file.
        };
        if len <= start {
            continue;
        }
        let mut file = fs::File::open(&path)?;
        file.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)?;
        if !buf.is_empty() {
            deltas.insert(rel, String::from_utf8_lossy(&buf).to_string());
        }
    }
    Ok(deltas)
}

pub struct AdvisoryMutex {
    lock_path: PathBuf,
    pid: u32,
    run_id: String,
    released: bool,
}

impl AdvisoryMutex {
    pub fn acquire(
        appdata_dir: &Path,
        mutex_name: &str,
        run_id: &str,
        ttl_secs: u64,
    ) -> Result<Self, PreviewError> {
        if !is_valid_run_id(mutex_name) {
            return Err(PreviewError::InvalidProfile(format!(
                "invalid mutex_name `{mutex_name}`"
            )));
        }
        if !is_valid_run_id(run_id) {
            return Err(PreviewError::State(StateError::InvalidRunId(
                run_id.to_string(),
            )));
        }

        let locks_dir = appdata_dir.join("WorkflowCreator").join("locks");
        fs::create_dir_all(&locks_dir)?;
        let lock_path = locks_dir.join(format!("{mutex_name}.lock.json"));
        let pid = std::process::id();
        let record = MutexLockRecord {
            mutex_name: mutex_name.to_string(),
            run_id: run_id.to_string(),
            pid,
            process_creation_time: process_creation_time(pid).unwrap_or_else(|| "unknown".into()),
            acquired_at_ms: now_ms(),
            ttl_ms: ttl_secs.saturating_mul(1000),
        };
        let body = serde_json::to_string_pretty(&record)? + "\n";

        for attempt in 0..2 {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut f) => {
                    f.write_all(body.as_bytes())?;
                    return Ok(Self {
                        lock_path,
                        pid,
                        run_id: run_id.to_string(),
                        released: false,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let raw = fs::read_to_string(&lock_path).unwrap_or_default();
                    if let Ok(existing) = serde_json::from_str::<MutexLockRecord>(&raw) {
                        let expired = now_ms().saturating_sub(existing.acquired_at_ms)
                            > existing.ttl_ms as i64;
                        let alive = is_process_alive_with_creation_time(
                            existing.pid,
                            &existing.process_creation_time,
                        );
                        if !expired && alive {
                            return Err(PreviewError::MutexBusy {
                                mutex_name: mutex_name.to_string(),
                                owner_pid: existing.pid,
                            });
                        }
                    }
                    if attempt == 0 {
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                    return Err(PreviewError::MutexBusy {
                        mutex_name: mutex_name.to_string(),
                        owner_pid: 0,
                    });
                }
                Err(err) => return Err(err.into()),
            }
        }

        Err(PreviewError::MutexBusy {
            mutex_name: mutex_name.to_string(),
            owner_pid: 0,
        })
    }

    pub fn release(mut self) {
        self.cleanup();
    }

    fn cleanup(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        if let Ok(raw) = fs::read_to_string(&self.lock_path) {
            if let Ok(rec) = serde_json::from_str::<MutexLockRecord>(&raw) {
                if rec.pid == self.pid && rec.run_id == self.run_id {
                    let _ = fs::remove_file(&self.lock_path);
                }
            }
        }
    }
}

impl Drop for AdvisoryMutex {
    fn drop(&mut self) {
        self.cleanup();
    }
}

pub fn save_preview_state(
    appdata_dir: &Path,
    record: &PreviewStateRecord,
) -> Result<PathBuf, PreviewError> {
    if !is_valid_run_id(&record.run_id) {
        return Err(PreviewError::State(StateError::InvalidRunId(
            record.run_id.clone(),
        )));
    }
    let dir = run_dir(appdata_dir, &record.run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("preview-state.json");
    let tmp = dir.join(format!("preview-state.{}.tmp", now_ms()));
    fs::write(&tmp, serde_json::to_string_pretty(record)? + "\n")?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub async fn wait_ready_probe(
    profile: &PreviewProfile,
    workdir: &Path,
    port: u16,
    timeout: Duration,
) -> Result<(), PreviewError> {
    let deadline = Instant::now() + timeout;
    match profile.ready_probe.kind.as_str() {
        "tcp_connect" => {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            while Instant::now() < deadline {
                if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
            Err(PreviewError::ProbeTimeout {
                probe_kind: "tcp_connect".to_string(),
                detail: format!("127.0.0.1:{port}"),
            })
        }
        "http_get" => {
            let url = profile
                .ready_probe
                .url
                .as_deref()
                .unwrap_or("http://127.0.0.1:{port}/")
                .replace("{port}", &port.to_string());
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .map_err(|err| PreviewError::InvalidProfile(err.to_string()))?;
            while Instant::now() < deadline {
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        return Ok(());
                    }
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Err(PreviewError::ProbeTimeout {
                probe_kind: "http_get".to_string(),
                detail: url,
            })
        }
        "log_glob" => {
            if profile.log_watch_globs.is_empty() {
                return Ok(());
            }
            let matcher = build_globset(&profile.log_watch_globs)?;
            while Instant::now() < deadline {
                let mut matched = Vec::new();
                collect_matching_files(workdir, workdir, &matcher, &mut matched)?;
                if !matched.is_empty() {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Err(PreviewError::ProbeTimeout {
                probe_kind: "log_glob".to_string(),
                detail: profile.log_watch_globs.join(", "),
            })
        }
        other => Err(PreviewError::InvalidProfile(format!(
            "unsupported ready_probe kind `{other}`"
        ))),
    }
}
