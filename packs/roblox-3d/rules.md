## Domain Pack Floors (`roblox-3d`)

*   Acquire the `roblox-studio` advisory mutex before driving preview runs, and keep `kill_on_cleanup: false` so Studio is never force-closed.
*   Stage generated models, rigs, and Luau inside a disposable preview place under `Workspace.__WorkflowPreview_<run_id>` to isolate experiments from user scenes.
*   Enforce **`0.28 m/stud` scale parity** across Blender/DCC exports, blueprints (`meters_per_stud` within `0.28 ± 0.005`), and rig translations; verify both meters-to-studs and studs-to-meters conversions on export.
*   Assign `Model.PrimaryPart` with the ground pivot centered at **`Y = 0`** and forward orientation facing **`-Z`**.
*   Pass a deterministic **`studio_repair.luau` verification contract**: confirm expected part count, explicit `Anchored`/`CanCollide` flags, intact `SurfaceAppearance` maps on `baked_pbr` assets, and `MaterialVariant` + `Highlight` configuration on `voxel_classic` assets.
*   Generate **360° multi-angle review sheets** for every visual sign-off, including a mandatory rear **`+Z` (Roblox Y-up; `+Y` in Blender Z-up) / `back_closeup`** view so hidden seams, clipping, and back-side geometry are always inspected.
*   Keep PBR definitions **material-agnostic**: drive `surface_grain` per role in the blueprint rather than hardcoding carbon fiber or blue edge wear. Prefer `SmoothPlastic` over excessive `Neon`, and avoid `Glass` occlusion behind visors or emissive cores (limit emissive roles to at most 1 unless explicitly approved).
*   Guarantee **`.rbxmx` rig and animation parity**: `Pose.Name == Motor6D.Part1.Name` (for example, keep `Pivot_<bone>` matching across both `Motor6D` and `Pose`), and apply a **single rest-offset** (`C0` vs `Transform`, never double-translated).
*   Write clean Luau runtime scripts: use `task.wait` / `task.spawn` / `task.delay` instead of deprecated globals, yield every `while true do` loop with `task.wait` or `break`, and release temporary instances with `Debris:AddItem(instance, ttl)` or `:Destroy()`.
*   Maintain memory discipline: record durable geometry/rig/physics rules as `floor_invariant`, approved material/style recipes as `approved_preset`, and keep `SKILL.md` at or below **3,000 tokens**.
