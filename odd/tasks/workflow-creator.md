# Workflow Creator — ODD Feature Logbook

*   **Design Spec:** [docs/designs/workflow-creator.md](../../docs/designs/workflow-creator.md)
*   **Branch:** `feat/workflow-creator-phase0`
*   **Architecture:** Lean single-crate Rust CLI (`workflow-creator`) + zero-dependency `Node v20.12+ / v22 LTS` standalone exports + default [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) Research gate.

## Specs

*   **S1 (Core Purpose & Multi-Host):** "crear cualquier tipo de workflow para cualquier tipo de necesidad, no importa de qué sea... lo unico que no seria algo unico de antigravity la idea es usarlo en cualquier lado."
*   **S2 (Independent Export):** "ese workflow no se va a guardar en la misma carpeta de donde está desarrollado el proyecto, sino que se va a crear independientemente para que funcione independientemente del Workflow Creator."
*   **S3 (Self-Learning Memory & Creative Variance):** "que siga aprendiendo y guardando una memoria por su cuenta sin tener el Workflow Creator instalado... No debe ser el techo ni la capacidad de inteligencia máxima. También tiene que tener la capacidad de inventar o variable. Y que el workflow tenga una memoria personal del usuario que vaya guardando todo lo que hizo con un engram."
*   **S4 (Default Research Security):** "a la hora de investigar este workflow utilice por defecto mi propio skill que le puse prompt_shield. [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield)."
*   **S5 (Lean Rust Architecture):** "Sí, el motor sí puede estar en Rust... Utilicemos la liviana entonces." (Single Rust crate, plain JSON/JSONL state, static ETA priors, no stdio MCP wrapper, post-approval append-only JSONL / direct `engram` CLI.)
*   **S6 (Live Previews, ETA & Visual References):** "tiempo de tolerancia máximo... simplemente se le diga un estimado al usuario... ver los resultados, por ejemplo... dentro del estudio o un video... localhost... es muy importante que también esté implementado el uso de Nanobana... para generar la referencia más que todo y generar los recursos de las páginas web."

## Tasks

| ID | Linked Specs | Phase / Description | Route | Risk | Commit | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| T1 | S1, S4, S5 | Phase 0: Git isolation, `.gitignore`, `rules/AGENTS.md`, multi-host manifests (`plugin.json`, `.claude-plugin`, `.codex-plugin`), `assets/logo.svg`, `skills/workflow-creator/SKILL.md`, and ODD logbook | inline | none | `0d6f1b7` | done |
| T2 | S1, S2, S3, S4 | Phase 0: Zero-dependency Node templates (`templates/memory.mjs`, `templates/verify-floors.mjs`), shared `skill-sync`-derived `install.mjs`, and `tests/node/*.test.mjs` | inline | item 2 (security guard in `memory.mjs`), item 5 (`install.mjs`) | `281146b` | done |
| T3 | S1, S2, S4, S5 | Phase 0: Single-crate Rust CLI (`Cargo.toml`, `Cargo.lock`, `src/{lib,main,schema,state,host_port,export}.rs`) and `tests/{schema,state,hermetic_export}_test.rs` | inline | item 2 (security/hermeticity gates), item 5 (Cargo deps) | `dd01281` | done |
| T4 | S1, S4, S6 | Phase 1: `HostCapabilityPort` yield/resume `compile --step` loop, standalone CLI-worker fallback, Nano Banana client, `src/eval.rs` Stage 0–2 funnel, and 4 read-only `agents/` grader personas | inline | item 2 (prompt-shield non-echo quarantine, Stage-0 security short-circuit) | `6c98eb0`, `8cc6905` | done |
| T5 | S1, S6 | Phase 1: `127.0.0.1` `axum` Local Browser Review Studio (`src/review_ui.rs`, `src/review_ui.html`) with `Host` + session token + path-traversal checks and CLI wiring | inline | item 2 (HTTP auth, Host header, symlink/traversal guard) | `603696c`, `8cc6905` | done |
| T6 | S1, S6 | Phase 2: Generic `PreviewProfile` runner (`src/preview.rs`) with OS process-tree containment, secret env scrubbing, and log watermarks | pending | — | — | pending |
| T7 | S1, S6 | Phase 2: `packs/web-localhost/` and `packs/assisted-external/` declarative Domain Packs | pending | — | — | pending |
| T8 | S1, S3, S6 | Phase 3: `packs/roblox-vfx/` Domain Pack + end-to-end standalone export benchmarks | pending | — | — | pending |

