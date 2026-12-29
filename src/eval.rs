use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::export::{scan_bundle_static, ExportError, SecurityFinding};
use crate::schema::{EvalCase, EvalsSpec, EvaluationReport, FinalistCard, FloorThresholds};

#[derive(Debug, Error)]
pub enum EvalError {
    #[error("export scan error: {0}")]
    Scan(#[from] ExportError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage0Result {
    pub pass: bool,
    pub findings: Vec<SecurityFinding>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage1CaseResult {
    pub id: String,
    pub kind: String,
    pub pass: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stage1Result {
    pub pass: bool,
    pub passed: usize,
    pub total: usize,
    pub pass1_rate: f64,
    pub error_fingerprint: Option<String>,
    pub stalled: bool,
    pub results: Vec<Stage1CaseResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbPairwiseVote {
    pub winner_ab: String,
    pub winner_ba: String,
}

/// Separate post-HITL telemetry. Deliberately never passed into `rank_stage2_finalists`
/// so pre-review ranking stays independent of human turnaround time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetProductivityMetric {
    pub round: u64,
    pub active_human_review_ms: u64,
    pub hitl_rework_turns: u64,
}

/// Stage 0 deterministic security & static floor check (`$0` LLM tokens).
pub fn run_stage0(candidate_dir: &Path, expected_slug: &str) -> Result<Stage0Result, EvalError> {
    let start = Instant::now();
    let findings = scan_bundle_static(candidate_dir, expected_slug)?;
    let duration_ms = start.elapsed().as_millis() as u64;
    Ok(Stage0Result {
        pass: findings.is_empty(),
        findings,
        duration_ms,
    })
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn get_by_dot_path<'a>(root: &'a Value, dot_path: &str) -> Option<&'a Value> {
    let mut cur = root;
    for part in dot_path.split('.').filter(|s| !s.is_empty()) {
        cur = cur.get(part)?;
    }
    Some(cur)
}

fn parse_command_spec(cmd: &Value) -> Option<(String, Vec<String>)> {
    if let Some(arr) = cmd.as_array() {
        let mut items = Vec::with_capacity(arr.len());
        for v in arr {
            items.push(v.as_str()?.to_string());
        }
        let first = items.first()?.clone();
        return Some((first, items.into_iter().skip(1).collect()));
    }
    if let Some(raw) = cmd.as_str() {
        let mut parts = Vec::new();
        let mut cur = String::new();
        let mut in_quotes = false;
        for ch in raw.chars() {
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
        if !cur.is_empty() {
            parts.push(cur);
        }
        let first = parts.first()?.clone();
        return Some((first, parts.into_iter().skip(1).collect()));
    }
    None
}

/// Checks simple literal or `^`/`$` line-anchored patterns without pulling in the `regex` crate.
fn pattern_present_in_text(text: &str, pattern: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    if let Some(inner) = pattern.strip_prefix('^').and_then(|s| s.strip_suffix('$')) {
        return text.lines().any(|line| line == inner);
    }
    if let Some(prefix) = pattern.strip_prefix('^') {
        return text.lines().any(|line| line.starts_with(prefix));
    }
    if let Some(suffix) = pattern.strip_suffix('$') {
        return text.lines().any(|line| line.ends_with(suffix));
    }
    text.contains(pattern)
}

fn resolve_confined_target(workdir: &Path, target: &str) -> Result<std::path::PathBuf, String> {
    if target.is_empty()
        || target.starts_with('/')
        || target.starts_with('\\')
        || target.contains(':')
        || target.contains('\0')
        || target.split(['/', '\\']).any(|seg| seg == "..")
    {
        return Err(format!("unsafe target path: {target}"));
    }
    let joined = workdir.join(target);
    if joined.exists() {
        let canon_root =
            fs::canonicalize(workdir).map_err(|e| format!("cannot canonicalize workdir: {e}"))?;
        let canon_target =
            fs::canonicalize(&joined).map_err(|e| format!("cannot canonicalize target: {e}"))?;
        if !canon_target.starts_with(&canon_root) {
            return Err(format!("target escapes workdir: {target}"));
        }
        return Ok(canon_target);
    }
    Ok(joined)
}

fn evaluate_case(case: &EvalCase, workdir: &Path, allow_exec: bool) -> Stage1CaseResult {
    match case.kind.as_str() {
        "file_exists" => {
            let target = case.target.as_deref().unwrap_or("");
            let path = match resolve_confined_target(workdir, target) {
                Ok(p) => p,
                Err(msg) => {
                    return Stage1CaseResult {
                        id: case.id.clone(),
                        kind: case.kind.clone(),
                        pass: false,
                        detail: msg,
                    };
                }
            };
            let pass = path.exists();
            Stage1CaseResult {
                id: case.id.clone(),
                kind: case.kind.clone(),
                pass,
                detail: if pass {
                    "exists".to_string()
                } else {
                    format!("missing: {target}")
                },
            }
        }
        "json_key_equals" => {
            let target = case.target.as_deref().unwrap_or("");
            let path = match resolve_confined_target(workdir, target) {
                Ok(p) => p,
                Err(msg) => {
                    return Stage1CaseResult {
                        id: case.id.clone(),
                        kind: case.kind.clone(),
                        pass: false,
                        detail: msg,
                    };
                }
            };
            let Ok(raw) = fs::read_to_string(&path) else {
                return Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: format!("missing: {target}"),
                };
            };
            let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
                return Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: format!("invalid json: {target}"),
                };
            };
            let dot = case.pattern.as_deref().unwrap_or("");
            let actual = get_by_dot_path(&parsed, dot);
            let pass = actual.is_some() && actual == case.expected.as_ref();
            Stage1CaseResult {
                id: case.id.clone(),
                kind: case.kind.clone(),
                pass,
                detail: if pass {
                    "matched".to_string()
                } else {
                    format!("value mismatch at {dot}")
                },
            }
        }
        "regex_absent" => {
            let target = case.target.as_deref().unwrap_or("");
            let path = match resolve_confined_target(workdir, target) {
                Ok(p) => p,
                Err(msg) => {
                    return Stage1CaseResult {
                        id: case.id.clone(),
                        kind: case.kind.clone(),
                        pass: false,
                        detail: msg,
                    };
                }
            };
            let Ok(raw) = fs::read_to_string(&path) else {
                return Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: format!("missing: {target}"),
                };
            };
            let pat = case.pattern.as_deref().unwrap_or("");
            let matched = pattern_present_in_text(&raw, pat);
            Stage1CaseResult {
                id: case.id.clone(),
                kind: case.kind.clone(),
                pass: !matched,
                detail: if matched {
                    format!("forbidden pattern matched: {pat}")
                } else {
                    "absent".to_string()
                },
            }
        }
        "command_exit_zero" => {
            if !allow_exec {
                return Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: "command_exit_zero disabled without --allow-exec".to_string(),
                };
            }
            let Some(cmd) = case.cmd.as_ref().and_then(parse_command_spec) else {
                return Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: "invalid or empty cmd".to_string(),
                };
            };
            match Command::new(&cmd.0)
                .args(&cmd.1)
                .current_dir(workdir)
                .env_clear()
                .envs(crate::preview::scrub_secret_env_vars(std::env::vars()))
                .output()
            {
                Ok(out) if out.status.success() => Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: true,
                    detail: "exit 0".to_string(),
                },
                Ok(out) => Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: format!("exit {}", out.status.code().unwrap_or(1)),
                },
                Err(err) => Stage1CaseResult {
                    id: case.id.clone(),
                    kind: case.kind.clone(),
                    pass: false,
                    detail: err.to_string(),
                },
            }
        }
        other => Stage1CaseResult {
            id: case.id.clone(),
            kind: other.to_string(),
            pass: false,
            detail: format!("unsupported assertion kind: {other}"),
        },
    }
}

