<p align="center">
  <img src="assets/logo.svg" alt="Workflow Creator" width="96" height="96" />
</p>

<h1 align="center">Workflow Creator</h1>

<p align="center">
  <strong>Local-first Rust compiler that builds, audits, previews, and exports standalone self-learning agent workflows secured by <a href="https://github.com/NastaFour/prompt-shield">NastaFour/prompt-shield</a>.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-0.2.0-0ea5e9" alt="Version 0.2.0" />
  <img src="https://img.shields.io/badge/rust-%3E%3D1.82-orange" alt="Rust >= 1.82" />
  <img src="https://img.shields.io/badge/node-%3E%3D20.12%20%7C%2022%20LTS-339933" alt="Node >= 20.12" />
  <img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License" />
  <img src="https://img.shields.io/badge/security-prompt--shield-16a34a" alt="Secured by prompt-shield" />
</p>

---

**Workflow Creator** compiles reusable, independent coding-agent workflows that run across **Google Antigravity, Claude Code, OpenAI Codex, Cursor, Windsurf, GitHub Copilot, OpenCode, Gemini CLI**, and terminal shells on Windows, macOS, and Linux — **without requiring Workflow Creator installed at runtime**.

## Why Workflow Creator?

- **Compile once, run anywhere:** Exports clean, hermetic bundles (`rules/AGENTS.md`, `SKILL.md`, `evals/`, `memory/`, and zero-dependency Node scripts) outside this repository.
- **Self-learning without bloating `SKILL.md`:** Lessons live in structured, compacted `memory/observations.jsonl` (with optional `engram` CLI mirroring) instead of turning `SKILL.md` into an 8,000-token changelog.
- **Always-on floors + creative freedom:** Hard engineering rules (`floor_invariant`) are always returned in full, while reusable style recipes (`approved_preset`) and excluded motifs (`anti_anchor`) let every new creative task stay fresh.
- **Security by default:** External research, references, and exported bundles pass through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py`), static secret/path/bytecode scanners, and secret-scrubbed subprocess execution.

## Architecture

```mermaid
flowchart LR
  A["init (spec.json)"] --> B["compile --step (yield/resume)"]
  B --> C["prompt-shield Research Gate"]
  C --> D["eval (Stage 0 static + Stage 1 floors)"]
  D --> E["preview (contained process + probes)"]
  E --> F["review (127.0.0.1 Studio / headless)"]
  F --> G["export (--from-dir / winner overlay)"]
  G --> H["Standalone Bundle (zero compiler dep)"]
  H --> I["audit (--strict / --fix-manifest)"]
  H --> J["memory.mjs (save / teach / consolidate)"]
```

## Built-in Domain Packs

| Pack | Target Domain | Preview & Containment | Included Checker |
| :--- | :--- | :--- | :--- |
| `web-localhost` | Web apps, portfolios, UI engineering | Ephemeral `127.0.0.1` server, `http_get` probe, `kill_on_cleanup: true` | `optimize-webp.mjs` |
| `assisted-external` | External engines (Unity, Unreal, desktop tools) | `log_glob` probe, `kill_on_cleanup: false`, watermarked log deltas | Built-in floor runner |
| `roblox-vfx` | Roblox VFX scripts and particles | `roblox-studio` OS advisory mutex, `kill_on_cleanup: false`, 4-phase sheets | `check-luau-floors.mjs` |
| `roblox-3d` | Roblox 3D models, rigs, and animations | `roblox-studio` OS advisory mutex, `0.28 m/stud`, `studio_repair.luau` contract | `check-roblox-3d-floors.mjs` |

## Teaching & Self-Learning Engine v2

Exported workflows ship with zero-dependency `scripts/_kernel/memory.mjs`:

- **3 clean memory layers:**
  - `floor_invariant` — hard rules **always returned in full** under `--anti-anchors` (never dropped by keyword mismatch).
  - `approved_preset` — positive reusable styles/recipes ranked by query relevance.
  - `anti_anchor` *(alias: `aesthetic_motif`)* — motifs to vary away from when `variance_level > 0`.
- **Spanish & Unicode NFD search:** Accented Spanish terms (`dragón`, `cañón`, `proporción`) match normalized queries while keeping security token checks isolated on raw ASCII tokens.
- **Batch teaching & compaction:**
  - `memory.mjs teach --file lessons.json --json` — atomically validates and upserts an entire batch of lessons (rejects unsafe batches with exit `3` before writing anything).
  - `memory.mjs consolidate --json` — deduplicates by `topic_key` and drops corrupt lines.
- **Upgrade-safe state:** Mutable `freeze_learning` and `variance_level` flags live in `memory/state.json`, leaving `config.default.json` immutable and letting `install.mjs` and `export --force` upgrade safely without wiping learned memory.

## Quickstart

### Prerequisites

- **Required:** **Rust `>= 1.82`** and **Node.js `v20.12+` / `v22 LTS`**
- **Optional (progressive capabilities):** Python `3.10+` + [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield), `engram` CLI, `agy` CLI, `codegraph` CLI, `GEMINI_API_KEY` (Nano Banana visual synthesis outside Antigravity)

### Build & Run

```bash
git clone https://github.com/NastaFour/workflow-NS-creator.git
cd workflow-NS-creator

