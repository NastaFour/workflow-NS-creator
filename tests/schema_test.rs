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
