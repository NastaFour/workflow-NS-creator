use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolProbe {
    pub found: bool,
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillsGvPaths {
    pub skill_spector: Option<String>,
    pub prompt_shield: Option<String>,
    pub validate_skills: Option<String>,
    pub verify_frontend_gates: Option<String>,
    pub ui_diff: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub node: ToolProbe,
    pub python: ToolProbe,
    pub cargo: ToolProbe,
    pub agy: ToolProbe,
    pub engram: ToolProbe,
    pub gemini_api_key_set: bool,
    pub browser: ToolProbe,
    pub skills_gv: SkillsGvPaths,
}

fn probe_command(exe: &str, version_arg: &str) -> ToolProbe {
    match Command::new(exe).arg(version_arg).output() {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let ver = if !stdout.is_empty() {
                stdout.lines().next().map(str::to_string)
            } else {
                stderr.lines().next().map(str::to_string)
            };
            ToolProbe {
                found: true,
                path: Some(exe.to_string()),
                version: ver,
            }
        }
        _ => ToolProbe {
            found: false,
            path: None,
            version: None,
        },
    }
}

fn user_home() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var("USERPROFILE").ok().map(PathBuf::from)
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("HOME").ok().map(PathBuf::from)
    }
}

/// Portable lookup chain for `skillsGV` and `NastaFour/prompt-shield` scripts:
/// 1. `$SKILLS_GV_ROOT` (supporting categorized layout or flat skill dirs)
/// 2. `~/.agents/skills/<skill-name>/scripts/<file>`
/// 3. `~/.gemini/skills/<skill-name>/scripts/<file>`
fn find_skill_script(category: &str, skill_name: &str, script_file: &str) -> Option<String> {
    let mut candidates = Vec::new();
    if let Ok(root) = std::env::var("SKILLS_GV_ROOT") {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            let base = PathBuf::from(trimmed);
            candidates.push(
                base.join(category)
                    .join(skill_name)
                    .join("scripts")
                    .join(script_file),
            );
            candidates.push(base.join(skill_name).join("scripts").join(script_file));
        }
    }
    if let Some(home) = user_home() {
        candidates.push(
            home.join(".agents")
                .join("skills")
                .join(skill_name)
                .join("scripts")
                .join(script_file),
        );
        candidates.push(
            home.join(".gemini")
                .join("skills")
                .join(skill_name)
                .join("scripts")
                .join(script_file),
        );
    }

    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

fn probe_browser() -> ToolProbe {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            "msedge",
            "chrome",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ]
    } else {
        &["chromium", "chromium-browser", "google-chrome"]
    };

    for exe in candidates {
        let probe = probe_command(exe, "--version");
        if probe.found {
            return probe;
        }
    }
    ToolProbe {
        found: false,
        path: None,
        version: None,
    }
}

pub fn run_doctor() -> DoctorReport {
    let python = {
        let p = probe_command("python", "--version");
        if p.found {
            p
        } else {
            probe_command("python3", "--version")
        }
    };

    let gemini_api_key_set = std::env::var("GEMINI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);

    DoctorReport {
        node: probe_command("node", "--version"),
        python,
        cargo: probe_command("cargo", "--version"),
        agy: probe_command("agy", "--version"),
        engram: probe_command("engram", "version"),
        gemini_api_key_set,
        browser: probe_browser(),
        skills_gv: SkillsGvPaths {
            skill_spector: find_skill_script(
                "00-meta-skills",
                "skill-spector",
                "skill-spector.mjs",
            ),
            prompt_shield: find_skill_script("03-ai-ml", "prompt-shield", "safe_read.py"),
            validate_skills: find_skill_script(
                "00-meta-skills",
                "skill-validator",
                "validate-skills.mjs",
            ),
            verify_frontend_gates: find_skill_script(
                "05-frontend",
                "design-driven",
                "verify-frontend-gates.mjs",
            ),
            ui_diff: find_skill_script("05-frontend", "ui-diff", "ui-diff.mjs"),
        },
    }
}
