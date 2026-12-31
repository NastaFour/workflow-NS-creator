import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import {
  checkBlueprintJson,
  checkLuauFile,
  checkRbxmxFile,
  checkTarget,
} from "../../packs/roblox-3d/scripts/check-roblox-3d-floors.mjs";

const CLI_PATH = resolve("packs/roblox-3d/scripts/check-roblox-3d-floors.mjs");

function runCli(args) {
  return spawnSync(process.execPath, [CLI_PATH, ...args], { encoding: "utf8" });
}

test("check-roblox-3d-floors passes on compliant Luau script", () => {
  const luau = `-- wait(1) in comment is ignored
--[[ spawn(function() end) in block comment is ignored ]]
local model = Instance.new("Model")
local root = Instance.new("Part")
model.PrimaryPart = root

local visor = Instance.new("Part")
visor.Material = Enum.Material.Glass
local core = Instance.new("Part")
core.Material = Enum.Material.Neon
-- SmoothPlastic override applied on inner housing
core.Material = Enum.Material.SmoothPlastic

task.spawn(function()
  while true do
    task.wait(0.1)
  end
end)
task.delay(0.5, function()
  model:Destroy()
end)
`;
  const findings = checkLuauFile("rig.luau", luau);
  assert.deepEqual(findings, []);
});

test("check-roblox-3d-floors flags deprecated globals, unyielded loop, missing PrimaryPart, and Glass+Neon occlusion", () => {
  const luau = `local model = Instance.new("Model")
local visor = Instance.new("Part")
visor.Material = Enum.Material.Glass
local glow = Instance.new("Part")
glow.Material = Enum.Material.Neon
wait(0.25)
spawn(function() end)
delay(1, function() end)
while true do
  glow.Transparency = 0.2
end
`;
  const findings = checkLuauFile("bad.luau", luau);
  const ids = findings.map((f) => f.rule_id);
  assert.equal(ids.filter((id) => id === "RBX3D-DEPRECATED-GLOBAL").length, 3, `got ${ids}`);
  assert.ok(ids.includes("RBX3D-UNYIELDED-LOOP"), `got ${ids}`);
  assert.ok(ids.includes("RBX3D-MISSING-PRIMARYPART"), `got ${ids}`);
  assert.ok(ids.includes("RBX3D-GLASS-NEON-OCCLUSION"), `got ${ids}`);
});

test("check-roblox-3d-floors accepts matching .rbxmx Pose and Motor6D names", () => {
  const rbxmx = `<roblox version="4">
  <Item class="Part" referent="RBX1">
    <Properties>
      <string name="Name">Pivot_Head</string>
    </Properties>
  </Item>
  <Item class="Motor6D" referent="RBX2">
    <Properties>
      <string name="Name">HeadJoint</string>
      <Ref name="Part1">RBX1</Ref>
    </Properties>
  </Item>
  <Item class="Pose" referent="RBX3">
    <Properties>
      <string name="Name">Pivot_Head</string>
    </Properties>
  </Item>
</roblox>`;
  assert.deepEqual(checkRbxmxFile("rig.rbxmx", rbxmx), []);
});

test("check-roblox-3d-floors flags Pose/Motor6D Pivot_<bone> mismatch in .rbxmx", () => {
  const rbxmx = `<roblox version="4">
  <Item class="Motor6D" referent="RBX1">
    <Properties>
      <string name="Name">Pivot_Head</string>
      <Ref name="Part1">RBX10</Ref>
    </Properties>
  </Item>
  <Item class="Part" referent="RBX2">
    <Properties>
      <string name="Name">Pivot_Arm</string>
    </Properties>
  </Item>
  <Item class="Motor6D" referent="RBX3">
    <Properties>
      <string name="Name">ArmMotor</string>
      <Ref name="Part1">RBX2</Ref>
    </Properties>
  </Item>
  <Item class="Pose" referent="RBX4">
    <Properties>
      <string name="Name">Head</string>
    </Properties>
  </Item>
  <Item class="Pose" referent="RBX5">
    <Properties>
      <string name="Name">Arm</string>
    </Properties>
  </Item>
</roblox>`;
  const findings = checkRbxmxFile("mismatch.rbxmx", rbxmx);
  assert.equal(findings.length, 2);
  assert.ok(findings.every((f) => f.rule_id === "RBX3D-POSE-MOTOR-MISMATCH"));
});

test("check-roblox-3d-floors validates blueprint JSON stud scale and emissive roles", () => {
  const okBlueprint = JSON.stringify({
    meters_per_stud: 0.28,
    roles: [
      { name: "armor", material: "SmoothPlastic", surface_grain: "matte" },
      { name: "visor", material: "Neon", emissive: true },
    ],
  });
  assert.deepEqual(checkBlueprintJson("ok.json", okBlueprint), []);

  const optedInBlueprint = JSON.stringify({
    meters_per_stud: 0.282,
    allow_multi_emissive: true,
    roles: {
      visor: { emissive: true },
      thruster: { material: "Neon" },
    },
  });
  assert.deepEqual(checkBlueprintJson("optin.json", optedInBlueprint), []);

  const unrelatedJson = JSON.stringify({ foo: "bar", count: 42 });
  assert.deepEqual(checkBlueprintJson("meta.json", unrelatedJson), []);

  const badBlueprint = JSON.stringify({
    meters_per_stud: 0.35,
    roles: [
      { name: "visor", emissive: true },
      { name: "chest", material: "Neon" },
    ],
  });
  const ids = checkBlueprintJson("bad.json", badBlueprint).map((f) => f.rule_id);
  assert.ok(ids.includes("RBX3D-STUD-SCALE"), `got ${ids}`);
  assert.ok(ids.includes("RBX3D-MULTI-GLOW"), `got ${ids}`);

  const badObjRoles = JSON.stringify({
    roles: {
      a: { emissive: true },
      b: { emissive: true },
    },
  });
  const objIds = checkBlueprintJson("bad-obj.json", badObjRoles).map((f) => f.rule_id);
  assert.deepEqual(objIds, ["RBX3D-MULTI-GLOW"]);
});

test("CLI reports --json shape and exit codes 0, 1, and 2", () => {
  const dir = mkdtempSync(join(tmpdir(), "wc-rbx3d-"));
  try {
    const okFile = join(dir, "ok.json");
    writeFileSync(okFile, JSON.stringify({ meters_per_stud: 0.28, roles: [] }));
    const passRes = runCli([okFile, "--json"]);
    assert.equal(passRes.status, 0, passRes.stderr);
    const passJson = JSON.parse(passRes.stdout);
    assert.equal(passJson.ok, true);
    assert.equal(passJson.files_checked, 1);
    assert.deepEqual(passJson.findings, []);

    const badFile = join(dir, "bad.json");
    writeFileSync(badFile, JSON.stringify({ meters_per_stud: 0.5 }));
    const failRes = runCli([dir, "--json"]);
    assert.equal(failRes.status, 1);
    const failJson = JSON.parse(failRes.stdout);
    assert.equal(failJson.ok, false);
    assert.equal(failJson.files_checked, 2);
    assert.equal(failJson.findings.length, 1);
    assert.equal(failJson.findings[0].rule_id, "RBX3D-STUD-SCALE");

    const dirCheck = checkTarget(dir);
    assert.equal(dirCheck.ok, false);

    const missingRes = runCli([join(dir, "does-not-exist")]);
    assert.equal(missingRes.status, 2);

    const usageRes = runCli([]);
    assert.equal(usageRes.status, 2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
