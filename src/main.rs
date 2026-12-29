use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser, Subcommand};

use workflow_creator::eval::{run_stage0, run_stage1_with_options};
use workflow_creator::export::{export_bundle, ExportError, ExportOptions};
use workflow_creator::host_port::{compile_step, run_doctor, HostPortError};
use workflow_creator::preview::{
    allocate_ephemeral_port, capture_log_watermarks, reap_stale_lease, save_preview_state,
    AdvisoryMutex, PreviewLifecycleState, PreviewStateRecord,
};
use workflow_creator::review_ui::{run_headless_review, start_review_server, ReviewStatePayload};
use workflow_creator::schema::{
    resolve_os_appdata_dir, validate_spec, EvalsSpec, SchemaError, WorkflowSpec,
};
use workflow_creator::state::{is_valid_run_id, static_eta_prior, StateError};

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
    /// Prepare a live preview session: reap stale leases, check mutex, and capture log watermarks.
    Preview {
        #[arg(long)]
        spec: PathBuf,
        #[arg(long)]
        run_id: String,
        #[arg(long, default_value = ".")]
        workdir: PathBuf,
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
        force: bool,
        #[arg(long)]
        update_scripts: bool,
        #[arg(long)]
        skip_external_scanners: bool,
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
            let state = ReviewStatePayload {
                run_id: run_id.clone(),
                eta: static_eta_prior(&pack),
                finalists: Vec::new(),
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
            Ok(0)
        }
        Commands::Export {
            spec,
            run_id,
            target,
            force,
            update_scripts,
            skip_external_scanners,
            json,
        } => {
            if !is_valid_run_id(&run_id) {
                eprintln!("invalid run_id: {run_id}");
                return Ok(2);
            }
            let opts = ExportOptions {
                spec_path: spec,
                run_id,
                target_dir: target,
                force,
                update_scripts,
                run_external_scanners: !skip_external_scanners,
            };
            match export_bundle(&opts) {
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
                Err(ExportError::Schema(err)) => {
                    eprintln!("schema error: {err}");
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
