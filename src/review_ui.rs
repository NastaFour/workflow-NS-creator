use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, Mutex};
use tokio::task::JoinHandle;

use crate::proc::{detect_unsafe_text, is_safe_relative_path, sha256_hex, write_file_atomic};
use crate::schema::{FeedbackSubmission, FinalistCard};
use crate::state::{
    append_event, is_valid_run_id, now_ms, run_dir, EventEntry, StateError, StaticEtaPrior,
};

const REVIEW_HTML: &str = include_str!("review_ui.html");

#[derive(Debug, Error)]
pub enum ReviewUiError {
    #[error("csprng error: {0}")]
    Random(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("state error: {0}")]
    State(#[from] StateError),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovedRuleSeed {
    pub schema_version: String,
    pub topic_key: String,
    pub title: String,
    pub r#type: String,
    pub layer: String,
    pub content: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewStatePayload {
    pub run_id: String,
    pub eta: StaticEtaPrior,
    pub finalists: Vec<FinalistCard>,
    pub diagnostic_enabled: bool,
}

#[derive(Serialize)]
struct ReviewStateResponse<'a> {
    #[serde(flatten)]
    state: &'a ReviewStatePayload,
    artifact_token: &'a str,
}

#[derive(Clone)]
struct SharedReviewState {
    appdata_dir: PathBuf,
    expected_host: String,
    token: String,
    artifact_token: String,
    payload: Arc<ReviewStatePayload>,
    feedback_tx: Arc<Mutex<Option<oneshot::Sender<FeedbackSubmission>>>>,
}

pub struct RunningReviewServer {
    pub addr: SocketAddr,
    pub port: u16,
    pub token: String,
    pub artifact_token: String,
    pub review_url: String,
    pub shutdown_tx: Option<oneshot::Sender<()>>,
    pub feedback_rx: Option<oneshot::Receiver<FeedbackSubmission>>,
    pub handle: JoinHandle<()>,
}

impl RunningReviewServer {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.handle.await;
    }
}

pub fn generate_session_token() -> Result<String, ReviewUiError> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf).map_err(|err| ReviewUiError::Random(err.to_string()))?;
    Ok(hex::encode(buf))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn check_host(shared: &SharedReviewState, headers: &HeaderMap) -> Result<(), StatusCode> {
    let host_ok = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(|h| h == shared.expected_host)
        .unwrap_or(false);
    if !host_ok {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(())
}

fn authorize_header_only(
    shared: &SharedReviewState,
    headers: &HeaderMap,
    expected_token: &str,
) -> Result<(), StatusCode> {
    check_host(shared, headers)?;
    let provided = headers.get("x-wc-token").and_then(|v| v.to_str().ok());
    match provided {
        Some(tok) if constant_time_eq(tok.as_bytes(), expected_token.as_bytes()) => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

fn authorize_header_or_query(
    shared: &SharedReviewState,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    expected_token: &str,
) -> Result<(), StatusCode> {
    check_host(shared, headers)?;
    let provided = if let Some(hdr) = headers.get("x-wc-token") {
        hdr.to_str().ok()
    } else {
        query.get("token").map(String::as_str)
    };
    match provided {
        Some(tok) if constant_time_eq(tok.as_bytes(), expected_token.as_bytes()) => Ok(()),
        _ => Err(StatusCode::FORBIDDEN),
    }
}

pub(crate) fn is_valid_candidate_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("txt") | Some("md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

async fn handle_review_page(
    State(shared): State<SharedReviewState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    if let Err(code) = authorize_header_or_query(&shared, &headers, &query, &shared.token) {
        return code.into_response();
    }
    let mut resp = Html(REVIEW_HTML).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'",
        ),
    );
    resp.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    resp.headers_mut()
        .insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    resp
}

async fn handle_state(State(shared): State<SharedReviewState>, headers: HeaderMap) -> Response {
    if let Err(code) = authorize_header_only(&shared, &headers, &shared.token) {
        return code.into_response();
    }
    let dto = ReviewStateResponse {
        state: shared.payload.as_ref(),
        artifact_token: &shared.artifact_token,
    };
    let mut resp = Json(dto).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

async fn handle_artifact(
    State(shared): State<SharedReviewState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
    AxumPath((candidate_id, rel_path)): AxumPath<(String, String)>,
) -> Response {
    if let Err(code) = authorize_header_or_query(&shared, &headers, &query, &shared.artifact_token)
    {
        return code.into_response();
    }
    if !is_valid_candidate_id(&candidate_id) || !is_safe_relative_path(&rel_path) {
        return StatusCode::FORBIDDEN.into_response();
    }

    let candidates_dir = run_dir(&shared.appdata_dir, &shared.payload.run_id).join("candidates");
    let Ok(canon_candidates) = fs::canonicalize(&candidates_dir) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cand_root = candidates_dir.join(&candidate_id);
    let Ok(canon_root) = fs::canonicalize(&cand_root) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !canon_root.starts_with(&canon_candidates) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let joined = canon_root.join(&rel_path);
    let Ok(canon_target) = fs::canonicalize(&joined) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !canon_target.starts_with(&canon_root) || !canon_target.is_file() {
        return StatusCode::FORBIDDEN.into_response();
    }

    let Ok(bytes) = fs::read(&canon_target) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let ctype = guess_content_type(&canon_target);
    let mut resp = (StatusCode::OK, bytes).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    resp.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "sandbox allow-scripts; default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'",
        ),
    );
    resp.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    resp
}

fn persist_feedback(
    appdata_dir: &Path,
    run_id: &str,
    submission: &FeedbackSubmission,
) -> Result<PathBuf, ReviewUiError> {
    let dir = run_dir(appdata_dir, run_id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("feedback.json");
    let body = serde_json::to_string_pretty(submission)? + "\n";
    write_file_atomic(&path, body.as_bytes())?;

    if submission.feedback_scope == "workflow_rule" && !submission.notes.trim().is_empty() {
        let trimmed = submission.notes.trim();
        let digest = sha256_hex(trimmed.as_bytes());
        let short_hash = &digest[..12.min(digest.len())];
        let title_line = trimmed.lines().next().unwrap_or("Approved workflow rule");
        let title: String = title_line.chars().take(80).collect();
        let seed = ApprovedRuleSeed {
            schema_version: "1.0".to_string(),
            topic_key: format!("workflow-rule/{run_id}/{short_hash}"),
            title,
            r#type: "pattern".to_string(),
            layer: "floor_invariant".to_string(),
            content: trimmed.to_string(),
            updated_at_ms: now_ms(),
        };
        let rules_path = dir.join("approved-rules.jsonl");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(rules_path)?;
        let line = serde_json::to_string(&seed)?;
        writeln!(file, "{line}")?;
    }

    append_event(
        appdata_dir,
        &EventEntry {
            ts_ms: now_ms(),
            run_id: run_id.to_string(),
            iter: 0,
            stage: "hitl_feedback".to_string(),
            exit_code: 0,
            duration_ms: submission.active_human_review_ms,
            tokens_est: 0,
            summary: format!(
                "winner={} scope={} another_round={}",
                submission.winner_id, submission.feedback_scope, submission.request_another_round
            ),
        },
    )?;
    Ok(path)
}

pub fn load_finalists(
    appdata_dir: &Path,
    run_id: &str,
) -> Result<Vec<FinalistCard>, ReviewUiError> {
    if !is_valid_run_id(run_id) {
        return Err(ReviewUiError::State(StateError::InvalidRunId(
            run_id.to_string(),
        )));
    }
    let path = run_dir(appdata_dir, run_id).join("finalists.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

fn validate_feedback(sub: &FeedbackSubmission) -> bool {
    is_valid_candidate_id(&sub.winner_id)
        && matches!(
            sub.feedback_scope.as_str(),
            "exemplar_tweak" | "workflow_rule"
        )
        && detect_unsafe_text(&sub.winner_id).is_none()
        && detect_unsafe_text(&sub.notes).is_none()
}

async fn handle_feedback(
    State(shared): State<SharedReviewState>,
    headers: HeaderMap,
    Json(submission): Json<FeedbackSubmission>,
) -> Response {
    if let Err(code) = authorize_header_only(&shared, &headers, &shared.token) {
        return code.into_response();
    }
    if !validate_feedback(&submission) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "winner_id must be a valid candidate identifier (ASCII alphanumeric, '-', or '_'), feedback_scope must be exemplar_tweak or workflow_rule, and fields must pass safe-text checks"
            })),
        )
            .into_response();
    }
    if persist_feedback(&shared.appdata_dir, &shared.payload.run_id, &submission).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if let Some(tx) = shared.feedback_tx.lock().await.take() {
        let _ = tx.send(submission);
    }
    (StatusCode::OK, Json(serde_json::json!({ "ok": true }))).into_response()
}

