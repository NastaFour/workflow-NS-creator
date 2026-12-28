# Workflow Creator

*   **Author:** NastaFour
*   **Status:** Revised (Post-Review)
*   **Date:** 2026-12-27

---

## Overview

Workflow Creator is a local-first, host-agnostic workflow compiler that builds, previews, evaluates, and exports standalone, self-learning agent workflows for creative and engineering tasks. Both Workflow Creator and its exported workflow bundles work across supported `AGENTS.md` and `SKILL.md` coding agents—including Google Antigravity, Claude Code, OpenAI Codex, Cursor, Windsurf, GitHub Copilot, OpenCode, Gemini CLI, and command-line shells—on Windows, macOS, and Linux.

Instead of emitting static single-file prompt templates, Workflow Creator separates creation from daily use across three modes:

1.  **Compile Mode:** Researches references through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py`), synthesizes candidate workflow harnesses around an exemplar task, filters broken builds before human review, opens a local browser preview with an upfront time estimate, collects Human-in-the-Loop (HITL) feedback, and exports an independent workflow bundle.
2.  **Run Mode:** Executes the exported workflow bundle in any external project without Workflow Creator installed, enforcing domain engineering floors while keeping creative variation open.
3.  **Evolve Mode:** Stores approved execution lessons and user taste preferences in `Engram` (when installed) or an append-only local JSONL notebook, controlled via `inspect`, `forget`, `freeze`, and `variance`.

---

## The Problem

Developers and technical creators often have a clear target quality bar—such as a developer portfolio site on `localhost`, a multi-layered Roblox Studio visual effect matching a reference clip, or a game mod mechanic—yet static agent prompts fail to reproduce that bar reliably across projects for four reasons:

1.  **Static Skills Become Creative Ceilings or Incomplete Checklists:** Hand-written `SKILL.md` files either omit deterministic domain physics, security checks, and runtime checks or overfit to a single example's theme, repeating past colors, layouts, or motion motifs on new tasks.
2.  **Blind Iteration Without Live Local Previews:** Text-only prompt generators inspect source code rather than rendered results, pushing build debugging onto humans instead of presenting running `localhost` pages, Studio viewports, or staged engine builds within predictable time windows.
3.  **Single-Score Reward Hacking and Quota Overruns:** Averaging cost, reliability, speed, aesthetics, goal adherence, and safety into one number allows cosmetic polish to hide functional bugs or unsafe shell commands, while running full multi-trial evaluation grids exhausts token and image quotas before a first preview.
4.  **Vendor Lock-In and Fragile Runtime Dependencies:** Workflows tied to one IDE UI, undocumented manifest extensions, or missing package managers (such as requiring `uv` or native C/C++ image libraries) fail when moved across folders, operating systems, or coding agents.

Workflow Creator resolves these causes as a decoupled compiler: it scans external research inputs through `NastaFour/prompt-shield` by default, uses pluggable visual synthesis (Nano Banana when available) for visual alignment and web assets, filters broken or unsafe candidates through staged local gates before human review, separates immutable domain floors from prior style motifs, and exports a plain-text multi-host workflow bundle with controllable memory.

---

## Goals

*   **Multi-Host Operation:** Support Workflow Creator and exported workflow bundles across Antigravity, Claude Code, Codex, Cursor, Windsurf, Copilot, OpenCode, Gemini CLI, and CLI shells on Windows, macOS, and Linux.
*   **Standalone Export Execution:** Export workflow bundles that execute, run floor checks, and record approved lessons without Workflow Creator installed on any host with `Node v20.12+ / v22 LTS` (plus target domain runtimes when running live previews).
*   **Zero-Trust Research Scanning by Default:** Scan external web pages, PDFs, third-party repositories, documentation, and imported skills through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10`) by default before synthesis in both Compile Mode and exported Run Mode Research steps.
*   **Live Local Previews With Calibrated Time Estimates:** Display upfront `[Compute Window + Expected Human Checkpoints]` estimates and run live local previews (automated browser/CLI/MCP checks for bridged tools; automated build plus log/dropzone watching for external game engines) before requesting human review.
*   **Staged Six-Axis Verification:** Enforce Security, Effectiveness, and baseline static checks as binary pass/fail gates before dispatching separate per-criterion judges for Functional Reliability, Aesthetic Design, and Easy Approach to Requirements Syntax (EARS) Objective Alignment, presenting at most 2–3 finalists while tracking Net Productivity across rounds.
*   **Floor-Not-Ceiling Creative Transfer:** Separate style-blind domain physics and engineering floors from example visual motifs so a workflow compiled around one concept (such as a black-hole visual effect) generates structurally valid, visually distinct new concepts (such as an angelic sword-slash effect).
*   **Controllable Self-Learning Memory:** Store approved lessons and user preferences via direct `Engram` CLI calls when installed or minimal append-only JSONL notebooks when absent, exposing `inspect`, `forget`, `freeze`, and `variance` controls.

---

## Non-Goals

*   **Parametric Model Training:** Weight fine-tuning or reinforcement learning (LoRA, SFT, GRPO) is out of scope; learning operates over instructions, verification gates, config parameters, and structured memory observations.
*   **Cloud Multi-Tenant Infrastructure:** Hosted SaaS control planes, remote multi-user databases, and cloud microVM orchestration are excluded from v1.
*   **Third-Party Runtime Toolchains in Exports:** Requiring `uv`, third-party YAML parsers, or native C/C++ image libraries (`sharp`, `Pillow`) inside exported standalone bundles is excluded.
*   **Bespoke Native Plugins for Unbridged Game Engines in v1:** Custom C++ or C# editor plugins for Unity, Unreal Engine, or Hytale are excluded; those engines integrate through the declarative `assisted-external` Domain Pack.
*   **Forced Image Synthesis on Non-Visual Domains:** Invoking Nano Banana storyboards on non-visual workflows (CLI utilities, backend APIs, data pipelines) or generating complex 3D meshes inside Roblox Studio is excluded.
*   **Zone 1 Stdio MCP Wrapper in v1:** Because all supported coding agents invoke the `workflow-creator` CLI with `--json` via `SKILL.md`, maintaining a separate JSON-RPC MCP wrapper binary is deferred.

---

## Open Questions

None. Prior runtime, workspace topology, and memory storage trade-offs are resolved in Alternatives A–I.

---

## Host Prerequisites & Distribution

Workflow Creator separates compiler prerequisites (**Zone 1**) from exported bundle prerequisites (**Zone 3**):

