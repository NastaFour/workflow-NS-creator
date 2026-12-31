use std::fs;

use serde_json::json;
use workflow_creator::eval::{
    rank_stage2_finalists, resolve_ab_tiebreak, run_pass3, run_stage0, run_stage1, AbPairwiseVote,
    NetProductivityMetric,
};
use workflow_creator::host_port::{
    build_cli_worker_command, compile_step, HostPortError, NanoAssetKind, NanoBananaClient,
    NextAction,
};
use workflow_creator::schema::{
    EvalCase, EvalsSpec, EvaluationReport, FloorThresholds, WorkflowSpec,
};
use workflow_creator::state::{load_run_state, now_ms, RunState, RunStatus};

#[test]
fn stage0_short_circuits_unsafe_candidate() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let cand = temp.path().join("bad-cand");
    fs::create_dir_all(cand.join("skills/demo-flow"))?;
    fs::write(
        cand.join("plugin.json"),
        serde_json::to_string(&json!({ "name": "demo-flow", "description": "Bad candidate" }))?,
    )?;
    fs::write(
        cand.join("skills/demo-flow/SKILL.md"),
        "---\nname: demo-flow\ndescription: \"Bad\"\nallowed-tools: Bash\n---\n",
    )?;
    let res = run_stage0(&cand, "demo-flow")?;
    assert!(!res.pass);
    assert!(res
        .findings
        .iter()
        .any(|f| f.rule_id == "SKILL-FRONTMATTER"));
    Ok(())
}

#[test]
fn stage1_detects_error_fingerprint_stall() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let evals = EvalsSpec {
        schema_version: "1.0".to_string(),
        cases: vec![
            EvalCase {
                id: "must_exist".to_string(),
                kind: "file_exists".to_string(),
                target: Some("index.html".to_string()),
                pattern: None,
                expected: None,
                cmd: None,
                timeout_secs: 5,
            },
            EvalCase {
                id: "no_todo".to_string(),
                kind: "regex_absent".to_string(),
                target: Some("notes.txt".to_string()),
                pattern: Some("^TODO".to_string()),
                expected: None,
                cmd: None,
                timeout_secs: 5,
            },
        ],
    };
    fs::write(temp.path().join("notes.txt"), "TODO: fix overflow\n")?;

    let first = run_stage1(&evals, temp.path(), None, true);
    assert!(!first.pass);
    assert!(!first.stalled);
    assert_eq!(first.passed, 0);
    let fp = first
        .error_fingerprint
        .clone()
        .ok_or("expected fingerprint")?;

    let second = run_stage1(&evals, temp.path(), Some(&fp), false);
    assert!(second.stalled);

    let changed = run_stage1(&evals, temp.path(), Some(&fp), true);
    assert!(!changed.stalled);
    Ok(())
}

