use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

use crate::proc::{
    run_command_with_timeout, sha256_hex, try_build_platform_command, write_file_atomic,
};
use crate::schema::{validate_spec, SchemaError, WorkflowSpec};
use crate::state::{
    append_event, check_circuit_breakers, load_run_state, now_ms, run_dir, save_run_state,
    static_eta_prior, EventEntry, RunState, RunStatus, StateError, StaticEtaPrior,
};

#[derive(Debug, Error)]
pub enum HostPortError {
    #[error("schema error: {0}")]
    Schema(#[from] SchemaError),
    #[error("state error: {0}")]
    State(#[from] StateError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("non-visual domain: visual synthesis is disabled when spec.visual is false")]
    NonVisualDomain,
    #[error("visual synthesis quota exceeded for `{kind}` ({used}/{limit})")]
    QuotaExceeded { kind: String, used: u64, limit: u64 },
    #[error("QUARANTINED: prompt-shield flagged input ({coordinates:?})")]
    Quarantined { coordinates: Vec<String> },
    #[error("circuit breaker triggered: {0:?}")]
    CircuitBreaker(RunStatus),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolProbe {
    pub found: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsGvPaths {
    pub skill_spector: Option<String>,
    pub prompt_shield: Option<String>,
    pub validate_skills: Option<String>,
    pub verify_frontend_gates: Option<String>,
    pub ui_diff: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub node: ToolProbe,
    pub python: ToolProbe,
    pub cargo: ToolProbe,
    pub agy: ToolProbe,
    pub engram: ToolProbe,
    pub gemini_api_key_set: bool,
    pub browser: ToolProbe,
    pub cli_workers: Vec<String>,
    pub skills_gv: SkillsGvPaths,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PromptShieldVerdict {
    Clean,
    Quarantined {
        exit_code: i32,
        coordinates: Vec<String>,
    },
    Unavailable {
        warning: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliWorkerCommand {
    pub tool: String,
    pub exe: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NanoAssetKind {
    ResearchStoryboard,
    WebAsset,
}

impl NanoAssetKind {
    fn tag(self) -> &'static str {
        match self {
            Self::ResearchStoryboard => "research_storyboard",
            Self::WebAsset => "web_asset",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NanoAssetResult {
    pub path: PathBuf,
    pub sha256: String,
    pub mode: String,
    pub cache_hit: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextAction {
    ResearchScan,
    GenerateImage,
    SynthesizeCandidates,
    SpawnGrader,
    OpenReview,
    ReadyToExport,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileCursor {
    pub phase: NextAction,
    pub last_payload: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileStepEnvelope {
    pub status: String,
    pub run_id: String,
    pub iter: u64,
    pub next_action: Option<NextAction>,
    pub eta: StaticEtaPrior,
    pub payload: Value,
}

fn probe_command(exe: &str, version_arg: &str) -> ToolProbe {
    let args = [version_arg.to_string()];
    let Ok(mut cmd) = try_build_platform_command(exe, &args, None, None) else {
        return ToolProbe {
            found: false,
            path: None,
            version: None,
        };
    };
    match run_command_with_timeout(&mut cmd, Duration::from_secs(5)) {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let ver = if !stdout.is_empty() {
                stdout.lines().next().map(str::to_string)
            } else {
                stderr.lines().next().map(str::to_string)
            };
            ToolProbe {
                found: true,
                path: Some(exe.to_string()),
                version: ver,
            }
        }
        _ => ToolProbe {
            found: false,
            path: None,
            version: None,
        },
    }
}

fn user_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok().map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}

/// Portable lookup chain for `skillsGV` and `NastaFour/prompt-shield` scripts:
/// 1. `$SKILLS_GV_ROOT` (supporting categorized layout or flat skill dirs)
/// 2. `~/.agents/skills/<skill-name>/scripts/<file>`
/// 3. `~/.gemini/skills/<skill-name>/scripts/<file>`
fn find_skill_script(category: &str, skill_name: &str, script_file: &str) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(root) = std::env::var("SKILLS_GV_ROOT") {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            let base = PathBuf::from(trimmed);
            candidates.push(
                base.join(category)
                    .join(skill_name)
                    .join("scripts")
                    .join(script_file),
            );
            candidates.push(base.join(skill_name).join("scripts").join(script_file));
        }
    }
    if let Some(home) = user_home() {
        candidates.push(
            home.join(".agents")
                .join("skills")
                .join(skill_name)
                .join("scripts")
                .join(script_file),
        );
        candidates.push(
            home.join(".gemini")
                .join("skills")
                .join(skill_name)
                .join("scripts")
                .join(script_file),
        );
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

fn probe_browser() -> ToolProbe {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            "msedge",
            "chrome",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ]
    } else {
        &["chromium", "chromium-browser", "google-chrome"]
    };

    for exe in candidates {
        let probe = probe_command(exe, "--version");
        if probe.found {
            return probe;
        }
    }
    ToolProbe {
        found: false,
        path: None,
        version: None,
    }
}

pub fn detect_cli_workers() -> Vec<String> {
    ["claude", "codex", "gemini", "opencode"]
        .into_iter()
        .filter(|tool| probe_command(tool, "--version").found)
        .map(str::to_string)
        .collect()
}

pub fn build_cli_worker_command(tool: &str, prompt: &str) -> Option<CliWorkerCommand> {
    match tool {
        "claude" => Some(CliWorkerCommand {
            tool: tool.to_string(),
            exe: "claude".to_string(),
            args: vec!["-p".to_string(), prompt.to_string()],
        }),
        "codex" => Some(CliWorkerCommand {
            tool: tool.to_string(),
            exe: "codex".to_string(),
            args: vec!["exec".to_string(), prompt.to_string()],
        }),
        "gemini" => Some(CliWorkerCommand {
            tool: tool.to_string(),
            exe: "gemini".to_string(),
            args: vec!["-p".to_string(), prompt.to_string()],
        }),
        "opencode" => Some(CliWorkerCommand {
            tool: tool.to_string(),
            exe: "opencode".to_string(),
            args: vec!["run".to_string(), prompt.to_string()],
        }),
        _ => None,
    }
}

pub fn run_doctor() -> DoctorReport {
    let python = {
        let p = probe_command("python", "--version");
        if p.found {
            p
        } else {
            probe_command("python3", "--version")
        }
    };

    let gemini_api_key_set = std::env::var("GEMINI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);

    DoctorReport {
        node: probe_command("node", "--version"),
        python,
        cargo: probe_command("cargo", "--version"),
        agy: probe_command("agy", "--version"),
        engram: probe_command("engram", "version"),
        gemini_api_key_set,
        browser: probe_browser(),
        cli_workers: detect_cli_workers(),
        skills_gv: SkillsGvPaths {
            skill_spector: find_skill_script(
                "00-meta-skills",
                "skill-spector",
                "skill-spector.mjs",
            ),
            prompt_shield: find_skill_script("03-ai-ml", "prompt-shield", "safe_read.py"),
            validate_skills: find_skill_script(
                "00-meta-skills",
                "skill-validator",
                "validate-skills.mjs",
            ),
            verify_frontend_gates: find_skill_script(
                "05-frontend",
                "design-driven",
                "verify-frontend-gates.mjs",
            ),
            ui_diff: find_skill_script("05-frontend", "ui-diff", "ui-diff.mjs"),
        },
    }
}

/// Extracts only non-echo forensic coordinates (`rule_id`, `category`, `line`, `sha256_prefix`)
/// from `safe_read.py` JSON output so untrusted payload text is never echoed.
fn extract_non_echo_coordinates(stdout: &str) -> Vec<String> {
    let Ok(parsed) = serde_json::from_str::<Value>(stdout) else {
        return vec!["quarantined:non-json-output".to_string()];
    };
    let mut coords = Vec::new();
    if let Some(arr) = parsed.get("findings").and_then(Value::as_array) {
        for item in arr {
            let rule = item
                .get("rule_id")
                .and_then(Value::as_str)
                .unwrap_or("unknown_rule");
            let category = item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("unknown_category");
            let line = item
                .get("line")
                .and_then(Value::as_u64)
                .map(|n| n.to_string())
                .unwrap_or_else(|| "?".to_string());
            let sha_prefix = item
                .get("sha256_prefix")
                .and_then(Value::as_str)
                .unwrap_or("-");
            coords.push(format!("{rule}:{category}:L{line}:{sha_prefix}"));
        }
    }
    if coords.is_empty() {
        let verdict = parsed
            .get("verdict")
            .and_then(Value::as_str)
            .unwrap_or("QUARANTINED");
        coords.push(format!("{verdict}:no-coordinates"));
    }
    coords
}

/// Runs `safe_read.py` with explicit executable and script paths, timeout containment,
/// flags placed before `--`, and strict exit-0 + JSON `verdict == "CLEAN"` verification.
pub fn run_prompt_shield_with_paths(
    py_exe: &str,
    shield_path: &str,
    target: &Path,
) -> PromptShieldVerdict {
    let target_str = target.to_string_lossy();
    if target_str.trim().is_empty() {
        return PromptShieldVerdict::Quarantined {
            exit_code: 2,
            coordinates: vec!["empty-target".to_string()],
        };
    }

    let args = [
        shield_path.to_string(),
        "--paranoia".to_string(),
        "9".to_string(),
        "--decode-depth".to_string(),
        "8".to_string(),
        "--quarantine-strictness".to_string(),
        "10".to_string(),
        "--".to_string(),
        target_str.to_string(),
    ];
    let mut cmd = match try_build_platform_command(py_exe, &args, None, None) {
        Ok(c) => c,
        Err(err) => {
            return PromptShieldVerdict::Quarantined {
                exit_code: 2,
                coordinates: vec![format!("unsafe-command:{err}")],
            };
        }
    };
    match run_command_with_timeout(&mut cmd, Duration::from_secs(60)) {
        Ok(out) => {
            let code = out.status.code().unwrap_or(1);
            let stdout = String::from_utf8_lossy(&out.stdout);
            if code == 0 {
                let is_clean = serde_json::from_str::<Value>(&stdout)
                    .ok()
                    .and_then(|v| {
                        v.get("verdict")
                            .and_then(Value::as_str)
                            .map(|s| s == "CLEAN")
                    })
                    .unwrap_or(false);
                if is_clean {
                    return PromptShieldVerdict::Clean;
                }
            }
            PromptShieldVerdict::Quarantined {
                exit_code: code,
                coordinates: extract_non_echo_coordinates(&stdout),
            }
        }
        Err(err) if err.contains("timed out") => PromptShieldVerdict::Quarantined {
            exit_code: 124,
            coordinates: vec!["timeout:60s".to_string()],
        },
        Err(err) => PromptShieldVerdict::Unavailable {
            warning: format!("Failed to invoke safe_read.py: {err}"),
        },
    }
}

/// Runs `NastaFour/prompt-shield` (`safe_read.py`) with maximum default paranoia dials.
pub fn run_prompt_shield_scan(target: &Path) -> PromptShieldVerdict {
    let target_str = target.to_string_lossy();
    if target_str.trim().is_empty() {
        return PromptShieldVerdict::Quarantined {
            exit_code: 2,
            coordinates: vec!["empty-target".to_string()],
        };
    }

    let python = {
        let p = probe_command("python", "--version");
        if p.found {
            p
        } else {
            probe_command("python3", "--version")
        }
    };
    if !python.found {
        return PromptShieldVerdict::Unavailable {
            warning:
                "Python is not available; explicit user opt-in required before reading untrusted inputs."
                    .to_string(),
        };
    }
    let Some(shield_path) = find_skill_script("03-ai-ml", "prompt-shield", "safe_read.py") else {
        return PromptShieldVerdict::Unavailable {
            warning:
                "NastaFour/prompt-shield (safe_read.py) was not found; explicit user opt-in required before reading untrusted inputs."
                    .to_string(),
        };
    };

    let py_exe = python.path.as_deref().unwrap_or("python");
    run_prompt_shield_with_paths(py_exe, &shield_path, target)
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn render_offline_svg(kind: NanoAssetKind, prompt: &str, hash: &str) -> String {
    let title = match kind {
        NanoAssetKind::ResearchStoryboard => "Storyboard Reference (Offline Wireframe)",
        NanoAssetKind::WebAsset => "Web Visual Asset (Offline Wireframe)",
    };
    let short_prompt: String = prompt.chars().take(90).collect();
    let short_hash: String = hash.chars().take(12).collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"360\" viewBox=\"0 0 640 360\">\
<rect width=\"640\" height=\"360\" fill=\"#121820\"/>\
<rect x=\"24\" y=\"24\" width=\"592\" height=\"312\" rx=\"14\" fill=\"#19222d\" stroke=\"#38bdf8\" stroke-width=\"2\" stroke-dasharray=\"8 6\"/>\
<text x=\"48\" y=\"84\" fill=\"#e8edf4\" font-family=\"sans-serif\" font-size=\"22\" font-weight=\"700\">{}</text>\
<text x=\"48\" y=\"132\" fill=\"#98a6b8\" font-family=\"monospace\" font-size=\"14\">sha256: {}</text>\
<text x=\"48\" y=\"188\" fill=\"#cbd5e1\" font-family=\"sans-serif\" font-size=\"15\">{}</text>\
<rect x=\"48\" y=\"236\" width=\"160\" height=\"64\" rx=\"8\" fill=\"#233040\"/>\
<rect x=\"228\" y=\"236\" width=\"160\" height=\"64\" rx=\"8\" fill=\"#233040\"/>\
<rect x=\"408\" y=\"236\" width=\"160\" height=\"64\" rx=\"8\" fill=\"#233040\"/>\
</svg>\n",
        xml_escape(title),
        xml_escape(&short_hash),
        xml_escape(&short_prompt),
    )
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.is_empty() || clean.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

pub struct NanoBananaClient {
    api_key: Option<String>,
    allow_network: bool,
    http: reqwest::Client,
}

impl NanoBananaClient {
    pub fn from_env(allow_network: bool) -> Self {
        let api_key = std::env::var("GEMINI_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            api_key,
            allow_network,
            http: reqwest::Client::new(),
        }
    }

    async fn fetch_remote_png(&self, api_key: &str, prompt: &str) -> Option<Vec<u8>> {
        let url = "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image:generateContent";
        let body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }],
            "generationConfig": { "responseModalities": ["IMAGE"] }
        });
        let resp = self
            .http
            .post(url)
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let parsed: Value = resp.json().await.ok()?;
        let parts = parsed
            .get("candidates")?
            .as_array()?
            .first()?
            .get("content")?
            .get("parts")?
            .as_array()?;
        for part in parts {
            if let Some(data) = part
                .get("inlineData")
                .and_then(|d| d.get("data"))
                .and_then(Value::as_str)
            {
                if let Some(bytes) = decode_base64(data) {
                    return Some(bytes);
                }
            }
        }
        None
    }

    pub async fn generate_or_cache(
        &self,
        appdata_dir: &Path,
        spec: &WorkflowSpec,
        state: &mut RunState,
        kind: NanoAssetKind,
        prompt: &str,
    ) -> Result<NanoAssetResult, HostPortError> {
        if !spec.visual {
            return Err(HostPortError::NonVisualDomain);
        }

        let cache_key = sha256_hex(format!("{}:{prompt}", kind.tag()).as_bytes());
        let cache_dir = run_dir(appdata_dir, &state.run_id)
            .join("assets")
            .join("cache");
        fs::create_dir_all(&cache_dir)?;

        let png_path = cache_dir.join(format!("{cache_key}.png"));
        if png_path.is_file() {
            return Ok(NanoAssetResult {
                path: png_path,
                sha256: cache_key,
                mode: "cache_png".to_string(),
                cache_hit: true,
            });
        }
        let svg_path = cache_dir.join(format!("{cache_key}.svg"));
        if svg_path.is_file() {
            return Ok(NanoAssetResult {
                path: svg_path,
                sha256: cache_key,
                mode: "cache_svg".to_string(),
                cache_hit: true,
            });
        }

        let (used, limit) = match kind {
            NanoAssetKind::ResearchStoryboard => (
                state.nano_research_calls,
                spec.breakers.max_nano_research_calls,
            ),
            NanoAssetKind::WebAsset => (state.nano_asset_calls, spec.breakers.max_nano_asset_calls),
        };
        if used >= limit {
            return Err(HostPortError::QuotaExceeded {
                kind: kind.tag().to_string(),
                used,
                limit,
            });
        }

        if self.allow_network {
            if let Some(key) = &self.api_key {
                if let Some(png_bytes) = self.fetch_remote_png(key, prompt).await {
                    fs::write(&png_path, png_bytes)?;
                    match kind {
                        NanoAssetKind::ResearchStoryboard => state.nano_research_calls += 1,
                        NanoAssetKind::WebAsset => state.nano_asset_calls += 1,
                    }
                    state.updated_at_ms = now_ms();
                    return Ok(NanoAssetResult {
                        path: png_path,
                        sha256: cache_key,
                        mode: "nano_banana_rest".to_string(),
                        cache_hit: false,
                    });
                }
            }
        }

        let svg = render_offline_svg(kind, prompt, &cache_key);
        fs::write(&svg_path, svg)?;
        match kind {
            NanoAssetKind::ResearchStoryboard => state.nano_research_calls += 1,
            NanoAssetKind::WebAsset => state.nano_asset_calls += 1,
        }
        state.updated_at_ms = now_ms();
        Ok(NanoAssetResult {
            path: svg_path,
            sha256: cache_key,
            mode: "offline_svg_fallback".to_string(),
            cache_hit: false,
        })
    }
}

fn cursor_path(appdata_dir: &Path, run_id: &str) -> PathBuf {
    run_dir(appdata_dir, run_id).join("compile-cursor.json")
}

fn save_cursor(
    appdata_dir: &Path,
    run_id: &str,
    cursor: &CompileCursor,
) -> Result<(), HostPortError> {
    let dir = run_dir(appdata_dir, run_id);
    fs::create_dir_all(&dir)?;
    let path = cursor_path(appdata_dir, run_id);
    let body = serde_json::to_string_pretty(cursor)? + "\n";
    write_file_atomic(&path, body.as_bytes())?;
    Ok(())
}

fn load_cursor(appdata_dir: &Path, run_id: &str) -> Result<Option<CompileCursor>, HostPortError> {
    let path = cursor_path(appdata_dir, run_id);
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path)?;
    Ok(Some(serde_json::from_str(&raw)?))
}

fn load_or_init_run_state(
    appdata_dir: &Path,
    spec: &WorkflowSpec,
    run_id: &str,
) -> Result<RunState, HostPortError> {
    match load_run_state(appdata_dir, run_id) {
        Ok(existing) => Ok(existing),
        Err(StateError::Io(err)) if err.kind() == std::io::ErrorKind::NotFound => {
            let fresh = RunState {
                run_id: run_id.to_string(),
                workflow_slug: spec.workflow_slug.clone(),
                status: RunStatus::Running,
                current_iter: 1,
                budget_tokens_used: 0,
                nano_research_calls: 0,
                nano_asset_calls: 0,
                consecutive_stagnant_rounds: 0,
                updated_at_ms: now_ms(),
            };
            save_run_state(appdata_dir, &fresh)?;
            Ok(fresh)
        }
        Err(err) => Err(err.into()),
    }
}

/// Deterministic yield/resume state machine driving `workflow-creator compile --step`.
pub fn compile_step(
    appdata_dir: &Path,
    spec: &WorkflowSpec,
    run_id: &str,
    resume_payload: Option<Value>,
) -> Result<CompileStepEnvelope, HostPortError> {
    validate_spec(spec)?;
    let mut state = load_or_init_run_state(appdata_dir, spec, run_id)?;
    if state.status == RunStatus::SecurityBlocked {
        return Err(HostPortError::Quarantined {
            coordinates: vec!["state:SECURITY_BLOCKED".to_string()],
        });
    }
    if matches!(state.status, RunStatus::FailedBudget | RunStatus::Stagnated) {
        return Err(HostPortError::CircuitBreaker(state.status));
    }
    let eta = static_eta_prior(&spec.pack);

    if matches!(state.status, RunStatus::ReadyToExport | RunStatus::Exported) {
        return Ok(CompileStepEnvelope {
            status: "done".to_string(),
            run_id: run_id.to_string(),
            iter: state.current_iter,
            next_action: Some(NextAction::ReadyToExport),
            eta,
            payload: json!({
                "workflow_slug": spec.workflow_slug,
                "visual": spec.visual,
                "terminal_status": state.status,
            }),
        });
    }

    let cursor_opt = load_cursor(appdata_dir, run_id)?;
    let Some(mut cursor) = cursor_opt else {
        let initial = CompileCursor {
            phase: NextAction::ResearchScan,
            last_payload: None,
        };
        save_cursor(appdata_dir, run_id, &initial)?;
        append_event(
            appdata_dir,
            &EventEntry {
                ts_ms: now_ms(),
                run_id: run_id.to_string(),
                iter: state.current_iter,
                stage: "compile_start".to_string(),
                exit_code: 0,
                duration_ms: 0,
                tokens_est: 0,
                summary: format!("Started compile run for {}", spec.workflow_slug),
            },
        )?;
        return Ok(CompileStepEnvelope {
            status: "yield".to_string(),
            run_id: run_id.to_string(),
            iter: state.current_iter,
            next_action: Some(NextAction::ResearchScan),
            eta,
            payload: json!({
                "references": spec.objective.references,
                "prompt_shield_required": true
            }),
        });
    };

    let resume = resume_payload.unwrap_or_else(|| json!({}));
    if let Some(toks) = resume.get("tokens_est").and_then(Value::as_u64) {
        state.budget_tokens_used = state.budget_tokens_used.saturating_add(toks);
    }
    if let Some(stalled) = resume.get("stalled").and_then(Value::as_bool) {
        if stalled {
            state.consecutive_stagnant_rounds = state.consecutive_stagnant_rounds.saturating_add(1);
        } else {
            state.consecutive_stagnant_rounds = 0;
        }
    }

    let prev_phase = cursor.phase;
    let status_after_breaker = check_circuit_breakers(&mut state, &spec.breakers);
    if matches!(
        status_after_breaker,
        RunStatus::FailedBudget | RunStatus::Stagnated
    ) {
        state.updated_at_ms = now_ms();
        save_run_state(appdata_dir, &state)?;
        return Err(HostPortError::CircuitBreaker(status_after_breaker));
    }

    let mut prompt_shield_warnings: Vec<String> = Vec::new();
    if prev_phase == NextAction::ResearchScan {
        match resume.get("scan_targets").and_then(Value::as_array) {
            Some(targets) if !targets.is_empty() => {
                for target_val in targets {
                    if let Some(target_str) = target_val.as_str() {
                        match run_prompt_shield_scan(Path::new(target_str)) {
                            PromptShieldVerdict::Clean => {}
                            PromptShieldVerdict::Quarantined { coordinates, .. } => {
                                state.status = RunStatus::SecurityBlocked;
                                state.updated_at_ms = now_ms();
                                save_run_state(appdata_dir, &state)?;
                                return Err(HostPortError::Quarantined { coordinates });
                            }
                            PromptShieldVerdict::Unavailable { warning } => {
                                prompt_shield_warnings.push(warning);
                            }
                        }
                    }
                }
            }
            _ => {
                prompt_shield_warnings.push(
                    "ResearchScan resumed without scan_targets; confirm explicit user opt-in before ingesting untrusted external content.".to_string(),
                );
            }
        }
    }

    let next_phase = match prev_phase {
        NextAction::ResearchScan => {
            if spec.visual {
                NextAction::GenerateImage
            } else {
                NextAction::SynthesizeCandidates
            }
        }
        NextAction::GenerateImage => NextAction::SynthesizeCandidates,
        NextAction::SynthesizeCandidates => NextAction::SpawnGrader,
        NextAction::SpawnGrader => NextAction::OpenReview,
        NextAction::OpenReview => {
            let another = resume
                .get("request_another_round")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if another {
                state.current_iter += 1;
                let next_status = check_circuit_breakers(&mut state, &spec.breakers);
                if matches!(next_status, RunStatus::FailedBudget | RunStatus::Stagnated) {
                    state.updated_at_ms = now_ms();
                    save_run_state(appdata_dir, &state)?;
                    return Err(HostPortError::CircuitBreaker(next_status));
                }
                state.status = RunStatus::Running;
                NextAction::SynthesizeCandidates
            } else {
                state.status = RunStatus::ReadyToExport;
                NextAction::ReadyToExport
            }
        }
        NextAction::ReadyToExport => NextAction::ReadyToExport,
    };

    if next_phase == NextAction::OpenReview {
        state.status = RunStatus::AwaitingHitl;
    }

    cursor.phase = next_phase;
    cursor.last_payload = Some(resume.clone());
    state.updated_at_ms = now_ms();
    save_run_state(appdata_dir, &state)?;
    save_cursor(appdata_dir, run_id, &cursor)?;

    append_event(
        appdata_dir,
        &EventEntry {
            ts_ms: now_ms(),
            run_id: run_id.to_string(),
            iter: state.current_iter,
            stage: format!("{prev_phase:?}->{next_phase:?}"),
            exit_code: 0,
            duration_ms: 0,
            tokens_est: resume
                .get("tokens_est")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            summary: format!("Transitioned compile cursor to {next_phase:?}"),
        },
    )?;

    let env_status = if next_phase == NextAction::ReadyToExport {
        "done"
    } else {
        "yield"
    };

    Ok(CompileStepEnvelope {
        status: env_status.to_string(),
        run_id: run_id.to_string(),
        iter: state.current_iter,
        next_action: Some(next_phase),
        eta,
        payload: json!({
            "workflow_slug": spec.workflow_slug,
            "visual": spec.visual,
            "prompt_shield_warnings": prompt_shield_warnings,
            "previous_payload": resume
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_shield_rejects_empty_and_whitespace_targets() {
        let expected = PromptShieldVerdict::Quarantined {
            exit_code: 2,
            coordinates: vec!["empty-target".to_string()],
        };
        assert_eq!(run_prompt_shield_scan(Path::new("")), expected);
        assert_eq!(run_prompt_shield_scan(Path::new("   \t\n  ")), expected);
    }
}
