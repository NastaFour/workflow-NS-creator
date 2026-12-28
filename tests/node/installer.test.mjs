import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { installBundle, uninstallBundle } from "../../install.mjs";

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