#[test]
fn stage2_rejects_reward_hacking_labels_finalists_and_excludes_net_productivity() {
    let floors = FloorThresholds::default();
    let _post_hitl_only = NetProductivityMetric {
        round: 1,
        active_human_review_ms: 99_999,
        hitl_rework_turns: 4,
    };

    let reports = vec![
        // High aesthetic but fails stage0 -> must be rejected.
        EvaluationReport {
            candidate_id: "pretty-unsafe".to_string(),
            stage0_pass: false,
            stage1_pass1: 1.0,
            reliability_pass3: None,
            functional: 1.0,
            aesthetic: 1.0,
            alignment: 1.0,
            tokens_est: 1000,
        },
        // High aesthetic but fails effectiveness_pass1 floor -> must be rejected.
        EvaluationReport {
            candidate_id: "pretty-broken".to_string(),
            stage0_pass: true,
            stage1_pass1: 0.5,
            reliability_pass3: None,
            functional: 0.5,
            aesthetic: 1.0,
            alignment: 0.95,
            tokens_est: 1000,
        },
        EvaluationReport {
            candidate_id: "balanced-win".to_string(),
            stage0_pass: true,
            stage1_pass1: 1.0,
            reliability_pass3: None,
            functional: 0.95,
            aesthetic: 0.92,
            alignment: 0.96,
            tokens_est: 14_000,
        },
        EvaluationReport {
            candidate_id: "craft-win".to_string(),
            stage0_pass: true,
            stage1_pass1: 0.95,
            reliability_pass3: None,
            functional: 0.85,
            aesthetic: 0.99,
            alignment: 0.90,
            tokens_est: 20_000,
        },
        EvaluationReport {
            candidate_id: "lean-win".to_string(),
            stage0_pass: true,
            stage1_pass1: 0.92,
            reliability_pass3: None,
            functional: 0.86,
            aesthetic: 0.82,
            alignment: 0.88,
            tokens_est: 4_000,
        },
        EvaluationReport {
            candidate_id: "extra-fourth".to_string(),
            stage0_pass: true,
            stage1_pass1: 0.91,
            reliability_pass3: None,
            functional: 0.81,
            aesthetic: 0.80,
            alignment: 0.86,
            tokens_est: 18_000,
        },
    ];

    let finalists = rank_stage2_finalists(&reports, &floors, 5);
    assert_eq!(finalists.len(), 3);
    assert_eq!(finalists[0].label, "Balanced");
    assert_eq!(finalists[0].candidate_id, "balanced-win");
    assert_eq!(finalists[1].label, "Highest Craft");
    assert_eq!(finalists[1].candidate_id, "craft-win");
    assert_eq!(finalists[2].label, "Fastest/Leanest");
    assert_eq!(finalists[2].candidate_id, "lean-win");
}

#[test]
fn ab_tiebreak_and_pass3_are_deterministic() {
    let a = EvaluationReport {
        candidate_id: "cand-a".to_string(),
        stage0_pass: true,
        stage1_pass1: 1.0,
        reliability_pass3: None,
        functional: 0.9,
        aesthetic: 0.8,
        alignment: 0.9,
        tokens_est: 10_000,
    };
    let b = EvaluationReport {
        candidate_id: "cand-b".to_string(),
        stage0_pass: true,
        stage1_pass1: 1.0,
        reliability_pass3: None,
        functional: 0.85,
        aesthetic: 0.95,
        alignment: 0.95,
        tokens_est: 8_000,
    };

    let unanimous = AbPairwiseVote {
        winner_ab: "cand-b".to_string(),
        winner_ba: "cand-b".to_string(),
    };
    assert_eq!(resolve_ab_tiebreak(&a, &b, &unanimous), "cand-b");

    let split = AbPairwiseVote {
        winner_ab: "cand-a".to_string(),
        winner_ba: "cand-b".to_string(),
    };
    assert_eq!(resolve_ab_tiebreak(&a, &b, &split), "cand-a");

    let mut calls = 0usize;
    let rate = run_pass3(
        || {
            calls += 1;
            // Group 1 passes all 3, group 2 fails on attempt 6 (2nd trial of group 2).
            calls != 5
        },
        2,
    );
    assert!((rate - 0.5).abs() < f64::EPSILON);
}

