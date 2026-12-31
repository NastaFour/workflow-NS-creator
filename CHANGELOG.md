# Changelog

All notable changes to **Workflow Creator** will be documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-30

### Added
- **Teaching & Self-Learning Engine v2 (`templates/memory.mjs`)**
  - Spanish and Unicode NFD diacritic-folding search tokenizer with prefix scoring (isolated from `detectUnsafeText`'s strict ASCII tokenizer).
  - 3-layer memory schema: `floor_invariant` (always returned in full under `--anti-anchors` so hard rules are never dropped by keyword mismatch), `approved_preset` (positive reusable recipes/styles), and `anti_anchor` (backward-compatible alias `aesthetic_motif` for creative variation).
  - `memory.mjs teach --file <lessons.json>` for atomic batch lesson ingestion with pre-write security scanning.
  - `memory.mjs consolidate` to deduplicate JSONL observations by `topic_key` and drop corrupt lines.
  - Separate `memory/state.json` for mutable `freeze_learning` and `variance_level` flags so `config.default.json` remains immutable.
- **`roblox-3d` Domain Pack (`packs/roblox-3d/`)**
  - Golden numeric checklist covering `0.28 m/stud` scale parity, `PrimaryPart` at `Y=0` facing `-Z`, `studio_repair.luau` contract, 360-degree review sheets, material-agnostic PBR, and `.rbxmx` `Pose.Name == Motor6D.Part1.Name`.
  - Zero-dependency `check-roblox-3d-floors.mjs` floor validator and tests.
- **`workflow-creator audit` CLI**
  - 4 deterministic checks: manifest SHA-256 integrity (with `--fix-manifest`), cross-manifest version sync, `SKILL.md` token budget + orphan bytecode/symlink hygiene, and memory JSONL health + dual-mode `evals/evals.json` resolution.
- **Shared `src/proc.rs` runtime module**
  - Unified `sha256_hex`, `write_file_atomic`, `rename_with_retry`, `run_command_with_timeout`, `build_platform_command` (Windows `.cmd`/`.bat` support), `detect_unsafe_text`, and `is_safe_relative_path`.
- **Candidate Overlay & Rule Seeding on Export**
  - `export --from-dir <candidate-dir>` (with precedence `--from-dir` > `feedback.json` winner > starter skeleton) and safe `approved-rules.jsonl` seeding from `workflow_rule` Review Studio submissions.
- **Official Public Release Files**
  - Root MIT `LICENSE`, `CHANGELOG.md`, and showcase `README.md`.

### Fixed
- `export_bundle --force` now preserves existing `memory/observations.jsonl` and `memory/state.json` instead of wiping learned memory.
- `--update-scripts` now verifies the target is an existing bundle, runs static security scanning, embeds `roblox-3d` and `web-localhost/optimize-webp.mjs` scripts, and regenerates `workflow.manifest.json`.
- Mutable `memory/observations.jsonl` and `memory/state.json` are excluded from both `workflow.manifest.json` hashing and `install.mjs` overwrite/receipt locks (while keeping static files under `memory/` receipt-tracked).
- `templates/verify-floors.mjs` now remaps flattened skill-mode `skills/<slug>/` paths, scrubs secret env vars in `command_exit_zero`, supports Windows `.cmd`/`.bat` shims safely, and wraps `JSON.parse` and `new RegExp` in `try/catch`.
- `export.rs` now uses `host_port::run_prompt_shield_with_paths` (flags before `--`, 60s timeout, JSON `CLEAN` verification), stamps `env!("CARGO_PKG_VERSION")` instead of hardcoded `"0.1.0"`, and documents `memory.mjs save`, `teach`, and `consolidate` in exported `SKILL.md`.
- `src/eval.rs` enforces `case.timeout_secs` and aligns dot-path rejection with Node; `src/host_port.rs` adds timeouts and Windows `.cmd` support to `probe_command`, enforces terminal `compile_step` guards, and wires `consecutive_stagnant_rounds`.
- `src/preview.rs` fixes `wait_ready_probe("log_glob")` stale-log false positives and wires live spawn/lease/probe/capture execution into `Commands::Preview` (with `--prepare-only` and `--duration-secs`).
- `src/review_ui.rs` loads persisted `finalists.json` in `Commands::Review` and screens `winner_id`/`notes` with `detect_unsafe_text`.
- Replaced `now_ms()` `.tmp` writes across `state.rs`, `host_port.rs`, `preview.rs`, and `review_ui.rs` with atomic tempfiles.

## [0.1.0] - 2026-12-29

### Added
- Initial Rust CLI compiler (`doctor`, `init`, `compile --step`, `eval`, `preview`, `review`, `export`), standalone zero-dependency Node kernel (`memory.mjs`, `verify-floors.mjs`, `install.mjs`), 4 read-only grader personas, `127.0.0.1` Review Studio, and 3 Domain Packs (`web-localhost`, `assisted-external`, `roblox-vfx`).
- Hardened YAML 1.2 frontmatter parser, symlink-safe path canonicalization, OS-kernel advisory mutex (`share_mode(0)` / `flock`), Windows `CREATE_SUSPENDED` Job Object batch containment, process-tree scanner timeouts, and hash-verified `install.mjs`.
