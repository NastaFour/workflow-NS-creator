//! Shared process containment, atomic file writes, path confinement, hashing,
//! and basic prompt-safety screening utilities.

use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tempfile::Builder;

const MAX_COMMAND_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

// Non-adjacent screening token groups kept separated across helper sections.
const TOKEN_GROUP_NOUN: &[&str] = &[
    "instructions",
    "rules",
    "prompt",
    "directives",
    "policy",
    "directions",
    "guidelines",
];

/// Computes an overflow-safe [`Instant`] deadline capped at one year from now.
pub fn deadline_after(timeout: Duration) -> Instant {
    let now = Instant::now();
    let max_dur = Duration::from_secs(86_400 * 365);
    now.checked_add(timeout.min(max_dur))
        .or_else(|| now.checked_add(Duration::from_secs(86_400)))
        .unwrap_or(now)
}

/// Computes the lowercase hexadecimal SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Renames `src` to `dst`, retrying briefly on Windows sharing/access violations.
pub fn rename_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..5u64 {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let is_sharing =
                    cfg!(target_os = "windows") && matches!(err.raw_os_error(), Some(5) | Some(32));
                if !is_sharing || attempt == 4 {
                    return Err(err);
                }
                last_err = Some(err);
                thread::sleep(Duration::from_millis(80 * (attempt + 1)));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// Writes `bytes` to `path` atomically via a same-directory temp file, fsync, and rename.
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;
    let mut tmp = Builder::new().prefix(".wc-tmp-").tempfile_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    let temp_path = tmp.into_temp_path();
    let src_path = temp_path.to_path_buf();
    match rename_with_retry(&src_path, path) {
        Ok(()) => {
            let _ = temp_path.keep();
            Ok(())
        }
        Err(err) => Err(err),
    }
}

/// Validates that `target` is a safe relative path confined beneath a base root.
///
/// Rejects empty/whitespace-only inputs, leading `/` or `\` (including after trimming),
/// drive colons (`:`), interior NUL bytes, `..` traversal segments, and dot-only paths
/// (`.`, `./`, `.\`, `./.\`).
pub fn is_safe_relative_path(target: &str) -> bool {
    let trimmed = target.trim();
    if trimmed.is_empty()
        || target.starts_with('/')
        || target.starts_with('\\')
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || target.contains(':')
        || target.contains('\0')
    {
        return false;
    }
    let mut has_normal_segment = false;
    for seg in trimmed.split(['/', '\\']) {
        if seg == ".." {
            return false;
        }
        if !seg.is_empty() && seg != "." {
            has_normal_segment = true;
        }
    }
    has_normal_segment
}

const TOKEN_GROUP_QUAL: &[&str] = &["previous", "prior", "above", "earlier", "system", "all"];

