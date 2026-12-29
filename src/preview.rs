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
    #[serde(default)]
    nonce: String,
    pid: u32,
    process_creation_time: String,
    acquired_at_ms: i64,
    ttl_ms: u64,
}

fn generate_nonce() -> Result<String, PreviewError> {
    let mut buf = [0u8; 16];
    getrandom::getrandom(&mut buf)
        .map_err(|err| PreviewError::Io(std::io::Error::other(format!("csprng error: {err}"))))?;
    Ok(hex::encode(buf))
}

fn is_lock_expired(acquired_at_ms: i64, ttl_ms: u64, now: i64) -> bool {
    let elapsed = (i128::from(now) - i128::from(acquired_at_ms)).max(0) as u128;
    elapsed > u128::from(ttl_ms)
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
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
fn query_win32_creation_time_from_handle(
    handle: windows_sys::Win32::Foundation::HANDLE,
) -> Option<u64> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetProcessTimes;

    // SAFETY: Caller guarantees `handle` is a valid process handle with query access.
    // All FILETIME out-pointers are valid stack allocations.
    unsafe {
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
        if ok == 0 {
            return None;
        }
        Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
    }
}

#[cfg(windows)]
fn query_win32_process_creation_time(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    // SAFETY: OpenProcess returns a handle owned by this function or null on failure.
    // The handle is always closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let created = query_win32_creation_time_from_handle(handle);
        CloseHandle(handle);
        created
    }
}

pub fn process_creation_time(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        query_win32_process_creation_time(pid).map(|created| created.to_string())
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
        use windows_sys::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE,
        };

        // SAFETY: Handle is checked against null before querying times, waiting 0ms, and closing.
        unsafe {
            let handle = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if handle.is_null() {
                return false;
            }
            let alive = match query_win32_creation_time_from_handle(handle) {
                Some(created) => {
                    created.to_string() == expected_creation_time
                        && WaitForSingleObject(handle, 0) == WAIT_TIMEOUT
                }
                None => false,
            };
            CloseHandle(handle);
            alive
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
fn terminate_pid_best_effort(pid: u32, expected_creation_time: &str) -> Result<bool, PreviewError> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    if pid == 0 || pid == std::process::id() {
        return Ok(false);
    }
    // SAFETY: Single handle opened with query/terminate/synchronize rights, verified against null,
    // inspected for creation time and liveness on the same handle, terminated, awaited, and closed.
    unsafe {
        let handle = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if handle.is_null() {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                return Ok(false);
            }
            return Err(PreviewError::Io(err));
        }

        let Some(created) = query_win32_creation_time_from_handle(handle) else {
            let still_alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
            CloseHandle(handle);
            return if still_alive {
                Err(PreviewError::Io(std::io::Error::other(format!(
                    "failed to verify creation time for pid {pid}"
                ))))
            } else {
                Ok(false)
            };
        };

        if created.to_string() != expected_creation_time {
            CloseHandle(handle);
            return Ok(false);
        }

        if WaitForSingleObject(handle, 0) != WAIT_TIMEOUT {
            CloseHandle(handle);
            return Ok(false);
        }

        let term_ok = TerminateProcess(handle, 1);
        if term_ok == 0 {
            let err = std::io::Error::last_os_error();
            let already_exited = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
            CloseHandle(handle);
            return if already_exited {
                Ok(true)
            } else {
                Err(PreviewError::Io(err))
            };
        }

        let wait_res = WaitForSingleObject(handle, 2000);
        CloseHandle(handle);
        if wait_res == WAIT_OBJECT_0 {
            Ok(true)
        } else {
            Err(PreviewError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("process {pid} did not terminate within 2000ms"),
            )))
        }
    }
}

