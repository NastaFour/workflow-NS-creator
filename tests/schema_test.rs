use serde_json::json;
use workflow_creator::schema::{
    resolve_os_appdata_dir, validate_antigravity_plugin_json, validate_skill_frontmatter,
    validate_spec, WorkflowSpec,
};

#[test]
fn valid_sample_spec_passes() -> Result<(), Box<dyn std::error::Error>> {
    let spec = WorkflowSpec::sample("portfolio-frontend", "web-localhost", "./out");
    validate_spec(&spec)?;
    Ok(())
}

#[test]
fn rejects_invalid_slugs() {
    for bad in [
        "",
        "UpperCase",
        "-leading",
        "trailing-",
        "double--dash",
        "has space",
    ] {
        let spec = WorkflowSpec::sample(bad, "web-localhost", "./out");
        assert!(validate_spec(&spec).is_err(), "expected error for `{bad}`");
    }
}

#[test]
fn rejects_disallowed_plugin_json_keys_and_invalid_fields() {
    let valid = json!({
        "name": "demo-flow",
        "description": "Demo standalone workflow",
        "logo": "assets/logo.svg",
        "suggestedPrompts": ["Run demo", "Verify floors", "Inspect memory"],
        "author": { "name": "NastaFour" }
    });
    assert!(validate_antigravity_plugin_json(&valid).is_ok());

    let extra_key = json!({
        "name": "demo-flow",
        "description": "Demo",
        "workflowGraph": {}
    });
    assert!(validate_antigravity_plugin_json(&extra_key).is_err());

    let too_many_prompts = json!({
        "name": "demo-flow",
        "description": "Demo",
        "suggestedPrompts": ["1", "2", "3", "4"]
    });
    assert!(validate_antigravity_plugin_json(&too_many_prompts).is_err());

    let https_logo = json!({
        "name": "demo-flow",
        "description": "Demo",
        "logo": "https://example.com/logo.svg"
    });
    assert!(validate_antigravity_plugin_json(&https_logo).is_err());

    let abs_logo = json!({
        "name": "demo-flow",
        "description": "Demo",
        "logo": "C:/temp/logo.svg"
    });
    assert!(validate_antigravity_plugin_json(&abs_logo).is_err());

    let traversal_logo = json!({
        "name": "demo-flow",
        "description": "Demo",
        "logo": "../outside.png"
    });
    assert!(validate_antigravity_plugin_json(&traversal_logo).is_err());
}

#[test]
fn skill_frontmatter_rejects_unrestricted_bash_and_mismatch() {
    let good = "---\nname: demo-flow\ndescription: \"Demo description\"\nallowed-tools: Read Bash(node:*) Bash(python:*)\n---\n# Demo\n";
    assert!(validate_skill_frontmatter(good, "demo-flow").is_ok());

    let bad_bash = "---\nname: demo-flow\ndescription: \"Demo\"\nallowed-tools: Read Bash\n---\n";
    assert!(validate_skill_frontmatter(bad_bash, "demo-flow").is_err());

    let bad_bash_star =
        "---\nname: demo-flow\ndescription: \"Demo\"\nallowed-tools: Read Bash(*)\n---\n";
    assert!(validate_skill_frontmatter(bad_bash_star, "demo-flow").is_err());

    let bad_bash_comma =
        "---\nname: demo-flow\ndescription: \"Demo\"\nallowed-tools: Read, Bash, Write\n---\n";
    assert!(validate_skill_frontmatter(bad_bash_comma, "demo-flow").is_err());

    let bad_name = "---\nname: other-flow\ndescription: \"Demo\"\n---\n";
    assert!(validate_skill_frontmatter(bad_name, "demo-flow").is_err());
}

#[test]
fn appdata_dir_honors_wc_appdata_override() -> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let expected = temp.path().to_path_buf();
    let prev = std::env::var_os("WC_APPDATA_DIR");
    std::env::set_var("WC_APPDATA_DIR", &expected);
    let resolved = resolve_os_appdata_dir();
    match prev {
        Some(v) => std::env::set_var("WC_APPDATA_DIR", v),
        None => std::env::remove_var("WC_APPDATA_DIR"),
    }
    assert_eq!(resolved?, expected);
    Ok(())
}