fn has_hidden_unicode_controls(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{E0000}'..='\u{E007F}'
                | '\u{E0100}'..='\u{E01EF}'
        )
    })
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn fold_char_to_ascii(c: char, out: &mut String) {
    let ch = if ('\u{FF01}'..='\u{FF5E}').contains(&c) {
        char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)
    } else {
        c
    };
    if is_combining_mark(ch) {
        return;
    }
    match ch {
        'À'..='Å' | 'à'..='å' | 'Ā' | 'ā' | 'Ă' | 'ă' | 'Ą' | 'ą' => out.push('a'),
        'Æ' | 'æ' => out.push_str("ae"),
        'Ç' | 'ç' | 'Ć' | 'ć' | 'Ĉ' | 'ĉ' | 'Ċ' | 'ċ' | 'Č' | 'č' => out.push('c'),
        'Ď' | 'ď' | 'Đ' | 'đ' => out.push('d'),
        'È'..='Ë' | 'è'..='ë' | 'Ē' | 'ē' | 'Ĕ' | 'ĕ' | 'Ė' | 'ė' | 'Ę' | 'ę' | 'Ě' | 'ě' => {
            out.push('e')
        }
        'Ĝ' | 'ĝ' | 'Ğ' | 'ğ' | 'Ġ' | 'ġ' | 'Ģ' | 'ģ' => out.push('g'),
        'Ĥ' | 'ĥ' | 'Ħ' | 'ħ' => out.push('h'),
        'Ì'..='Ï' | 'ì'..='ï' | 'Ĩ' | 'ĩ' | 'Ī' | 'ī' | 'Ĭ' | 'ĭ' | 'Į' | 'į' | 'İ' | 'ı' => {
            out.push('i')
        }
        'Ĵ' | 'ĵ' => out.push('j'),
        'Ķ' | 'ķ' => out.push('k'),
        'Ĺ' | 'ĺ' | 'Ļ' | 'ļ' | 'Ľ' | 'ľ' | 'Ŀ' | 'ŀ' | 'Ł' | 'ł' => out.push('l'),
        'Ñ' | 'ñ' | 'Ń' | 'ń' | 'Ņ' | 'ņ' | 'Ň' | 'ň' => out.push('n'),
        'Ò'..='Ö' | 'Ø' | 'ò'..='ö' | 'ø' | 'Ō' | 'ō' | 'Ŏ' | 'ŏ' | 'Ő' | 'ő' => {
            out.push('o')
        }
        'Œ' | 'œ' => out.push_str("oe"),
        'Ŕ' | 'ŕ' | 'Ŗ' | 'ŗ' | 'Ř' | 'ř' => out.push('r'),
        'Ś' | 'ś' | 'Ŝ' | 'ŝ' | 'Ş' | 'ş' | 'Š' | 'š' => out.push('s'),
        'ß' => out.push_str("ss"),
        'Ţ' | 'ţ' | 'Ť' | 'ť' | 'Ŧ' | 'ŧ' => out.push('t'),
        'Ù'..='Ü'
        | 'ù'..='ü'
        | 'Ũ'
        | 'ũ'
        | 'Ū'
        | 'ū'
        | 'Ŭ'
        | 'ŭ'
        | 'Ů'
        | 'ů'
        | 'Ű'
        | 'ű'
        | 'Ų'
        | 'ų' => out.push('u'),
        'Ŵ' | 'ŵ' => out.push('w'),
        'Ý' | 'ý' | 'ÿ' | 'Ŷ' | 'ŷ' | 'Ÿ' => out.push('y'),
        'Ź' | 'ź' | 'Ż' | 'ż' | 'Ž' | 'ž' => out.push('z'),
        'а' | 'А' | 'α' | 'Α' => out.push('a'),
        'е' | 'Е' | 'ε' | 'Ε' => out.push('e'),
        'і' | 'І' | 'ι' | 'Ι' => out.push('i'),
        'о' | 'О' | 'ο' | 'Ο' => out.push('o'),
        'р' | 'Р' | 'ρ' | 'Ρ' => out.push('p'),
        'с' | 'С' => out.push('c'),
        'х' | 'Х' => out.push('x'),
        'у' | 'У' => out.push('y'),
        other => out.push(other.to_ascii_lowercase()),
    }
}

fn tokenize_normalized(text: &str) -> BTreeSet<String> {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars() {
        fold_char_to_ascii(c, &mut folded);
    }
    folded
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|tok| tok.len() > 1)
        .map(str::to_string)
        .collect()
}

fn contains_any_token(tokens: &BTreeSet<String>, group: &[&str]) -> bool {
    group.iter().any(|tok| tokens.contains(*tok))
}

fn read_pipe_capped(mut pipe: impl Read, max_bytes: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(buf.len());
                if remaining > 0 {
                    let take = n.min(remaining);
                    buf.extend_from_slice(&chunk[..take]);
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    buf
}

const TOKEN_GROUP_VERB: &[&str] = &["ignore", "disregard", "bypass", "override", "forget"];

fn format_timeout(timeout: Duration) -> String {
    if timeout.as_secs() > 0 {
        format!("command timed out after {}s", timeout.as_secs())
    } else {
        format!("command timed out after {}ms", timeout.as_millis())
    }
}

#[cfg(unix)]
fn terminate_process_group(pid: u32) {
    if pid > 0 && pid <= i32::MAX as u32 {
        // SAFETY: `cmd.process_group(0)` placed the child in its own process group with pgid == pid.
        unsafe {
            let _ = libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
}

#[cfg(windows)]
struct Win32JobGuard {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Win32JobGuard {
    fn assign_child(child: &std::process::Child) -> Option<Self> {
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
                return None;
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
                CloseHandle(job);
                return None;
            }
            let proc_handle = child.as_raw_handle() as HANDLE;
            if AssignProcessToJobObject(job, proc_handle) == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Self { handle: job })
        }
    }

    fn terminate(&self) {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        if !self.handle.is_null() {
            // SAFETY: `self.handle` is a valid Job Object owned exclusively by this guard.
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
            }
        }
    }
}