#[test]
fn compile_step_roundtrip_and_circuit_breaker() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let spec = WorkflowSpec::sample("demo-compile", "web-localhost", "./out");

    let s1 = compile_step(temp.path(), &spec, "run-1", None)?;
    assert_eq!(s1.status, "yield");
    assert_eq!(s1.next_action, Some(NextAction::ResearchScan));

    let s2 = compile_step(
        temp.path(),
        &spec,
        "run-1",
        Some(json!({ "tokens_est": 500 })),
    )?;
    assert_eq!(s2.next_action, Some(NextAction::GenerateImage));

    let s3 = compile_step(temp.path(), &spec, "run-1", Some(json!({})))?;
    assert_eq!(s3.next_action, Some(NextAction::SynthesizeCandidates));

    let s4 = compile_step(temp.path(), &spec, "run-1", Some(json!({})))?;
    assert_eq!(s4.next_action, Some(NextAction::SpawnGrader));

    let s5 = compile_step(temp.path(), &spec, "run-1", Some(json!({})))?;
    assert_eq!(s5.next_action, Some(NextAction::OpenReview));

    let s6 = compile_step(
        temp.path(),
        &spec,
        "run-1",
        Some(json!({ "request_another_round": false })),
    )?;
    assert_eq!(s6.status, "done");
    assert_eq!(s6.next_action, Some(NextAction::ReadyToExport));

    let st = load_run_state(temp.path(), "run-1")?;
    assert_eq!(st.status, RunStatus::ReadyToExport);
    assert_eq!(st.budget_tokens_used, 500);

    // Budget breaker triggers exit 4 error variant.
    let mut tight = spec.clone();
    tight.breakers.max_budget_tokens = 100;
    let _ = compile_step(temp.path(), &tight, "run-budget", None)?;
    let err = compile_step(
        temp.path(),
        &tight,
        "run-budget",
        Some(json!({ "tokens_est": 200 })),
    );
    assert!(matches!(
        err,
        Err(HostPortError::CircuitBreaker(RunStatus::FailedBudget))
    ));

    // SecurityBlocked is terminal: re-invoking compile_step must stay Quarantined.
    let mut blocked_state = RunState {
        run_id: "run-blocked".to_string(),
        workflow_slug: spec.workflow_slug.clone(),
        status: RunStatus::SecurityBlocked,
        current_iter: 1,
        budget_tokens_used: 0,
        nano_research_calls: 0,
        nano_asset_calls: 0,
        consecutive_stagnant_rounds: 0,
        updated_at_ms: now_ms(),
    };
    workflow_creator::state::save_run_state(temp.path(), &blocked_state)?;
    let blocked_err = compile_step(temp.path(), &spec, "run-blocked", Some(json!({})));
    assert!(matches!(
        blocked_err,
        Err(HostPortError::Quarantined { .. })
    ));

    // Traversal run_id is rejected before any path join.
    blocked_state.run_id = "../escape".to_string();
    assert!(workflow_creator::state::save_run_state(temp.path(), &blocked_state).is_err());
    let bad_run = compile_step(temp.path(), &spec, "../escape", None);
    assert!(matches!(
        bad_run,
        Err(HostPortError::State(
            workflow_creator::state::StateError::InvalidRunId(_)
        ))
    ));
    Ok(())
}

#[tokio::test]
async fn nano_banana_offline_svg_fallback_and_cache_hit() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let spec = WorkflowSpec::sample("demo-visual", "web-localhost", "./out");
    let client = NanoBananaClient::from_env(false);
    let mut state = RunState {
        run_id: "nb-run".to_string(),
        workflow_slug: spec.workflow_slug.clone(),
        status: RunStatus::Running,
        current_iter: 1,
        budget_tokens_used: 0,
        nano_research_calls: 0,
        nano_asset_calls: 0,
        consecutive_stagnant_rounds: 0,
        updated_at_ms: now_ms(),
    };

    let first = client
        .generate_or_cache(
            temp.path(),
            &spec,
            &mut state,
            NanoAssetKind::ResearchStoryboard,
            "Angel sword slash <bright>",
        )
        .await?;
    assert!(!first.cache_hit);
    assert_eq!(first.mode, "offline_svg_fallback");
    assert_eq!(state.nano_research_calls, 1);
    let svg = fs::read_to_string(&first.path)?;
    assert!(svg.contains("&lt;bright&gt;"));

    let second = client
        .generate_or_cache(
            temp.path(),
            &spec,
            &mut state,
            NanoAssetKind::ResearchStoryboard,
            "Angel sword slash <bright>",
        )
        .await?;
    assert!(second.cache_hit);
    assert_eq!(state.nano_research_calls, 1);

    let mut non_visual = spec;
    non_visual.visual = false;
    let err = client
        .generate_or_cache(
            temp.path(),
            &non_visual,
            &mut state,
            NanoAssetKind::WebAsset,
            "hero",
        )
        .await;
    assert!(matches!(err, Err(HostPortError::NonVisualDomain)));

    assert!(build_cli_worker_command("claude", "grade").is_some());
    assert!(build_cli_worker_command("codex", "grade").is_some());
    assert!(build_cli_worker_command("unknown", "grade").is_none());
    Ok(())
}

