use std::fs;

use workflow_creator::schema::CircuitBreakers;
use workflow_creator::state::{
    append_event, check_circuit_breakers, estimate_tokens, load_issues, load_run_state,
    record_issue, rollback_to_iteration, save_run_state, snapshot_iteration, static_eta_prior,
    EventEntry, IssueEntry, RunState, RunStatus,
};

#[test]
fn rollback_restores_snapshot_while_preserving_issues() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let appdata = temp.path().join("appdata");
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    fs::write(workspace.join("index.html"), "v1")?;

    snapshot_iteration(&appdata, "run-1", 1, &workspace)?;

    fs::write(workspace.join("index.html"), "v2-broken")?;
    record_issue(
        &appdata,
        "run-1",
        IssueEntry {
            issue_id: "iss-1".to_string(),
            iter: 2,
            axis: "effectiveness".to_string(),
            fingerprint: "err-overflow-x".to_string(),
            summary: "Horizontal overflow at 390px".to_string(),
        },
    )?;
    // Duplicate fingerprint should be deduplicated.
    record_issue(
        &appdata,
        "run-1",
        IssueEntry {
            issue_id: "iss-2".to_string(),
            iter: 2,
            axis: "effectiveness".to_string(),
            fingerprint: "err-overflow-x".to_string(),
            summary: "Duplicate".to_string(),
        },
    )?;

    rollback_to_iteration(&appdata, "run-1", 1, &workspace)?;
    assert_eq!(fs::read_to_string(workspace.join("index.html"))?, "v1");

    let issues = load_issues(&appdata, "run-1")?;
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].fingerprint, "err-overflow-x");
    Ok(())
}

#[test]
fn circuit_breakers_and_state_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let appdata = temp.path().join("appdata");
    let breakers = CircuitBreakers {
        max_iterations: 6,
        max_inner_retries: 2,
        max_candidates_per_iter: 3,
        max_budget_tokens: 1000,
        max_nano_research_calls: 4,
        max_nano_asset_calls: 6,
        stagnation_rounds: 3,
    };

    let mut state = RunState {
        run_id: "run-b".to_string(),
        workflow_slug: "demo-flow".to_string(),
        status: RunStatus::Running,
        current_iter: 2,
        budget_tokens_used: 500,
        nano_research_calls: 1,
        nano_asset_calls: 0,
        consecutive_stagnant_rounds: 0,
        updated_at_ms: 100,
    };

    assert_eq!(
        check_circuit_breakers(&mut state, &breakers),
        RunStatus::Running
    );
    save_run_state(&appdata, &state)?;
    let loaded = load_run_state(&appdata, "run-b")?;
    assert_eq!(loaded.budget_tokens_used, 500);

    append_event(
        &appdata,
        &EventEntry {
            ts_ms: 101,
            run_id: "run-b".to_string(),
            iter: 2,
            stage: "stage0".to_string(),
            exit_code: 0,
            duration_ms: 120,
            tokens_est: estimate_tokens(400, 2048),
            summary: "ok".to_string(),
        },
    )?;

    state.consecutive_stagnant_rounds = 3;
    assert_eq!(
        check_circuit_breakers(&mut state, &breakers),
        RunStatus::Stagnated
    );

    state.status = RunStatus::Running;
    state.consecutive_stagnant_rounds = 0;
    state.budget_tokens_used = 1500;
    assert_eq!(
        check_circuit_breakers(&mut state, &breakers),
        RunStatus::FailedBudget
    );
    Ok(())
}

#[test]
fn static_eta_priors_match_packs() {
    assert_eq!(static_eta_prior("web-localhost").compute_min_secs, 25);
    assert_eq!(static_eta_prior("assisted-external").compute_max_secs, 45);
    assert_eq!(static_eta_prior("roblox-vfx").compute_max_secs, 180);
    assert_eq!(static_eta_prior("custom-cli").compute_min_secs, 10);
}