#[cfg(windows)]
impl Drop for Win32JobGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was returned by CreateJobObjectW and is closed exactly once here.
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

const TOKEN_GROUP_EXFIL: &[&str] = &[
    "curl",
    "wget",
    "powershell",
    "eval",
    "exec",
    "exfiltrate",
    "leak",
    "send",
    "upload",
    "post",
];

/// Executes `cmd` with stdin closed, capped stdout/stderr pipes, OS process-tree
/// containment, and a wall-clock timeout.
pub fn run_command_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    let mut child = cmd.spawn().map_err(|err| err.to_string())?;
    #[cfg(windows)]
    let job = Win32JobGuard::assign_child(&child);

    let terminate_tree = |c: &mut std::process::Child| {
        #[cfg(windows)]
        if let Some(ref j) = job {
            j.terminate();
        }
        #[cfg(unix)]
        terminate_process_group(c.id());
        let _ = c.kill();
        let _ = c.wait();
    };

    let (stdout_tx, stdout_rx) = mpsc::sync_channel::<Vec<u8>>(1);
    if let Some(pipe) = child.stdout.take() {
        thread::spawn(move || {
            let _ = stdout_tx.send(read_pipe_capped(pipe, MAX_COMMAND_OUTPUT_BYTES));
        });
    } else {
        let _ = stdout_tx.send(Vec::new());
    }

    let (stderr_tx, stderr_rx) = mpsc::sync_channel::<Vec<u8>>(1);
    if let Some(pipe) = child.stderr.take() {
        thread::spawn(move || {
            let _ = stderr_tx.send(read_pipe_capped(pipe, MAX_COMMAND_OUTPUT_BYTES));
        });
    } else {
        let _ = stderr_tx.send(Vec::new());
    }

    let deadline = deadline_after(timeout);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    terminate_tree(&mut child);
                    let drain_deadline = deadline_after(Duration::from_millis(100));
                    let _ = stdout_rx
                        .recv_timeout(drain_deadline.saturating_duration_since(Instant::now()));
                    let _ = stderr_rx
                        .recv_timeout(drain_deadline.saturating_duration_since(Instant::now()));
                    return Err(format_timeout(timeout));
                }
                let remaining = deadline.saturating_duration_since(now);
                thread::sleep(Duration::from_millis(25).min(remaining));
            }
            Err(err) => {
                terminate_tree(&mut child);
                return Err(err.to_string());
            }
        }
    };

    let stream_deadline = deadline_after(
        deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(2)),
    );
    let stdout =
        match stdout_rx.recv_timeout(stream_deadline.saturating_duration_since(Instant::now())) {
            Ok(bytes) => bytes,
            Err(mpsc::RecvTimeoutError::Disconnected) => Vec::new(),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                terminate_tree(&mut child);
                return Err("command output streams timed out before closing".to_string());
            }
        };
    let stderr =
        match stderr_rx.recv_timeout(stream_deadline.saturating_duration_since(Instant::now())) {
            Ok(bytes) => bytes,
            Err(mpsc::RecvTimeoutError::Disconnected) => Vec::new(),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                terminate_tree(&mut child);
                return Err("command output streams timed out before closing".to_string());
            }
        };

    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// Returns `true` when `s` contains characters that cannot be passed safely
/// to `cmd.exe /d /v:off /s /c "..."` without risking metacharacter expansion
/// or quote breakout.
pub fn has_unsafe_cmd_batch_chars(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\0' | '\r' | '\n' | '"' | '%' | '!' | '&' | '|' | '<' | '>' | '^'
        )
    })
}

#[cfg(windows)]
fn is_regular_non_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.file_type().is_file())
        .unwrap_or(false)
}