#[test]
fn stage1_empty_cases_fail_closed_and_command_exec_is_gated_and_scrubbed(
) -> Result<(), Box<dyn std::error::Error>> {
    use workflow_creator::eval::run_stage1_with_options;

    let temp = tempfile::tempdir()?;
    let empty = EvalsSpec {
        schema_version: "1.0".to_string(),
        cases: Vec::new(),
    };
    let empty_res = run_stage1(&empty, temp.path(), None, false);
    assert!(!empty_res.pass);
    assert!((empty_res.pass1_rate - 0.0).abs() < f64::EPSILON);

    let cmd_spec = EvalsSpec {
        schema_version: "1.0".to_string(),
        cases: vec![EvalCase {
            id: "check_env_scrubbed".to_string(),
            kind: "command_exit_zero".to_string(),
            target: None,
            pattern: None,
            expected: None,
            cmd: Some(json!([
                "node",
                "-e",
                "process.exit(process.env.OPENAI_API_KEY ? 1 : 0)"
            ])),
            timeout_secs: 5,
        }],
    };

    let blocked = run_stage1(&cmd_spec, temp.path(), None, false);
    assert!(!blocked.pass);
    assert_eq!(
        blocked.results[0].detail,
        "command_exit_zero disabled without --allow-exec"
    );

    let prev = std::env::var_os("OPENAI_API_KEY");
    std::env::set_var("OPENAI_API_KEY", "sk-test-should-be-scrubbed-1234567890");
    let allowed = run_stage1_with_options(&cmd_spec, temp.path(), None, false, true);
    match prev {
        Some(v) => std::env::set_var("OPENAI_API_KEY", v),
        None => std::env::remove_var("OPENAI_API_KEY"),
    }
    assert!(
        allowed.pass,
        "expected scrubbed command_exit_zero to pass, got {:?}",
        allowed.results
    );
    Ok(())
}