pub async fn start_review_server(
    appdata_dir: PathBuf,
    state: ReviewStatePayload,
) -> Result<RunningReviewServer, ReviewUiError> {
    if !is_valid_run_id(&state.run_id) {
        return Err(ReviewUiError::State(StateError::InvalidRunId(
            state.run_id.clone(),
        )));
    }
    let token = generate_session_token()?;
    let artifact_token = generate_session_token()?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let port = addr.port();
    let expected_host = format!("127.0.0.1:{port}");
    let review_url = format!("http://{expected_host}/__review?token={token}");

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    let (feedback_tx, feedback_rx) = oneshot::channel::<FeedbackSubmission>();

    let shared = SharedReviewState {
        appdata_dir,
        expected_host,
        token: token.clone(),
        artifact_token: artifact_token.clone(),
        payload: Arc::new(state),
        feedback_tx: Arc::new(Mutex::new(Some(feedback_tx))),
    };

    let app = Router::new()
        .route("/__review", get(handle_review_page))
        .route("/__api/state", get(handle_state))
        .route("/__artifacts/{candidate_id}/{*path}", get(handle_artifact))
        .route("/__api/feedback", post(handle_feedback))
        .with_state(shared);

    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok(RunningReviewServer {
        addr,
        port,
        token,
        artifact_token,
        review_url,
        shutdown_tx: Some(shutdown_tx),
        feedback_rx: Some(feedback_rx),
        handle,
    })
}

/// Headless SSH/terminal fallback persisting optional JSON feedback directly.
pub fn run_headless_review(
    appdata_dir: &Path,
    state: &ReviewStatePayload,
    feedback_file: Option<&Path>,
) -> Result<Option<FeedbackSubmission>, ReviewUiError> {
    if !is_valid_run_id(&state.run_id) {
        return Err(ReviewUiError::State(StateError::InvalidRunId(
            state.run_id.clone(),
        )));
    }
    let dir = run_dir(appdata_dir, &state.run_id);
    fs::create_dir_all(&dir)?;
    let body = serde_json::to_string_pretty(state)? + "\n";
    write_file_atomic(&dir.join("review-state.json"), body.as_bytes())?;
    let Some(file) = feedback_file else {
        return Ok(None);
    };
    let raw = fs::read_to_string(file)?;
    let submission: FeedbackSubmission = serde_json::from_str(&raw)?;
    if !validate_feedback(&submission) {
        return Err(ReviewUiError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid feedback submission",
        )));
    }
    persist_feedback(appdata_dir, &state.run_id, &submission)?;
    Ok(Some(submission))
}