| Layer | Required Prerequisites | Optional / Degraded Capabilities | Distribution |
| :--- | :--- | :--- | :--- |
| **Zone 1: `workflow-creator` CLI (Compiler)** | Rust `>= 1.82` for source builds (no C SQLite toolchain required); or prebuilt signed per-OS release binary verified by SHA-256 checksum | `Node v20.12+` (for `skillsGV` JS scanners & installer); Python `3.10+` + [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py`); Chromium/Edge (for Web UI checks); `GEMINI_API_KEY` or Antigravity `image-generator` (for Nano Banana); `agy` CLI (for strict Antigravity validation) | Source `cargo build --release --locked`, or GitHub release binaries + `install.mjs` (derived from `skill-sync`) |
| **Zone 3: Exported Workflow Bundle** | `Node v20.12+ / v22 LTS` (standard library only; zero `npm` packages, zero `uv`, zero compiled binaries) | `engram` CLI (scalable FTS5 memory); Python `3.10+` + [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (Research scanning); target domain runtime/MCP (e.g., Roblox Studio MCP, Unity/Unreal/Hytale) | Plain-text directory copied or linked by `install.mjs` into any supported agent folder |

---

## Critical User Journeys (CUJs)

### CUJ 1: Compiling a Reference-Driven Frontend Workflow With Live Previews

*   **Given:** A user has `workflow-creator` and a reference URL or screenshot for a developer portfolio site.
*   **When:** The user starts **Compile Mode** with the goal and reference.
*   **Then:**
    1.  Workflow Creator asks up to 5 intake questions and scans external references with `NastaFour/prompt-shield` before reading them.
    2.  It displays an upfront compute-and-checkpoint time estimate and builds candidate workflows in the background.
    3.  Failed builds are filtered out before human review; up to 3 passing finalists open side by side in a local browser review page.
    4.  The user tags feedback as either an **Exemplar Tweak** (current deliverable only) or a **Reusable Workflow Rule** (all future runs).
    5.  Once approved, Workflow Creator scans, validates, and exports a standalone multi-host folder outside the compiler workspace.

### CUJ 2: Far-Transfer Creative Invention in an Exported Roblox VFX Workflow

*   **Given:** A standalone Roblox VFX workflow compiled around a black-hole implosion exemplar is installed in a separate project without Workflow Creator.
*   **When:** The user runs the exported workflow in **Run Mode** asking for an "angelic sword slash that shatters the arena."
*   **Then:**
    1.  The host agent loads `SKILL.md`, enforces Roblox physics and performance floors as positive rules, and treats prior black-hole palette and radial motifs as excluded style motifs (anti-anchors).
    2.  During Research, the host agent scans external references with `NastaFour/prompt-shield` (warning and halting if quarantined or asking explicit opt-in if unavailable).
    3.  The host agent invokes the user's Roblox Studio MCP tool directly against a clean preview place, runs deterministic checks via `verify-floors.mjs`, and saves any user-approved lesson via `memory.mjs` or `engram`.

### CUJ 3: Running Across Non-Antigravity Hosts

*   **Given:** A developer works inside Claude Code, OpenAI Codex, Cursor, Windsurf, or a terminal on Windows, macOS, or Linux without Antigravity-specific tools.
*   **When:** The developer installs Workflow Creator or an exported bundle via `install.mjs` and starts a compile or execution session.
*   **Then:**
    1.  Verification uses native host subagents where available, or a configured standalone CLI worker on single-thread hosts (with `doctor` listing missing setup steps on closed GUI IDEs).
    2.  Image synthesis uses `GEMINI_API_KEY` or configured MCP image tools when present, or falls back to user-supplied references or SVG moodboard wireframes.
    3.  Human review runs in the local browser review page (or plain-text terminal fallback over headless SSH), producing exported bundles conforming to the same directory schema and manifest validation rules.

### CUJ 4: Auditing, Freezing, and Tuning Self-Learning Memory (`Evolve Mode`)

*   **Given:** An exported workflow has accumulated approved project lessons and personal taste preferences across multiple runs.
*   **When:** A developer investigates an unexpected style shift or prepares the workflow for deterministic CI.
*   **Then:** The developer uses `memory.mjs` (or `engram`) to `inspect` active rules loaded for the run, `forget <topic_key>` to remove a specific rule, `freeze` (or `freeze --off`) to toggle read-only mode, and `variance <0.0..1.0>` to adjust creative variation without editing `SKILL.md`.

---

## Technical Plan (Architecture)

### Three-Zone Compiler Topology

Workflow Creator isolates compiler machinery (**Zone 1**) from exported standalone bundles (**Zone 3**) through a staging security and schema gate (**Zone 2**):

```mermaid
flowchart LR
  subgraph Z1["Zone 1: Workflow Creator (Single Rust Crate + Multi-Host Skills)"]
    Intake["Intake & Spec Builder"] --> Research["Research + prompt-shield Gate"]
    Research --> Synth["Host-Driven Candidate Synthesis"]
    Synth --> Preview["PreviewProfile Runner"]
    Preview --> Funnel["Staged 6-Axis Funnel"]
    Funnel --> Studio["Local Browser Review Studio"]
    Studio -->|"Exemplar Tweak / Workflow Rule"| Synth
    Funnel -->|"Defect Clusters (issues.json)"| Synth
  end

  subgraph Z2["Zone 2: Staging Gate ({target}/.wc-stage-*)"]
    Stage["Same-Volume Staging Dir"] --> Sec["Security & prompt-shield Scan"]
    Sec --> Schema["Manifest & Hermeticity Check"]
  end

  subgraph Z3["Zone 3: Standalone Export ({target}/{slug}/)"]
    Bundle["rules/AGENTS.md + SKILL.md + config.default.json"] -->|"invokes"| Floors["verify-floors.mjs + install.mjs"]
    Floors -->|"reads/writes"| Mem["engram CLI or Append-Only JSONL"]
  end

  Studio -->|"Approve & Export"| Stage
  Schema -->|"Atomic Rename / Backup Swap"| Bundle
```

1.  **Zone 1 (`workflow-creator` Single Rust Crate):** Runs as a native CLI binary paired with `rules/AGENTS.md`, `skills/workflow-creator/SKILL.md`, and multi-host plugin manifests (`plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`). Per-run state, checkpoints, event logs, and defect records live as plain JSON/JSONL files under `<OS-LocalAppData>/WorkflowCreator/runs/<run_id>/` (`state.json`, `events.jsonl`, `issues.json`). Deduplicated defect clusters from `issues.json` feed back into the next outer iteration as negative structural constraints.
2.  **Zone 2 (Staging Hermeticity & Security Gate):** Creates a hidden sibling staging folder inside `<target>`'s parent directory so the final rename stays on the same filesystem volume. Strips `__pycache__` and `*.pyc`, runs `skill-spector.mjs --strict`, [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py`), and `validate-skills.mjs --strict` (plus built-in Rust baseline checks), validates offline manifest schemas (plus `agy plugin validate --strict` when `agy` is on `PATH`), and rejects any inward path pointing back to Workflow Creator before committing via atomic rename.
3.  **Zone 3 (Standalone Exported Bundle):** Ships plain-text manifests, `SKILL.md`, `config.default.json`, `evals/evals.json`, Domain Pack rules, and `Node v20.12+ / v22 LTS` scripts (`verify-floors.mjs`, `memory.mjs`, and a shared `skill-sync`-derived `install.mjs`). Contains zero compiled binaries and zero duplicated preview orchestrators.

### Core Subsystem Interfaces

#### 1. `HostCapabilityPort` & Default `NastaFour/prompt-shield` Research Gate

