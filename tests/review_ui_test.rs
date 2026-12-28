use std::fs;

use reqwest::header::HOST;
use reqwest::StatusCode;
use serde_json::json;
use workflow_creator::review_ui::{run_headless_review, start_review_server, ReviewStatePayload};
use workflow_creator::schema::{EvaluationReport, FeedbackSubmission, FinalistCard};
use workflow_creator::state::{run_dir, static_eta_prior};

fn sample_state(run_id: &str) -> ReviewStatePayload {
    ReviewStatePayload {
        run_id: run_id.to_string(),
        eta: static_eta_prior("web-localhost"),
        finalists: vec![FinalistCard {
            candidate_id: "cand-1".to_string(),
            label: "Balanced".to_string(),
            scores: EvaluationReport {
                candidate_id: "cand-1".to_string(),
                stage0_pass: true,
                stage1_pass1: 1.0,
                reliability_pass3: None,
                functional: 0.95,
                aesthetic: 0.9,
                alignment: 0.96,
                tokens_est: 9000,
            },
            artifacts: vec!["index.html".to_string()],
            dominated_by: None,
        }],
        diagnostic_enabled: true,
    }
}

#[tokio::test]
async fn review_ui_enforces_host_token_and_path_traversal_guards(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let run_id = "ui-sec-run";
    let cand_dir = run_dir(temp.path(), run_id)
        .join("candidates")
        .join("cand-1");
    fs::create_dir_all(&cand_dir)?;
    fs::write(cand_dir.join("index.html"), "<h1>Preview OK</h1>")?;
    let secret_outside = temp.path().join("outside-secret.txt");
    fs::write(&secret_outside, "top-secret")?;

    let mut server = start_review_server(temp.path().to_path_buf(), sample_state(run_id)).await?;
    assert_eq!(server.addr.ip().to_string(), "127.0.0.1");

    let base = format!("http://127.0.0.1:{}", server.port);
    let client = reqwest::Client::builder().build()?;

    // Missing token -> 403
    let missing_tok = client.get(format!("{base}/__api/state")).send().await?;
    assert_eq!(missing_tok.status(), StatusCode::FORBIDDEN);

    // Wrong token -> 403
    let bad_tok = client
        .get(format!("{base}/__api/state"))
        .header("X-WC-Token", "deadbeef")
        .send()
        .await?;
    assert_eq!(bad_tok.status(), StatusCode::FORBIDDEN);

    // Mismatched Host header -> 403
    let bad_host = client
        .get(format!("{base}/__api/state"))
        .header(HOST, "evil.example:1234")
        .header("X-WC-Token", &server.token)
        .send()
        .await?;
    assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

    // Valid HTML page configures iframe sandbox="allow-scripts" without allow-same-origin.
    let html_resp = client.get(&server.review_url).send().await?;
    assert_eq!(html_resp.status(), StatusCode::OK);
    let html = html_resp.text().await?;
    assert!(html.contains("setAttribute(\"sandbox\", \"allow-scripts\")"));
    assert!(!html.contains("allow-same-origin"));

    // Valid state request -> 200
    let state_resp = client
        .get(format!("{base}/__api/state"))
        .header("X-WC-Token", &server.token)
        .send()
        .await?;
    assert_eq!(state_resp.status(), StatusCode::OK);

    // Valid artifact -> 200
    let ok_art = client
        .get(format!("{base}/__artifacts/cand-1/index.html"))
        .header("X-WC-Token", &server.token)
        .send()
        .await?;
    assert_eq!(ok_art.status(), StatusCode::OK);
    assert!(ok_art.text().await?.contains("Preview OK"));

    // Path traversal -> 403 or 404 (never 200)
    let trav = client
        .get(format!(
            "{base}/__artifacts/cand-1/%2e%2e/%2e%2e/outside-secret.txt"
        ))
        .header("X-WC-Token", &server.token)
        .send()
        .await?;
    assert!(matches!(
        trav.status(),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    ));

    // Invalid feedback_scope -> 400
    let bad_fb = client
        .post(format!("{base}/__api/feedback"))
        .header("X-WC-Token", &server.token)
        .json(&json!({
            "winner_id": "cand-1",
            "feedback_scope": "invalid_scope",
            "notes": "bad",
            "active_human_review_ms": 100,
            "request_another_round": false
        }))
        .send()
        .await?;
    assert_eq!(bad_fb.status(), StatusCode::BAD_REQUEST);

    // Valid feedback -> 200 and persists feedback.json
    let ok_fb = client
        .post(format!("{base}/__api/feedback"))
        .header("X-WC-Token", &server.token)
        .json(&json!({
            "winner_id": "cand-1",
            "feedback_scope": "workflow_rule",
            "notes": "Keep crisp hierarchy",
            "active_human_review_ms": 4200,
            "request_another_round": false
        }))
        .send()
        .await?;
    assert_eq!(ok_fb.status(), StatusCode::OK);

    let saved_raw = fs::read_to_string(run_dir(temp.path(), run_id).join("feedback.json"))?;
    let saved: FeedbackSubmission = serde_json::from_str(&saved_raw)?;
    assert_eq!(saved.winner_id, "cand-1");
    assert_eq!(saved.feedback_scope, "workflow_rule");
    assert_eq!(saved.active_human_review_ms, 4200);

    if let Some(rx) = server.feedback_rx.take() {
        let received = rx.await?;
        assert_eq!(received.winner_id, "cand-1");
    }

    server.shutdown().await;
    Ok(())
}

#[test]
fn headless_review_persists_feedback_file() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let fb_path = temp.path().join("fb.json");
    fs::write(
        &fb_path,
        serde_json::to_string_pretty(&json!({
            "winner_id": "cand-1",
            "feedback_scope": "exemplar_tweak",
            "notes": "Minor spacing tweak",
            "active_human_review_ms": 1500,
            "request_another_round": true
        }))?,
    )?;

    let res = run_headless_review(temp.path(), &sample_state("hl-run"), Some(&fb_path))?;
    assert!(res.is_some());
    let persisted = run_dir(temp.path(), "hl-run").join("feedback.json");
    assert!(persisted.is_file());

    // Reject path traversal in run_id.
    let bad_res = run_headless_review(temp.path(), &sample_state("../escape"), None);
    assert!(bad_res.is_err());
    Ok(())
}