#[test]
fn cli_eval_stage1_runs_stage0_first_and_gates_allow_exec() -> Result<(), Box<dyn std::error::Error>>
{
    let temp = tempfile::tempdir()?;
    let spec_path = temp.path().join("spec.json");
    let spec = WorkflowSpec::sample("eval-gate", "web-localhost", "./out");
    fs::write(&spec_path, serde_json::to_string_pretty(&spec)?)?;

    // Candidate fails Stage 0 (unrestricted Bash in SKILL.md) even though evals.json passes.
    let bad_cand = temp.path().join("bad-cand");
    fs::create_dir_all(bad_cand.join("skills/eval-gate"))?;
    fs::create_dir_all(bad_cand.join("evals"))?;
    fs::write(
        bad_cand.join("plugin.json"),
        serde_json::to_string(&json!({ "name": "eval-gate", "description": "Bad" }))?,
    )?;
    fs::write(
        bad_cand.join("skills/eval-gate/SKILL.md"),
        "---\nname: eval-gate\ndescription: \"Bad\"\nallowed-tools: Bash\n---\n",
    )?;
    fs::write(
        bad_cand.join("evals/evals.json"),
        serde_json::to_string(&json!({
            "schema_version": "1.0",
            "cases": [{
                "id": "exists",
                "kind": "file_exists",
                "target": "plugin.json",
                "timeout_secs": 5
            }]
        }))?,
    )?;

    assert_cmd::Command::cargo_bin("workflow-creator")?
        .args([
            "eval",
            "--spec",
            &spec_path.to_string_lossy(),
            "--candidate",
            &bad_cand.to_string_lossy(),
            "--stage",
            "1",
        ])
        .assert()
        .code(3);

    // Clean candidate with trusted --evals containing command_exit_zero.
    let good_cand = temp.path().join("good-cand");
    fs::create_dir_all(good_cand.join("skills/eval-gate"))?;
    fs::write(
        good_cand.join("plugin.json"),
        serde_json::to_string(&json!({ "name": "eval-gate", "description": "Good" }))?,
    )?;
    fs::write(
        good_cand.join("skills/eval-gate/SKILL.md"),
        "---\nname: eval-gate\ndescription: \"Good\"\nallowed-tools: Read Bash(node:*)\n---\n",
    )?;
    let trusted_evals = temp.path().join("trusted-evals.json");
    fs::write(
        &trusted_evals,
        serde_json::to_string(&json!({
            "schema_version": "1.0",
            "cases": [{
                "id": "cmd_case",
                "kind": "command_exit_zero",
                "cmd": ["node", "-e", "process.exit(0)"],
                "timeout_secs": 5
            }]
        }))?,
    )?;

    assert_cmd::Command::cargo_bin("workflow-creator")?
        .args([
            "eval",
            "--spec",
            &spec_path.to_string_lossy(),
            "--candidate",
            &good_cand.to_string_lossy(),
            "--stage",
            "1",
            "--evals",
            &trusted_evals.to_string_lossy(),
        ])
        .assert()
        .code(1);

    assert_cmd::Command::cargo_bin("workflow-creator")?
        .args([
            "eval",
            "--spec",
            &spec_path.to_string_lossy(),
            "--candidate",
            &good_cand.to_string_lossy(),
            "--stage",
            "1",
            "--evals",
            &trusted_evals.to_string_lossy(),
            "--allow-exec",
        ])
        .assert()
        .code(0);
    Ok(())
}

#[test]
fn eval_command_exit_zero_timeout_and_dot_path_confinement(
) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::{Duration, Instant};
    use workflow_creator::eval::run_stage1_with_options;

    let temp = tempfile::tempdir()?;

    // Reject dot-only and leading-whitespace absolute paths.
    let dot_evals = EvalsSpec {
        schema_version: "1.0".to_string(),
        cases: [".", "./", ".\\", "./.\\", " /etc/passwd"]
            .into_iter()
            .enumerate()
            .map(|(i, target)| EvalCase {
                id: format!("unsafe_{i}"),
                kind: "file_exists".to_string(),
                target: Some(target.to_string()),
                pattern: None,
                expected: None,
                cmd: None,
                timeout_secs: 5,
            })
            .collect(),
    };
    let dot_res = run_stage1(&dot_evals, temp.path(), None, false);
    assert!(!dot_res.pass);
    assert_eq!(dot_res.passed, 0);
    for r in &dot_res.results {
        assert!(
            r.detail.contains("unsafe target path"),
            "expected unsafe target path for {}, got {}",
            r.id,
            r.detail
        );
    }

    // Timeout kills hanging command_exit_zero process promptly.
    let hang_evals = EvalsSpec {
        schema_version: "1.0".to_string(),
        cases: vec![EvalCase {
            id: "hang_cmd".to_string(),
            kind: "command_exit_zero".to_string(),
            target: None,
            pattern: None,
            expected: None,
            cmd: Some(json!(["node", "-e", "setTimeout(()=>{}, 15000)"])),
            timeout_secs: 1,
        }],
    };
    let started = Instant::now();
    let hang_res = run_stage1_with_options(&hang_evals, temp.path(), None, false, true);
    let elapsed = started.elapsed();
    assert!(!hang_res.pass);
    assert!(
        hang_res.results[0].detail.contains("timed out"),
        "expected timeout detail, got {}",
        hang_res.results[0].detail
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "expected prompt termination after timeout, took {elapsed:?}"
    );
    Ok(())
}

