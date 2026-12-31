import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { platform, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import { discoverBundle, installBundle, isValidSlug, uninstallBundle } from "../../install.mjs";

function makeSampleBundle() {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-test-"));
  const bundleRoot = join(base, "bundle");
  const skillDir = join(bundleRoot, "skills", "sample-flow");
  const rulesDir = join(bundleRoot, "rules");
  const targetDir = join(base, "target");
  mkdirSync(skillDir, { recursive: true });
  mkdirSync(rulesDir, { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleRoot, "plugin.json"), JSON.stringify({ name: "sample-flow", version: "0.1.0" }));
  writeFileSync(join(rulesDir, "AGENTS.md"), "# Sample Flow\n");
  writeFileSync(join(skillDir, "SKILL.md"), "---\nname: sample-flow\ndescription: demo\n---\n");
  return { base, bundleRoot, targetDir };
}

test("install supports dry-run, copy, and uninstall preserves modified and foreign files", () => {
  const { base, bundleRoot, targetDir } = makeSampleBundle();
  try {
    const dry = installBundle({ bundleRoot, target: targetDir, dryRun: true });
    assert.equal(dry.results.length, 1);
    assert.equal(existsSync(join(targetDir, "sample-flow")), false);

    const installed = installBundle({ bundleRoot, target: targetDir });
    assert.equal(installed.slug, "sample-flow");
    const destSkill = join(targetDir, "sample-flow", "skills", "sample-flow", "SKILL.md");
    const destAgents = join(targetDir, "sample-flow", "rules", "AGENTS.md");
    const foreignFile = join(targetDir, "sample-flow", "user-note.txt");
    assert.ok(existsSync(destSkill));
    assert.ok(existsSync(destAgents));

    // Modify one owned file and add a foreign file.
    writeFileSync(destAgents, "# Edited by user\n");
    writeFileSync(foreignFile, "keep me");

    const removed = uninstallBundle({ target: targetDir });
    assert.equal(removed.missingReceipt, false);
    assert.equal(existsSync(destSkill), false);
    assert.equal(existsSync(destAgents), true);
    assert.equal(readFileSync(destAgents, "utf8"), "# Edited by user\n");
    assert.equal(existsSync(foreignFile), true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("install supports symlink mode with junction or copy fallback on Windows", () => {
  const { base, bundleRoot, targetDir } = makeSampleBundle();
  try {
    const res = installBundle({ bundleRoot, target: targetDir, symlink: true });
    assert.equal(res.results.length, 1);
    assert.ok(["junction", "symlink", "copy-fallback"].includes(res.results[0].strategy));
    assert.ok(existsSync(join(targetDir, "sample-flow", "plugin.json")));

    const out = uninstallBundle({ target: targetDir });
    assert.equal(out.retained.length, 0);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("install isolates receipts per slug, cleans dangling symlinks, and protects unowned dirs", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-hard-"));
  const targetDir = join(base, "target");
  const bundleA = join(base, "bundle-a");
  const bundleB = join(base, "bundle-b");
  mkdirSync(join(bundleA, "skills", "flow-a"), { recursive: true });
  mkdirSync(join(bundleB, "skills", "flow-b"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleA, "plugin.json"), JSON.stringify({ name: "flow-a", version: "0.1.0" }));
  writeFileSync(join(bundleA, "skills", "flow-a", "SKILL.md"), "---\nname: flow-a\ndescription: a\n---\n");
  writeFileSync(join(bundleB, "plugin.json"), JSON.stringify({ name: "flow-b", version: "0.1.0" }));
  writeFileSync(join(bundleB, "skills", "flow-b", "SKILL.md"), "---\nname: flow-b\ndescription: b\n---\n");
  try {
    installBundle({ bundleRoot: bundleA, target: targetDir });
    installBundle({ bundleRoot: bundleB, target: targetDir });
    assert.ok(existsSync(join(targetDir, ".install-receipt.flow-a.json")));
    assert.ok(existsSync(join(targetDir, ".install-receipt.flow-b.json")));

    const removedA = uninstallBundle({ target: targetDir, slug: "flow-a" });
    assert.equal(removedA.missingReceipt, false);
    assert.equal(existsSync(join(targetDir, "flow-a", "plugin.json")), false);
    assert.equal(existsSync(join(targetDir, "flow-b", "plugin.json")), true);

    // Symlink mode refuses to overwrite an unowned real directory.
    const bundleC = join(base, "bundle-c");
    mkdirSync(join(bundleC, "skills", "flow-c"), { recursive: true });
    writeFileSync(join(bundleC, "plugin.json"), JSON.stringify({ name: "flow-c", version: "0.1.0" }));
    const unownedDir = join(targetDir, "flow-c");
    mkdirSync(unownedDir, { recursive: true });
    writeFileSync(join(unownedDir, "keep.txt"), "user data");
    assert.throws(
      () => installBundle({ bundleRoot: bundleC, target: targetDir, symlink: true }),
      /Refusing to overwrite unowned directory/,
    );
    assert.equal(readFileSync(join(unownedDir, "keep.txt"), "utf8"), "user data");

    // Broken symlink is cleaned up on uninstall.
    const bundleD = join(base, "bundle-d");
    mkdirSync(join(bundleD, "skills", "flow-d"), { recursive: true });
    writeFileSync(join(bundleD, "plugin.json"), JSON.stringify({ name: "flow-d", version: "0.1.0" }));
    const resD = installBundle({ bundleRoot: bundleD, target: targetDir, symlink: true });
    if (resD.results[0].strategy === "junction" || resD.results[0].strategy === "symlink") {
      rmSync(bundleD, { recursive: true, force: true });
      const removedD = uninstallBundle({ target: targetDir, slug: "flow-d" });
      assert.ok(removedD.removed.some((r) => r.reason === "link-removed"));
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-02: slug validation, uninstall root confinement, and copy overwrite protection", () => {
  assert.equal(isValidSlug("sample-flow-1"), true);
  for (const bad of ["", "../evil", "BadCase", "con", "nul", "com1", "lpt9", "a".repeat(65), "foo_bar", "-lead", "trail-"]) {
    assert.equal(isValidSlug(bad), false, `expected invalid slug: ${bad}`);
  }

  const base = mkdtempSync(join(tmpdir(), "wc-inst-jdc02-"));
  const bundleRoot = join(base, "bundle");
  const targetDir = join(base, "target");
  const outsideDir = join(base, "outside");
  mkdirSync(join(bundleRoot, "skills", "con"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  mkdirSync(outsideDir, { recursive: true });
  writeFileSync(join(bundleRoot, "plugin.json"), JSON.stringify({ name: "con" }));
  try {
    assert.throws(() => discoverBundle(bundleRoot), /Invalid bundle slug/);
    assert.throws(() => installBundle({ bundleRoot, target: targetDir }), /Invalid bundle slug/);
    assert.throws(() => uninstallBundle({ target: targetDir, slug: "../escape" }), /Invalid bundle slug/);

    // Receipt pointing outside targetDir must be retained, never deleted.
    const victim = join(outsideDir, "victim.txt");
    writeFileSync(victim, "must-survive");
    const forgedReceipt = join(targetDir, ".install-receipt.safe-flow.json");
    writeFileSync(
      forgedReceipt,
      JSON.stringify({
        schema_version: "1.0",
        slug: "safe-flow",
        entries: [{ path: victim, kind: "file", sha256: "deadbeef" }],
      }),
    );
    const out = uninstallBundle({ target: targetDir, slug: "safe-flow" });
    assert.equal(existsSync(victim), true);
    assert.ok(out.retained.some((r) => r.path === victim && r.reason === "outside-allowed-root"));

    // Copy mode refuses to overwrite unowned pre-existing regular file.
    const validBundle = join(base, "valid-bundle");
    mkdirSync(join(validBundle, "skills", "safe-copy"), { recursive: true });
    writeFileSync(join(validBundle, "plugin.json"), JSON.stringify({ name: "safe-copy" }));
    writeFileSync(join(validBundle, "skills", "safe-copy", "SKILL.md"), "---\nname: safe-copy\n---\n");
    const preExisting = join(targetDir, "safe-copy", "plugin.json");
    mkdirSync(join(targetDir, "safe-copy"), { recursive: true });
    writeFileSync(preExisting, "user-owned-plugin");
    assert.throws(
      () => installBundle({ bundleRoot: validBundle, target: targetDir }),
      /Refusing to overwrite unowned file/,
    );
    assert.equal(readFileSync(preExisting, "utf8"), "user-owned-plugin");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-03: copy reinstall over owned symlink unlinks first and clears stale link receipt; CLI scopes uninstall", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-jdc03-"));
  const targetDir = join(base, "target");
  const bundleA = join(base, "bundle-a");
  const bundleB = join(base, "bundle-b");
  mkdirSync(join(bundleA, "skills", "flow-a"), { recursive: true });
  mkdirSync(join(bundleB, "skills", "flow-b"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleA, "plugin.json"), JSON.stringify({ name: "flow-a", version: "1.0.0" }));
  writeFileSync(join(bundleA, "skills", "flow-a", "SKILL.md"), "---\nname: flow-a\n---\n");
  copyFileSync(resolve("install.mjs"), join(bundleA, "install.mjs"));
  writeFileSync(join(bundleB, "plugin.json"), JSON.stringify({ name: "flow-b", version: "1.0.0" }));
  writeFileSync(join(bundleB, "skills", "flow-b", "SKILL.md"), "---\nname: flow-b\n---\n");
  try {
    // Symlink -> copy transition for owned symlink.
    const symRes = installBundle({ bundleRoot: bundleA, target: targetDir, symlink: true });
    const destA = join(targetDir, "flow-a");
    if (symRes.results[0].strategy === "junction" || symRes.results[0].strategy === "symlink") {
      assert.equal(lstatSync(destA).isSymbolicLink(), true);
      writeFileSync(join(bundleA, "plugin.json"), JSON.stringify({ name: "flow-a", version: "2.0.0" }));
      const copyRes = installBundle({ bundleRoot: bundleA, target: targetDir, symlink: false });
      assert.equal(copyRes.results[0].strategy, "copy");
      assert.equal(lstatSync(destA).isSymbolicLink(), false);
      const receipt = JSON.parse(readFileSync(join(targetDir, ".install-receipt.flow-a.json"), "utf8"));
      assert.equal(receipt.entries.some((e) => e.path === destA && e.kind === "link"), false);
      // Verify source bundle was never clobbered.
      assert.equal(JSON.parse(readFileSync(join(bundleA, "plugin.json"), "utf8")).version, "2.0.0");
    } else {
      installBundle({ bundleRoot: bundleA, target: targetDir, symlink: false });
    }

    // Unowned symlink at destDir is refused in copy mode.
    const unownedBundle = join(base, "bundle-u");
    const unownedTarget = join(base, "unowned-src");
    mkdirSync(join(unownedBundle, "skills", "flow-u"), { recursive: true });
    mkdirSync(unownedTarget, { recursive: true });
    writeFileSync(join(unownedBundle, "plugin.json"), JSON.stringify({ name: "flow-u" }));
    const destU = join(targetDir, "flow-u");
    let createdUnownedLink = false;
    try {
      symlinkSync(unownedTarget, destU, platform() === "win32" ? "junction" : "dir");
      createdUnownedLink = true;
    } catch {
      // Skip if host disallows creating junction/symlink.
    }
    if (createdUnownedLink) {
      assert.throws(
        () => installBundle({ bundleRoot: unownedBundle, target: targetDir, symlink: false }),
        /Refusing to overwrite unowned symlink/,
      );
    }

    // CLI --uninstall scopes to its own bundle and preserves bundle-b.
    installBundle({ bundleRoot: bundleB, target: targetDir });
    const helpRun = spawnSync(process.execPath, [join(bundleA, "install.mjs"), "--help"], { encoding: "utf8" });
    assert.ok(helpRun.stdout.includes("--slug"));
    const uninstRun = spawnSync(
      process.execPath,
      [join(bundleA, "install.mjs"), "--uninstall", "--target", targetDir],
      { encoding: "utf8" },
    );
    assert.equal(uninstRun.status, 0, uninstRun.stderr);
    assert.equal(existsSync(join(targetDir, ".install-receipt.flow-a.json")), false);
    assert.equal(existsSync(join(targetDir, ".install-receipt.flow-b.json")), true);
    assert.equal(existsSync(join(targetDir, "flow-b", "plugin.json")), true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-04: mode=skill copy install includes evals/ and plugin.json without mutating skillSrc on symlink", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-jdc04-"));
  const bundleRoot = join(base, "bundle");
  const skillDir = join(bundleRoot, "skills", "skill-solo");
  const targetDir = join(base, "target");
  mkdirSync(skillDir, { recursive: true });
  mkdirSync(join(bundleRoot, "evals"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleRoot, "plugin.json"), JSON.stringify({ name: "skill-solo", version: "1.0.0" }));
  writeFileSync(join(bundleRoot, "evals", "evals.json"), JSON.stringify({ schema_version: "1.0", cases: [] }));
  writeFileSync(join(skillDir, "SKILL.md"), "---\nname: skill-solo\ndescription: demo\n---\n");
  try {
    const copyRes = installBundle({
      bundleRoot,
      target: targetDir,
      tools: ["claude-code"],
      symlink: false,
    });
    assert.equal(copyRes.results.length, 1);
    const dest = join(targetDir, ".claude", "skills", "skill-solo");
    assert.ok(existsSync(join(dest, "SKILL.md")));
    assert.ok(existsSync(join(dest, "plugin.json")));
    assert.ok(existsSync(join(dest, "evals", "evals.json")));

    const receipt = JSON.parse(readFileSync(copyRes.receiptPath, "utf8"));
    assert.ok(receipt.entries.some((e) => e.path === join(dest, "plugin.json")));
    assert.ok(receipt.entries.some((e) => e.path === join(dest, "evals", "evals.json")));

    const removed = uninstallBundle({ target: targetDir, slug: "skill-solo" });
    assert.equal(removed.retained.length, 0);
    assert.equal(existsSync(join(dest, "plugin.json")), false);
    assert.equal(existsSync(join(dest, "evals", "evals.json")), false);

    // Symlink mode must not copy evals/ or plugin.json back into skillSrc.
    const symTargetDir = join(base, "sym-target");
    mkdirSync(symTargetDir, { recursive: true });
    const symRes = installBundle({
      bundleRoot,
      target: symTargetDir,
      tools: ["claude-code"],
      symlink: true,
    });
    if (symRes.results[0].strategy === "junction" || symRes.results[0].strategy === "symlink") {
      assert.equal(existsSync(join(skillDir, "plugin.json")), false);
      assert.equal(existsSync(join(skillDir, "evals", "evals.json")), false);
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-02 R2: hash-verified re-install preserves user-modified owned files and updates unmodified ones", () => {
  const { base, bundleRoot, targetDir } = makeSampleBundle();
  const skillDir = join(bundleRoot, "skills", "sample-flow");
  writeFileSync(join(skillDir, "config.default.json"), JSON.stringify({ floor: 1 }));
  try {
    installBundle({ bundleRoot, target: targetDir });
    const destSkill = join(targetDir, "sample-flow", "skills", "sample-flow", "SKILL.md");
    const destConfig = join(targetDir, "sample-flow", "skills", "sample-flow", "config.default.json");

    // Unmodified owned file updates cleanly when source changes.
    writeFileSync(join(skillDir, "SKILL.md"), "---\nname: sample-flow\ndescription: v2\n---\n");
    installBundle({ bundleRoot, target: targetDir });
    assert.ok(readFileSync(destSkill, "utf8").includes("description: v2"));

    // User-modified owned file must be refused on re-install.
    writeFileSync(destConfig, JSON.stringify({ floor: 99, custom: true }));
    assert.throws(
      () => installBundle({ bundleRoot, target: targetDir }),
      /Refusing to overwrite user-modified file/,
    );
    assert.equal(JSON.parse(readFileSync(destConfig, "utf8")).custom, true);

    // User-modified SKILL.md must also be refused on re-install.
    writeFileSync(destConfig, JSON.stringify({ floor: 1 }));
    writeFileSync(destSkill, "# user customized skill\n");
    assert.throws(
      () => installBundle({ bundleRoot, target: targetDir }),
      /Refusing to overwrite user-modified file/,
    );
    assert.equal(readFileSync(destSkill, "utf8"), "# user customized skill\n");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-02 R2: copy mode refuses to traverse an intermediate symlinked subdirectory inside destDir", () => {
  const { base, bundleRoot, targetDir } = makeSampleBundle();
  const outsideDir = join(base, "outside");
  mkdirSync(outsideDir, { recursive: true });
  try {
    const destSkillsParent = join(targetDir, "sample-flow", "skills");
    mkdirSync(destSkillsParent, { recursive: true });
    const intermediateLink = join(destSkillsParent, "sample-flow");
    let linked = false;
    try {
      symlinkSync(outsideDir, intermediateLink, platform() === "win32" ? "junction" : "dir");
      linked = true;
    } catch {
      // Skip if host disallows creating junction/symlink.
    }
    if (linked) {
      assert.throws(
        () => installBundle({ bundleRoot, target: targetDir, symlink: false }),
        /Refusing to traverse symlinked directory/,
      );
      assert.equal(existsSync(join(outsideDir, "SKILL.md")), false);
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-04 R2: mode=skill copy install copies memory/ and records its entries in receipt", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-mem-"));
  const bundleRoot = join(base, "bundle");
  const skillDir = join(bundleRoot, "skills", "skill-mem");
  const targetDir = join(base, "target");
  mkdirSync(skillDir, { recursive: true });
  mkdirSync(join(bundleRoot, "memory"), { recursive: true });
  mkdirSync(join(bundleRoot, "evals"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleRoot, "plugin.json"), JSON.stringify({ name: "skill-mem", version: "1.0.0" }));
  writeFileSync(join(bundleRoot, "evals", "evals.json"), JSON.stringify({ schema_version: "1.0", cases: [] }));
  writeFileSync(join(bundleRoot, "memory", "README.md"), "# Memory schema\n");
  writeFileSync(join(skillDir, "SKILL.md"), "---\nname: skill-mem\ndescription: demo\n---\n");
  try {
    const copyRes = installBundle({
      bundleRoot,
      target: targetDir,
      tools: ["claude-code"],
      symlink: false,
    });
    const dest = join(targetDir, ".claude", "skills", "skill-mem");
    const destMemFile = join(dest, "memory", "README.md");
    assert.ok(existsSync(destMemFile));
    assert.equal(readFileSync(destMemFile, "utf8"), "# Memory schema\n");

    const receipt = JSON.parse(readFileSync(copyRes.receiptPath, "utf8"));
    assert.ok(receipt.entries.some((e) => e.path === destMemFile && e.kind === "file" && typeof e.sha256 === "string"));

    const removed = uninstallBundle({ target: targetDir, slug: "skill-mem" });
    assert.equal(removed.retained.length, 0);
    assert.equal(existsSync(destMemFile), false);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("v0.2.0: plugin-mode and skill-mode preserve mutable memory across legacy receipt upgrades and uninstall", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-mem-upgrade-"));
  const bundleRoot = join(base, "bundle");
  const skillDir = join(bundleRoot, "skills", "flow-mem");
  const targetDir = join(base, "target");
  mkdirSync(skillDir, { recursive: true });
  mkdirSync(join(bundleRoot, "memory"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(join(bundleRoot, "plugin.json"), JSON.stringify({ name: "flow-mem", version: "0.2.0" }));
  writeFileSync(join(bundleRoot, "memory", "README.md"), "# Memory v1\n");
  writeFileSync(join(bundleRoot, "memory", "observations.jsonl"), "");
  writeFileSync(join(bundleRoot, "memory", "state.json"), JSON.stringify({ schema_version: "1.0", freeze_learning: false }));
  writeFileSync(join(skillDir, "SKILL.md"), "---\nname: flow-mem\ndescription: v1\n---\n");

  try {
    // 1. Plugin-mode install seeds memory files WITHOUT tracking them in receipt, while README.md IS tracked.
    const pluginInstall = installBundle({ bundleRoot, target: targetDir });
    const pluginDest = join(targetDir, "flow-mem");
    const pluginObs = join(pluginDest, "memory", "observations.jsonl");
    const pluginState = join(pluginDest, "memory", "state.json");
    const pluginReadme = join(pluginDest, "memory", "README.md");
    assert.ok(existsSync(pluginObs));
    assert.ok(existsSync(pluginState));
    assert.ok(existsSync(pluginReadme));

    const pluginReceipt = JSON.parse(readFileSync(pluginInstall.receiptPath, "utf8"));
    assert.equal(pluginReceipt.entries.some((e) => e.path === pluginObs), false);
    assert.equal(pluginReceipt.entries.some((e) => e.path === pluginState), false);
    assert.equal(pluginReceipt.entries.some((e) => e.path === pluginReadme), true);

    // Simulate legacy v0.1.0 receipt that erroneously recorded hashes for observations.jsonl & state.json.
    pluginReceipt.entries.push(
      { path: pluginObs, kind: "file", sha256: "legacy-old-obs-hash" },
      { path: pluginState, kind: "file", sha256: "legacy-old-state-hash" },
    );
    writeFileSync(pluginInstall.receiptPath, JSON.stringify(pluginReceipt, null, 2));

    // User modifies both mutable memory files; source README.md upgrades to v2.
    writeFileSync(pluginObs, '{"topic_key":"workflow/flow-mem/user-rule"}\n');
    writeFileSync(pluginState, JSON.stringify({ schema_version: "1.0", freeze_learning: true, variance_level: 0.9 }));
    writeFileSync(join(bundleRoot, "memory", "README.md"), "# Memory v2\n");

    // Upgrade must succeed without overwriting user memory, while updating README.md and dropping legacy memory entries.
    installBundle({ bundleRoot, target: targetDir });
    assert.equal(readFileSync(pluginObs, "utf8"), '{"topic_key":"workflow/flow-mem/user-rule"}\n');
    assert.equal(JSON.parse(readFileSync(pluginState, "utf8")).variance_level, 0.9);
    assert.equal(readFileSync(pluginReadme, "utf8"), "# Memory v2\n");

    const upgradedReceipt = JSON.parse(readFileSync(pluginInstall.receiptPath, "utf8"));
    assert.equal(upgradedReceipt.entries.some((e) => e.path === pluginObs), false);
    assert.equal(upgradedReceipt.entries.some((e) => e.path === pluginState), false);
    assert.equal(upgradedReceipt.entries.some((e) => e.path === pluginReadme), true);

    // Uninstall removes README.md while preserving mutable memory files.
    const pluginUninst = uninstallBundle({ target: targetDir, slug: "flow-mem" });
    assert.equal(pluginUninst.retained.length, 0);
    assert.equal(existsSync(pluginReadme), false);
    assert.equal(existsSync(pluginObs), true);
    assert.equal(existsSync(pluginState), true);

    // 2. Skill-mode install, upgrade, and uninstall also preserve mutable memory.
    const skillTarget = join(base, "skill-target");
    mkdirSync(skillTarget, { recursive: true });
    const skillInstall = installBundle({ bundleRoot, target: skillTarget, tools: ["claude-code"], symlink: false });
    const skillDest = join(skillTarget, ".claude", "skills", "flow-mem");
    const skillObs = join(skillDest, "memory", "observations.jsonl");
    const skillState = join(skillDest, "memory", "state.json");
    const skillReadme = join(skillDest, "memory", "README.md");

    const skillReceipt = JSON.parse(readFileSync(skillInstall.receiptPath, "utf8"));
    assert.equal(skillReceipt.entries.some((e) => e.path === skillObs), false);
    assert.equal(skillReceipt.entries.some((e) => e.path === skillState), false);
    assert.equal(skillReceipt.entries.some((e) => e.path === skillReadme), true);

    skillReceipt.entries.push(
      { path: skillObs, kind: "file", sha256: "legacy-skill-obs" },
      { path: skillState, kind: "file", sha256: "legacy-skill-state" },
    );
    writeFileSync(skillInstall.receiptPath, JSON.stringify(skillReceipt, null, 2));
    writeFileSync(skillObs, '{"topic_key":"workflow/flow-mem/skill-user"}\n');
    writeFileSync(skillState, JSON.stringify({ schema_version: "1.0", freeze_learning: false, variance_level: 0.2 }));

    installBundle({ bundleRoot, target: skillTarget, tools: ["claude-code"], symlink: false });
    assert.equal(readFileSync(skillObs, "utf8"), '{"topic_key":"workflow/flow-mem/skill-user"}\n');
    assert.equal(JSON.parse(readFileSync(skillState, "utf8")).variance_level, 0.2);

    const skillUninst = uninstallBundle({ target: skillTarget, slug: "flow-mem" });
    assert.equal(skillUninst.retained.length, 0);
    assert.equal(existsSync(skillReadme), false);
    assert.equal(existsSync(skillObs), true);
    assert.equal(existsSync(skillState), true);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDR1-B04: legacy direct uninstall preserves mutable memory without prior upgrade and discoverBundle sorts deterministically", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-inst-legacy-uninst-"));
  const targetDir = join(base, "target");
  const bundleRoot = join(base, "bundle");
  mkdirSync(join(bundleRoot, "skills", "beta-flow"), { recursive: true });
  mkdirSync(join(bundleRoot, "skills", "alpha-flow"), { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  try {
    // discoverBundle picks alpha-flow deterministically via code-unit sort when no plugin.json exists.
    assert.equal(discoverBundle(bundleRoot).slug, "alpha-flow");

    // Simulate a legacy v0.1.0 receipt tracking memory/observations.jsonl, memory/state.json, and memory/README.md.
    const dest = join(targetDir, "legacy-flow");
    mkdirSync(join(dest, "memory"), { recursive: true });
    const obsPath = join(dest, "memory", "observations.jsonl");
    const statePath = join(dest, "memory", "state.json");
    const readmePath = join(dest, "memory", "README.md");
    writeFileSync(obsPath, '{"topic_key":"workflow/legacy-flow/rule"}\n');
    writeFileSync(statePath, JSON.stringify({ schema_version: "1.0", freeze_learning: true }));
    writeFileSync(readmePath, "# Legacy readme\n");

    const receiptPath = join(targetDir, ".install-receipt.legacy-flow.json");
    const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
    writeFileSync(
      receiptPath,
      JSON.stringify({
        schema_version: "1.0",
        slug: "legacy-flow",
        entries: [
          { path: obsPath, kind: "file", sha256: sha(obsPath) },
          { path: statePath, kind: "file", sha256: sha(statePath) },
          { path: readmePath, kind: "file", sha256: sha(readmePath) },
        ],
      }),
    );

    const out = uninstallBundle({ target: targetDir, slug: "legacy-flow" });
    assert.equal(existsSync(readmePath), false);
    assert.equal(existsSync(obsPath), true);
    assert.equal(existsSync(statePath), true);
    assert.ok(out.retained.some((r) => r.path === obsPath && r.reason === "mutable-memory"));
    assert.ok(out.retained.some((r) => r.path === statePath && r.reason === "mutable-memory"));
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});
