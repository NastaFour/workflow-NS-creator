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
