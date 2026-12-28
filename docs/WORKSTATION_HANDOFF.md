# Workstation Handoff Guide

Use this document to resume **Workflow Creator** on another PC (Windows, macOS, or Linux) with full architectural context and zero lost decisions.

## Current Branch & Status

*   **Repository:** `https://github.com/NastaFour/workflow-NS-creator`
*   **Active Branch:** `feat/workflow-creator-phase0` (Phase 0 complete and `APPROVED` by independent read-only verifier; see `odd/tasks/workflow-creator.md`)
*   **Default Branch:** `main` (holds baseline architecture spec `af77ba4`)
*   **Completed Phase 0 Tasks:** `T1` (`0d6f1b7`), `T2` (`281146b`), `T3` (`dd01281`), verifier fixes (`e1bb99e`), logbook updates (`470afd6`, `f04ef1d`).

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
git clone -b feat/workflow-creator-phase0 https://github.com/NastaFour/workflow-NS-creator.git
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
node --test tests/node/memory_kernel.test.mjs tests/node/verify_floors.test.mjs tests/node/installer.test.mjs
./target/release/workflow-creator doctor --json
```

If `agy` is installed, also run:

```bash
agy plugin validate . --strict
```

## Next Work Queue (Phase 1)

### Non-Blocking Phase 0 Follow-Ups (Fold Into Phase 1)

1.  **`install.mjs`:** Use a per-slug install receipt (instead of sharing one global `.install-receipt.json`), detect dangling symlinks with `lstatSync` during uninstall, and avoid removing unowned real directories in `--symlink` mode.
2.  **`src/schema.rs`:** Reject `..` path-traversal segments in `plugin.json` `logo`, and split `allowed-tools` on commas as well as whitespace.
3.  **`src/export.rs`:** Expand `has_host_absolute_path` beyond `C:\Users` / `C:/Users` to cover `/Users/`, `/home/`, and other Windows drive letters.
4.  **`templates/memory.mjs`:** Resolve `root/config.default.json` cleanly when `--root` is passed without `--config`, and avoid passing `--project <slug>` unconditionally when `search --scope personal` queries `engram`.

### Phase 1 Feature Tasks (`odd/tasks/workflow-creator.md`)

*   **`T4`:** `HostCapabilityPort` yield/resume `compile --step` loop, standalone CLI-worker fallback (`claude -p`, `codex exec`, `gemini -p`, `opencode run`), Nano Banana client, `src/eval.rs` Stage 0–2 funnel, and `agents/` single-criterion grader personas.
*   **`T5`:** `127.0.0.1` `axum` Local Browser Review Studio (`src/review_ui.rs`, `src/review_ui.html`) with `Host` header check, per-run session token, iframe `sandbox`, and `canonicalize()` path-traversal rejection.

## Ready-to-Paste Agent Resume Prompt

```text
Read docs/WORKSTATION_HANDOFF.md, odd/tasks/workflow-creator.md, docs/designs/workflow-creator.md, and rules/AGENTS.md.
Run `gentle-ai codegraph init --cwd .` (if `.codegraph/` is missing) and `codegraph sync -q .`, then confirm host readiness with `cargo run -- doctor --json`.
We are on branch feat/workflow-creator-phase0 with Phase 0 approved.
Wait for my confirmation before starting Phase 1 (T4 and T5).
Reply in plain, warm Rioplatense Spanish without heavy technical jargon, while keeping all code/docs/commits in neutral English with no Co-Authored-By.
```