/// Evaluates Stage-1 deterministic cases with explicit execution gating and computes
/// a failure fingerprint + stall flag.
pub fn run_stage1_with_options(
    spec: &EvalsSpec,
    workdir: &Path,
    previous_fingerprint: Option<&str>,
    artifact_hash_changed: bool,
    allow_exec: bool,
) -> Stage1Result {
    let results: Vec<Stage1CaseResult> = spec
        .cases
        .iter()
        .map(|c| evaluate_case(c, workdir, allow_exec))
        .collect();
    let passed = results.iter().filter(|r| r.pass).count();
    let total = results.len();
    let pass1_rate = if total == 0 {
        0.0
    } else {
        passed as f64 / total as f64
    };
    let pass = total > 0 && passed == total;

    let error_fingerprint = if pass {
        None
    } else if total == 0 {
        Some(sha256_hex("empty_evals"))
    } else {
        let mut failed_lines: Vec<String> = results
            .iter()
            .filter(|r| !r.pass)
            .map(|r| format!("{}:{}", r.id, r.detail))
            .collect();
        failed_lines.sort();
        Some(sha256_hex(&failed_lines.join("\n")))
    };

    let stalled = match (&error_fingerprint, previous_fingerprint) {
        (Some(cur), Some(prev)) => cur == prev && !artifact_hash_changed,
        _ => false,
    };

    Stage1Result {
        pass,
        passed,
        total,
        pass1_rate,
        error_fingerprint,
        stalled,
        results,
    }
}

