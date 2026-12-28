# Workflow Creator

Local-first, multi-host workflow compiler written in Rust (`workflow-creator`) that builds, validates, and exports standalone, self-learning agent workflows for `AGENTS.md` and `SKILL.md` coding agents (Google Antigravity, Claude Code, OpenAI Codex, Cursor, Windsurf, GitHub Copilot, OpenCode, Gemini CLI, and terminal shells) on Windows, macOS, and Linux.

## Operating Modes

*   **Compile Mode:** Researches external references through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py`), enforces deterministic floors, previews candidates locally, and exports an independent workflow bundle outside this repository.
*   **Run Mode:** Executes an exported workflow directly in any project without Workflow Creator installed, using zero-dependency `Node v20.12+ / v22 LTS` scripts (`verify-floors.mjs`, `memory.mjs`, and `install.mjs`).
*   **Evolve Mode:** Persists approved lessons and creative preferences via the `engram` CLI (when installed) mirrored with append-only local JSONL (`inspect`, `search --anti-anchors`, `forget`, `freeze [--off]`, `variance [<0.0..1.0>]`).

## Prerequisites

### Required

*   **Rust `>= 1.82`** (builds the single-crate `workflow-creator` CLI; no C SQLite toolchain required).
*   **Node.js `v20.12+` / `v22 LTS`** (runs tests, installer, and standalone exported `.mjs` scripts).

### Optional (Progressive Capabilities)

*   **Python `3.10+` + [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield)** (`safe_read.py`) — default Research quarantine scanner and export security gate.
*   **`engram` CLI** — indexed cross-session memory backend alongside the local JSONL mirror.
*   **`gentle-ai` / `codegraph` CLI** — local AST code graph for structural exploration and blast-radius checks.
*   **`agy` CLI** — strict Antigravity plugin validation (`agy plugin validate --strict`).
*   **`GEMINI_API_KEY`** — optional Nano Banana REST visual synthesis outside Antigravity.

## Quickstart

```bash
git clone -b feat/workflow-creator-phase2-3 https://github.com/NastaFour/workflow-NS-creator.git
cd workflow-NS-creator

# Optional: initialize the local CodeGraph index (machine-specific, gitignored)
gentle-ai codegraph init --cwd .
codegraph sync -q .

# Build and verify
cargo build --release --locked
cargo test --all-targets
node --test tests/node/memory_kernel.test.mjs tests/node/verify_floors.test.mjs tests/node/installer.test.mjs tests/node/roblox_floors.test.mjs

# Inspect host readiness, scaffold a spec, compile step-by-step, preview, review, and export
./target/release/workflow-creator doctor --json
./target/release/workflow-creator init --slug demo-flow --pack web-localhost --out ./demo.spec.json --json
./target/release/workflow-creator compile --spec ./demo.spec.json --run-id demo --step --json
./target/release/workflow-creator preview --spec ./demo.spec.json --run-id demo --json
./target/release/workflow-creator review --run-id demo --pack web-localhost --headless --json
./target/release/workflow-creator export --spec ./demo.spec.json --run-id demo --target ../exported-workflows --force --json
```

To install a bundle into detected coding agents:

```bash
node install.mjs --dry-run
node install.mjs --symlink
```

## Key Documents

*   [docs/designs/workflow-creator.md](docs/designs/workflow-creator.md) — Canonical architecture specification and implementation plan.
*   [odd/tasks/workflow-creator.md](odd/tasks/workflow-creator.md) — ODD feature logbook, task status, and verification evidence.
*   [docs/WORKSTATION_HANDOFF.md](docs/WORKSTATION_HANDOFF.md) — Cross-PC setup steps, locked decisions, and Phase 1 resume prompt.
*   [rules/AGENTS.md](rules/AGENTS.md) — Always-on repository conventions and default `prompt-shield` research rule.