#[test]
fn validates_pack_and_display_name_in_spec() {
    let mut bad_pack = WorkflowSpec::sample("demo-flow", "Invalid_Pack", "./out");
    assert!(validate_spec(&bad_pack).is_err());
    bad_pack.pack = "web-localhost".to_string();
    assert!(validate_spec(&bad_pack).is_ok());

    for bad_display in [
        "",
        "   ",
        "Line1\nLine2",
        "Line1\rLine2",
        "Null\0Name",
        "Front---Matter",
    ] {
        let mut spec = WorkflowSpec::sample("demo-flow", "web-localhost", "./out");
        spec.display_name = bad_display.to_string();
        assert!(
            validate_spec(&spec).is_err(),
            "expected error for display_name `{bad_display:?}`"
        );
    }
}

#[test]
fn skill_frontmatter_rejects_duplicates_block_scalars_and_bash_variants() {
    let dup_name = "---\nname: demo-flow\nname: demo-flow\ndescription: \"Ok\"\n---\n";
    assert!(validate_skill_frontmatter(dup_name, "demo-flow").is_err());

    let dup_desc = "---\nname: demo-flow\ndescription: \"One\"\ndescription: \"Two\"\n---\n";
    assert!(validate_skill_frontmatter(dup_desc, "demo-flow").is_err());

    let dup_tools =
        "---\nname: demo-flow\ndescription: \"Ok\"\nallowed-tools: Read\nallowed-tools: Write\n---\n";
    assert!(validate_skill_frontmatter(dup_tools, "demo-flow").is_err());

    for blank in ["", "   ", "\"   \"", "'   '"] {
        let fm = format!("---\nname: demo-flow\ndescription: {blank}\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_err(),
            "expected error for blank description `{blank}`"
        );
    }

    for indicator in [">", "|", ">-", "|-", ">+", "|+"] {
        let fm = format!("---\nname: demo-flow\ndescription: {indicator}\n  folded text\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_err(),
            "expected error for block scalar `{indicator}`"
        );
    }

    for bad_tools in [
        "allowed-tools: [Read, Bash]",
        "allowed-tools: [Read, \"bash(*)\"]",
        "allowed-tools: ['bash(*:*)']",
        "allowed-tools: Read 'BASH(**)'",
        "allowed-tools: Read bash( * )",
        "allowed-tools:\n  - Read\n  - \"Bash( * )\"",
        "allowed-tools:\n  - Read\n  - bash(*:*)",
    ] {
        let fm = format!("---\nname: demo-flow\ndescription: \"Ok\"\n{bad_tools}\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_err(),
            "expected error for `{bad_tools}`"
        );
    }

    let valid_block = "---\nname: demo-flow\ndescription: \"Ok\"\nallowed-tools:\n  - Read\n  - \"Bash(node:*)\"\n  - 'Bash(python:*)'\n---\n";
    assert!(validate_skill_frontmatter(valid_block, "demo-flow").is_ok());

    let valid_flow =
        "---\nname: demo-flow\ndescription: \"Ok\"\nallowed-tools: [Read, \"Bash(node:*)\"]\n---\n";
    assert!(validate_skill_frontmatter(valid_flow, "demo-flow").is_ok());
}