*   **Default Research Quarantine Gate:** Every external URL fetch, PDF, third-party repository, doc file, or imported skill read during Research passes through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10`). Exit code `3` (`QUARANTINED`) halts ingestion and outputs only non-echo forensic coordinates (`category`, `line`, `rule_id`, `sha256_prefix`). If Python or `safe_read.py` is absent, Workflow Creator emits a visible fail-closed warning requiring explicit user opt-in before reading untrusted external text.
*   **Yield/Resume Host Bridge:** Because a child CLI binary cannot call host IDE tools directly, `workflow-creator compile --step` acts as a resumable state machine returning JSON `{ "status": "yield", "next_action": ... }` envelopes when it needs the host AI agent to synthesize candidates, spawn isolated graders, or invoke native image generation. The host agent executes the requested action and passes the result JSON back on the next `--step` call.
*   **Maker-Checker Isolation:** Uses fresh-context native subagents where supported (`invoke_subagent` in Antigravity, `Agent` in Claude Code, `spawn_agent` in Codex). On single-thread hosts or bare terminals, `workflow-creator eval` spawns one configured standalone CLI worker (`claude -p`, `codex exec`, `gemini -p`, or `opencode run`) against a read-only candidate snapshot. On closed GUI IDEs without external CLI credentials, `doctor` prints concrete setup steps instead of silently self-grading.
*   **Visual Synthesis Port (Pluggable Nano Banana):** Active only when `workflow.spec.json` sets `"visual": true`, capped at `4` research storyboard calls and `6` web asset calls per compile session (cached by prompt SHA-256). Probes Antigravity's `image-generator` first, then Gemini Nano Banana REST API (when `GEMINI_API_KEY` is set) or an external image MCP server, degrading to user-supplied references or local SVG wireframes offline. Optional Compile-mode `.webp` conversion runs in a separate Web asset helper (never inside process containment), keeping `.png`/`.svg` when no browser binary exists.
*   **Local Browser Review Studio:** Served on `127.0.0.1` (available ephemeral port) with `Host: 127.0.0.1:<port>` validation and a single per-run random session token enforced on all `GET` and `POST` routes. Preview iframes render with restrictive `sandbox` attributes. Displays up to 3 finalists, upfront vs. elapsed time windows, an opt-in 6-axis diagnostic drawer, and a required choice tagging each comment as **Exemplar Tweak** or **Reusable Workflow Rule** (plus a `--headless` terminal/file fallback for remote SSH sessions).

#### 2. Data-Driven `PreviewProfile` Runner & Declarative Domain Packs

Instead of a closed enum or hardcoded engine physics in Rust, the engine uses one generic `PreviewProfile` supervisor driven by declarative **Domain Packs** (`packs/<name>/pack.json`):

*   **Uniform Preview Contract:** Each pack configures `launch_cmd`, `ready_probe` (`http_get`, `tcp_connect`, or `log_glob`), `capture_cmd`, `ttl_secs`, `kill_on_cleanup`, optional `log_watch_globs`, and optional `mutex_name`.
*   **Cross-Platform Process Containment:** Spawned preview processes record `{ pid, process_creation_time, port, ttl_ms }` in `.preview-lease.json` and terminate their full child process tree on exit, timeout, or crash recovery (OS Job Objects on Windows; detached process groups on Unix). Only sensitive API/cloud secret variables (`GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `AWS_*`, `GITHUB_TOKEN`) are stripped from preview child environments; `PATH`, `SystemRoot`, `LOCALAPPDATA`, and `NODE_PATH` remain intact so local builds work normally.
*   **v1 Reference Domain Packs:**
    *   `packs/web-localhost/`: Launches candidate dev servers on an available ephemeral port, checks HTTP readiness directly on that port (no intrusive custom healthcheck route required in user apps), and runs `verify-frontend-gates.mjs` plus `ui-diff` when `skillsGV` is detected.
    *   `packs/assisted-external/`: Covers unbridged engines (Unity, Unreal, Hytale). Records byte-offset and high-resolution mtime watermarks on `log_watch_globs` (`Editor.log`, `Saved/Logs/`) during launch so only new lines are inspected; sets `kill_on_cleanup: false` so cleanup never terminates user-owned editor processes.
    *   `packs/roblox-vfx/`: Acquires a host-wide advisory mutex carrying `(pid, process_creation_time)` for stale-lock recovery. Targets an empty preview place in addition to `Workspace.__WorkflowPreview_<run_id>` so generated Luau cannot damage unsaved user projects. All Roblox particle physics rules (half-width `ParticleEmitter.Size`, `Shape` under `Part`, `FX` collision group, `Debris` cleanup, event budget) and 4-phase filmstrip prompts live in `packs/roblox-vfx/` templates and floor scripts—not in compiled Rust.

#### 3. Staged Six-Axis Evaluation Funnel & Static Time Estimates

Evaluation short-circuits across three stages so broken candidates never waste LLM quota:

| Stage | Axes Checked | Execution & Latency Target | Pass Rule |
| :--- | :--- | :--- | :--- |
| **Stage 0: Deterministic Floors** | Security (Axis 6), Static Effectiveness (Axis 2), Static Budget (Axis 1) | Built-in Rust static checks (`< 500 ms`) + external `skillsGV` scanners (`< 1 s` when present); `$0` LLM tokens | Binary pass/fail; auto-repair up to `max_inner_retries = 2` |
| **Stage 1: Live Sensor Gate** | Runtime `pass@1` (Axis 2) | Generic `PreviewProfile` execution + identical error-fingerprint hash and DOM/AST change stall detector | Binary pass/fail; escalates to Review Studio after 2 consecutive zero-survivor outer iterations |
| **Stage 2: Per-Criterion Judges** | Functional Reliability (Axis 4), Aesthetic Design (Axis 4), EARS Objective Alignment (Axis 5), Runtime Efficiency (Axis 1) | Separate read-only grader calls + position-swapped `(A,B)/(B,A)` blind comparison; `max_candidates_per_iter = 3` | Filters to `<= 3` named finalists (*Balanced*, *Highest Craft*, *Fastest/Leanest*); runs `pass^3` only on the winning export candidate |

*   **Scoring & Net Productivity Separation:** `Net Productivity` (`active_human_review_ms` and `hitl_rework_turns`) is measured *after* Review Studio interactions and tracked separately across rounds—it is never used before human review to rank Stage 2 finalists, and milliseconds are never summed with turn counts.
*   **Static Time Estimates:** Before each iteration, the CLI displays static tier windows (`[compute_min–compute_max + expected checkpoints]`) based on the active Domain Pack and `max_inner_retries`, updating with live elapsed time and one-line stage heartbeats.

#### 4. Floor-vs-Motif Contract & Lean `Engram-First` / Append-Only JSONL Memory

*   **Single Config Authority:** `skills/<slug>/config.default.json` holds all tunable thresholds (`variance_level`, `freeze_learning`, `memory_recall_max_tokens`, `memory_recall_top_k`, `verify_cmd`, `log_watch_globs`). `rules/AGENTS.md` and `SKILL.md` reference keys symbolically rather than duplicating values.
*   **Style-Blind Floors vs. Anti-Anchors:** Compiled `SKILL.md` files split rules into `## Hard Invariant Floors` (positive engineering/physics requirements) and `## Creative Variance & Anti-Anchors` (prior exemplar motifs excluded during new creative concepts).
*   **Minimal Dual-Mode Memory:** When `engram` is installed on the host, exported workflows call the `engram` CLI (`engram search|save|delete|sync`) directly. When absent, `memory.mjs` stores **post-approval** active lessons in append-only plain-text JSONL (`memory/observations.jsonl` for workflow seeds; `<OS-LocalAppData>/WorkflowMemory/personal-observations.jsonl` for cross-workflow preferences, `schema_version: "1.0"`) filtered by `layer`, `motif_tags`, keywords, and recency (targeting `< 2 ms` under 500 entries and `< 5 ms` up to 1,000 entries). Prompt-injection checks in `memory.mjs` use non-contiguous token-set predicates so `safe_read.py` exits `0` on emitted scripts. `forget <topic_key>` performs an atomic sibling temp-file rewrite while ignoring truncated tail lines.
*   **Exported Script Updates:** Updating helper scripts in an older export uses `workflow-creator export --update-scripts --target <path>` reviewed via `git diff`, avoiding a stateful SHA-256 kernel upgrade orchestrator.

