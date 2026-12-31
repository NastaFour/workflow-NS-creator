use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

pub const ALLOWED_ANTIGRAVITY_KEYS: &[&str] = &[
    "name",
    "displayName",
    "version",
    "description",
    "logo",
    "suggestedPrompts",
    "author",
    "homepage",
    "repository",
    "disabled",
];

pub const ALLOWED_LOGO_EXTS: &[&str] = &[".png", ".svg", ".jpg", ".jpeg", ".webp"];

pub const BUILTIN_PACKS: &[&str] = &[
    "web-localhost",
    "assisted-external",
    "roblox-vfx",
    "roblox-3d",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PackMetadata {
    pub visual: bool,
    pub launch_cmd: &'static str,
    pub ready_probe_kind: &'static str,
    pub ready_probe_url: Option<&'static str>,
    pub ttl_secs: u64,
    pub kill_on_cleanup: bool,
    pub log_watch_globs: &'static [&'static str],
    pub mutex_name: Option<&'static str>,
    pub compute_min_secs: u64,
    pub compute_max_secs: u64,
    pub expected_checkpoints: &'static str,
}

pub fn pack_metadata(pack: &str) -> PackMetadata {
    match pack {
        "web-localhost" => PackMetadata {
            visual: true,
            launch_cmd: "npm run dev -- --port {port}",
            ready_probe_kind: "http_get",
            ready_probe_url: Some("http://127.0.0.1:{port}/"),
            ttl_secs: 45,
            kill_on_cleanup: true,
            log_watch_globs: &[],
            mutex_name: None,
            compute_min_secs: 25,
            compute_max_secs: 90,
            expected_checkpoints: "1-2 HITL checkpoints",
        },
        "assisted-external" => PackMetadata {
            visual: true,
            launch_cmd: "echo staged-for-external-engine",
            ready_probe_kind: "log_glob",
            ready_probe_url: None,
            ttl_secs: 60,
            kill_on_cleanup: false,
            log_watch_globs: &["Editor.log", "Saved/Logs/*.log"],
            mutex_name: None,
            compute_min_secs: 15,
            compute_max_secs: 45,
            expected_checkpoints: "user observation turnaround",
        },
        "roblox-vfx" => PackMetadata {
            visual: true,
            launch_cmd: "echo roblox-studio-ready",
            ready_probe_kind: "log_glob",
            ready_probe_url: None,
            ttl_secs: 90,
            kill_on_cleanup: false,
            log_watch_globs: &["logs/*.log"],
            mutex_name: Some("roblox-studio"),
            compute_min_secs: 45,
            compute_max_secs: 180,
            expected_checkpoints: "1-2 HITL checkpoints",
        },
        "roblox-3d" => PackMetadata {
            visual: true,
            launch_cmd: "echo roblox-studio-3d-ready",
            ready_probe_kind: "log_glob",
            ready_probe_url: None,
            ttl_secs: 120,
            kill_on_cleanup: false,
            log_watch_globs: &["logs/*.log"],
            mutex_name: Some("roblox-studio"),
            compute_min_secs: 60,
            compute_max_secs: 210,
            expected_checkpoints: "1-2 HITL checkpoints",
        },
        _ => PackMetadata {
            visual: true,
            launch_cmd: "npm run dev -- --port {port}",
            ready_probe_kind: "http_get",
            ready_probe_url: Some("http://127.0.0.1:{port}/"),
            ttl_secs: 45,
            kill_on_cleanup: true,
            log_watch_globs: &[],
            mutex_name: None,
            compute_min_secs: 10,
            compute_max_secs: 30,
            expected_checkpoints: "1 HITL checkpoint",
        },
    }
}