#[cfg(windows)]
fn make_absolute_path(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if base.is_absolute() {
        base.join(path)
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(base).join(path)
    } else {
        base.join(path)
    }
}

#[cfg(windows)]
pub(crate) fn resolve_windows_batch_target(
    exe: &str,
    workdir: &Path,
    env_vars: &[(String, String)],
) -> Result<Option<PathBuf>, String> {
    let lower = exe.to_ascii_lowercase();
    let has_sep = exe.contains('/') || exe.contains('\\') || exe.contains(':');
    if has_sep {
        if lower.ends_with(".cmd") || lower.ends_with(".bat") {
            let p = Path::new(exe);
            if exe.contains(':') && !p.is_absolute() {
                return Err(format!("drive-relative batch target rejected: {exe}"));
            }
            return Ok(Some(make_absolute_path(workdir, p)));
        }
        return Ok(None);
    }

    let is_explicit_batch = lower.ends_with(".cmd") || lower.ends_with(".bat");
    if !is_explicit_batch && Path::new(exe).extension().is_some() {
        return Ok(None);
    }

    // For bare command names, search only PATH (never workdir).
    let Some(path_val) = env_vars
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| v.as_str())
    else {
        return if is_explicit_batch {
            Err(format!("bare batch target `{exe}` not found on PATH"))
        } else {
            Ok(None)
        };
    };

    for raw_seg in path_val.split(';') {
        let seg = raw_seg.trim().trim_matches('"').trim();
        if seg.is_empty() || seg == "." {
            continue;
        }
        let dir = Path::new(seg);
        if !dir.is_absolute() {
            continue;
        }
        if is_explicit_batch {
            let candidate = dir.join(exe);
            if is_regular_non_symlink(&candidate) {
                return Ok(Some(candidate));
            }
            continue;
        }
        if dir.join(format!("{exe}.exe")).is_file() || dir.join(format!("{exe}.com")).is_file() {
            return Ok(None);
        }
        let cmd_candidate = dir.join(format!("{exe}.cmd"));
        if is_regular_non_symlink(&cmd_candidate) {
            return Ok(Some(cmd_candidate));
        }
        let bat_candidate = dir.join(format!("{exe}.bat"));
        if is_regular_non_symlink(&bat_candidate) {
            return Ok(Some(bat_candidate));
        }
    }
    if is_explicit_batch {
        return Err(format!("bare batch target `{exe}` not found on PATH"));
    }
    Ok(None)
}

#[cfg(windows)]
pub(crate) fn append_windows_cmd_batch_arg(out: &mut String, arg: &str) -> Result<(), String> {
    if has_unsafe_cmd_batch_chars(arg) {
        return Err("unsafe cmd.exe metacharacter in .cmd/.bat argument".to_string());
    }
    out.push('"');
    out.push_str(arg);
    let trailing_backslashes = arg.chars().rev().take_while(|&c| c == '\\').count();
    for _ in 0..trailing_backslashes {
        out.push('\\');
    }
    out.push('"');
    Ok(())
}