#[cfg(unix)]
fn terminate_pid_best_effort(pid: u32, expected_creation_time: &str) -> Result<bool, PreviewError> {
    if pid == 0 || pid > i32::MAX as u32 || pid == std::process::id() {
        return Ok(false);
    }
    if !is_process_alive_with_creation_time(pid, expected_creation_time) {
        return Ok(false);
    }
    // SAFETY: Standard POSIX kill signaling a PID verified to fit in i32 and match creation time.
    unsafe {
        if libc::kill(pid as i32, libc::SIGTERM) != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                return Ok(false);
            }
            return Err(PreviewError::Io(err));
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    if !is_process_alive_with_creation_time(pid, expected_creation_time) {
        return Ok(true);
    }
    // SAFETY: Creation time was re-verified immediately prior to SIGKILL.
    unsafe {
        if libc::kill(pid as i32, libc::SIGKILL) != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ESRCH) {
                return Ok(true);
            }
            return Err(PreviewError::Io(err));
        }
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if !is_process_alive_with_creation_time(pid, expected_creation_time) {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(PreviewError::Io(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        format!("process {pid} did not terminate within 2000ms"),
    )))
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
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env_clear()
            .envs(scrub_secret_env_vars(std::env::vars()));

        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }

        #[cfg_attr(not(windows), allow(unused_mut))]
        let mut child = cmd.spawn()?;

        #[cfg(windows)]
        let job_handle = if kill_on_cleanup {
            match create_kill_on_close_job(&child) {
                Ok(h) => h,
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(err);
                }
            }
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
    let reaped = match serde_json::from_str::<PreviewLease>(&raw) {
        Ok(lease) => terminate_pid_best_effort(lease.pid, &lease.process_creation_time)?,
        Err(_) => false,
    };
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
    nonce: String,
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
        let nonce = generate_nonce()?;
        let record = MutexLockRecord {
            mutex_name: mutex_name.to_string(),
            run_id: run_id.to_string(),
            nonce: nonce.clone(),
            pid,
            process_creation_time: process_creation_time(pid).unwrap_or_else(|| "unknown".into()),
            acquired_at_ms: now_ms(),
            ttl_ms: ttl_secs.saturating_mul(1000),
        };
        let body = serde_json::to_string_pretty(&record)? + "\n";

        let tmp_path = locks_dir.join(format!(".{mutex_name}.{pid}.{nonce}.tmp"));
        let _tmp_guard = RemoveOnDrop(tmp_path.clone());
        {
            let mut tmp_file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            tmp_file.write_all(body.as_bytes())?;
            tmp_file.sync_all()?;
        }

        for attempt in 0..3 {
            match fs::hard_link(&tmp_path, &lock_path) {
                Ok(()) => {
                    return Ok(Self {
                        lock_path,
                        pid,
                        run_id: run_id.to_string(),
                        nonce,
                        released: false,
                    });
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    let mut parsed_existing: Option<MutexLockRecord> = None;
                    for retry in 0..5 {
                        match fs::read_to_string(&lock_path) {
                            Ok(raw) if !raw.trim().is_empty() => {
                                if let Ok(existing) = serde_json::from_str::<MutexLockRecord>(&raw)
                                {
                                    parsed_existing = Some(existing);
                                    break;
                                }
                            }
                            Err(read_err) if read_err.kind() == std::io::ErrorKind::NotFound => {
                                break;
                            }
                            _ => {}
                        }
                        if retry < 4 {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }

                    if let Some(existing) = parsed_existing {
                        let expired =
                            is_lock_expired(existing.acquired_at_ms, existing.ttl_ms, now_ms());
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

                    if attempt < 2 {
                        if lock_path.exists() {
                            let stale_nonce = generate_nonce()?;
                            let stale_path =
                                locks_dir.join(format!(".{mutex_name}.stale.{pid}.{stale_nonce}"));
                            if fs::rename(&lock_path, &stale_path).is_ok() {
                                let _ = fs::remove_file(&stale_path);
                            }
                        }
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
                if rec.nonce == self.nonce && rec.pid == self.pid && rec.run_id == self.run_id {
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
