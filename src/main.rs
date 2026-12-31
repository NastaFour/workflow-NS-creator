use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use anyhow::Context;
use clap::{Parser, Subcommand};

use workflow_creator::eval::{run_stage0, run_stage1_with_options};
use workflow_creator::export::{audit_bundle, export_bundle_from, ExportError, ExportOptions};
use workflow_creator::host_port::{compile_step, run_doctor, HostPortError};
use workflow_creator::preview::{
    allocate_ephemeral_port, capture_log_watermarks, parse_launch_cmd, read_log_deltas,
    reap_stale_lease, save_preview_state, scrub_secret_env_vars, wait_ready_probe_since,
    write_lease, AdvisoryMutex, ContainedChild, PreviewLifecycleState, PreviewStateRecord,
};
use workflow_creator::proc::{
    deadline_after, run_command_with_timeout, try_build_platform_command,
};
use workflow_creator::review_ui::{
    load_finalists, run_headless_review, start_review_server, ReviewStatePayload,
};
use workflow_creator::schema::{
    resolve_os_appdata_dir, validate_spec, EvalsSpec, PreviewLease, SchemaError, WorkflowSpec,
};
use workflow_creator::state::{is_valid_run_id, now_ms, run_dir, static_eta_prior, StateError};

#[derive(Debug, Parser)]
#[command(
    name = "workflow-creator",
    version,
    about = "Local-first multi-host workflow compiler"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect local toolchains, skillsGV validators, CLI workers, and NastaFour/prompt-shield.
    Doctor {
        #[arg(long)]
        json: bool,
    },
    /// Initialize a starter workflow.spec.json file.
    Init {
        #[arg(long)]
        slug: String,
        #[arg(long, default_value = "web-localhost")]
        pack: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        target: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Advance the yield/resume workflow compilation state machine by one step.
    Compile {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long, default_value = "default-run")]
        run_id: String,
        #[arg(long)]
        step: bool,
        #[arg(long)]
        resume_payload: Option<PathBuf>,
        #[arg(long)]
        headless: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run deterministic Stage 0 or Stage 1 evaluation checks on a candidate directory.
    Eval {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        candidate: PathBuf,
        #[arg(long, default_value_t = 0)]
        stage: u8,
        #[arg(long)]
        evals: Option<PathBuf>,
        #[arg(long)]
        allow_exec: bool,
        #[arg(long)]
        json: bool,
    },
    /// Launch the 127.0.0.1 Review Studio or run headless feedback collection.
    Review {
        #[arg(long)]
        run_id: String,
        #[arg(long, default_value = "web-localhost")]
        pack: String,
        #[arg(long)]
        headless: bool,
        #[arg(long)]
        feedback_file: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Prepare or run a live preview session: reap stale leases, check mutex, and capture log watermarks.
    Preview {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        run_id: String,
        #[arg(long, default_value = ".")]
        workdir: PathBuf,
        #[arg(long)]
        prepare_only: bool,
        #[arg(long)]
        duration_secs: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// Export a validated standalone workflow bundle outside Workflow Creator.
    Export {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        run_id: String,
        #[arg(long)]
        target: PathBuf,
        #[arg(long)]
        from_dir: Option<PathBuf>,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        update_scripts: bool,
        #[arg(long)]
        skip_external_scanners: bool,
        #[arg(long)]
        json: bool,
    },
    /// Audit an exported standalone workflow bundle (manifest, versions, hygiene, memory & evals).
    Audit {
        #[arg(long)]
        bundle: PathBuf,
        #[arg(long)]
        fix_manifest: bool,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        json: bool,
    },
}

fn resolve_confined_evals_path(candidate: &Path) -> Result<PathBuf, anyhow::Error> {
    let canon_candidate = fs::canonicalize(candidate)
        .with_context(|| format!("failed to canonicalize candidate {}", candidate.display()))?;
    let evals_dir = candidate.join("evals");
    let raw_evals_path = evals_dir.join("evals.json");
    let dir_meta = fs::symlink_metadata(&evals_dir)
        .with_context(|| format!("missing evals directory at {}", evals_dir.display()))?;
    if dir_meta.file_type().is_symlink() {
        anyhow::bail!(
            "evals directory must not be a symlink: {}",
            evals_dir.display()
        );
    }
    let file_meta = fs::symlink_metadata(&raw_evals_path)
        .with_context(|| format!("missing evals file at {}", raw_evals_path.display()))?;
    if file_meta.file_type().is_symlink() {
        anyhow::bail!(
            "evals file must not be a symlink: {}",
            raw_evals_path.display()
        );
    }
    let canon_evals = fs::canonicalize(&raw_evals_path).with_context(|| {
        format!(
            "failed to canonicalize evals at {}",
            raw_evals_path.display()
        )
    })?;
    if !canon_evals.starts_with(&canon_candidate) {
        anyhow::bail!(
            "evals file escapes candidate directory: {}",
            raw_evals_path.display()
        );
    }
    Ok(canon_evals)
}

fn is_inside_double_quotes(prefix: &str) -> bool {
    let mut in_quotes = false;
    let mut backslashes = 0usize;
    for ch in prefix.chars() {
        if ch == '\\' {
            backslashes += 1;
            continue;
        }
        if ch == '"' && backslashes % 2 == 0 {
            in_quotes = !in_quotes;
        }
        backslashes = 0;
    }
    in_quotes
}

fn replace_placeholder_quoted(template: &str, placeholder: &str, value: &str) -> String {
    let mut out = String::with_capacity(template.len() + value.len() + 2);
    let mut rest = template;
    while let Some(idx) = rest.find(placeholder) {
        out.push_str(&rest[..idx]);
        if is_inside_double_quotes(&out) {
            out.push_str(value);
        } else {
            out.push('"');
            out.push_str(value);
            out.push('"');
        }
        rest = &rest[idx + placeholder.len()..];
    }
    out.push_str(rest);
    out
}

fn load_spec_file(path: &PathBuf) -> Result<WorkflowSpec, anyhow::Error> {
    let raw =
        fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let spec: WorkflowSpec = serde_json::from_str(&raw)
        .with_context(|| format!("invalid JSON in {}", path.display()))?;
    Ok(spec)
}

async fn run(cli: Cli) -> Result<u8, anyhow::Error> {
    match cli.command {
        Commands::Doctor { json } => {
            let report = run_doctor();
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!("node: {}", report.node.found);
                println!("python: {}", report.python.found);
                println!("cargo: {}", report.cargo.found);
                println!("agy: {}", report.agy.found);
                println!("engram: {}", report.engram.found);
                println!("cli-workers: {}", report.cli_workers.join(", "));
                println!(
                    "prompt-shield: {}",
                    report.skills_gv.prompt_shield.is_some()
                );
                println!(
                    "skill-spector: {}",
                    report.skills_gv.skill_spector.is_some()
                );
            }
            Ok(0)
        }
        Commands::Init {
            slug,
            pack,
            out,
            target,
            json,
        } => {
            let export_dir = target.unwrap_or_else(|| format!("../exported-{slug}"));
            let spec = WorkflowSpec::sample(&slug, &pack, &export_dir);
            if let Err(err) = validate_spec(&spec) {
                eprintln!("{err}");
                return Ok(2);
            }
            if let Some(parent) = out.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent)?;
                }
            }
            fs::write(&out, serde_json::to_string_pretty(&spec)? + "\n")
                .with_context(|| format!("failed to write {}", out.display()))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&spec)?);
            } else {
                println!("Created spec: {}", out.display());
            }
            Ok(0)
        }
        Commands::Compile {
            spec,
            run_id,
            step: _,
            resume_payload,
            headless: _,
            json,
        } => {
            let parsed_spec = load_spec_file(&spec)?;
            let appdata = resolve_os_appdata_dir()?;
            let resume = match resume_payload {
                Some(path) => {
                    let raw = fs::read_to_string(&path)
                        .with_context(|| format!("failed to read {}", path.display()))?;
                    Some(serde_json::from_str(&raw)?)
                }
                None => None,
            };
            match compile_step(&appdata, &parsed_spec, &run_id, resume) {
                Ok(envelope) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&envelope)?);
                    } else {
                        println!(
                            "status={} run_id={} iter={} next={:?}",
                            envelope.status, envelope.run_id, envelope.iter, envelope.next_action
                        );
                    }
                    Ok(0)
                }
                Err(HostPortError::Schema(err)) => {
                    eprintln!("schema error: {err}");
                    Ok(2)
                }
                Err(HostPortError::State(StateError::InvalidRunId(bad))) => {
                    eprintln!("invalid run_id: {bad}");
                    Ok(2)
                }
                Err(HostPortError::Quarantined { coordinates }) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "status": "QUARANTINED",
                                "coordinates": coordinates,
                            }))?
                        );
                    } else {
                        eprintln!("QUARANTINED: {coordinates:?}");
                    }
                    Ok(3)
                }
                Err(HostPortError::CircuitBreaker(status)) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "status": status,
                            }))?
                        );
                    } else {
                        eprintln!("circuit breaker triggered: {status:?}");
                    }
                    Ok(4)
                }
                Err(err) => Err(err.into()),
            }
        }
        Commands::Eval {
            spec,
            candidate,
            stage,
            evals,
            allow_exec,
            json,
        } => {
            let parsed_spec = load_spec_file(&spec)?;
            if let Err(err) = validate_spec(&parsed_spec) {
                eprintln!("schema error: {err}");
                return Ok(2);
            }
            match stage {
                0 => {
                    let res = run_stage0(&candidate, &parsed_spec.workflow_slug)?;
                    if json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Stage 0: {} ({} findings, {} ms)",
                            if res.pass { "PASS" } else { "FAIL" },
                            res.findings.len(),
                            res.duration_ms
                        );
                    }
                    Ok(if res.pass { 0 } else { 3 })
                }
                1 => {
                    let s0 = run_stage0(&candidate, &parsed_spec.workflow_slug)?;
                    if !s0.pass {
                        if json {
                            println!("{}", serde_json::to_string_pretty(&s0)?);
                        } else {
                            println!(
                                "Stage 0: FAIL ({} findings, {} ms)",
                                s0.findings.len(),
                                s0.duration_ms
                            );
                        }
                        return Ok(3);
                    }
                    let evals_path = match evals {
                        Some(path) => path,
                        None => resolve_confined_evals_path(&candidate)?,
                    };
                    let raw = fs::read_to_string(&evals_path).with_context(|| {
                        format!("missing evals file at {}", evals_path.display())
                    })?;
                    let parsed_evals: EvalsSpec = serde_json::from_str(&raw)?;
                    let res =
                        run_stage1_with_options(&parsed_evals, &candidate, None, false, allow_exec);
                    if json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Stage 1: {}/{} passed (pass@1={:.2})",
                            res.passed, res.total, res.pass1_rate
                        );
                    }
                    Ok(if res.pass { 0 } else { 1 })
                }
                other => {
                    eprintln!("unsupported stage `{other}`: use 0 or 1 (stage 2 runs via host grader personas)");
                    Ok(2)
                }
            }
        }
        Commands::Review {
            run_id,
            pack,
            headless,
            feedback_file,
            json,
        } => {
            if !is_valid_run_id(&run_id) {
                eprintln!("invalid run_id: {run_id}");
                return Ok(2);
            }
            let appdata = resolve_os_appdata_dir()?;
            let finalists = load_finalists(&appdata, &run_id)?;
            let state = ReviewStatePayload {
                run_id: run_id.clone(),
                eta: static_eta_prior(&pack),
                finalists,
                diagnostic_enabled: true,
            };
            if headless {
                let saved = run_headless_review(&appdata, &state, feedback_file.as_deref())?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "mode": "headless",
                            "run_id": run_id,
                            "feedback_saved": saved.is_some(),
                        }))?
                    );
                } else {
                    println!(
                        "Headless review prepared for {run_id} (feedback_saved={})",
                        saved.is_some()
                    );
                }
                return Ok(0);
            }

            let mut server = start_review_server(appdata, state).await?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "mode": "browser",
                        "run_id": run_id,
                        "url": server.review_url,
                        "port": server.port,
                    }))?
                );
            } else {
                println!("Review Studio listening at {}", server.review_url);
            }
            if let Some(rx) = server.feedback_rx.take() {
                tokio::select! {
                    _ = rx => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
            }
            server.shutdown().await;
            Ok(0)
        }
        Commands::Preview {
            spec,
            run_id,
            workdir,
            prepare_only,
            duration_secs,
            json,
        } => {
            if !is_valid_run_id(&run_id) {
                eprintln!("invalid run_id: {run_id}");
                return Ok(2);
            }
            let parsed_spec = load_spec_file(&spec)?;
            if let Err(err) = validate_spec(&parsed_spec) {
                eprintln!("schema error: {err}");
                return Ok(2);
            }
            let appdata = resolve_os_appdata_dir()?;
            let reaped = reap_stale_lease(&appdata, &run_id)?;
            let _mutex_guard = if let Some(mutex_name) = &parsed_spec.preview_profile.mutex_name {
                Some(AdvisoryMutex::acquire(
                    &appdata,
                    mutex_name,
                    &run_id,
                    parsed_spec.preview_profile.ttl_secs,
                )?)
            } else {
                None
            };
            let port = allocate_ephemeral_port()?;
            let watermarks =
                capture_log_watermarks(&workdir, &parsed_spec.preview_profile.log_watch_globs)?;
            if prepare_only {
                let lifecycle = if parsed_spec.preview_profile.kill_on_cleanup {
                    PreviewLifecycleState::Validated
                } else {
                    PreviewLifecycleState::AwaitingHumanObservation
                };
                let record = PreviewStateRecord {
                    run_id: run_id.clone(),
                    state: lifecycle,
                    log_watermarks: watermarks,
                    artifacts: Vec::new(),
                };
                let state_path = save_preview_state(&appdata, &record)?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "run_id": run_id,
                            "pack": parsed_spec.pack,
                            "port": port,
                            "prepare_only": true,
                            "reaped_stale_lease": reaped,
                            "state_path": state_path,
                            "state": record.state,
                            "watermarks_count": record.log_watermarks.len(),
                        }))?
                    );
                } else {
                    println!(
                        "Preview prepared for {run_id} (pack={}, port={port}, watermarks={})",
                        parsed_spec.pack,
                        record.log_watermarks.len()
                    );
                }
                return Ok(0);
            }

            let profile = &parsed_spec.preview_profile;
            let (exe, args) = parse_launch_cmd(&profile.launch_cmd, port)?;
            let mut child = ContainedChild::spawn(&exe, &args, &workdir, profile.kill_on_cleanup)?;
            let pid = child.pid();
            let ctime = child
                .creation_time()
                .unwrap_or_else(|| "unknown".to_string());
            let lease = PreviewLease {
                run_id: run_id.clone(),
                pid,
                process_creation_time: ctime,
                port,
                ttl_ms: profile.ttl_secs.saturating_mul(1000),
                started_at_ms: now_ms(),
            };
            let lease_path = write_lease(&appdata, &lease)?;

            let ttl = Duration::from_secs(profile.ttl_secs.max(1));
            let mut probe_err: Option<String> = None;
            let mut child_exited_early = false;
            let probe_deadline = deadline_after(ttl);
            loop {
                if child.has_exited() {
                    child_exited_early = true;
                    let code = child.exit_code();
                    if profile.ready_probe.kind == "log_glob" {
                        let _ = read_log_deltas(&workdir, &profile.log_watch_globs, &watermarks)?;
                    }
                    if let Some(rc) = code {
                        if rc != 0 {
                            probe_err =
                                Some(format!("preview process exited early with code {rc}"));
                        } else if profile.ready_probe.kind != "log_glob" {
                            probe_err = Some(
                                "preview process exited early with code 0 before ready probe succeeded"
                                    .to_string(),
                            );
                        }
                    } else if profile.ready_probe.kind != "log_glob" {
                        probe_err =
                            Some("preview process exited before ready probe succeeded".to_string());
                    }
                    break;
                }
                let remaining = probe_deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    probe_err = Some(match profile.ready_probe.kind.as_str() {
                        "log_glob" => format!(
                            "ready probe `log_glob` timed out: {}",
                            profile.log_watch_globs.join(", ")
                        ),
                        "http_get" => format!(
                            "ready probe `http_get` timed out: {}",
                            profile
                                .ready_probe
                                .url
                                .as_deref()
                                .unwrap_or("http://127.0.0.1:{port}/")
                                .replace("{port}", &port.to_string())
                        ),
                        other => format!("ready probe `{other}` timed out: 127.0.0.1:{port}"),
                    });
                    break;
                }
                let slice = remaining.min(Duration::from_millis(200));
                if wait_ready_probe_since(profile, &workdir, port, slice, Some(&watermarks))
                    .await
                    .is_ok()
                {
                    break;
                }
            }

            let out_dir = run_dir(&appdata, &run_id).join("preview-artifacts");
            let mut capture_exit: Option<i32> = None;
            let mut capture_error: Option<String> = None;
            let mut artifacts = Vec::new();
            if probe_err.is_none() {
                if let Some(capture_template) = &profile.capture_cmd {
                    if let Ok(meta) = fs::symlink_metadata(&out_dir) {
                        if !meta.file_type().is_symlink() && meta.is_dir() {
                            fs::remove_dir_all(&out_dir)?;
                        } else {
                            fs::remove_file(&out_dir)?;
                        }
                    }
                    fs::create_dir_all(&out_dir)?;
                    let port_str = port.to_string();
                    let workdir_str = workdir.to_string_lossy();
                    let out_dir_str = out_dir.to_string_lossy();
                    let expanded = capture_template.replace("{port}", &port_str);
                    let expanded = replace_placeholder_quoted(&expanded, "{workdir}", &workdir_str);
                    let expanded = replace_placeholder_quoted(&expanded, "{out_dir}", &out_dir_str);
                    match parse_launch_cmd(&expanded, port) {
                        Ok((cap_exe, cap_args)) => {
                            let scrubbed = scrub_secret_env_vars(std::env::vars());
                            match try_build_platform_command(
                                &cap_exe,
                                &cap_args,
                                Some(&workdir),
                                Some(&scrubbed),
                            ) {
                                Ok(mut cmd) => match run_command_with_timeout(&mut cmd, ttl) {
                                    Ok(out) => {
                                        capture_exit = Some(out.status.code().unwrap_or(1));
                                        if out.status.success() {
                                            if let Ok(entries) = fs::read_dir(&out_dir) {
                                                for entry in entries.flatten() {
                                                    if entry.path().is_file() {
                                                        artifacts.push(
                                                            entry
                                                                .file_name()
                                                                .to_string_lossy()
                                                                .to_string(),
                                                        );
                                                    }
                                                }
                                                artifacts.sort();
                                            }
                                        } else {
                                            capture_error = Some(format!(
                                                "capture_cmd exited with code {}",
                                                out.status.code().unwrap_or(1)
                                            ));
                                        }
                                    }
                                    Err(err) => {
                                        capture_error = Some(err);
                                    }
                                },
                                Err(err) => {
                                    capture_error = Some(err);
                                }
                            }
                        }
                        Err(err) => {
                            capture_error = Some(err.to_string());
                        }
                    }
                }
            }

            if let Some(secs) = duration_secs {
                if secs > 0 && !child_exited_early {
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
            }

            let log_deltas = read_log_deltas(&workdir, &profile.log_watch_globs, &watermarks)?;

            let lifecycle = if probe_err.is_some() {
                if profile.kill_on_cleanup {
                    PreviewLifecycleState::CleanedUp
                } else {
                    PreviewLifecycleState::AwaitingHumanObservation
                }
            } else if !artifacts.is_empty() || capture_exit == Some(0) {
                PreviewLifecycleState::Captured
            } else if profile.kill_on_cleanup {
                PreviewLifecycleState::Validated
            } else {
                PreviewLifecycleState::AwaitingHumanObservation
            };

            let record = PreviewStateRecord {
                run_id: run_id.clone(),
                state: lifecycle,
                log_watermarks: watermarks,
                artifacts,
            };
            let state_path = save_preview_state(&appdata, &record)?;

            let lease_kept = if profile.kill_on_cleanup {
                child.terminate();
                let _ = fs::remove_file(&lease_path);
                false
            } else {
                true
            };

            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "run_id": run_id,
                        "pack": parsed_spec.pack,
                        "port": port,
                        "pid": pid,
                        "reaped_stale_lease": reaped,
                        "lease_kept": lease_kept,
                        "child_exited_early": child_exited_early,
                        "probe_error": probe_err,
                        "capture_exit": capture_exit,
                        "capture_error": capture_error,
                        "state_path": state_path,
                        "state": record.state,
                        "artifacts": record.artifacts,
                        "log_deltas": log_deltas,
                    }))?
                );
            } else {
                println!(
                    "Preview finished for {run_id} (pack={}, port={port}, pid={pid}, state={:?}, lease_kept={lease_kept})",
                    parsed_spec.pack, record.state
                );
                if let Some(ref err) = probe_err {
                    eprintln!("probe_error: {err}");
                }
                if let Some(ref err) = capture_error {
                    eprintln!("capture_error: {err}");
                }
            }
            if probe_err.is_some() || capture_error.is_some() {
                return Ok(1);
            }
            Ok(0)
        }
        Commands::Export {
            spec,
            run_id,
            target,
            from_dir,
            force,
            update_scripts,
            skip_external_scanners,
            json,
        } => {
            if !is_valid_run_id(&run_id) {
                eprintln!("invalid run_id: {run_id}");
                return Ok(2);
            }
            if update_scripts && from_dir.is_some() {
                eprintln!("--from-dir cannot be combined with --update-scripts");
                return Ok(2);
            }
            if let Some(ref src) = from_dir {
                if !src.is_dir() {
                    eprintln!(
                        "--from-dir does not exist or is not a directory: {}",
                        src.display()
                    );
                    return Ok(2);
                }
            }
            let opts = ExportOptions {
                spec_path: spec,
                run_id,
                target_dir: target,
                force,
                update_scripts,
                run_external_scanners: !skip_external_scanners,
            };
            match export_bundle_from(&opts, from_dir.as_deref()) {
                Ok(res) => {
                    if json {
                        println!("{}", serde_json::to_string_pretty(&res)?);
                    } else {
                        println!(
                            "Exported {} ({}) -> {}",
                            res.workflow_slug,
                            res.mode,
                            res.export_path.display()
                        );
                    }
                    Ok(0)
                }
                Err(ExportError::Schema(SchemaError::InvalidSlug(s))) => {
                    eprintln!("invalid slug: {s}");
                    Ok(2)
                }
                Err(ExportError::InvalidRunId(bad)) => {
                    eprintln!("invalid run_id: {bad}");
                    Ok(2)
                }
                Err(ExportError::Schema(err)) => {
                    eprintln!("schema error: {err}");
                    Ok(2)
                }
                Err(ExportError::InvalidBundle(path)) => {
                    eprintln!(
                        "bundle directory missing or lacks plugin.json: {}",
                        path.display()
                    );
                    Ok(2)
                }
                Err(ExportError::InvalidSourceDir(path)) => {
                    eprintln!("invalid source directory: {}", path.display());
                    Ok(2)
                }
                Err(ExportError::SecurityBlocked(findings)) => {
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&serde_json::json!({
                                "status": "SECURITY_BLOCKED",
                                "findings": findings,
                            }))?
                        );
                    } else {
                        eprintln!("SECURITY_BLOCKED:");
                        for f in findings {
                            eprintln!("  [{}] {}: {}", f.rule_id, f.rel_path, f.message);
                        }
                    }
                    Ok(3)
                }
                Err(err) => Err(err.into()),
            }
        }
        Commands::Audit {
            bundle,
            fix_manifest,
            strict,
            json,
        } => match audit_bundle(&bundle, fix_manifest, strict) {
            Ok(report) => {
                if json {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                } else {
                    println!(
                        "Audit {}: {} ({} error(s), {} warning(s), manifest_updated={})",
                        report.workflow_slug,
                        if report.pass { "PASS" } else { "FAIL" },
                        report.errors,
                        report.warnings,
                        report.manifest_updated
                    );
                    for f in &report.findings {
                        println!(
                            "  [{:?}] ({}) {}: {}",
                            f.severity, f.check, f.rel_path, f.message
                        );
                    }
                }
                Ok(if report.pass { 0 } else { 1 })
            }
            Err(ExportError::InvalidBundle(path)) => {
                eprintln!(
                    "bundle directory missing or lacks plugin.json: {}",
                    path.display()
                );
                Ok(2)
            }
            Err(err) => Err(err.into()),
        },
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::replace_placeholder_quoted;

    #[test]
    fn replace_placeholder_quoted_respects_existing_double_quotes() {
        assert_eq!(
            replace_placeholder_quoted("tool \"{out_dir}/shot.png\"", "{out_dir}", "C:/tmp/a b"),
            "tool \"C:/tmp/a b/shot.png\""
        );
        assert_eq!(
            replace_placeholder_quoted("tool \"--out={out_dir}\"", "{out_dir}", "C:/tmp/a b"),
            "tool \"--out=C:/tmp/a b\""
        );
        assert_eq!(
            replace_placeholder_quoted("tool \"{out_dir}\"", "{out_dir}", "C:/tmp/out"),
            "tool \"C:/tmp/out\""
        );
        assert_eq!(
            replace_placeholder_quoted("tool {out_dir}", "{out_dir}", "C:/tmp/a b"),
            "tool \"C:/tmp/a b\""
        );
    }
}
