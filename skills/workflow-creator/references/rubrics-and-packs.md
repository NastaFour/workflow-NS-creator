# Evaluation Rubrics & Built-In Domain Packs

This reference accompanies `skills/workflow-creator/SKILL.md` with the 6-axis evaluation funnel and the 4 declarative Domain Packs bundled in Workflow Creator.

## Staged 6-Axis Evaluation Funnel

| Stage | Axes | Rule |
| :--- | :--- | :--- |
| **Stage 0: Deterministic Floors** | Security (Axis 6), Static Effectiveness (Axis 2), Static Budget (Axis 1) | Binary pass/fail (`$0` LLM tokens); short-circuits unsafe or leaking candidates before grading. |
| **Stage 1: Live Sensor Gate** | Runtime `pass@1` (Axis 2) | Runs `evals/evals.json` checks (confined inside `workdir`) and computes a failure fingerprint to detect repeated stalled errors. |
| **Stage 2: Per-Criterion Judges** | Functional Reliability (Axis 4), Aesthetic Design (Axis 4), EARS Objective Alignment (Axis 5), Runtime Efficiency (Axis 1) | Dispatches the 4 read-only personas under `agents/`, runs swapped `(A,B)/(B,A)` tie-breaking, rejects cosmetic reward hacking, and selects up to 3 finalists (*Balanced*, *Highest Craft*, *Fastest/Leanest*). |

`Net Productivity` (`active_human_review_ms`, `hitl_rework_turns`) is recorded *after* Review Studio feedback and is never used to rank finalists prior to human review.

## Built-In Domain Packs (`packs/`)

| Pack | Target Workflow | Ready Probe | Cleanup Mode | Key Extras |
| :--- | :--- | :--- | :--- | :--- |
| **`web-localhost`** | Frontend sites, portfolios, web apps | `http_get` on ephemeral `127.0.0.1` port | `kill_on_cleanup: true` (OS Job Object / process group) | Optional `optimize-webp.mjs` asset helper |
| **`assisted-external`** | Unity, Unreal Engine, Hytale, unbridged engines | `log_glob` (`Editor.log`, `Saved/Logs/*.log`, `logs/*.log`) | `kill_on_cleanup: false` (never kills user-owned editors) | Byte-offset + mtime log watermark deltas |
| **`roblox-vfx`** | Roblox Studio particle & VFX authoring | `log_glob` (`logs/*.log`) | `kill_on_cleanup: false` + `roblox-studio` advisory mutex | `check-luau-floors.mjs` deterministic Luau checker, half-width emitter sizing, `FX` collision group, 4-phase filmstrip guide |
| **`roblox-3d`** | Roblox Studio 3D models & rigs | `log_glob` (`logs/*.log`) | `kill_on_cleanup: false` + `roblox-studio` advisory mutex | `check-roblox-3d-floors.mjs` checker, `0.28 m/stud` scale parity, `PrimaryPart` `Y=0`/`-Z` rules, `.rbxmx` Pose/Motor6D parity, 360° review sheet guide |