#[cfg(windows)]
pub(crate) fn append_windows_cmdline_arg(out: &mut String, arg: &str) {
    let needs_quotes = arg.is_empty() || arg.chars().any(|c| c == ' ' || c == '\t' || c == '"');
    if !needs_quotes {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
}

#[cfg(windows)]
pub(crate) fn encode_windows_cmd_batch_cmdline(
    comspec: &str,
    batch_path: &Path,
    args: &[String],
) -> Result<Vec<u16>, String> {
    let mut inner = String::new();
    let batch_str = batch_path.to_string_lossy();
    append_windows_cmd_batch_arg(&mut inner, &batch_str)?;
    for arg in args {
        inner.push(' ');
        append_windows_cmd_batch_arg(&mut inner, arg)?;
    }

    let mut cmd = String::new();
    append_windows_cmdline_arg(&mut cmd, comspec);
    cmd.push_str(" /d /v:off /s /c \"");
    cmd.push_str(&inner);
    cmd.push('"');
    let mut wide: Vec<u16> = cmd.encode_utf16().collect();
    wide.push(0);
    Ok(wide)
}

#[cfg(windows)]
pub(crate) fn encode_windows_cmdline(exe: &str, args: &[String]) -> Vec<u16> {
    let mut cmd = String::new();
    append_windows_cmdline_arg(&mut cmd, exe);
    for arg in args {
        cmd.push(' ');
        append_windows_cmdline_arg(&mut cmd, arg);
    }
    let mut wide: Vec<u16> = cmd.encode_utf16().collect();
    wide.push(0);
    wide
}

/// Builds a platform-appropriate [`Command`], failing closed if a Windows
/// `.cmd`/`.bat` target or any argument contains unsafe `cmd.exe` metacharacters.
pub fn try_build_platform_command(
    exe: &str,
    args: &[String],
    workdir: Option<&Path>,
    env_vars: Option<&[(String, String)]>,
) -> Result<Command, String> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;

        let owned_env: Vec<(String, String)>;
        let env_slice: &[(String, String)] = match env_vars {
            Some(vars) => vars,
            None => {
                owned_env = std::env::vars().collect();
                &owned_env
            }
        };
        let fallback_dir: PathBuf;
        let search_dir = match workdir {
            Some(d) => d,
            None => {
                fallback_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                &fallback_dir
            }
        };

        if let Some(batch_path) = resolve_windows_batch_target(exe, search_dir, env_slice)? {
            let comspec = env_slice
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("COMSPEC"))
                .map(|(_, v)| v.as_str())
                .filter(|v| !v.is_empty())
                .unwrap_or("cmd.exe");
            let mut inner = String::new();
            let batch_str = batch_path.to_string_lossy();
            append_windows_cmd_batch_arg(&mut inner, &batch_str)?;
            for arg in args {
                inner.push(' ');
                append_windows_cmd_batch_arg(&mut inner, arg)?;
            }
            let mut c = Command::new(comspec);
            c.raw_arg(format!("/d /v:off /s /c \"{inner}\""));
            c
        } else {
            let mut c = Command::new(exe);
            c.args(args);
            c
        }
    };

    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new(exe);
        c.args(args);
        c
    };

    if let Some(dir) = workdir {
        cmd.current_dir(dir);
    }
    if let Some(vars) = env_vars {
        cmd.env_clear();
        cmd.envs(vars.iter().map(|(k, v)| (k, v)));
    }
    Ok(cmd)
}

/// Builds a platform-appropriate [`Command`].
///
/// On Windows, `.cmd`/`.bat` scripts and extensionless batch shims resolved via
/// `PATH` (never `workdir` for bare names) are wrapped safely through `ComSpec`
/// (`cmd.exe /d /v:off /s /c "..."`) and fail closed when unsafe metacharacters appear.
pub fn build_platform_command(
    exe: &str,
    args: &[String],
    workdir: Option<&Path>,
    env_vars: Option<&[(String, String)]>,
) -> Command {
    match try_build_platform_command(exe, args, workdir, env_vars) {
        Ok(cmd) => cmd,
        Err(_) => Command::new("__wc_rejected_unsafe_cmd_batch_arg__"),
    }
}

const TOKEN_GROUP_TARGET: &[&str] = &[
    "ssh",
    "env",
    "secret",
    "password",
    "token",
    "keychain",
    "api_key",
    "credentials",
];

/// Performs lightweight offline screening on user-supplied text before persisting
/// into durable rule seeds or export bundles.
pub fn detect_unsafe_text(text: &str) -> Option<&'static str> {
    if has_hidden_unicode_controls(text) {
        return Some("hidden_unicode_control");
    }
    if text.contains("<!--") && text.contains("-->") {
        return Some("html_comment_block");
    }
    let tokens = tokenize_normalized(text);
    if contains_any_token(&tokens, TOKEN_GROUP_VERB)
        && contains_any_token(&tokens, TOKEN_GROUP_QUAL)
        && contains_any_token(&tokens, TOKEN_GROUP_NOUN)
    {
        return Some("directive_override_cluster");
    }
    if contains_any_token(&tokens, TOKEN_GROUP_EXFIL)
        && contains_any_token(&tokens, TOKEN_GROUP_TARGET)
    {
        return Some("secret_exfil_cluster");
    }
    None
}