#[test]
fn compile_step_stagnation_breaker_and_terminal_idempotency(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let mut spec = WorkflowSpec::sample("stag-flow", "web-localhost", "./out");
    spec.breakers.stagnation_rounds = 2;

    // 1. Start run -> yield ResearchScan
    let _ = compile_step(temp.path(), &spec, "stag-reset", None)?;
    // 2. First stalled resume -> consecutive_stagnant_rounds = 1
    let _ = compile_step(
        temp.path(),
        &spec,
        "stag-reset",
        Some(json!({ "stalled": true })),
    )?;
    let st1 = load_run_state(temp.path(), "stag-reset")?;
    assert_eq!(st1.consecutive_stagnant_rounds, 1);
    // 3. Recovery resume -> resets to 0
    let _ = compile_step(
        temp.path(),
        &spec,
        "stag-reset",
        Some(json!({ "stalled": false })),
    )?;
    let st2 = load_run_state(temp.path(), "stag-reset")?;
    assert_eq!(st2.consecutive_stagnant_rounds, 0);

    // Trigger stagnation breaker on 2 consecutive stalled resumes.
    let _ = compile_step(temp.path(), &spec, "stag-trip", None)?;
    let _ = compile_step(
        temp.path(),
        &spec,
        "stag-trip",
        Some(json!({ "stalled": true })),
    )?;
    let trip = compile_step(
        temp.path(),
        &spec,
        "stag-trip",
        Some(json!({ "stalled": true })),
    );
    assert!(matches!(
        trip,
        Err(HostPortError::CircuitBreaker(RunStatus::Stagnated))
    ));

    // Terminal ReadyToExport is idempotent and does not mutate cursor.
    let ready_state = RunState {
        run_id: "ready-idem".to_string(),
        workflow_slug: spec.workflow_slug.clone(),
        status: RunStatus::ReadyToExport,
        current_iter: 2,
        budget_tokens_used: 123,
        nano_research_calls: 0,
        nano_asset_calls: 0,
        consecutive_stagnant_rounds: 0,
        updated_at_ms: now_ms(),
    };
    workflow_creator::state::save_run_state(temp.path(), &ready_state)?;
    let done_env = compile_step(
        temp.path(),
        &spec,
        "ready-idem",
        Some(json!({ "stalled": true })),
    )?;
    assert_eq!(done_env.status, "done");
    assert_eq!(done_env.next_action, Some(NextAction::ReadyToExport));
    assert_eq!(done_env.iter, 2);
    assert!(!temp
        .path()
        .join("WorkflowCreator/runs/ready-idem/compile-cursor.json")
        .exists());

    // Terminal Stagnated and FailedBudget fail closed before creating any cursor.
    for (run_id, status) in [
        ("stag-terminal", RunStatus::Stagnated),
        ("budget-terminal", RunStatus::FailedBudget),
    ] {
        let term = RunState {
            run_id: run_id.to_string(),
            workflow_slug: spec.workflow_slug.clone(),
            status,
            current_iter: 1,
            budget_tokens_used: 0,
            nano_research_calls: 0,
            nano_asset_calls: 0,
            consecutive_stagnant_rounds: 0,
            updated_at_ms: now_ms(),
        };
        workflow_creator::state::save_run_state(temp.path(), &term)?;
        let res = compile_step(temp.path(), &spec, run_id, Some(json!({})));
        assert!(
            matches!(res, Err(HostPortError::CircuitBreaker(s)) if s == status),
            "expected CircuitBreaker({status:?}) for {run_id}, got {res:?}"
        );
        assert!(!temp
            .path()
            .join(format!("WorkflowCreator/runs/{run_id}/compile-cursor.json"))
            .exists());
    }
    Ok(())
}