---

## Alternatives Considered

### Alternative A: Locking Workflow Creator and Exported Workflows to Google Antigravity

*   **Pros:** Simplifies UI and orchestration by relying on Antigravity MCP Apps, `invoke_subagent`, and native `image-generator`.
*   **Cons:** Prevents running Workflow Creator or exported bundles inside Claude Code, OpenAI Codex, Cursor, Windsurf, Gemini CLI, OpenCode, or CLI shells.
*   **Reason for Rejection:** Both Workflow Creator and exported bundles need to operate across supported `AGENTS.md`/`SKILL.md` hosts without single-vendor lock-in.

### Alternative B: Shipping Compiled Rust Binaries or `.rs` Source Inside Exported Bundles

*   **Pros:** Shares one compiled language across compiler and exported bundles without requiring Node.js on target machines.
*   **Cons:** Windows `.exe` builds fail on macOS/Linux, trigger SmartScreen/Gatekeeper warnings on unsigned binaries, and prevent plain-text security auditing; uncompiled `.rs` source requires `rustup` and a local C/MSVC linker on every recipient host.
*   **Reason for Rejection:** Keeping Zone 1 compiled in Rust while exporting plain-text manifests and `Node v20.12+ / v22 LTS` `.mjs` scripts preserves cross-OS portability and Git auditability.

### Alternative C: Pure Node.js Zone 1 Engine Without a Rust Core

*   **Pros:** Removes the `cargo` build step for contributors and uses one language end to end.
*   **Cons:** Lacks compile-time type safety across state-machine transitions and lacks direct OS Job Object bindings in Node's standard library.
*   **Reason for Rejection:** A pure-Rust single-crate CLI (with no C SQLite toolchain) provides static typing, predictable process-tree termination on Windows/Unix, and low startup latency.

### Alternative D: Embedded SQLite + FTS5 + Custom BM25 + `promote` State Machine in Zone 3 Exports

*   **Pros:** Supports sub-millisecond indexed search past tens of thousands of local records without installing `engram`.
*   **Cons:** Node's built-in `node:sqlite` remains experimental with stderr warnings and non-locked semver APIs; binary `.db` files pollute Git diffs and risk Windows NTFS WAL contention; rebuilding `promote` receipts, lockfiles, compaction, and bidirectional HTTP `sync-engram` duplicates what `engram` already provides.
*   **Reason for Rejection:** Post-approval append-only JSONL with tag/layer/keyword filtering covers typical local lesson counts (`< 1,000` records) with zero experimental APIs, while users scaling beyond thousands of lessons can install the `engram` CLI directly.

### Alternative E: 7-Crate Rust Workspace, Embedded C SQLite State, Quantile ETA & Stdio MCP Wrapper

*   **Pros:** Separates modules into independent Cargo crates, indexes run issues in SQLite FTS5, calibrates empirical P50/P90 quantiles after Run 5, and exposes an MCP server interface alongside the CLI.
*   **Cons:** Requires a C compiler toolchain for bundled SQLite, adds cross-crate boilerplate for one binary, duplicates CLI transport with an extra MCP wrapper, and adds ~5 relational tables for single-user runs capped at 6 iterations.
*   **Reason for Rejection:** A single Rust crate with clean internal modules, plain `state.json`/`events.jsonl`/`issues.json` files, static ETA priors, and CLI `--json` covers identical product capabilities with substantially lower build and maintenance overhead.

### Alternative F: `uv run` Third-Party Python Toolchains & YAML Config in Exports

*   **Pros:** Enables third-party libraries (`PyYAML`, `Pillow`, DSPy) inside exported scripts.
*   **Cons:** `uv` is absent on many developer machines, and neither Python nor Node standard libraries include a YAML parser or WebP encoder.
*   **Reason for Rejection:** `config.default.json` parses natively in Node `v20.12+` and Rust (`serde_json`) without third-party packages; Compile-mode `.webp` conversion moves to an optional Web asset helper with `.png`/`.svg` fallback.

### Alternative G: Full Candidate x Trial x Criterion Evaluation Matrix Before First Human Preview

*   **Pros:** Measures exhaustive multi-trial reliability and pairwise A/B scores across every candidate on every iteration.
*   **Cons:** Multiplies candidates, retries, trials, and multimodal vision calls into 30+ agent executions and millions of tokens per round while creating unresolved multi-axis ties.
*   **Reason for Rejection:** Sequential pass/fail gates (`Stage 0` deterministic → `Stage 1` live `pass@1` → `Stage 2` per-criterion judges over `<= 3` candidates → `pass^3` on the winner only) keep iteration interactive and within quota.

### Alternative H: Closed Custom `plugin.json` Keys vs. Immutable Static-Only `SKILL.md` Exports

*   **Pros:** Stores all metadata in one root file; immutable static exports eliminate post-export memory mutation.
*   **Cons:** Unknown top-level keys in Antigravity's `plugin.json` fail `agy plugin validate --strict`; static-only exports cannot learn new user preferences or verified fixes after leaving Workflow Creator.
*   **Reason for Rejection:** Placing extended metadata in `skills/<slug>/references/workflow.manifest.json` satisfies strict loaders, and separating style-blind floors from post-approval JSONL/`engram` memory enables controlled learning across sessions.

### Alternative I: Rebuilding Custom Installers and Security Scanners From Scratch

*   **Pros:** Zero external catalog dependencies during Compile Mode.
*   **Cons:** Duplicates tested tools (`skill-sync`, `skill-spector.mjs`, `NastaFour/prompt-shield` `safe_read.py`, `validate-skills.mjs`, `verify-frontend-gates.mjs`, `ui-diff`).
*   **Reason for Rejection:** Workflow Creator reuses existing `skillsGV` and `NastaFour/prompt-shield` tooling at compile/research/export time (with baseline Rust static checks when external tools are absent) and derives one shared installer from `skill-sync`.

---

## Non-Functional Requirements

*   **Security & Supply-Chain Integrity:**
    *   External research content passes through [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) (`safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10`) before synthesis; exit `3` quarantines the source without echoing payloads.
    *   Staged exports pass `skill-spector --strict`, `safe_read.py`, offline manifest checks, and built-in static rules (scoped `allowed-tools`, no secrets, no host-absolute paths, no inward Workflow Creator references, no `__pycache__`/`*.pyc`); critical findings exit `3` (`SECURITY_BLOCKED`).
    *   Local Browser Review Studio binds to `127.0.0.1`, verifies `Host: 127.0.0.1:<port>`, requires a random per-run session token on all `GET` and `POST` routes, and sandboxes preview iframes.