## Log

*   **L1 (2026-12-27):** Original request: "Tengo una súper idea para desarrollar llamado o que pienso llamar Workflow Creator. Es un sistema arnés de skill para que la gente se conecte para crear cualquier tipo de workflow para cualquier tipo de necesidad, no importa de qué sea... que se va a crear independientemente para que funcione independientemente del Workflow Creator."
*   **L2 (2026-12-27):** Multi-host correction: "lo unico que no seria algo unico de antigravity la idea es usarlo en cualquier lado"
*   **L3 (2026-12-27):** Runtime & fallback memory decision: Rust engine + plain-text `.mjs` exports; JSONL plain-text fallback with direct `engram` upgrade path.
*   **L4 (2026-12-28):** Research scanner & Lean architecture decision: default `NastaFour/prompt-shield` in Research phase; adopted Lean Stage-8 architecture (`Utilicemos la liviana entonces.`).
*   **L5 (2026-12-28):** Authorization to begin Phase 0: "Sí."
*   **L6 (2026-12-28):** Phase 0 verified and committed on `feat/workflow-creator-phase0` (`0d6f1b7`, `281146b`, `dd01281`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets` (11/11 passed), `cargo build --release --locked`, `node --test` (7/7 passed), `skill-spector.mjs . --strict` (0 findings, Risk 0/100), `validate-skills.mjs skills --strict --skip-index-sync --harness-check` (1/1 passed, 0 errors, 0 warnings), `safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10` (CLEAN on `skills`, `rules/AGENTS.md`, `install.mjs`, `templates`), `agy plugin validate . --strict` (passed), and E2E release smoke export (`SMOKE_OK`, `agy_validated: true`, `validate-skills.mjs` 1/1 passed, `verify-floors.mjs` 2/2 passed).
*   **L7 (2026-12-28):** Independent read-only verifier caught two blocking bugs (first-match `has_secret_token` short-circuit in `src/export.rs`, and `engram` vs JSONL parity + `engram v3.8.0` positional `save` args in `templates/memory.mjs`). Fixed in `e1bb99e` with regression tests (`sk_after_hyphen.txt` and isolated `ENGRAM_DATA_DIR` parity test); re-verified `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets` (11/11), `cargo build --release --locked`, `node --test` (8/8), and `safe_read.py` (CLEAN on `templates`). Non-blocking follow-ups noted for Phase 1: per-slug install receipt & broken-symlink cleanup in `install.mjs`, `..` logo check & comma-split `allowed-tools` in `src/schema.rs`, and broader host-path patterns in `src/export.rs`.
*   **L8 (2026-12-28):** Phase 1 implemented and verified on `feat/workflow-creator-phase1` (`78f9ae2` Phase 0 hardening, `6c98eb0` HostCapabilityPort/eval/personas, `603696c` Review Studio & CLI wiring, `8cc6905` tests): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all-targets` (19/19 passed), `cargo build --release --locked`, `node --test` (10/10 passed), `agy plugin validate . --strict` (`skills 1 · agents 4 · rules 1`), `skill-spector.mjs . --strict` (0 findings, Risk 0/100), `validate-skills.mjs skills --strict --skip-index-sync --harness-check` (1/1 passed), `safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10` (CLEAN on `skills`, `rules/AGENTS.md`, `agents`, `install.mjs`, `templates`, `src/review_ui.html`), and `codegraph sync -q .` (19 files, 450 nodes, 1,042 edges).