/// Evaluates Stage-1 deterministic cases with `allow_exec = false` and computes
/// a failure fingerprint + stall flag.
pub fn run_stage1(
    spec: &EvalsSpec,
    workdir: &Path,
    previous_fingerprint: Option<&str>,
    artifact_hash_changed: bool,
) -> Stage1Result {
    run_stage1_with_options(
        spec,
        workdir,
        previous_fingerprint,
        artifact_hash_changed,
        false,
    )
}

/// Resolves position-swapped `(A,B)/(B,A)` blind comparison votes deterministically.
pub fn resolve_ab_tiebreak(
    a: &EvaluationReport,
    b: &EvaluationReport,
    vote: &AbPairwiseVote,
) -> String {
    if vote.winner_ab == vote.winner_ba {
        return vote.winner_ab.clone();
    }
    match a.functional.total_cmp(&b.functional) {
        std::cmp::Ordering::Greater => a.candidate_id.clone(),
        std::cmp::Ordering::Less => b.candidate_id.clone(),
        std::cmp::Ordering::Equal => match a.alignment.total_cmp(&b.alignment) {
            std::cmp::Ordering::Greater => a.candidate_id.clone(),
            std::cmp::Ordering::Less => b.candidate_id.clone(),
            std::cmp::Ordering::Equal => match a.tokens_est.cmp(&b.tokens_est) {
                std::cmp::Ordering::Less => a.candidate_id.clone(),
                std::cmp::Ordering::Greater => b.candidate_id.clone(),
                std::cmp::Ordering::Equal => {
                    if a.candidate_id <= b.candidate_id {
                        a.candidate_id.clone()
                    } else {
                        b.candidate_id.clone()
                    }
                }
            },
        },
    }
}

/// Ranks Stage-2 finalists after hard Stage-0, effectiveness, and alignment floor gates.
/// Rejects cosmetic reward hacking and caps output at `max_finalists.min(3)`.
pub fn rank_stage2_finalists(
    reports: &[EvaluationReport],
    floors: &FloorThresholds,
    max_finalists: usize,
) -> Vec<FinalistCard> {
    let cap = max_finalists.min(3);
    if cap == 0 {
        return Vec::new();
    }

    let eligible: Vec<&EvaluationReport> = reports
        .iter()
        .filter(|r| {
            r.stage0_pass
                && r.stage1_pass1 >= floors.effectiveness_pass1
                && r.alignment >= floors.objective_alignment
        })
        .collect();

    if eligible.is_empty() {
        return Vec::new();
    }

    let mut chosen: Vec<(&EvaluationReport, &'static str)> = Vec::new();

    let mean_score = |r: &EvaluationReport| (r.functional + r.aesthetic + r.alignment) / 3.0;

    if let Some(balanced) = eligible.iter().copied().max_by(|a, b| {
        mean_score(a)
            .total_cmp(&mean_score(b))
            .then_with(|| a.functional.total_cmp(&b.functional))
            .then_with(|| b.tokens_est.cmp(&a.tokens_est))
    }) {
        chosen.push((balanced, "Balanced"));
    }

    if chosen.len() < cap {
        if let Some(craft) = eligible
            .iter()
            .copied()
            .filter(|r| !chosen.iter().any(|(c, _)| c.candidate_id == r.candidate_id))
            .max_by(|a, b| {
                a.aesthetic
                    .total_cmp(&b.aesthetic)
                    .then_with(|| a.alignment.total_cmp(&b.alignment))
            })
        {
            chosen.push((craft, "Highest Craft"));
        }
    }

    if chosen.len() < cap {
        if let Some(lean) = eligible
            .iter()
            .copied()
            .filter(|r| !chosen.iter().any(|(c, _)| c.candidate_id == r.candidate_id))
            .min_by(|a, b| {
                a.tokens_est
                    .cmp(&b.tokens_est)
                    .then_with(|| b.functional.total_cmp(&a.functional))
            })
        {
            chosen.push((lean, "Fastest/Leanest"));
        }
    }

    chosen
        .into_iter()
        .map(|(r, label)| FinalistCard {
            candidate_id: r.candidate_id.clone(),
            label: label.to_string(),
            scores: r.clone(),
            artifacts: Vec::new(),
            dominated_by: None,
        })
        .collect()
}

/// Runs `trial_groups` groups of 3 consecutive trials on the winning export candidate.
pub fn run_pass3<F>(mut trial: F, trial_groups: usize) -> f64
where
    F: FnMut() -> bool,
{
    if trial_groups == 0 {
        return 0.0;
    }
    let mut consecutive_pass_groups = 0usize;
    for _ in 0..trial_groups {
        let ok = trial() && trial() && trial();
        if ok {
            consecutive_pass_groups += 1;
        }
    }
    consecutive_pass_groups as f64 / trial_groups as f64
}
