use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Context;
use clap::{Parser, Subcommand};

use workflow_creator::export::{export_bundle, ExportError, ExportOptions};
use workflow_creator::host_port::run_doctor;
use workflow_creator::schema::{validate_spec, SchemaError, WorkflowSpec};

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
    /// Inspect local toolchains, skillsGV validators, and NastaFour/prompt-shield.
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

fn run(cli: Cli) -> Result<u8, anyhow::Error> {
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
        Commands::Export {
            spec,
            run_id,
            target,
            force,
            update_scripts,
            skip_external_scanners,
            json,
        } => {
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}