cargo build --release --locked

# 1. Inspect host readiness
./target/release/workflow-creator doctor --json

# 2. Scaffold, compile, evaluate, preview, review, export, and audit
./target/release/workflow-creator init --slug my-roblox-models --pack roblox-3d --out ./spec.json --json
./target/release/workflow-creator compile --spec ./spec.json --run-id run-1 --step --json
./target/release/workflow-creator eval --spec ./spec.json --candidate ./candidate --stage 1 --allow-exec --json
./target/release/workflow-creator preview --spec ./spec.json --run-id run-1 --prepare-only --json
./target/release/workflow-creator review --run-id run-1 --pack roblox-3d --headless --json
./target/release/workflow-creator export --spec ./spec.json --run-id run-1 --target ../exported-workflows --force --json
./target/release/workflow-creator audit --bundle ../exported-workflows/my-roblox-models --strict --json
```

### Upgrading & Teaching an Exported Workflow

```bash
# Refresh _kernel scripts and install.mjs while preserving memory/ and config.default.json
./target/release/workflow-creator export --spec ./spec.json --run-id run-1 --target ../exported-workflows --update-scripts --json

# Batch-teach lessons inside an exported workflow
node skills/my-roblox-models/scripts/_kernel/memory.mjs teach --file ./lessons.json --json
node skills/my-roblox-models/scripts/_kernel/memory.mjs search "proporción espada" --anti-anchors --json
node skills/my-roblox-models/scripts/_kernel/memory.mjs consolidate --json
node skills/my-roblox-models/scripts/_kernel/verify-floors.mjs --json
```

## Multi-Host Installation

```bash
node install.mjs --dry-run
node install.mjs --symlink   # or omit --symlink for hash-verified copy mode
```

Supported installs preserve user-owned `memory/observations.jsonl` and `memory/state.json` across upgrades and uninstalls, block symlinked subdirectories within the install root, and support dual-mode `verify-floors.mjs` execution (both plugin layout and flattened skill layout).

## Security by Default

- **Default Research Quarantine:** External references are scanned via `safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10` (flags before `--`, 60s timeout, JSON `verdict == "CLEAN"` check).
- **Hardened Execution:** Process-tree timeouts (Unix `-pgid` / Windows `CREATE_SUSPENDED` Job Objects), 4 MiB pipe caps, `stdin` set to null, secret env scrubbing, OS-kernel advisory mutexes (`share_mode(0)` / `flock`), and zero `.unwrap()` / `.expect()` across Rust `src/` and `tests/`.
- **Strict Packaging:** Static checks block hardcoded secrets, host user paths, inward compiler references, symlinks, orphan `.pyc`/`__pycache__`, and unsafe YAML 1.2 `allowed-tools` shell escapes.

## Verification

### Portable Gates (CI / Any Machine)

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release --locked
node --test tests/node/*.test.mjs
```

### Optional Maintainer-Local Gates

When installed on the host, the compiler and maintainers also run `agy plugin validate . --strict`, `skill-spector`, `validate-skills`, `NastaFour/prompt-shield` (`safe_read.py`), and `codegraph sync -q .`.

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 NastaFour.
