## Domain Pack Floors (`roblox-vfx`)

*   Acquire the `roblox-studio` advisory mutex before driving preview runs, and keep `kill_on_cleanup: false` so Studio is never force-closed.
*   Stage generated Luau inside a disposable preview place and under `Workspace.__WorkflowPreview_<run_id>` to isolate experiments from user scenes.
*   Compute `ParticleEmitter.Size` using half-width radii relative to target stud widths.
*   Parent `Shape`-based emitters under a `Part` (never bare attachments when volumetric shape emission is expected).
*   Assign spawned debris/projectiles to the `FX` collision group so effects never snag player movement or camera physics.
*   Guarantee cleanup via `Debris:AddItem(instance, ttl)` or explicit `:Destroy()`, and use `task.wait` / `task.spawn` / `task.delay` instead of deprecated globals.
*   Keep particle `Rate` and burst counts bounded so client framerate stays smooth on mobile and desktop.
*   Structure visual references and captures as a **4-phase filmstrip**: (1) anticipation/charge, (2) activation/release, (3) peak impact, and (4) dissipation/afterglow.
*   Enforce far-transfer creative freedom: when moving from one concept (e.g., a black-hole implosion) to another (e.g., an angelic sword slash), preserve only the physics floors above and treat prior colors, shapes, and motion motifs as excluded anti-anchors.