*   **Performance, Latency & Quota Ceilings:**
    *   Incremental `cargo build` targets `< 5 s`; native Rust Stage-0 checks target `< 500 ms` (or `< 1 s` when invoking external Node/Python `skillsGV` validators).
    *   Default compile circuit breakers: `max_iterations = 6`, `max_inner_retries = 2`, `max_candidates_per_iter = 3`, `max_budget_tokens = 250000` (using `ceil(chars/4)` + image-byte estimation when host token telemetry is absent), `max_nano_research_calls = 4`, `max_nano_asset_calls = 6`, `max_preview_ttl_secs = 45` (Web) / `90` (Roblox mutex), and `memory_recall_max_tokens = 800`.
    *   Exported JSONL filtering targets `< 2 ms` under 500 records and `< 5 ms` up to 1,000 records, emitting a non-blocking advisory to install `engram` above 2,500 records.
*   **Rollout, Crash Recovery & Portability:**
    *   Every outer iteration writes an immutable JSON checkpoint and snapshot directory before side effects so rejected iterations roll back to `iter-(N-1)` while retaining defect clusters in `issues.json`.
    *   Export staging allocates inside `<target>`'s parent directory via `tempdir_in` for same-volume atomic rename, supporting `--force` backup-swap overwrite and bounded retry for Windows sharing violations.

---

## Risks, Limits & Mitigations

| Risk / External Limit | Impact | Deterministic Mitigation |
| :--- | :--- | :--- |
| **Missing Python / `NastaFour/prompt-shield`** | Research phase cannot run deterministic indirect-prompt-injection scanning | Fail-closed warning requiring explicit user opt-in before ingesting untrusted content; `security_receipt.scanner_mode` records `"builtin_only"` on export |
| **Missing Chromium / Edge / Playwright** | Web UI screenshots, `ui-diff`, and optional `.webp` transcoding unavailable | Degrade to HTTP readiness + build/lint checks and retain `.png`/`.svg` assets |
| **Crashed Roblox Studio leaving mutex locked** | Blocks subsequent Roblox preview runs | Store `(pid, process_creation_time)` in mutex file; verify liveness and reap stale lock automatically |
| **External `engram` CLI missing or unreachable** | Cannot persist/search via global Engram store | Fall back seamlessly to local append-only JSONL (`memory/observations.jsonl` + personal file) |
| **Non-deterministic LLM grading & position bias** | Unstable finalist ordering or split A/B votes | Separate single-criterion read-only judges + position-swapped `(A,B)/(B,A)` comparison with deterministic tie-breaker |
| **False-positive anti-anchor suppression** | User deliberately wants a motif similar to the training exemplar | Expose `variance <0.0..1.0>` and explicit prompt override so anti-anchors yield when the user requests a motif |
| **Closed GUI IDE without headless CLI worker** | Out-of-process Maker-Checker worker cannot run on Cursor/Windsurf/Copilot | `doctor` detects absence upfront and prints concrete setup steps (`claude`, `codex`, `gemini`, or `opencode` CLI) instead of self-grading |
| **Untrusted web/repo content during Research** | Indirect prompt injection or secret exfiltration | Default `safe_read.py` quarantine + secret env-var scrubbing on preview child processes |

---

## Additional Resources

