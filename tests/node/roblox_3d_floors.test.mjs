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

test("JDR1-B03: Pose.Name == resolved Motor6D.Part1.Name without Pivot_ false positives, XML comments/CDATA", () => {
  // Motor6D.Name = "Pivot_Head", Part1 resolves to "Head", Pose = "Head" -> PASS!
  const okXml = `<roblox version="4">
  <Item class="MeshPart" referent="RBX1">
    <!-- comment before Properties -->
    <Properties>
      <string name="Name"><![CDATA[Head]]></string>
    </Properties>
  </Item>
  <Item class="Motor6D" referent="RBX2">
    <Properties>
      <string name="Name">Pivot_Head</string>
      <Ref name="Part1">RBX1</Ref>
    </Properties>
  </Item>
  <Item class="Keyframe" referent="RBX3">
    <Properties>
      <string name="Name">Idle</string>
    </Properties>
    <Item class="Pose" referent="RBX4">
      <Properties>
        <string name="Name">RootChassis</string>
      </Properties>
      <Item class="Pose" referent="RBX5">
        <Properties>
          <string name="Name">Head</string>
        </Properties>
      </Item>
    </Item>
  </Item>
</roblox>`;
  assert.deepEqual(checkRbxmxFile("ok-pivot-motor.rbxmx", okXml), []);

  // Case mismatch, reverse Pivot_ pose, and general mismatch all emit RBX3D-POSE-MOTOR-MISMATCH.
  const badXml = `<roblox version="4">
  <Item class="Part" referent="RBX1"><Properties><string name="Name">Pivot_head</string></Properties></Item>
  <Item class="Part" referent="RBX2"><Properties><string name="Name">Head</string></Properties></Item>
  <Item class="Part" referent="RBX3"><Properties><string name="Name">LeftUpperArm</string></Properties></Item>
  <Item class="Motor6D" referent="RBX10"><Properties><string name="Name">M1</string><Ref name="Part1">RBX1</Ref></Properties></Item>
  <Item class="Motor6D" referent="RBX11"><Properties><string name="Name">M2</string><Ref name="Part1">RBX2</Ref></Properties></Item>
  <Item class="Motor6D" referent="RBX12"><Properties><string name="Name">M3</string><Ref name="Part1">RBX3</Ref></Properties></Item>
  <Item class="Pose" referent="RBX20"><Properties><string name="Name">head</string></Properties></Item>
  <Item class="Pose" referent="RBX21"><Properties><string name="Name">Pivot_Head</string></Properties></Item>
  <Item class="Pose" referent="RBX22"><Properties><string name="Name">LeftArm</string></Properties></Item>
</roblox>`;
  const findings = checkRbxmxFile("bad-general.rbxmx", badXml);
  assert.equal(findings.length, 3, JSON.stringify(findings));
  assert.ok(findings.every((f) => f.rule_id === "RBX3D-POSE-MOTOR-MISMATCH"));
});

test("JDR1-B03: Luau leveled comments/strings, function wait def, per-loop check, and comment-free SmoothPlastic", () => {
  const cleanLuau = `--[=[
  wait(1)
  spawn(function() end)
  delay(1, function() end)
]=]
local a = "wait(1)"
local b = [=[spawn(function() end)]=]
local c = [[delay(1, function() end)]]
local function wait(sec)
  return task.wait(sec)
end
`;
  assert.deepEqual(checkLuauFile("clean.luau", cleanLuau), []);

  const perLoopAndSmooth = `while true do
  local x = 1
end
while true do
  task.wait(0.1)
end
local visor = Instance.new("Part")
visor.Material = Enum.Material.Glass
local core = Instance.new("Part")
core.Material = Enum.Material.Neon
-- SmoothPlastic mentioned only in comment should NOT silence Glass+Neon
`;
  const findings = checkLuauFile("loops.luau", perLoopAndSmooth);
  const ids = findings.map((f) => f.rule_id);
  assert.ok(ids.includes("RBX3D-UNYIELDED-LOOP"), `got ${ids}`);
  assert.ok(ids.includes("RBX3D-GLASS-NEON-OCCLUSION"), `got ${ids}`);
});

test("JDR1-B03: blueprint JSON handles 0.275 epsilon, BOM, non-numeric scale, case-insensitive Neon, and invalid blueprint JSON", () => {
  // 0.275 must pass within 0.28 +/- 0.005 epsilon.
  const eps = "\uFEFF" + JSON.stringify({ meters_per_stud: 0.275, roles: [{ name: "core", emissive: true }] });
  assert.deepEqual(checkBlueprintJson("blueprint.json", eps), []);

  // Non-numeric meters_per_stud is flagged.
  for (const badScale of ["0.5", null, "0.28"]) {
    const ids = checkBlueprintJson("bp.json", JSON.stringify({ meters_per_stud: badScale })).map((f) => f.rule_id);
    assert.deepEqual(ids, ["RBX3D-STUD-SCALE"], `expected RBX3D-STUD-SCALE for ${JSON.stringify(badScale)}`);
  }

  // Case-insensitive Neon and Enum.Material.Neon.
  const multiNeon = JSON.stringify({
    roles: [
      { name: "visor", material: "neon" },
      { name: "core", material: "Enum.Material.NEON" },
    ],
  });
  assert.deepEqual(
    checkBlueprintJson("bp.json", multiNeon).map((f) => f.rule_id),
    ["RBX3D-MULTI-GLOW"],
  );

  // Invalid JSON on a file named *blueprint* emits RBX3D-INVALID-JSON.
  assert.deepEqual(
    checkBlueprintJson("model-blueprint.json", "{broken").map((f) => f.rule_id),
    ["RBX3D-INVALID-JSON"],
  );
  // Unrelated invalid JSON is ignored.
  assert.deepEqual(checkBlueprintJson("other.json", "{broken"), []);
});

test("JDR2-B03: inline Luau if-expr in while loop, commented .rbxmx Item, and unresolved RBX999 referent", () => {
  const inlineIfLuau = `while true do
  local v = if true then 1 else 0
  local w = if false then (if true then 2 else 3) else 4
end
while true do
  local ok = if true then 1 else 0
  task.wait(0.1)
end
`;
  const loopFindings = checkLuauFile("inline-if.luau", inlineIfLuau);
  assert.equal(loopFindings.length, 1, JSON.stringify(loopFindings));
  assert.equal(loopFindings[0].rule_id, "RBX3D-UNYIELDED-LOOP");
  assert.equal(loopFindings[0].line, 1);

  const commentedAndUnresolved = `<roblox version="4">
  <!--
  <Item class="Part" referent="RBX999">
    <Properties><string name="Name">Ghost</string></Properties>
  </Item>
  -->
  <Item class="Motor6D" referent="RBX2">
    <Properties>
      <string name="Name">UnresolvedMotor</string>
      <Ref name="Part1">RBX999</Ref>
    </Properties>
  </Item>
  <Item class="Keyframe" referent="RBX3">
    <Properties><string name="Name">Walk</string></Properties>
    <Item class="Pose" referent="RBX4">
      <Properties><string name="Name">Root</string></Properties>
      <Item class="Pose" referent="RBX5">
        <Properties><string name="Name">UnresolvedMotor</string></Properties>
      </Item>
    </item>
  </Item>
</roblox>`;
  // Unresolved RBX999 must NOT fall back to motor.name ("UnresolvedMotor") or match commented Ghost!
  assert.deepEqual(checkRbxmxFile("unresolved.rbxmx", commentedAndUnresolved), []);
});