#[test]
fn skill_frontmatter_rejects_column_zero_quoted_keys_escapes_and_multi_token_quotes() {
    for bad_tools in [
        // (a) Column-0 YAML block sequence items
        "allowed-tools:\n- Read\n- Bash",
        "allowed-tools:\n- Read\n-\tBash(*)",
        // (b) Quoted / spaced YAML keys
        "\"allowed-tools\": Bash",
        "'allowed-tools': Bash",
        "allowed-tools : Bash",
        "\"allowed-tools\":\n- Read\n- Bash",
        // (c) Double-quoted YAML escapes
        "allowed-tools: \"\\u0042ash\"",
        "allowed-tools: \"\\x42ash\"",
        "allowed-tools: \"\\U00000042ash\"",
        "allowed-tools: \"Read\\t\\u0042ash(*)\"",
        // (d) Quoted multi-token values
        "allowed-tools: \"Read Bash\"",
        "allowed-tools: \"Read, Bash(*)\"",
        "allowed-tools:\n- \"Read, Bash(*)\"",
        "allowed-tools:\n  - \"Read Bash\"",
        "allowed-tools: \"Read \\\"Bash\\\"\"",
    ] {
        let fm = format!("---\nname: demo-flow\ndescription: \"Ok\"\n{bad_tools}\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_err(),
            "expected error for `{bad_tools}`"
        );
    }

    // (e) Valid read-only quoted / column-0 variants
    for good_tools in [
        "\"allowed-tools\":\n- Read\n- Glob",
        "'allowed-tools':\n- Read\n- \"Bash(node:*)\"",
        "allowed-tools : \"Read, Glob\"",
        "allowed-tools:\n- Read\n- \"Read, Bash(node:*)\"",
    ] {
        let fm = format!("---\nname: demo-flow\ndescription: \"Ok\"\n{good_tools}\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_ok(),
            "expected ok for `{good_tools}`"
        );
    }
}

#[test]
fn skill_frontmatter_rejects_yaml12_escapes_multiline_scalars_and_double_wrapped_quotes() {
    for bad_tools in [
        // YAML 1.2 whitespace / control escapes
        "allowed-tools: \"Bash\\ (*)\"",
        "allowed-tools: \"Bash\\\t(*)\"",
        "allowed-tools: \"Bash(\\ *)\"",
        "allowed-tools: \"Bash(\\v*)\"",
        "allowed-tools: \"Bash(\\f*)\"",
        "allowed-tools: \"Bash(\\_*)\"",
        "allowed-tools: \"Bash(\\N*)\"",
        "allowed-tools: \"Bash(\\L*)\"",
        "allowed-tools: \"Bash(\\P*)\"",
        "allowed-tools: \"Bash\\0\"",
        // Multi-line quoted scalars & escaped line folds
        "allowed-tools: \"Read\n  Bash\"",
        "allowed-tools: 'Read\n  Bash'",
        "allowed-tools:\n- \"Read\n  Bash\"",
        "allowed-tools: \"Ba\\\n  sh\"",
        // Double-wrapped multi-token quotes
        "allowed-tools: \"\\\"Read, Bash(*)\\\"\"",
        "allowed-tools: \"'Read, Bash(*)'\"",
        "allowed-tools: \"\\\"Bash Read\\\"\"",
    ] {
        let fm = format!("---\nname: demo-flow\ndescription: \"Ok\"\n{bad_tools}\n---\n");
        assert!(
            validate_skill_frontmatter(&fm, "demo-flow").is_err(),
            "expected error for `{bad_tools}`"
        );
    }

    let valid_multiline =
        "---\nname: demo-flow\ndescription: \"Ok\"\nallowed-tools: \"Read\n  Glob\"\n---\n";
    assert!(
        validate_skill_frontmatter(valid_multiline, "demo-flow").is_ok(),
        "expected valid multiline read-only scalar to pass"
    );
}

#[test]
fn builtin_packs_and_exported_config_defaults_match_v02() {
    use workflow_creator::schema::{pack_metadata, ExportedConfig, BUILTIN_PACKS};

    assert!(BUILTIN_PACKS.contains(&"web-localhost"));
    assert!(BUILTIN_PACKS.contains(&"assisted-external"));
    assert!(BUILTIN_PACKS.contains(&"roblox-vfx"));
    assert!(BUILTIN_PACKS.contains(&"roblox-3d"));

    let r3d = pack_metadata("roblox-3d");
    assert!(r3d.visual);
    assert_eq!(r3d.ttl_secs, 120);
    assert!(!r3d.kill_on_cleanup);
    assert_eq!(r3d.mutex_name, Some("roblox-studio"));
    assert_eq!(r3d.compute_min_secs, 60);
    assert_eq!(r3d.compute_max_secs, 210);

    let cfg = ExportedConfig::default();
    assert_eq!(cfg.memory_recall_max_tokens, 1400);
    assert_eq!(cfg.memory_recall_top_k, 8);
}
