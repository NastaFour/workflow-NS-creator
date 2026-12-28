use std::fs;
use std::process::Command;

use workflow_creator::export::{export_bundle, scan_bundle_static, ExportError, ExportOptions};
use workflow_creator::host_port::run_doctor;
use workflow_creator::schema::WorkflowSpec;

#[test]
fn exports_standalone_bundle_and_update_scripts_preserves_user_files(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let spec_path = temp.path().join("spec.json");
    let target_dir = temp.path().join("exports");
    let appdata_dir = temp.path().join("appdata");
    fs::create_dir_all(&appdata_dir)?;

    let spec = WorkflowSpec::sample(
        "demo-standalone",
        "web-localhost",
        &target_dir.to_string_lossy(),
    );
    fs::write(&spec_path, serde_json::to_string_pretty(&spec)?)?;

    let opts = ExportOptions {
        spec_path: spec_path.clone(),
        run_id: "test-run".to_string(),
        target_dir: target_dir.clone(),
        force: false,
        update_scripts: false,
        run_external_scanners: true,
    };
    let result = export_bundle(&opts)?;
    let bundle_root = &result.export_path;
    assert!(bundle_root.join("plugin.json").is_file());
    assert!(bundle_root.join(".claude-plugin/plugin.json").is_file());
    assert!(bundle_root.join(".codex-plugin/plugin.json").is_file());
    assert!(bundle_root.join("rules/AGENTS.md").is_file());
    assert!(bundle_root.join("install.mjs").is_file());

    let skill_root = bundle_root.join("skills").join("demo-standalone");
    let verify_script = skill_root.join("scripts/_kernel/verify-floors.mjs");
    let memory_script = skill_root.join("scripts/_kernel/memory.mjs");
    assert!(verify_script.is_file());
    assert!(memory_script.is_file());

    // Confirm --force overwrite is required when directory exists.
    assert!(matches!(
        export_bundle(&opts),
        Err(ExportError::TargetExists(_))
    ));

    // Execute standalone exported scripts with empty PATH fallback to node executable.
    let floor_out = Command::new("node")
        .arg(&verify_script)
        .arg("--json")
        .env("WC_APPDATA_DIR", &appdata_dir)
        .env("WC_MEMORY_LOCAL_ONLY", "1")
        .output()?;
    assert!(
        floor_out.status.success(),
        "verify-floors failed: {}",
        String::from_utf8_lossy(&floor_out.stderr)
    );

    let mem_save = Command::new("node")
        .arg(&memory_script)
        .args([
            "save",
            "--topic-key",
            "workflow/demo-standalone/user-rule",
            "--title",
            "User rule",
            "--layer",
            "floor_invariant",
            "--content",
            "What: User preference saved after export.",
        ])
        .env("WC_APPDATA_DIR", &appdata_dir)
        .env("WC_MEMORY_LOCAL_ONLY", "1")
        .output()?;
    assert!(
        mem_save.status.success(),
        "memory save failed: {}",
        String::from_utf8_lossy(&mem_save.stderr)
    );

    let cfg_path = skill_root.join("config.default.json");
    let custom_cfg = fs::read_to_string(&cfg_path)?.replace("0.35", "0.77");
    fs::write(&cfg_path, custom_cfg)?;

    let update_opts = ExportOptions {
        update_scripts: true,
        force: true,
        run_external_scanners: false,
        ..opts
    };
    let updated = export_bundle(&update_opts)?;
    assert_eq!(updated.mode, "update_scripts");
    assert!(fs::read_to_string(&cfg_path)?.contains("0.77"));
    assert!(
        fs::read_to_string(bundle_root.join("memory/observations.jsonl"))?.contains("user-rule")
    );

    // Verify NastaFour/prompt-shield safe_read.py exits 0 on emitted _kernel/memory.mjs if available.
    let doc = run_doctor();
    if doc.python.found {
        if let Some(shield) = doc.skills_gv.prompt_shield {
            let py_exe = doc.python.path.unwrap_or_else(|| "python".to_string());
            let mem_str = memory_script.to_string_lossy();
            let shield_out = Command::new(py_exe)
                .args([
                    shield.as_str(),
                    mem_str.as_ref(),
                    "--paranoia",
                    "9",
                    "--decode-depth",
                    "8",
                    "--quarantine-strictness",
                    "10",
                ])
                .output()?;
            assert!(
                shield_out.status.success(),
                "safe_read.py quarantined memory.mjs: stdout={} stderr={}",
                String::from_utf8_lossy(&shield_out.stdout),
                String::from_utf8_lossy(&shield_out.stderr)
            );
        }
    }

    Ok(())
}

