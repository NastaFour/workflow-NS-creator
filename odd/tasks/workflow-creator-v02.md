# Workflow Creator v0.2.0 — ODD Feature Logbook

*   **Design Spec:** Deep Audit & EGM-Refined v0.2.0 Plan (`deep_audit_and_v02_plan.md`, Engram `#709` / `#710`)
*   **Branch:** `feat/workflow-creator-v0.2.0`
*   **Target Version:** `0.2.0`

## Specs

*   **S1 (Teaching Efficiency & Self-Learning):** "Con uno de los cuatro workflows que estoy trabajando es con el que estoy trabajando más, que es el de los modelos, que le estoy enseñando cómo hacer modelos de Roblox y a cada rato le estoy pasando cosas, pero ¿habría alguna forma de poner esa forma de enseñanza más eficiente?"
*   **S2 (Deep Bugfixes & Audit):** "Me gustaría mejorar el workflow creator, encontrar los errores, bugs o cualquier cosa... A partir de esos logs que he encontrado, ¿puedes hacer una auditoría más profunda para ver si encuentras cosas, además de planificar con engram los próximos pasos para mejorar esto en general?"
*   **S3 (Official Public Release):** "y tal para ya crear etiquetas descripcion readme listo para presentar oficialmente"
*   **S4 (Helium Verification):** "trata de hacer varias rondas de revision con helium cuando finiquites esta nueva ver"
*   **S5 (Migration Answer & Authorization):** "SI, le tendria que decir al chat del workflow que guarde la memoria otra vez de todo lo que hicimos para eso no?"

## Tasks

| ID | Linked Specs | Description | Route | Risk | Commit | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| T1 | S1, S2 | Teaching & Memory Engine v2 (`templates/memory.mjs`), dual-mode `verify-floors.mjs`, upgrade-safe `install.mjs`, and Node tests | delegated (parallel Wave 1) | item 2 (security guard / env scrubbing), item 3 (shared kernel contracts), item 5 (`install.mjs`) | pending | pending |
| T2 | S1, S2 | Built-in `packs/roblox-3d/` Domain Pack with golden numeric checklist, `check-roblox-3d-floors.mjs`, tests, and pack reference docs | delegated (parallel Wave 1) | none | pending | pending |
| T3 | S2 | Shared `src/proc.rs`, single-source pack metadata, F1–F7/N1–N10 Rust compiler fixes (`export`, `eval`, `host_port`, `review_ui`, `preview`), thin `audit` CLI, and Rust tests | delegated (parallel Wave 1) | item 2 (security/timeout/path guards), item 3 (CLI & manifest contracts), item 4 (process containment) | pending | pending |
| T4 | S2, S3 | Integrate `roblox-3d` in `src/export.rs` & `tests/e2e_packs_test.rs`, bump version to `0.2.0`, add `LICENSE` & `CHANGELOG.md`, rewrite showcase `README.md`, run all gates + live E2E smoke test | inline | item 5 (release manifests & version bump) | pending | pending |
| T5 | S4, S5 | Blind `Gemini Helium (High)` Judgment Day + surgical fixes (if any) + Final Read-Only `review-validator`, Engram closure, and `v02_release_report.md` | delegated (`jd-judge-a/b`, `jd-fix-worker`, `review-validator`) | item 2, 3, 4 | pending | pending |

## Log

*   **L1 (2026-12-30):** "Lo utilicé mucho para crear varios workflows que tienen que ver con Roblox y me gustaría usar un prompt para evaluar qué tan eficientes son, cómo se pueden mejorar y evaluar todos los aspectos posibles de esto y la eficiencia. Con uno de los cuatro workflows que estoy trabajando es con el que estoy trabajando más, que es el de los modelos, que le estoy enseñando cómo hacer modelos de Roblox y a cada rato le estoy pasando cosas, pero ¿habría alguna forma de poner esa forma de enseñanza más eficiente? Me gustaría mejorar el workflow creator, encontrar los errores, bugs o cualquier cosa."
*   **L2 (2026-12-30):** "A partir de esos logs que he encontrado, ¿puedes hacer una auditoría más profunda para ver si encuentras cosas, además de planificar con engram los próximos pasos para mejorar esto en general? Una mejora en general de lo que podríamos hacer para workflow, investiga. y tal para ya crear etiquetas descripcion readme listo para presentar oficialmente trata de hacer varias rondas de revision con helium cuando finiquites esta nueva ver"
*   **L3 (2026-12-30):** "SI, le tendria que decir al chat del workflow que guarde la memoria otra vez de todo lo que hicimos para eso no?"
