import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { checkLuauDirectory } from "../../packs/roblox-vfx/scripts/check-luau-floors.mjs";

test("check-luau-floors passes on compliant Luau VFX script", () => {
  const dir = mkdtempSync(join(tmpdir(), "wc-luau-ok-"));
  try {
    writeFileSync(
      join(dir, "slash.luau"),
      `local Debris = game:GetService("Debris")
local fx = Instance.new("Part")
fx.CollisionGroup = "FX"
Debris:AddItem(fx, 1.5)
task.wait(0.1)
`,
    );
    const res = checkLuauDirectory(dir);
    assert.equal(res.ok, true);
    assert.equal(res.files_checked, 1);
    assert.equal(res.findings.length, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("check-luau-floors flags missing cleanup, deprecated globals, and unyielded loops", () => {
  const dir = mkdtempSync(join(tmpdir(), "wc-luau-bad-"));
  try {
    writeFileSync(
      join(dir, "bad.luau"),
      `local fx = Instance.new("ParticleEmitter")
wait(1)
while true do
  fx:Emit(1)
end
`,
    );
    const res = checkLuauDirectory(dir);
    assert.equal(res.ok, false);
    const ids = res.findings.map((f) => f.rule_id);
    assert.ok(ids.includes("LUAU-CLEANUP-MISSING"), `got ${ids}`);
    assert.ok(ids.includes("LUAU-DEPRECATED-GLOBAL"), `got ${ids}`);
    assert.ok(ids.includes("LUAU-UNYIELDED-LOOP"), `got ${ids}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