#[test]
fn static_scanner_blocks_secrets_paths_inward_refs_unrestricted_bash_and_pyc(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::create_dir_all(root.join("skills/bad-flow"))?;
    fs::write(
        root.join("plugin.json"),
        serde_json::to_string(&serde_json::json!({
            "name": "bad-flow",
            "description": "Bad flow"
        }))?,
    )?;
    fs::write(
        root.join("skills/bad-flow/SKILL.md"),
        "---\nname: bad-flow\ndescription: \"Bad\"\nallowed-tools: Bash\n---\n",
    )?;
    let fake_key = format!("{}{}1234567890ABCDEFGHIJ", "AI", "za");
    let fake_sk = format!("{}{}1234567890abcdefghijklmnop", "sk", "-");
    let abs_path = format!("{}:/{}", "C", "Users/alice/secret.txt");
    fs::write(
        root.join("leak.txt"),
        format!(
            "task-runner risk-free disk-space\n{fake_key}\n{abs_path}\ncrates/wc-core/src/lib.rs\n"
        ),
    )?;
    fs::write(
        root.join("sk_after_hyphen.txt"),
        format!("task-runner risk-free disk-space {fake_sk}\n"),
    )?;
    fs::write(
        root.join("other_drive.txt"),
        format!("{}:/{}\n", "D", "Users/bob/key.txt"),
    )?;
    fs::write(root.join("unix_home.txt"), "path=/home/alice/project\n")?;
    fs::write(root.join("orphan.pyc"), b"pyc")?;

    let findings = scan_bundle_static(root, "bad-flow")?;
    let ids: Vec<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    assert!(ids.contains(&"SKILL-FRONTMATTER"), "got {ids:?}");
    assert!(ids.contains(&"SECRET-LITERAL"), "got {ids:?}");
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "SECRET-LITERAL" && f.rel_path == "sk_after_hyphen.txt"),
        "expected SECRET-LITERAL in sk_after_hyphen.txt, got {findings:?}"
    );
    assert!(ids.contains(&"HOST-ABSOLUTE-PATH"), "got {ids:?}");
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "HOST-ABSOLUTE-PATH" && f.rel_path == "other_drive.txt"),
        "expected HOST-ABSOLUTE-PATH in other_drive.txt, got {findings:?}"
    );
    assert!(
        findings
            .iter()
            .any(|f| f.rule_id == "HOST-ABSOLUTE-PATH" && f.rel_path == "unix_home.txt"),
        "expected HOST-ABSOLUTE-PATH in unix_home.txt, got {findings:?}"
    );
    assert!(ids.contains(&"INWARD-CREATOR-REF"), "got {ids:?}");
    assert!(ids.contains(&"SC8-ORPHAN-BYTECODE"), "got {ids:?}");
    Ok(())
}

#[test]
fn cli_export_returns_exit_code_2_on_invalid_slug() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let spec_path = temp.path().join("bad-spec.json");
    let target = temp.path().join("out");
    let spec = WorkflowSpec::sample("Bad_Slug", "web-localhost", &target.to_string_lossy());
    fs::write(&spec_path, serde_json::to_string_pretty(&spec)?)?;

    let mut cmd = assert_cmd::Command::cargo_bin("workflow-creator")?;
    cmd.args([
        "export",
        "--spec",
        &spec_path.to_string_lossy(),
        "--run-id",
        "bad",
        "--target",
        &target.to_string_lossy(),
    ]);
    cmd.assert().code(2);
    Ok(())
}
