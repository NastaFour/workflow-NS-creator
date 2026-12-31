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
    assert_eq!(static_eta_prior("roblox-3d").compute_min_secs, 60);
    assert_eq!(static_eta_prior("roblox-3d").compute_max_secs, 210);
    assert_eq!(
        static_eta_prior("roblox-3d").expected_checkpoints,
        "1-2 HITL checkpoints"
    );
    assert_eq!(static_eta_prior("custom-cli").compute_min_secs, 10);
}

#[test]
fn snapshot_and_rollback_reject_non_directories_and_overlapping_paths(
) -> Result<(), Box<dyn std::error::Error>> {
    use workflow_creator::state::StateError;

    let temp = tempfile::tempdir()?;
    let appdata = temp.path().join("appdata");
    let workspace = temp.path().join("workspace");
    fs::create_dir_all(&workspace)?;
    fs::write(workspace.join("a.txt"), "hello")?;

    // Reject non-directory file passed as workspace to snapshot_iteration.
    let regular_file = temp.path().join("file.txt");
    fs::write(&regular_file, "not a dir")?;
    assert!(snapshot_iteration(&appdata, "run-err", 1, &regular_file).is_err());

    // Reject appdata nested inside workspace.
    let nested_appdata = workspace.join("appdata-inside");
    assert!(matches!(
        snapshot_iteration(&nested_appdata, "run-err", 1, &workspace),
        Err(StateError::OverlappingPaths(_))
    ));

    // Reject workspace nested inside appdata.
    fs::create_dir_all(&appdata)?;
    let nested_ws = appdata.join("ws-inside");
    fs::create_dir_all(&nested_ws)?;
    assert!(matches!(
        snapshot_iteration(&appdata, "run-err", 1, &nested_ws),
        Err(StateError::OverlappingPaths(_))
    ));

    // Create a valid snapshot, then verify rollback rejects overlapping paths.
    snapshot_iteration(&appdata, "run-ok", 1, &workspace)?;
    assert!(matches!(
        rollback_to_iteration(&appdata, "run-ok", 1, &nested_ws),
        Err(StateError::OverlappingPaths(_))
    ));
    assert!(matches!(
        rollback_to_iteration(&nested_appdata, "run-ok", 1, &workspace),
        Err(StateError::OverlappingPaths(_))
    ));

    // Reject non-directory file passed as snapshot source on rollback.
    let bad_snap_dir = appdata
        .join("WorkflowCreator")
        .join("runs")
        .join("run-bad-snap")
        .join("snapshots");
    fs::create_dir_all(&bad_snap_dir)?;
    fs::write(bad_snap_dir.join("iter-1"), "not a directory")?;
    assert!(rollback_to_iteration(&appdata, "run-bad-snap", 1, &workspace).is_err());

    // Reject non-directory file passed as workspace destination on rollback.
    assert!(rollback_to_iteration(&appdata, "run-ok", 1, &regular_file).is_err());

    // Re-snapshot and rollback succeed via staged swap without losing existing content.
    fs::write(workspace.join("a.txt"), "v2")?;
    snapshot_iteration(&appdata, "run-ok", 1, &workspace)?;
    fs::write(workspace.join("a.txt"), "v3-dirty")?;
    rollback_to_iteration(&appdata, "run-ok", 1, &workspace)?;
    assert_eq!(fs::read_to_string(workspace.join("a.txt"))?, "v2");
    Ok(())
}

#[test]
fn disjoint_path_check_rejects_non_existent_parent_traversal(
) -> Result<(), Box<dyn std::error::Error>> {
    use workflow_creator::state::StateError;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let out = root.join("out");
    fs::create_dir_all(&out)?;
    fs::write(out.join("file.txt"), "data")?;

    let missing_parent_to_out = root.join("missing").join("..").join("out");
    assert!(matches!(
        snapshot_iteration(&missing_parent_to_out, "run-trav", 1, &out),
        Err(StateError::OverlappingPaths(_))
    ));
    assert!(matches!(
        rollback_to_iteration(&missing_parent_to_out, "run-trav", 1, &out),
        Err(StateError::OverlappingPaths(_))
    ));

    let nested_via_missing = root.join("out").join("sub").join("..").join("nested");
    assert!(matches!(
        snapshot_iteration(&nested_via_missing, "run-trav", 1, &out),
        Err(StateError::OverlappingPaths(_))
    ));
    assert!(matches!(
        rollback_to_iteration(&nested_via_missing, "run-trav", 1, &out),
        Err(StateError::OverlappingPaths(_))
    ));

    // Traversal on the workspace side must also fail closed during rollback.
    assert!(matches!(
        rollback_to_iteration(&out, "run-trav", 1, &missing_parent_to_out),
        Err(StateError::OverlappingPaths(_))
    ));
    Ok(())
}

#[test]
fn disjoint_path_check_rejects_symlink_parent_traversal() -> Result<(), Box<dyn std::error::Error>>
{
    use workflow_creator::state::StateError;

    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let real_sub = root.join("real").join("sub");
    let real_out = root.join("real").join("out");
    fs::create_dir_all(&real_sub)?;
    fs::create_dir_all(&real_out)?;
    fs::write(real_out.join("file.txt"), "data")?;

    let link = root.join("link");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&real_sub, &link)?;
    }
    #[cfg(windows)]
    {
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&real_sub)
            .output()?;
        if !out.status.success() {
            return Err(format!(
                "failed to create directory junction: {}",
                String::from_utf8_lossy(&out.stderr)
            )
            .into());
        }
    }

    let via_link_to_out = link.join("..").join("out");
    let via_link_to_nested = via_link_to_out.join("new_sub");

    assert!(matches!(
        snapshot_iteration(&via_link_to_out, "run-sym", 1, &real_out),
        Err(StateError::OverlappingPaths(_))
    ));
    assert!(matches!(
        snapshot_iteration(&via_link_to_nested, "run-sym", 1, &real_out),
        Err(StateError::OverlappingPaths(_))
    ));
    assert!(matches!(
        rollback_to_iteration(&real_out, "run-sym", 1, &via_link_to_out),
        Err(StateError::OverlappingPaths(_))
    ));
    Ok(())
}
