# Workstation Handoff Guide

Use this document to resume **Workflow Creator** on another PC (Windows, macOS, or Linux) with full architectural context and zero lost decisions.

## Current Branch & Status

*   **Repository:** `https://github.com/NastaFour/workflow-NS-creator`
*   **Active Branch:** `feat/workflow-creator-phase2-3` (Phases 0–3 complete; v1 implemented and verified — see `odd/tasks/workflow-creator.md`)
*   **Remote Branches:** `main` (`af77ba4`), `feat/workflow-creator-phase0` (`11a63de`), `feat/workflow-creator-phase1` (`4407a1d`)
*   **Completed Tasks:** `T1`–`T8` (all planned v1 phases complete: compiler core, standalone Node kernel, `HostCapabilityPort` + Nano Banana, 6-axis eval funnel + 4 grader personas, `127.0.0.1` Review Studio, `PreviewProfile` runner, and `web-localhost` / `assisted-external` / `roblox-vfx` Domain Packs).

## Locked Architectural Decisions

*   **Multi-Host First:** Both Workflow Creator and exported bundles run across Antigravity, Claude Code, Codex, Cursor, Windsurf, Copilot, OpenCode, Gemini CLI, and bare terminals (never Antigravity-only).
*   **Lean Single-Crate Rust Architecture:** Single crate `workflow-creator` (no multi-crate split, no embedded SQLite, no stdio MCP wrapper). Per-run state uses plain JSON/JSONL (`state.json`, `events.jsonl`, `issues.json`) and static ETA priors.
*   **Zero-Dependency Exports:** Exported Zone 3 bundles ship plain-text manifests and `Node v20.12+ / v22 LTS` `.mjs` scripts (`verify-floors.mjs`, `memory.mjs`, `install.mjs`) with zero compiled binaries, zero `npm` packages, and zero `uv`.
*   **Default Research Quarantine:** Research in both Zone 1 and Zone 3 runs [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10`) by default; exit `3` halts ingestion without echoing payloads.
*   **Dual-Mode Self-Learning Memory:** `templates/memory.mjs` writes approved lessons to local append-only JSONL and mirrors best-effort to `engram save <title> <msg> --type ... --scope ... --project ...` when the `engram` CLI is installed. Supports `search --anti-anchors`, `get`, `inspect`, `forget`, `freeze [--off]`, and `variance [<0.0..1.0>]`.
*   **Visual Synthesis:** Optional Nano Banana integration is scoped to visual domains (`"visual": true`) for references and web assets.
*   **Language & Commit Conventions:** Code, docs, identifiers, UI strings, and commit messages default to neutral English with Conventional Commits and zero `Co-Authored-By` / AI attribution. In direct chat, the user prefers plain, warm Rioplatense Spanish without heavy technical jargon.

## New PC Bootstrap Steps

### 1. Clone and Checkout

```bash
git clone -b feat/workflow-creator-phase2-3 https://github.com/NastaFour/workflow-NS-creator.git
cd workflow-NS-creator
```

### 2. Install Tools

*   **Required:**
    *   Rust (`>= 1.82`) via `rustup`
    *   Node.js (`v20.12+` or `v22 LTS`)
*   **Optional (recommended):**
    *   Python `3.10+` and [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (placed under `~/.agents/skills/prompt-shield`, `~/.gemini/skills/prompt-shield`, or `$SKILLS_GV_ROOT`)
    *   `engram` CLI (on `PATH`)
    *   `gentle-ai` and `codegraph` CLI (on `PATH`)
    *   `agy` CLI (for strict Antigravity plugin validation)

### 3. Regenerate the Local CodeGraph Index

`.codegraph/` is intentionally gitignored because SQLite byte offsets and absolute paths are checkout-specific. Regenerate it once per PC (or per git worktree):

```bash
gentle-ai codegraph init --cwd .
codegraph sync -q .
codegraph status .
```

### 4. Local Environment Overrides (Optional)

Copy `.env.example` to `.env` if you need custom paths or `GEMINI_API_KEY`:

*   **Windows (PowerShell):** `Copy-Item .env.example .env`
*   **macOS / Linux:** `cp .env.example .env`

### 5. Verify Readiness

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release --locked
node --test tests/node/memory_kernel.test.mjs tests/node/verify_floors.test.mjs tests/node/installer.test.mjs tests/node/roblox_floors.test.mjs
./target/release/workflow-creator doctor --json
```

If `agy` is installed, also run:

```bash
agy plugin validate . --strict
```

## Post-v1 Roadmap (Optional)

All planned v1 tasks (`T1`–`T8`, Phases 0–3) are implemented. Optional future work tracked in `docs/designs/workflow-creator.md`:

*   Native engine MCP bridges for Unity, Unreal Engine, and Hytale as official servers mature.
*   Optional stdio MCP facade over the existing CLI `--json` contract.
*   Optional indexed telemetry store / empirical quantile ETA calibration if JSONL ever bottlenecks.
*   Cross-machine encrypted personal memory sync layered over `engram sync`.

## Ready-to-Paste Agent Resume Prompt

```text
Read docs/WORKSTATION_HANDOFF.md, odd/tasks/workflow-creator.md, docs/designs/workflow-creator.md, and rules/AGENTS.md.
Run `gentle-ai codegraph init --cwd .` (if `.codegraph/` is missing) and `codegraph sync -q .`, then confirm host readiness with `cargo run -- doctor --json`.
Phases 0-3 (T1-T8) are complete. Ask how I want to proceed (creating/exporting a real workflow, opening a PR to main, or adding a post-v1 feature).
Reply in plain, warm Rioplatense Spanish without heavy technical jargon, while keeping all code/docs/commits in neutral English with no Co-Authored-By.
```
