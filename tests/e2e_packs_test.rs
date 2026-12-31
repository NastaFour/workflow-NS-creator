use std::fs;
use std::process::Command;

use serde_json::Value;
use workflow_creator::export::{export_bundle, ExportOptions};

#[test]
fn all_three_domain_packs_export_cleanly_and_support_far_transfer(
) -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let appdata = temp.path().join("appdata");
    let exports_root = temp.path().join("exports");
    fs::create_dir_all(&appdata)?;
    fs::create_dir_all(&exports_root)?;

    let specs = [
        (
            "web-localhost",
            "packs/web-localhost/sample.spec.json",
            "portfolio-frontend",
        ),
        (
            "assisted-external",
            "packs/assisted-external/sample.spec.json",
            "external-engine-mod",
        ),
        (
            "roblox-vfx",
            "packs/roblox-vfx/sample.spec.json",
            "roblox-vfx-studio",
        ),
        (
            "roblox-3d",
            "packs/roblox-3d/sample.spec.json",
            "roblox-3d-foundry",
        ),
    ];

    for (pack, spec_rel, slug) in specs {
        let opts = ExportOptions {
            spec_path: spec_rel.into(),
            run_id: format!("e2e-{pack}"),
            target_dir: exports_root.clone(),
            force: true,
            update_scripts: false,
            run_external_scanners: true,
        };
        let res = export_bundle(&opts)?;
        assert_eq!(res.workflow_slug, slug);

        let skill_dir = res.export_path.join("skills").join(slug);
        let verify_script = skill_dir.join("scripts/_kernel/verify-floors.mjs");
        let memory_script = skill_dir.join("scripts/_kernel/memory.mjs");
        assert!(
            verify_script.is_file(),
            "missing verify-floors.mjs for {pack}"
        );
        assert!(memory_script.is_file(), "missing memory.mjs for {pack}");

        let floor_out = Command::new("node")
            .arg(&verify_script)
            .arg("--json")
            .env("WC_APPDATA_DIR", &appdata)
            .env("WC_MEMORY_LOCAL_ONLY", "1")
            .output()?;
        assert!(
            floor_out.status.success(),
            "verify-floors failed for {pack}: {}",
            String::from_utf8_lossy(&floor_out.stderr)
        );
        let floor_json: Value = serde_json::from_slice(&floor_out.stdout)?;
        assert_eq!(floor_json.get("ok").and_then(Value::as_bool), Some(true));

        if pack == "roblox-vfx" {
            let luau_script = skill_dir.join("scripts/_kernel/check-luau-floors.mjs");
            assert!(
                luau_script.is_file(),
                "missing check-luau-floors.mjs in roblox export"
            );

            // Far-transfer test: black-hole motif stays in excluded_motifs while physics floor stays positive.
            let save_floor = Command::new("node")
                .arg(&memory_script)
                .args([
                    "save",
                    "--topic-key",
                    "workflow/roblox-vfx-studio/half-width-emitter",
                    "--title",
                    "Half-width emitter scaling",
                    "--layer",
                    "floor_invariant",
                    "--content",
                    "What: Always compute ParticleEmitter.Size as half-width radius.",
                ])
                .env("WC_APPDATA_DIR", &appdata)
                .env("WC_MEMORY_LOCAL_ONLY", "1")
                .output()?;
            assert!(save_floor.status.success());

            let save_motif = Command::new("node")
                .arg(&memory_script)
                .args([
                    "save",
                    "--topic-key",
                    "workflow/roblox-vfx-studio/black-hole-motif",
                    "--title",
                    "Black hole dark purple radial implosion",
                    "--layer",
                    "aesthetic_motif",
                    "--motif-tags",
                    "black-hole,purple,radial",
                    "--content",
                    "What: Dark purple void swirl from initial training exemplar.",
                ])
                .env("WC_APPDATA_DIR", &appdata)
                .env("WC_MEMORY_LOCAL_ONLY", "1")
                .output()?;
            assert!(save_motif.status.success());

            let search_out = Command::new("node")
                .arg(&memory_script)
                .args(["search", "angelic sword slash", "--anti-anchors"])
                .env("WC_APPDATA_DIR", &appdata)
                .env("WC_MEMORY_LOCAL_ONLY", "1")
                .output()?;
            assert!(search_out.status.success());
            let parsed: Value = serde_json::from_slice(&search_out.stdout)?;
            let pos = parsed
                .get("positive_rules")
                .and_then(Value::as_array)
                .ok_or("missing positive_rules")?;
            let excl = parsed
                .get("excluded_motifs")
                .and_then(Value::as_array)
                .ok_or("missing excluded_motifs")?;
            assert!(pos.iter().any(|r| {
                r.get("topic_key").and_then(Value::as_str)
                    == Some("workflow/roblox-vfx-studio/half-width-emitter")
            }));
            assert!(excl.iter().any(|r| {
                r.get("topic_key").and_then(Value::as_str)
                    == Some("workflow/roblox-vfx-studio/black-hole-motif")
            }));
        }

        if pack == "roblox-3d" {
            let rbx3d_script = skill_dir.join("scripts/_kernel/check-roblox-3d-floors.mjs");
            assert!(
                rbx3d_script.is_file(),
                "missing check-roblox-3d-floors.mjs in roblox-3d export"
            );

            let save_floor = Command::new("node")
                .arg(&memory_script)
                .args([
                    "save",
                    "--topic-key",
                    "workflow/roblox-3d-foundry/stud-scale",
                    "--title",
                    "Stud scale parity",
                    "--layer",
                    "floor_invariant",
                    "--content",
                    "What: Keep Roblox scale at 0.28 meters per stud.",
                ])
                .env("WC_APPDATA_DIR", &appdata)
                .env("WC_MEMORY_LOCAL_ONLY", "1")
                .output()?;
            assert!(save_floor.status.success());

            let audit = workflow_creator::export::audit_bundle(&res.export_path, false, true)?;
            assert!(
                audit.errors == 0 && audit.warnings == 0,
                "expected clean strict audit for roblox-3d export: {:?}",
                audit.findings
            );

            // Re-exporting with --force must preserve learned memory.
            let reexported = export_bundle(&opts)?;
            let obs_after =
                fs::read_to_string(reexported.export_path.join("memory/observations.jsonl"))?;
            assert!(obs_after.contains("workflow/roblox-3d-foundry/stud-scale"));
        }
    }
    Ok(())
}