#[derive(Debug, Error)]
pub enum SchemaError {
    #[error("invalid slug `{0}`: must be non-empty lowercase kebab-case")]
    InvalidSlug(String),
    #[error("invalid threshold `{field}`={value}: must be within [0.0, 1.0]")]
    InvalidThreshold { field: &'static str, value: f64 },
    #[error("invalid breaker `{field}`={value}: must be > 0")]
    InvalidBreaker { field: &'static str, value: u64 },
    #[error("invalid plugin.json: {0}")]
    InvalidPluginJson(String),
    #[error("invalid SKILL.md frontmatter: {0}")]
    InvalidSkillFrontmatter(String),
    #[error("could not resolve OS local app-data directory")]
    AppDataUnavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowSpec {
    pub spec_version: String,
    pub workflow_slug: String,
    pub display_name: String,
    pub visual: bool,
    pub pack: String,
    pub preview_profile: PreviewProfile,
    pub export_target_dir: String,
    pub objective: ObjectiveContract,
    pub floors: FloorThresholds,
    pub breakers: CircuitBreakers,
}

impl WorkflowSpec {
    pub fn sample(slug: &str, pack: &str, export_target_dir: &str) -> Self {
        let meta = pack_metadata(pack);
        let ready_probe = ReadyProbe {
            kind: meta.ready_probe_kind.to_string(),
            url: meta.ready_probe_url.map(str::to_string),
        };
        let log_watch_globs = meta
            .log_watch_globs
            .iter()
            .map(|g| (*g).to_string())
            .collect();
        let mutex = meta.mutex_name.map(str::to_string);

        let display_name = slug
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        Self {
            spec_version: "1.0".to_string(),
            workflow_slug: slug.to_string(),
            display_name,
            visual: meta.visual,
            pack: pack.to_string(),
            preview_profile: PreviewProfile {
                launch_cmd: meta.launch_cmd.to_string(),
                ready_probe,
                capture_cmd: None,
                ttl_secs: meta.ttl_secs,
                kill_on_cleanup: meta.kill_on_cleanup,
                log_watch_globs,
                mutex_name: mutex,
            },
            export_target_dir: export_target_dir.to_string(),
            objective: ObjectiveContract {
                primary_goal: format!(
                    "Produce verified deliverables for {slug} respecting engineering floors."
                ),
                ears_requirements: vec![
                    "WHEN verifying outputs THE SYSTEM SHALL pass all deterministic floor checks."
                        .to_string(),
                ],
                non_goals: vec![
                    "Do not copy trademarked assets or proprietary fonts from external references."
                        .to_string(),
                ],
                references: vec![],
            },
            floors: FloorThresholds::default(),
            breakers: CircuitBreakers::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewProfile {
    pub launch_cmd: String,
    pub ready_probe: ReadyProbe,
    pub capture_cmd: Option<String>,
    pub ttl_secs: u64,
    pub kill_on_cleanup: bool,
    pub log_watch_globs: Vec<String>,
    pub mutex_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadyProbe {
    pub kind: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObjectiveContract {
    pub primary_goal: String,
    pub ears_requirements: Vec<String>,
    pub non_goals: Vec<String>,
    pub references: Vec<ReferenceItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceItem {
    pub kind: String,
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FloorThresholds {
    pub security_pass: f64,
    pub effectiveness_pass1: f64,
    pub reliability_pass3: f64,
    pub objective_alignment: f64,
}

impl Default for FloorThresholds {
    fn default() -> Self {
        Self {
            security_pass: 1.0,
            effectiveness_pass1: 0.9,
            reliability_pass3: 0.8,
            objective_alignment: 0.85,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CircuitBreakers {
    pub max_iterations: u64,
    pub max_inner_retries: u64,
    pub max_candidates_per_iter: u64,
    pub max_budget_tokens: u64,
    pub max_nano_research_calls: u64,
    pub max_nano_asset_calls: u64,
    pub stagnation_rounds: u64,
}

impl Default for CircuitBreakers {
    fn default() -> Self {
        Self {
            max_iterations: 6,
            max_inner_retries: 2,
            max_candidates_per_iter: 3,
            max_budget_tokens: 250_000,
            max_nano_research_calls: 4,
            max_nano_asset_calls: 6,
            stagnation_rounds: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedConfig {
    pub schema_version: String,
    pub variance_level: f64,
    pub freeze_learning: bool,
    pub memory_recall_max_tokens: u64,
    pub memory_recall_top_k: u64,
    pub personal_memory_enabled: bool,
    pub research_prompt_shield: bool,
    pub verify_cmd: Option<String>,
    pub log_watch_globs: Vec<String>,
}

impl Default for ExportedConfig {
    fn default() -> Self {
        Self {
            schema_version: "1.0".to_string(),
            variance_level: 0.35,
            freeze_learning: false,
            memory_recall_max_tokens: 1400,
            memory_recall_top_k: 8,
            personal_memory_enabled: true,
            research_prompt_shield: true,
            verify_cmd: None,
            log_watch_globs: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowManifest {
    pub schema_version: String,
    pub workflow_slug: String,
    pub created_by: String,
    pub exported_at_utc: String,
    pub validation: ValidationMeta,
    pub files: Vec<ManifestFileEntry>,
    pub security_receipt: SecurityReceipt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationMeta {
    pub agy_validated: bool,
    pub validated_agy_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFileEntry {
    pub rel_path: String,
    pub sha256: String,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityReceipt {
    pub scanner_mode: String,
    pub skill_spector_exit: Option<i32>,
    pub prompt_shield_exit: Option<i32>,
    pub audited_at_utc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationRecord {
    pub schema_version: String,
    pub id: String,
    pub workflow_slug: String,
    pub topic_key: String,
    pub title: String,
    pub r#type: String,
    pub layer: String,
    pub motif_tags: Vec<String>,
    pub scope: String,
    pub content: String,
    pub provenance: ObservationProvenance,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationProvenance {
    pub run_id: String,
    pub artifact_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalsSpec {
    pub schema_version: String,
    pub cases: Vec<EvalCase>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalCase {
    pub id: String,
    pub kind: String,
    pub target: Option<String>,
    pub pattern: Option<String>,
    pub expected: Option<Value>,
    pub cmd: Option<Value>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginAuthor {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginJsonAllowed {
    pub name: String,
    #[serde(rename = "displayName", skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(rename = "suggestedPrompts", skip_serializing_if = "Option::is_none")]
    pub suggested_prompts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<PluginAuthor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalPluginManifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: PluginAuthor,
    pub skills: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewLease {
    pub run_id: String,
    pub pid: u32,
    pub process_creation_time: String,
    pub port: u16,
    pub ttl_ms: u64,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvaluationReport {
    pub candidate_id: String,
    pub stage0_pass: bool,
    pub stage1_pass1: f64,
    pub reliability_pass3: Option<f64>,
    pub functional: f64,
    pub aesthetic: f64,
    pub alignment: f64,
    pub tokens_est: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinalistCard {
    pub candidate_id: String,
    pub label: String,
    pub scores: EvaluationReport,
    pub artifacts: Vec<String>,
    pub dominated_by: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedbackSubmission {
    pub winner_id: String,
    pub feedback_scope: String,
    pub notes: String,
    pub active_human_review_ms: u64,
    pub request_another_round: bool,
}

pub fn is_valid_kebab_slug(slug: &str) -> bool {
    if slug.is_empty() || slug.starts_with('-') || slug.ends_with('-') || slug.contains("--") {
        return false;
    }
    slug.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn validate_spec(spec: &WorkflowSpec) -> Result<(), SchemaError> {
    if !is_valid_kebab_slug(&spec.workflow_slug) {
        return Err(SchemaError::InvalidSlug(spec.workflow_slug.clone()));
    }
    if !is_valid_kebab_slug(&spec.pack) {
        return Err(SchemaError::InvalidSlug(spec.pack.clone()));
    }
    if spec.display_name.trim().is_empty()
        || spec.display_name.contains('\r')
        || spec.display_name.contains('\n')
        || spec.display_name.contains('\0')
        || spec.display_name.contains("---")
    {
        return Err(SchemaError::InvalidSkillFrontmatter(
            "`display_name` must be non-empty and free of newlines, NUL, or `---`".to_string(),
        ));
    }

    for (field, value) in [
        ("security_pass", spec.floors.security_pass),
        ("effectiveness_pass1", spec.floors.effectiveness_pass1),
        ("reliability_pass3", spec.floors.reliability_pass3),
        ("objective_alignment", spec.floors.objective_alignment),
    ] {
        if !(0.0..=1.0).contains(&value) || value.is_nan() {
            return Err(SchemaError::InvalidThreshold { field, value });
        }
    }

    for (field, value) in [
        ("max_iterations", spec.breakers.max_iterations),
        (
            "max_candidates_per_iter",
            spec.breakers.max_candidates_per_iter,
        ),
        ("max_budget_tokens", spec.breakers.max_budget_tokens),
        ("stagnation_rounds", spec.breakers.stagnation_rounds),
    ] {
        if value == 0 {
            return Err(SchemaError::InvalidBreaker { field, value });
        }
    }

    Ok(())
}

pub fn validate_antigravity_plugin_json(value: &Value) -> Result<(), SchemaError> {
    let obj = value
        .as_object()
        .ok_or_else(|| SchemaError::InvalidPluginJson("root must be a JSON object".to_string()))?;

    let allowed: BTreeSet<&str> = ALLOWED_ANTIGRAVITY_KEYS.iter().copied().collect();
    for key in obj.keys() {
        if !allowed.contains(key.as_str()) {
            return Err(SchemaError::InvalidPluginJson(format!(
                "disallowed top-level key `{key}`"
            )));
        }
    }

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| SchemaError::InvalidPluginJson("missing string `name`".to_string()))?;
    if !is_valid_kebab_slug(name) {
        return Err(SchemaError::InvalidSlug(name.to_string()));
    }

    let description = obj
        .get("description")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            SchemaError::InvalidPluginJson("missing string `description`".to_string())
        })?;
    if description.trim().is_empty() {
        return Err(SchemaError::InvalidPluginJson(
            "`description` must be non-empty".to_string(),
        ));
    }

    if let Some(logo) = obj.get("logo") {
        let logo_str = logo
            .as_str()
            .ok_or_else(|| SchemaError::InvalidPluginJson("`logo` must be a string".to_string()))?;
        let lower = logo_str.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || logo_str.starts_with('/')
            || logo_str.starts_with('\\')
            || (logo_str.len() >= 2 && logo_str.as_bytes()[1] == b':')
            || logo_str.split(['/', '\\']).any(|seg| seg == "..")
        {
            return Err(SchemaError::InvalidPluginJson(format!(
                "`logo` must be a relative path inside the plugin: `{logo_str}`"
            )));
        }
        if !ALLOWED_LOGO_EXTS.iter().any(|ext| lower.ends_with(ext)) {
            return Err(SchemaError::InvalidPluginJson(format!(
                "`logo` must end in a supported image extension: `{logo_str}`"
            )));
        }
    }

    if let Some(prompts) = obj.get("suggestedPrompts") {
        let arr = prompts.as_array().ok_or_else(|| {
            SchemaError::InvalidPluginJson("`suggestedPrompts` must be an array".to_string())
        })?;
        if arr.len() > 3 {
            return Err(SchemaError::InvalidPluginJson(format!(
                "`suggestedPrompts` allows at most 3 items, found {}",
                arr.len()
            )));
        }
        for item in arr {
            let s = item.as_str().ok_or_else(|| {
                SchemaError::InvalidPluginJson(
                    "`suggestedPrompts` entries must be strings".to_string(),
                )
            })?;
            if s.trim().is_empty() {
                return Err(SchemaError::InvalidPluginJson(
                    "`suggestedPrompts` entries must be non-empty".to_string(),
                ));
            }
        }
    }

    Ok(())
}

fn strip_matching_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &trimmed[1..trimmed.len() - 1];
        }
    }
    trimmed
}

fn decode_yaml_hex_escape(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    digits: usize,
    prefix: char,
    out: &mut String,
) {
    let mut hex = String::with_capacity(digits);
    for _ in 0..digits {
        match chars.next() {
            Some(c) => hex.push(c),
            None => break,
        }
    }
    if hex.len() == digits && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        if let Ok(code) = u32::from_str_radix(&hex, 16) {
            if let Some(ch) = char::from_u32(code) {
                out.push(ch);
                return;
            }
        }
    }
    out.push('\\');
    out.push(prefix);
    out.push_str(&hex);
}

fn decode_yaml_double_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('0') => out.push('\0'),
            Some('a') => out.push('\x07'),
            Some('b') => out.push('\x08'),
            Some('t') | Some('\t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('v') => out.push('\x0B'),
            Some('f') => out.push('\x0C'),
            Some('r') => out.push('\r'),
            Some('e') => out.push('\x1B'),
            Some(' ') => out.push(' '),
            Some('"') => out.push('"'),
            Some('/') => out.push('/'),
            Some('\\') => out.push('\\'),
            Some('N') => out.push('\u{0085}'),
            Some('_') => out.push('\u{00A0}'),
            Some('L') => out.push('\u{2028}'),
            Some('P') => out.push('\u{2029}'),
            Some('\n') => {
                while matches!(chars.peek(), Some(' ' | '\t')) {
                    let _ = chars.next();
                }
            }
            Some('\r') => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                while matches!(chars.peek(), Some(' ' | '\t')) {
                    let _ = chars.next();
                }
            }
            Some('x') => decode_yaml_hex_escape(&mut chars, 2, 'x', &mut out),
            Some('u') => decode_yaml_hex_escape(&mut chars, 4, 'u', &mut out),
            Some('U') => decode_yaml_hex_escape(&mut chars, 8, 'U', &mut out),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn decode_yaml_single_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\'' && chars.peek() == Some(&'\'') {
            let _ = chars.next();
            out.push('\'');
        } else {
            out.push(ch);
        }
    }
    out
}

fn unquote_yaml_scalar(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if first == b'"' && last == b'"' {
            return decode_yaml_double_quoted(&trimmed[1..trimmed.len() - 1]);
        }
        if first == b'\'' && last == b'\'' {
            return decode_yaml_single_quoted(&trimmed[1..trimmed.len() - 1]);
        }
    }
    trimmed.to_string()
}

fn split_yaml_key_value(line: &str) -> Option<(String, &str)> {
    let mut in_quote: Option<char> = None;
    let mut chars = line.char_indices().peekable();
    let mut colon_idx: Option<usize> = None;

    while let Some((idx, ch)) = chars.next() {
        match in_quote {
            Some('"') => {
                if ch == '\\' {
                    let _ = chars.next();
                } else if ch == '"' {
                    in_quote = None;
                }
            }
            Some('\'') => {
                if ch == '\'' {
                    if let Some(&(_, '\'')) = chars.peek() {
                        let _ = chars.next();
                    } else {
                        in_quote = None;
                    }
                }
            }
            Some(_) => {
                in_quote = None;
            }
            None => match ch {
                '"' | '\'' => in_quote = Some(ch),
                ':' => {
                    colon_idx = Some(idx);
                    break;
                }
                _ => {}
            },
        }
    }

    let idx = colon_idx?;
    let raw_key = line[..idx].trim();
    if raw_key.is_empty() {
        return None;
    }
    let key = unquote_yaml_scalar(raw_key).trim().to_string();
    Some((key, &line[idx + 1..]))
}

fn split_tool_tokens_plain(raw: &str, tokens: &mut Vec<String>) {
    let mut cur = String::new();
    let mut paren_depth: usize = 0;

    for ch in raw.chars() {
        match ch {
            '(' => {
                paren_depth += 1;
                cur.push(ch);
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                cur.push(ch);
            }
            '[' | ']' | ',' if paren_depth == 0 => {
                let tok = strip_matching_quotes(&cur).trim();
                if !tok.is_empty() {
                    tokens.push(tok.to_string());
                }
                cur.clear();
            }
            c if c.is_whitespace() && paren_depth == 0 => {
                let tok = strip_matching_quotes(&cur).trim();
                if !tok.is_empty() {
                    tokens.push(tok.to_string());
                }
                cur.clear();
            }
            c => cur.push(c),
        }
    }

    let tok = strip_matching_quotes(&cur).trim();
    if !tok.is_empty() {
        tokens.push(tok.to_string());
    }
}

fn has_unclosed_yaml_quote(s: &str) -> bool {
    let mut in_quote: Option<char> = None;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match in_quote {
            Some('"') => {
                if ch == '\\' {
                    let _ = chars.next();
                } else if ch == '"' {
                    in_quote = None;
                }
            }
            Some('\'') => {
                if ch == '\'' {
                    if chars.peek() == Some(&'\'') {
                        let _ = chars.next();
                    } else {
                        in_quote = None;
                    }
                }
            }
            Some(_) => {
                in_quote = None;
            }
            None => {
                if ch == '"' || ch == '\'' {
                    in_quote = Some(ch);
                }
            }
        }
    }
    in_quote.is_some()
}

fn flush_allowed_tool_segment(cur: &mut String, tokens: &mut Vec<String>, depth: usize) {
    let trimmed = cur.trim();
    if !trimmed.is_empty() {
        let decoded = unquote_yaml_scalar(trimmed);
        if !decoded.trim().is_empty() {
            if decoded != trimmed && depth < 4 {
                tokens.extend(parse_allowed_tool_tokens_depth(&decoded, depth + 1));
            } else {
                split_tool_tokens_plain(&decoded, tokens);
            }
        }
    }
    cur.clear();
}

fn parse_allowed_tool_tokens(raw: &str) -> Vec<String> {
    parse_allowed_tool_tokens_depth(raw, 0)
}

fn parse_allowed_tool_tokens_depth(raw: &str, depth: usize) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_quote: Option<char> = None;
    let mut paren_depth: usize = 0;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        match in_quote {
            Some('"') => {
                cur.push(ch);
                if ch == '\\' {
                    if let Some(escaped) = chars.next() {
                        cur.push(escaped);
                    }
                } else if ch == '"' {
                    in_quote = None;
                }
            }
            Some('\'') => {
                cur.push(ch);
                if ch == '\'' {
                    if chars.peek() == Some(&'\'') {
                        if let Some(next_q) = chars.next() {
                            cur.push(next_q);
                        }
                    } else {
                        in_quote = None;
                    }
                }
            }
            Some(_) => {
                cur.push(ch);
                in_quote = None;
            }
            None => match ch {
                '"' | '\'' => {
                    in_quote = Some(ch);
                    cur.push(ch);
                }
                '(' => {
                    paren_depth += 1;
                    cur.push(ch);
                }
                ')' => {
                    paren_depth = paren_depth.saturating_sub(1);
                    cur.push(ch);
                }
                '[' | ']' | ',' if paren_depth == 0 => {
                    flush_allowed_tool_segment(&mut cur, &mut tokens, depth);
                }
                c if c.is_whitespace() && paren_depth == 0 => {
                    flush_allowed_tool_segment(&mut cur, &mut tokens, depth);
                }
                c => cur.push(c),
            },
        }
    }

    flush_allowed_tool_segment(&mut cur, &mut tokens, depth);
    tokens
}

fn is_forbidden_bash_tool(tok: &str) -> bool {
    let normalized: String = tok
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .flat_map(char::to_lowercase)
        .collect();
    matches!(
        normalized.as_str(),
        "bash" | "bash(*)" | "bash(*:*)" | "bash(**)"
    )
}

pub fn validate_skill_frontmatter(content: &str, expected_slug: &str) -> Result<(), SchemaError> {
    let trimmed = content.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Err(SchemaError::InvalidSkillFrontmatter(
            "missing opening `---` delimiter".to_string(),
        ));
    }

    let mut name: Option<String> = None;
    let mut description: Option<String> = None;
    let mut allowed_tools_seen = false;
    let mut allowed_tools_parts: Vec<String> = Vec::new();
    let mut in_allowed_tools_block = false;
    let mut block_key_indent: usize = 0;
    let mut closed = false;

    for line in lines {
        let line_trimmed = line.trim();
        if line_trimmed == "---" {
            closed = true;
            break;
        }

        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();

        if in_allowed_tools_block {
            if let Some(last) = allowed_tools_parts.last_mut() {
                if has_unclosed_yaml_quote(last) {
                    last.push('\n');
                    last.push_str(line);
                    continue;
                }
            }
            if line_trimmed.is_empty() || line_trimmed.starts_with('#') {
                continue;
            }
            let is_seq_item = line_trimmed.starts_with('-')
                && (line_trimmed.len() == 1 || line_trimmed.as_bytes()[1].is_ascii_whitespace());
            if is_seq_item {
                let after_dash = line_trimmed[1..].trim();
                if !after_dash.is_empty() {
                    allowed_tools_parts.push(after_dash.to_string());
                }
                continue;
            }
            if indent > block_key_indent {
                if let Some(last) = allowed_tools_parts.last_mut() {
                    last.push('\n');
                    last.push_str(line);
                } else {
                    allowed_tools_parts.push(line_trimmed.to_string());
                }
                continue;
            }
            in_allowed_tools_block = false;
        }

        if indent > 0 {
            continue;
        }

        let Some((key, rest)) = split_yaml_key_value(line) else {
            continue;
        };

        match key.as_str() {
            "name" => {
                if name.is_some() {
                    return Err(SchemaError::InvalidSkillFrontmatter(
                        "duplicate top-level key `name`".to_string(),
                    ));
                }
                name = Some(strip_matching_quotes(rest).trim().to_string());
            }
            "description" => {
                if description.is_some() {
                    return Err(SchemaError::InvalidSkillFrontmatter(
                        "duplicate top-level key `description`".to_string(),
                    ));
                }
                let raw_desc = rest.trim();
                if matches!(raw_desc, ">" | "|" | ">-" | "|-" | ">+" | "|+") {
                    return Err(SchemaError::InvalidSkillFrontmatter(format!(
                        "block scalar indicator `{raw_desc}` is forbidden in `description`"
                    )));
                }
                description = Some(strip_matching_quotes(raw_desc).to_string());
            }
            "allowed-tools" => {
                if allowed_tools_seen {
                    return Err(SchemaError::InvalidSkillFrontmatter(
                        "duplicate top-level key `allowed-tools`".to_string(),
                    ));
                }
                allowed_tools_seen = true;
                in_allowed_tools_block = true;
                block_key_indent = indent;
                let inline = rest.trim();
                if !inline.is_empty() {
                    allowed_tools_parts.push(inline.to_string());
                }
            }
            _ => {}
        }
    }

    if !closed {
        return Err(SchemaError::InvalidSkillFrontmatter(
            "missing closing `---` delimiter".to_string(),
        ));
    }

    let actual_name = name.ok_or_else(|| {
        SchemaError::InvalidSkillFrontmatter("missing required `name` field".to_string())
    })?;
    if !is_valid_kebab_slug(&actual_name) || actual_name != expected_slug {
        return Err(SchemaError::InvalidSkillFrontmatter(format!(
            "`name` ({actual_name}) must match slug `{expected_slug}`"
        )));
    }

    let desc = description.ok_or_else(|| {
        SchemaError::InvalidSkillFrontmatter("missing required `description` field".to_string())
    })?;
    if desc.trim().is_empty() || desc.len() >= 1024 {
        return Err(SchemaError::InvalidSkillFrontmatter(format!(
            "`description` length must be 1..1023 non-whitespace chars, got {}",
            desc.len()
        )));
    }

    for part in allowed_tools_parts {
        for tok in parse_allowed_tool_tokens(&part) {
            if is_forbidden_bash_tool(&tok) {
                return Err(SchemaError::InvalidSkillFrontmatter(format!(
                    "unrestricted shell permission `{tok}` is forbidden in `allowed-tools`"
                )));
            }
        }
    }

    Ok(())
}

pub fn resolve_os_appdata_dir() -> Result<PathBuf, SchemaError> {
    if let Ok(custom) = std::env::var("WC_APPDATA_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            if !local.trim().is_empty() {
                return Ok(PathBuf::from(local));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return Ok(PathBuf::from(profile).join("AppData").join("Local"));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return Ok(PathBuf::from(home)
                    .join("Library")
                    .join("Application Support"));
            }
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return Ok(PathBuf::from(xdg));
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return Ok(PathBuf::from(home).join(".local").join("share"));
            }
        }
    }

    Err(SchemaError::AppDataUnavailable)
}
