use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tempfile::Builder;
use thiserror::Error;

use crate::schema::{CircuitBreakers, SchemaError};

#[derive(Debug, Error)]
pub enum StateError {
    #[error("schema error: {0}")]
    Schema(#[from] SchemaError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("snapshot not found for iter {0}")]
    SnapshotNotFound(u64),
    #[error("invalid run_id `{0}`: must match [A-Za-z0-9_-]{{1,64}}")]
    InvalidRunId(String),
    #[error("overlapping paths forbidden: {0}")]
    OverlappingPaths(String),
}

pub fn is_valid_run_id(run_id: &str) -> bool {
    !run_id.is_empty()
        && run_id.len() <= 64
        && run_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn ensure_valid_run_id(run_id: &str) -> Result<(), StateError> {
    if !is_valid_run_id(run_id) {
        return Err(StateError::InvalidRunId(run_id.to_string()));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunStatus {
    Running,
    AwaitingHitl,
    ReadyToExport,
    Exported,
    FailedBudget,
    Stagnated,
    SecurityBlocked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunState {
    pub run_id: String,
    pub workflow_slug: String,
    pub status: RunStatus,
    pub current_iter: u64,
    pub budget_tokens_used: u64,
    pub nano_research_calls: u64,
    pub nano_asset_calls: u64,
    pub consecutive_stagnant_rounds: u64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEntry {
    pub ts_ms: i64,
    pub run_id: String,
    pub iter: u64,
    pub stage: String,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub tokens_est: u64,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueEntry {
    pub issue_id: String,
    pub iter: u64,
    pub axis: String,
    pub fingerprint: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaticEtaPrior {
    pub pack: String,
    pub compute_min_secs: u64,
    pub compute_max_secs: u64,
    pub expected_checkpoints: String,
}

pub fn static_eta_prior(pack: &str) -> StaticEtaPrior {
    match pack {
        "web-localhost" => StaticEtaPrior {
            pack: pack.to_string(),
            compute_min_secs: 25,
            compute_max_secs: 90,
            expected_checkpoints: "1-2 HITL checkpoints".to_string(),
        },
        "assisted-external" => StaticEtaPrior {
            pack: pack.to_string(),
            compute_min_secs: 15,
            compute_max_secs: 45,
            expected_checkpoints: "user observation turnaround".to_string(),
        },
        "roblox-vfx" => StaticEtaPrior {
            pack: pack.to_string(),
            compute_min_secs: 45,
            compute_max_secs: 180,
            expected_checkpoints: "1-2 HITL checkpoints".to_string(),
        },
        _ => StaticEtaPrior {
            pack: pack.to_string(),
            compute_min_secs: 10,
            compute_max_secs: 30,
            expected_checkpoints: "1 HITL checkpoint".to_string(),
        },
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn estimate_tokens(text_chars: usize, image_bytes: u64) -> u64 {
    let text_tokens = (text_chars as u64).div_ceil(4);
    let image_tokens = image_bytes.div_ceil(1024);
    text_tokens.saturating_add(image_tokens)
}

pub fn run_dir(appdata_dir: &Path, run_id: &str) -> PathBuf {
    appdata_dir
        .join("WorkflowCreator")
        .join("runs")
        .join(run_id)
}

pub fn save_run_state(appdata_dir: &Path, state: &RunState) -> Result<PathBuf, StateError> {
    ensure_valid_run_id(&state.run_id)?;
    let dir = run_dir(appdata_dir, &state.run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("state.json");
    let tmp = dir.join(format!("state.{}.tmp", now_ms()));
    let body = serde_json::to_string_pretty(state)? + "\n";
    fs::write(&tmp, body)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

pub fn load_run_state(appdata_dir: &Path, run_id: &str) -> Result<RunState, StateError> {
    ensure_valid_run_id(run_id)?;
    let path = run_dir(appdata_dir, run_id).join("state.json");
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn append_event(appdata_dir: &Path, event: &EventEntry) -> Result<(), StateError> {
    ensure_valid_run_id(&event.run_id)?;
    let dir = run_dir(appdata_dir, &event.run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("events.jsonl");
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let line = serde_json::to_string(event)?;
    writeln!(file, "{line}")?;
    Ok(())
}

pub fn record_issue(
    appdata_dir: &Path,
    run_id: &str,
    issue: IssueEntry,
) -> Result<Vec<IssueEntry>, StateError> {
    ensure_valid_run_id(run_id)?;
    let mut issues = load_issues(appdata_dir, run_id)?;
    if !issues
        .iter()
        .any(|existing| existing.fingerprint == issue.fingerprint)
    {
        issues.push(issue);
    }
    let dir = run_dir(appdata_dir, run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("issues.json");
    let tmp = dir.join(format!("issues.{}.tmp", now_ms()));
    fs::write(&tmp, serde_json::to_string_pretty(&issues)? + "\n")?;
    fs::rename(&tmp, &path)?;
    Ok(issues)
}

pub fn load_issues(appdata_dir: &Path, run_id: &str) -> Result<Vec<IssueEntry>, StateError> {
    ensure_valid_run_id(run_id)?;
    let path = run_dir(appdata_dir, run_id).join("issues.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn canonicalize_existing_or_parent(path: &Path) -> Result<PathBuf, std::io::Error> {
    let absolute = if path.is_relative() {
        std::env::current_dir()?.join(path)
    } else {
        path.to_path_buf()
    };
    let mut resolved = PathBuf::new();
    let mut missing_tail: Vec<std::ffi::OsString> = Vec::new();

    for comp in absolute.components() {
        match comp {
            Component::Prefix(p) => {
                resolved.push(p.as_os_str());
            }
            Component::RootDir => {
                resolved.push(comp.as_os_str());
            }
            Component::CurDir => {}
            Component::Normal(seg) => {
                if missing_tail.is_empty() {
                    let candidate = resolved.join(seg);
                    if candidate.exists() {
                        resolved = fs::canonicalize(&candidate)?;
                    } else {
                        if !resolved.as_os_str().is_empty() && resolved.exists() {
                            resolved = fs::canonicalize(&resolved)?;
                        }
                        missing_tail.push(seg.to_os_string());
                    }
                } else {
                    missing_tail.push(seg.to_os_string());
                }
            }
            Component::ParentDir => {
                if !missing_tail.is_empty() {
                    let _ = missing_tail.pop();
                } else {
                    if !resolved.as_os_str().is_empty() && resolved.exists() {
                        resolved = fs::canonicalize(&resolved)?;
                    }
                    let _ = resolved.pop();
                }
            }
        }
    }

    if !resolved.as_os_str().is_empty() && resolved.exists() {
        resolved = fs::canonicalize(&resolved)?;
    }
    for part in missing_tail {
        resolved.push(part);
    }
    Ok(resolved)
}

fn ensure_disjoint_paths(a: &Path, b: &Path, label: &str) -> Result<(), StateError> {
    let canon_a = canonicalize_existing_or_parent(a)?;
    let canon_b = canonicalize_existing_or_parent(b)?;
    if canon_a.starts_with(&canon_b) || canon_b.starts_with(&canon_a) {
        return Err(StateError::OverlappingPaths(format!(
            "{label}: `{}` overlaps `{}`",
            canon_a.display(),
            canon_b.display()
        )));
    }
    Ok(())
}

fn staged_replace_dir(src: &Path, dst: &Path) -> Result<(), StateError> {
    if !src.is_dir() {
        return Err(StateError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("source path is not a directory: {}", src.display()),
        )));
    }
    let parent = match dst.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;

    let staging = Builder::new()
        .prefix(".wc-swap-stage-")
        .tempdir_in(parent)?;
    copy_dir_recursive(src, staging.path())?;
    let staging_path = staging.keep();

    if dst.exists() {
        let backup = Builder::new()
            .prefix(".wc-swap-backup-")
            .tempdir_in(parent)?;
        let backup_path = backup.keep();
        if let Err(err) = fs::remove_dir(&backup_path) {
            let _ = fs::remove_dir_all(&staging_path);
            return Err(err.into());
        }
        if let Err(err) = fs::rename(dst, &backup_path) {
            let _ = fs::remove_dir_all(&staging_path);
            return Err(err.into());
        }
        if let Err(err) = fs::rename(&staging_path, dst) {
            let _ = fs::rename(&backup_path, dst);
            let _ = fs::remove_dir_all(&staging_path);
            return Err(err.into());
        }
        let _ = fs::remove_dir_all(&backup_path);
    } else if let Err(err) = fs::rename(&staging_path, dst) {
        let _ = fs::remove_dir_all(&staging_path);
        return Err(err.into());
    }
    Ok(())
}

pub fn snapshot_iteration(
    appdata_dir: &Path,
    run_id: &str,
    iter: u64,
    workspace_dir: &Path,
) -> Result<PathBuf, StateError> {
    ensure_valid_run_id(run_id)?;
    if !workspace_dir.is_dir() {
        return Err(StateError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "workspace path is not a directory: {}",
                workspace_dir.display()
            ),
        )));
    }
    let dest = run_dir(appdata_dir, run_id)
        .join("snapshots")
        .join(format!("iter-{iter}"));
    ensure_disjoint_paths(workspace_dir, appdata_dir, "workspace/appdata")?;
    ensure_disjoint_paths(workspace_dir, &dest, "workspace/snapshot")?;
    staged_replace_dir(workspace_dir, &dest)?;
    Ok(dest)
}

/// Restores workspace files from `snapshots/iter-<target_iter>` while leaving
/// `issues.json` untouched so defect clusters feed back into the next iteration.
pub fn rollback_to_iteration(
    appdata_dir: &Path,
    run_id: &str,
    target_iter: u64,
    workspace_dir: &Path,
) -> Result<(), StateError> {
    ensure_valid_run_id(run_id)?;
    let src = run_dir(appdata_dir, run_id)
        .join("snapshots")
        .join(format!("iter-{target_iter}"));
    ensure_disjoint_paths(workspace_dir, appdata_dir, "workspace/appdata")?;
    ensure_disjoint_paths(workspace_dir, &src, "workspace/snapshot")?;
    if !src.exists() {
        return Err(StateError::SnapshotNotFound(target_iter));
    }
    if !src.is_dir() {
        return Err(StateError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("snapshot path is not a directory: {}", src.display()),
        )));
    }
    if workspace_dir.exists() && !workspace_dir.is_dir() {
        return Err(StateError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "workspace path is not a directory: {}",
                workspace_dir.display()
            ),
        )));
    }
    staged_replace_dir(&src, workspace_dir)?;
    Ok(())
}

pub fn check_circuit_breakers(state: &mut RunState, breakers: &CircuitBreakers) -> RunStatus {
    if state.budget_tokens_used > breakers.max_budget_tokens
        || state.current_iter > breakers.max_iterations
    {
        state.status = RunStatus::FailedBudget;
        return state.status;
    }
    if state.consecutive_stagnant_rounds >= breakers.stagnation_rounds {
        state.status = RunStatus::Stagnated;
        return state.status;
    }
    state.status
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}