*   [NastaFour/prompt-shield](https://github.com/NastaFour/prompt-shield) — Default zero-trust read-mode scanner (`safe_read.py`) for Research and export gates.
*   [Agent Skills Specification](https://agentskills.io/specification) — Open `SKILL.md` progressive-disclosure format.
*   [Agent Plugins Specification](https://agent-plugins.org/specification) — Open plugin packaging layout.
*   [AGENTS.md](https://agents.md/) — Cross-agent repository instruction standard.
*   [Engram](https://github.com/Gentleman-Programming/engram) — Optional persistent SQLite + FTS5 cross-session memory binary.
*   [Roblox Studio MCP Docs](https://create.roblox.com/docs/studio/mcp) — Built-in Studio MCP server setup and tool reference.

---

## Future Improvements

*   **Native Engine MCP Bridges (Unity, Unreal, Hytale):** Add automated viewport capture Domain Packs as official or community MCP servers mature for those engines.
*   **Optional Stdio MCP Server Facade:** Add an MCP transport wrapper over the existing CLI if a host harness emerges without shell execution capability.
*   **Optional Indexed Telemetry Store:** Add SQLite/FTS5 telemetry and empirical quantile ETA calculation if multi-user or high-volume compile sessions demonstrate measurable bottlenecks over JSON/JSONL.
*   **Cross-Machine Encrypted Personal Memory Sync:** Layer optional encrypted remote sync on top of `engram sync` for creators moving between workstations.

---

## Detailed Implementation Plan

### Implementation Phasing & Checkpoints

Every phase leaves the single-crate `workflow-creator` repository compiling under `cargo check` and passing all tests:

*   **Phase 0 (Single-Crate Skeleton, Schemas, `prompt-shield` Gate, Staging Exporter & Installer):** `Cargo.toml`, `Cargo.lock`, `schema`, `state` (JSON/JSONL checkpoints + `issues.json`), `export` (same-volume `tempdir_in`, Zone 2 gates, `templates/memory.mjs`, `templates/verify-floors.mjs`), `install.mjs`, multi-host manifests, and CLI `doctor`/`init`/`export`.
*   **Phase 1 (`HostCapabilityPort`, Staged 6-Axis Funnel & Local Browser Review Studio):** Yield/resume `compile --step` loop, standalone CLI-worker fallback, Stage 0–2 evaluator, `127.0.0.1` `axum` review server with `Host` + session token validation, and `SKILL.md` + isolated grader personas.
*   **Phase 2 (`PreviewProfile` Runner, Nano Banana Port, `web-localhost` & `assisted-external` Packs):** Cross-platform process-tree containment, secret-var scrubbing, pluggable Nano Banana client (`reqwest` + `rustls-tls`) + optional Web `.webp` helper, `packs/web-localhost/`, and `packs/assisted-external/`.
*   **Phase 3 (`roblox-vfx` Domain Pack & End-to-End Benchmarks):** `packs/roblox-vfx/` (advisory mutex contract, disposable preview place guidance, physics floor scripts, 4-phase filmstrip guide) plus full standalone export regression tests.

### Pre-Determined Dependencies & Wire Contracts

#### 1. Single-Crate `Cargo.toml` Dependencies (`edition = "2021"`, `rust-version = "1.82"`)

```toml
[package]
name = "workflow-creator"
version = "0.1.0"
edition = "2021"
rust-version = "1.82"

[lints.clippy]
unwrap_used = "deny"
expect_used = "deny"

[dependencies]
anyhow = "1"
axum = "0.8"
clap = { version = "4", features = ["derive"] }
getrandom = "0.2"
globset = "0.4"
hex = "0.4"
reqwest = { version = "0.12", default-features = false, features = ["json", "rustls-tls"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sha2 = "0.10"
tempfile = "3"
thiserror = "2"
time = { version = "0.3", features = ["formatting"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "process", "time", "fs", "sync", "io-std", "signal"] }

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.59", features = ["Win32_System_JobObjects", "Win32_Foundation", "Win32_System_Threading", "Win32_Security"] }

[target.'cfg(unix)'.dependencies]
libc = "0.2"

[dev-dependencies]
assert_cmd = "2"
predicates = "3"
```

#### 2. Canonical JSON Contracts

**`workflow.spec.json`**

```jsonc
{
  "spec_version": "1.0",
  "workflow_slug": "portfolio-frontend",       // kebab-case
  "display_name": "Portfolio Frontend",
  "visual": true,
  "pack": "web-localhost",                     // folder name under packs/ or custom path
  "preview_profile": {
    "launch_cmd": "npm run dev -- --port {port}",
    "ready_probe": { "kind": "http_get", "url": "http://127.0.0.1:{port}/" },
    "capture_cmd": null,
    "ttl_secs": 45,
    "kill_on_cleanup": true,
    "log_watch_globs": [],
    "mutex_name": null
  },
  "export_target_dir": "/path/to/export",
  "objective": {
    "primary_goal": "Build responsive portfolio pages matching the reference direction.",
    "ears_requirements": ["WHEN viewport is 390px wide THE SYSTEM SHALL render zero horizontal overflow."],
    "non_goals": ["Do not copy trademarked logos or proprietary fonts from references."],
    "references": [{ "kind": "url", "uri": "https://example.com/ref" }]
  },
  "floors": {
    "security_pass": 1.0,
    "effectiveness_pass1": 0.9,
    "reliability_pass3": 0.8,
    "objective_alignment": 0.85
  },
  "breakers": {
    "max_iterations": 6,
    "max_inner_retries": 2,
    "max_candidates_per_iter": 3,
    "max_budget_tokens": 250000,
    "max_nano_research_calls": 4,
    "max_nano_asset_calls": 6,
    "stagnation_rounds": 3
  }
}
```

**`skills/<slug>/config.default.json`**

```jsonc
{
  "schema_version": "1.0",
  "variance_level": 0.35,                      // 0.0 (tight) .. 1.0 (exploratory)
  "freeze_learning": false,
  "memory_recall_max_tokens": 800,
  "memory_recall_top_k": 3,
  "personal_memory_enabled": true,
  "research_prompt_shield": true,
  "verify_cmd": null,
  "log_watch_globs": []
}
```

**`skills/<slug>/references/workflow.manifest.json`**

```jsonc
{
  "schema_version": "1.0",
  "workflow_slug": "portfolio-frontend",
  "created_by": "workflow-creator@0.1.0",
  "exported_at_utc": "2026-12-27T00:00:00Z",
  "validation": {
    "agy_validated": false,
    "validated_agy_version": null
  },
  "files": [
    { "rel_path": "skills/portfolio-frontend/SKILL.md", "sha256": "<hex>", "role": "doc" }
  ],
  "security_receipt": {
    "scanner_mode": "skillsgv_and_builtin",    // or "builtin_only"
    "skill_spector_exit": 0,                   // nullable when external scanner absent
    "prompt_shield_exit": 0,                   // nullable when external scanner absent
    "audited_at_utc": "2026-12-27T00:00:00Z"
  }
}
```

**`memory/observations.jsonl` (post-approval active records; 1 JSON object per line)**

```jsonc
{
  "schema_version": "1.0",
  "id": "obs_1766800000000_a1b2c3d4",
  "workflow_slug": "portfolio-frontend",
  "topic_key": "workflow/portfolio-frontend/layout-grid",
  "title": "Prefer fluid clamp typography for mobile headers",
  "type": "pattern",                           // decision | bugfix | architecture | pattern | preference
  "layer": "floor_invariant",                  // floor_invariant | aesthetic_motif
  "motif_tags": ["editorial", "dark"],
  "scope": "workflow",                         // workflow | personal
  "content": "What: ...\nWhy: ...\nWhere: ...\nLearned: ...",
  "provenance": { "run_id": "<id>", "artifact_sha256": "<hex>" },
  "updated_at_ms": 1766800000000
}
```

**`evals/evals.json`**

```jsonc
{
  "schema_version": "1.0",
  "cases": [
    {
      "id": "case_01",
      "kind": "file_exists",                   // file_exists | json_key_equals | regex_absent | command_exit_zero
      "target": "index.html",
      "pattern": null,
      "expected": null,
      "cmd": null,
      "timeout_secs": 30
    }
  ]
}
```

**Multi-Host Manifests (`plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json`)**

*   Antigravity `plugin.json` permits these 10 top-level keys only: `name` (lowercase kebab-case), `displayName`, `version`, `description`, `logo` (relative square path ending in `.png|.svg|.jpg|.jpeg|.webp`), `suggestedPrompts` (array of up to 3 non-empty strings), `author` (`{ "name": string, "url"?: string }`), `homepage`, `repository`, `disabled` (boolean).
*   `.claude-plugin/plugin.json` and `.codex-plugin/plugin.json` emit `{ "name": "<slug>", "version": "0.1.0", "description": "<string>", "author": { "name": "<string>" }, "skills": "./skills/", "agents": "./agents/" }`.

**Runtime Wire Envelopes (`yield/resume`, `PreviewLease`, `EvaluationReport`, `FinalistCard`, Review API, `preview-state.json`, `events.jsonl`)**

*   `compile --step` yield envelope: `{ "status": "yield" | "done" | "error", "run_id": "<id>", "iter": 1, "next_action": "research_scan" | "synthesize_candidates" | "spawn_grader" | "generate_image" | "open_review" | "ready_to_export", "payload": {} }`.
*   `PreviewLease` (`.preview-lease.json`): `{ "run_id": "<id>", "pid": 1234, "process_creation_time": "<os-token>", "port": 51234, "ttl_ms": 45000, "started_at_ms": 0 }`.
*   `preview-state.json`: `{ "run_id": "<id>", "state": "VALIDATED" | "AWAITING_HUMAN_OBSERVATION" | "CAPTURED" | "CLEANED_UP", "log_watermarks": { "<path>": { "byte_offset": 0, "mtime_ms": 0 } }, "artifacts": [] }`.
*   `EvaluationReport` & `FinalistCard`: `{ "candidate_id": "<id>", "label": "Balanced" | "Highest Craft" | "Fastest/Leanest", "stage0_pass": true, "stage1_pass1": 1.0, "reliability_pass3": null, "scores": { "functional": 0.9, "aesthetic": 0.85, "alignment": 0.95, "tokens_est": 12000 }, "artifacts": [], "dominated_by": null }`.
*   Review Studio HTTP endpoints (all check `Host: 127.0.0.1:<port>` and `X-WC-Token` / `?token=`):
    *   `GET /__review?token=<hex>` -> HTML page.
    *   `GET /__api/state` -> `{ "run_id", "eta", "finalists": FinalistCard[], "diagnostic_enabled": true }`.
    *   `GET /__artifacts/{candidate_id}/{*path}` -> file bytes after rejecting `..`, absolute prefixes, and any symlink escaping candidate root via `canonicalize()`.
    *   `POST /__api/feedback` (`feedback.json`) -> `{ "winner_id": "<id>", "feedback_scope": "exemplar_tweak" | "workflow_rule", "notes": "<string>", "active_human_review_ms": 0, "request_another_round": false }`.
*   `events.jsonl` (per run under `<OS-LocalAppData>/WorkflowCreator/runs/<run_id>/events.jsonl`): `{ "ts_ms": 0, "run_id": "<id>", "iter": 1, "stage": "<string>", "exit_code": 0, "duration_ms": 0, "tokens_est": 0, "summary": "<string>" }`.

#### 3. Operational Contracts (CLI, Paths, Process Time, Scoring, ETA Priors, `doctor()` Lookup)

*   **CLI Subcommands & Exit Codes (`workflow-creator`):**
    *   `doctor [--json]`
    *   `init --slug <kebab> --pack <name> --out <spec.json>`
    *   `compile --spec <spec.json> [--run-id <id>] [--step] [--resume-payload <file>] [--headless] [--json]`
    *   `eval --spec <spec.json> --candidate <dir> [--stage 0|1|2] [--json]`
    *   `review --run-id <id> [--headless] [--json]`
    *   `export --spec <spec.json> --run-id <id> --target <dir> [--force] [--update-scripts] [--json]`
    *   Exit codes: `0` success, `1` runtime/eval failure, `2` invalid arguments/schema, `3` `SECURITY_BLOCKED` / `QUARANTINED`, `4` circuit breaker (`FAILED_BUDGET` / `STAGNATED`).
*   **Cross-Language `<OS-LocalAppData>` Resolution (Rust & Node identical):**
    *   Override: `WC_APPDATA_DIR` env var when set.
    *   Windows: `%LOCALAPPDATA%`. macOS: `~/Library/Application Support`. Linux: `$XDG_DATA_HOME` or `~/.local/share`.
*   **`process_creation_time` per OS:**
    *   Windows: `GetProcessTimes` (`creation_time` 64-bit FILETIME decimal string).
    *   Linux: `/proc/<pid>/stat` field 22 (`starttime` ticks).
    *   macOS: `ps -p <pid> -o lstart=` trimmed string.
*   **Scoring & Tie-Breaking (`eval.rs`):**
    *   `effectiveness_pass1 = passed_eval_cases / total_eval_cases` in `[0.0, 1.0]`.
    *   `reliability_pass3 = consecutive_3_pass_count / trial_groups` in `[0.0, 1.0]` (winner export candidate only).
    *   `functional`, `aesthetic`, `alignment` normalized `[0.0, 1.0]` by single-criterion grader JSON output.
    *   Position-swapped `(A,B)` and `(B,A)` blind comparison: unanimous win -> winner; split vote -> higher `functional`, then higher `alignment`, then lower `tokens_est`.
    *   Finalist labels: `Highest Craft` = max `aesthetic`; `Fastest/Leanest` = min `tokens_est`; `Balanced` = max `(functional + aesthetic + alignment) / 3`.
*   **Static ETA Priors (`state.rs`):**
    *   `web-localhost`: `[25s–90s compute + 1–2 HITL checkpoints]`.
    *   `assisted-external`: `[15s–45s build + user observation turnaround]`.
    *   `roblox-vfx`: `[45s–180s compute + 1–2 HITL checkpoints]`.
    *   Default/CLI: `[10s–30s compute + 1 HITL checkpoint]`.
*   **Portable `doctor()` Lookup Chain for `skillsGV` / `NastaFour/prompt-shield`:**
    1. `$SKILLS_GV_ROOT` environment variable (if set).
    2. `~/.agents/skills/<skill-name>/scripts/`.
    3. `~/.gemini/skills/<skill-name>/scripts/`.
    *   Maps: `skill-spector/scripts/skill-spector.mjs`, `prompt-shield/scripts/safe_read.py`, `skill-validator/scripts/validate-skills.mjs`, `design-driven/scripts/verify-frontend-gates.mjs`, `ui-diff`.
    *   `engram` CLI lookup: `engram` on `PATH` using `engram search`, `engram save`, `engram delete`, `engram sync`.

### Target Files to Create/Modify

1.  **`Cargo.toml` & `Cargo.lock` (Create — Phase 0):** Single-crate package manifest using the `[dependencies]` block above; seed `Cargo.lock` via `cargo generate-lockfile`.
2.  **`.gitignore` (Create — Phase 0):** Ignore `/target/`, `/.workflow-creator/`, `.preview-lease.json`, and `*.pyc`/`__pycache__/`; track `docs/designs/`, `templates/`, and `packs/`.
3.  **`rules/AGENTS.md` (Create — Phase 0):** Repository map, build/test commands, `Compile / Run / Evolve` entry instructions, and mandatory `NastaFour/prompt-shield` Research rule.
4.  **`plugin.json`, `.claude-plugin/plugin.json`, `.codex-plugin/plugin.json` (Create — Phase 0):** Compatibility manifests matching the 10-key Antigravity contract (`logo: "assets/logo.svg"`, 3 `suggestedPrompts`, `author: { name }`) and Claude/Codex contracts.
5.  **`assets/logo.svg` (Create — Phase 0):** Square `256x256` transparent-background SVG icon with `10%` outer margin and contrast suitable for light and dark UIs.
6.  **`install.mjs` (Create — Phase 0):** Single shared installer script derived from `skill-sync` (auto-discovers slug from sibling `plugin.json`, detects all supported agent directories including Antigravity, Claude Code, Codex, Cursor, Windsurf, Copilot, OpenCode, Gemini CLI; uses Windows `'junction'` with directory-copy fallback and records SHA-256 hashes in `.install-receipt.json` for `--uninstall`). Embedded verbatim into exported bundles during `export`.
7.  **`src/lib.rs` & `src/main.rs` (Create — Phase 0):** Module exports (`schema`, `state`, `host_port`, `eval`, `preview`, `review_ui`, `export`) and `clap` CLI handling `doctor`, `init`, `compile`, `eval`, `review`, `export` with `--json` output and documented exit codes.
8.  **`src/schema.rs` (Create — Phase 0):** `serde` structs and offline validators for all canonical JSON contracts (`validate_spec`, `validate_antigravity_plugin_json`, `validate_skill_frontmatter`, `resolve_os_appdata_dir`).
9.  **`src/state.rs` (Create — Phase 0):** Plain JSON/JSONL run persistence (`state.json`, `events.jsonl`, `issues.json`), snapshot creation/rollback to `iter-(N-1)`, circuit-breaker counters (`max_iterations`, `max_budget_tokens` via `ceil(chars/4)` + image-byte estimation), static ETA lookup table, and deduplicated defect-cluster loader feeding `iter + 1`.
10. **`src/export.rs` (Create — Phase 0):** Same-volume staging via `tempfile::Builder::new().prefix(".wc-stage-").tempdir_in(target_parent)`, `__pycache__`/`*.pyc` stripping, Stage-0 security + hermeticity checks, optional `agy plugin validate --strict`, `--force` sibling backup-swap overwrite with Windows sharing-violation retry, and `--update-scripts` mode.
11. **`templates/memory.mjs` & `templates/verify-floors.mjs` (Create — Phase 0):** Zero-dependency `Node v20.12+ / v22 LTS` scripts embedded into exports. `memory.mjs` implements `search` (layer/tag/keyword/recency filtering over post-approval `observations.jsonl`, supporting `--anti-anchors`), `get`, `save` (with non-contiguous token-set prompt-injection checks passing `safe_read.py` exit `0`), `inspect`, `forget <topic_key>` (atomic sibling temp-file rewrite ignoring truncated tail lines), `freeze [--off]`, and `variance [<0.0..1.0>]` (plus direct `engram` CLI delegation when installed). `verify-floors.mjs` executes `evals/evals.json` assertions using `config.default.json`.
12. **`src/host_port.rs` (Create — Phase 1):** Portable `doctor()` lookup chain, default `NastaFour/prompt-shield` Research scanner runner (`safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10`), yield/resume envelope builder, standalone CLI-worker launcher (`claude -p`, `codex exec`, `gemini -p`, `opencode run`), and pluggable Nano Banana client (`reqwest` + `rustls-tls`, SHA-256 prompt cache, offline SVG wireframe fallback).
13. **`src/eval.rs` (Create — Phase 1):** Stage-0 native static checks (`allowed-tools`, hardcoded secrets, host-absolute paths, inward Workflow Creator links, orphan `.pyc`) plus optional `skillsGV` invocation, Stage-1 error-fingerprint/DOM-AST stall breaker, Stage-2 per-criterion scoring, `(A,B)/(B,A)` tie-breaking, finalist labeling, and `pass^3` runner for winning export candidates.
14. **`src/review_ui.rs` & `src/review_ui.html` (Create — Phase 1):** `axum` HTTP server bound to `127.0.0.1:0`, enforcing `Host: 127.0.0.1:<port>`, single per-run CSPRNG session token, iframe `sandbox`, `canonicalize()` path-traversal rejection on `/__artifacts/{candidate_id}/{*path}`, `active_human_review_ms` recording, and `--headless` fallback.
15. **`src/preview.rs` (Create — Phase 2):** Generic `PreviewProfile` supervisor, `.preview-lease.json` reaper with per-OS `process_creation_time` verification, Win32 Job Object / Unix process-group containment, targeted secret env-var scrubbing, byte-offset/mtime log watermarks, and `(pid, process_creation_time)` advisory mutex lockfiles.
16. **`packs/web-localhost/pack.json`, `packs/assisted-external/pack.json`, & `packs/roblox-vfx/pack.json` (Create — Phase 2–3):** Declarative Domain Pack configs, floor-check scripts, and reference guides (including optional Compile-mode Web `.webp` helper in `packs/web-localhost/`, Unity/Unreal/Hytale log globs in `packs/assisted-external/`, and Roblox emitter scale/parenting/`FX` collision/4-phase filmstrip rules in `packs/roblox-vfx/`).
17. **`skills/workflow-creator/SKILL.md` & `skills/workflow-creator/references/rubrics-and-packs.md` (Create — Phase 1–3):** `SKILL.md` under 350 lines with space-separated `allowed-tools: Read Write Edit Glob Grep Bash(cargo:*) Bash(node:*) Bash(python:*) Bash(agy:*)`, instructing `Compile`, `Run`, and `Evolve` via CLI `--json` and mandating `NastaFour/prompt-shield` during Research; detailed rubrics and pack tables in `references/rubrics-and-packs.md`.
18. **`agents/grader-functional.md`, `agents/grader-aesthetic.md`, `agents/grader-alignment.md`, & `agents/comparator-ab.md` (Create — Phase 1):** Single-criterion read-only evaluator personas shared across supported hosts and CLI workers.
19. **Automated Test Suites (Create — Phases 0–3):**
    *   `tests/schema_test.rs`: Rejects unknown `plugin.json` keys, `> 3` `suggestedPrompts`, absolute/`https://` logos, invalid slugs; verifies `<OS-LocalAppData>` resolution.
    *   `tests/state_test.rs`: Verifies `iter-(N-1)` rollback, `issues.json` defect persistence across rollbacks, `FAILED_BUDGET`/`STAGNATED` transitions, and static ETA priors.
    *   `tests/hermetic_export_test.rs`: Verifies same-volume export, `--force` overwrite, `--update-scripts`, `SECURITY_BLOCKED` on injected secrets/unrestricted `Bash`/`.pyc`/inward paths, standalone execution with `workflow-creator` removed from `PATH`, and `safe_read.py --paranoia 9 --decode-depth 8 --quarantine-strictness 10` exiting `0` against emitted `_kernel/memory.mjs`.
    *   `tests/funnel_test.rs`: Verifies Stage-0 short-circuiting, reward-hacking rejection, error-fingerprint stall breaker, `(A,B)/(B,A)` tie-breaking, and `Net Productivity` exclusion from pre-HITL ranking.
    *   `tests/review_ui_test.rs`: Verifies `127.0.0.1` bind, `403` on bad `Host`/missing token, `..`/symlink path-traversal rejection on `/__artifacts/`, and `--headless` fallback.
    *   `tests/preview_cleanup_test.rs`: Verifies grandchild TCP process termination within `2 s`, secret env-var scrubbing with intact `PATH`, log watermark delta reads, advisory mutex stale-lock recovery, and `kill_on_cleanup: false` safety.
    *   `tests/node/memory_kernel.test.mjs`, `tests/node/verify_floors.test.mjs`, & `tests/node/installer.test.mjs`: Run via `node --test`, verifying tag/layer/anti-anchor filtering, `inspect`, `forget` (including truncated-tail recovery), `freeze [--off]`, `variance`, non-contiguous prompt-injection checks, `evals.json` assertions, Windows junction/copy fallback, and `--uninstall` hash checks.

### Verification Plan

Run all commands from the repository root. Set `$SKILLS_GV_ROOT` to your local `skillsGV` catalog directory (or leave unset to rely on `~/.agents/skills/` / `~/.gemini/skills/`).

*   **Release Build:** `cargo build --release --locked`
*   **Formatting & Lints:** `cargo fmt --all -- --check` and `cargo clippy --all-targets -- -D warnings`
*   **Rust Tests:** `cargo test --all-targets`
*   **Node Kernel & Installer Tests:** `node --test tests/node/memory_kernel.test.mjs tests/node/verify_floors.test.mjs tests/node/installer.test.mjs`
*   **Security & Skill Gates (`$SKILLS_GV_ROOT` / `NastaFour/prompt-shield`):**
    *   `node "$SKILLS_GV_ROOT/00-meta-skills/skill-spector/scripts/skill-spector.mjs" . --strict`
    *   `python "$SKILLS_GV_ROOT/03-ai-ml/prompt-shield/scripts/safe_read.py" . --paranoia 9 --decode-depth 8 --quarantine-strictness 10` (excluding `target/` and `.git/`)
    *   `node "$SKILLS_GV_ROOT/00-meta-skills/skill-validator/scripts/validate-skills.mjs" skills --strict --skip-index-sync --harness-check`
*   **Multi-Host Plugin Validation & Hermetic Export Smoke Test:**
    *   `agy plugin validate . --strict` (when `agy` is installed)
    *   `cargo run -- export --spec packs/web-localhost/sample.spec.json --run-id smoke --target <temp-dir> --force`
    *   `agy plugin validate "<temp-dir>/portfolio-frontend" --strict` (when `agy` is installed)
    *   Execute `node "<temp-dir>/portfolio-frontend/skills/portfolio-frontend/scripts/_kernel/verify-floors.mjs"` and `memory.mjs` in an environment where `workflow-creator` is absent from `PATH`.

---

*Drafted with Google's Elephant-Goldfish Model (EGM)*
