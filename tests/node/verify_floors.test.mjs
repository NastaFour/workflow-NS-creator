import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import test from "node:test";
import {
  evaluateCase,
  hasUnsafeCmdBatchChars,
  remapSkillModePath,
  resolveConfinedTarget,
  runFloorVerification,
  scrubSecretEnvVars,
} from "../../templates/verify-floors.mjs";

test("verify-floors evaluates all 4 deterministic assertion kinds", () => {
  const workdir = mkdtempSync(join(tmpdir(), "wc-floors-test-"));
  try {
    writeFileSync(join(workdir, "index.html"), "<!doctype html><main>Hello</main>");
    writeFileSync(join(workdir, "meta.json"), JSON.stringify({ nested: { ok: true } }));
    const evalsPath = join(workdir, "evals.json");
    writeFileSync(
      evalsPath,
      JSON.stringify({
        schema_version: "1.0",
        cases: [
          { id: "c1", kind: "file_exists", target: "index.html" },
          { id: "c2", kind: "json_key_equals", target: "meta.json", pattern: "nested.ok", expected: true },
          { id: "c3", kind: "regex_absent", target: "index.html", pattern: "TODO_BROKEN" },
          {
            id: "c4",
            kind: "command_exit_zero",
            cmd: [process.execPath, "-e", "process.exit(0)"],
            timeout_secs: 10,
          },
        ],
      }),
    );

    const passRes = runFloorVerification({ workdir, evalsPath });
    assert.equal(passRes.ok, true);
    assert.equal(passRes.passed, 4);
    assert.equal(passRes.pass_rate, 1);

    writeFileSync(
      evalsPath,
      JSON.stringify({
        schema_version: "1.0",
        cases: [
          { id: "f1", kind: "file_exists", target: "missing.html" },
          { id: "f2", kind: "json_key_equals", target: "meta.json", pattern: "nested.ok", expected: false },
          { id: "f3", kind: "regex_absent", target: "index.html", pattern: "Hello" },
          {
            id: "f4",
            kind: "command_exit_zero",
            cmd: [process.execPath, "-e", "process.exit(2)"],
            timeout_secs: 10,
          },
        ],
      }),
    );

    const failRes = runFloorVerification({ workdir, evalsPath });
    assert.equal(failRes.ok, false);
    assert.equal(failRes.passed, 0);
    assert.equal(failRes.total, 4);
  } finally {
    rmSync(workdir, { recursive: true, force: true });
  }
});

test("JDC-01: resolveConfinedTarget rejects traversal, absolutes, drives, NUL, and escaping symlinks", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-floors-confine-"));
  const workdir = join(base, "work");
  const outside = join(base, "outside");
  mkdirSync(workdir, { recursive: true });
  mkdirSync(outside, { recursive: true });
  writeFileSync(join(outside, "secret.json"), JSON.stringify({ secret: "TOP_SECRET_VALUE" }));
  writeFileSync(join(workdir, "safe.json"), JSON.stringify({ secret: "TOP_SECRET_VALUE" }));
  try {
    for (const bad of [
      "",
      "   ",
      null,
      "../outside/secret.json",
      "sub/../../outside/secret.json",
      "/etc/passwd",
      "\\windows\\system32",
      "C:\\secret.json",
      "safe.json:stream",
      "safe.json\0.txt",
    ]) {
      assert.throws(() => resolveConfinedTarget(workdir, bad), /invalid target/, `expected rejection for ${JSON.stringify(bad)}`);
      const res = evaluateCase({ id: "t", kind: "file_exists", target: bad }, workdir);
      assert.equal(res.pass, false);
    }

    // json_key_equals never leaks arbitrary JSON values in detail.
    const mismatch = evaluateCase(
      { id: "m1", kind: "json_key_equals", target: "safe.json", pattern: "secret", expected: "other" },
      workdir,
    );
    assert.equal(mismatch.pass, false);
    assert.equal(mismatch.detail, "value mismatch at secret");
    assert.ok(!mismatch.detail.includes("TOP_SECRET_VALUE"));

    // Symlink escaping workdir is rejected across all file-reading assertions.
    const linkPath = join(workdir, "escape.json");
    let linked = false;
    try {
      symlinkSync(join(outside, "secret.json"), linkPath, "file");
      linked = true;
    } catch {
      // Skip symlink sub-check if OS denies file symlinks.
    }
    if (linked) {
      for (const kind of ["file_exists", "json_key_equals", "regex_absent"]) {
        const res = evaluateCase({ id: `sym-${kind}`, kind, target: "escape.json", pattern: "secret", expected: "x" }, workdir);
        assert.equal(res.pass, false);
        assert.ok(res.detail.includes("symlink escapes workdir"), res.detail);
      }
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-04: verify-floors CLI prefers skillDir evals/evals.json over bundleRoot evals/evals.json", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-floors-layout-"));
  const skillDir = join(base, "my-skill");
  const kernelDir = join(skillDir, "scripts", "_kernel");
  mkdirSync(kernelDir, { recursive: true });
  mkdirSync(join(skillDir, "evals"), { recursive: true });
  const parentRoot = resolve(skillDir, "..", "..");
  try {
    copyFileSync(resolve("templates/verify-floors.mjs"), join(kernelDir, "verify-floors.mjs"));
    writeFileSync(join(skillDir, "marker-skill.txt"), "ok");
    writeFileSync(
      join(skillDir, "evals", "evals.json"),
      JSON.stringify({
        schema_version: "1.0",
        cases: [{ id: "skill-eval", kind: "file_exists", target: "marker-skill.txt" }],
      }),
    );
    // Parent evals would fail if picked instead of skillDir evals.
    const parentEvalsDir = join(parentRoot, "evals");
    mkdirSync(parentEvalsDir, { recursive: true });
    writeFileSync(
      join(parentEvalsDir, "evals.json"),
      JSON.stringify({
        schema_version: "1.0",
        cases: [{ id: "parent-eval", kind: "file_exists", target: "nonexistent-parent-marker.txt" }],
      }),
    );

    const run = spawnSync(
      process.execPath,
      [join(kernelDir, "verify-floors.mjs"), "--workdir", skillDir, "--json"],
      { encoding: "utf8" },
    );
    assert.equal(run.status, 0, run.stderr);
    const parsed = JSON.parse(run.stdout);
    assert.equal(parsed.ok, true);
    assert.equal(parsed.results[0].id, "skill-eval");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-04 R2: skill-mode verify-floors without --workdir evaluates relative to skillDir", () => {
  const base = mkdtempSync(join(tmpdir(), "wc-floors-skill-default-"));
  const sharedHostRoot = join(base, "host-config");
  const skillDir = join(sharedHostRoot, "skills", "my-skill");
  const kernelDir = join(skillDir, "scripts", "_kernel");
  mkdirSync(kernelDir, { recursive: true });
  mkdirSync(join(skillDir, "evals"), { recursive: true });
  try {
    copyFileSync(resolve("templates/verify-floors.mjs"), join(kernelDir, "verify-floors.mjs"));
    // Marker exists ONLY in skillDir, not in sharedHostRoot (../..).
    writeFileSync(join(skillDir, "marker-only-in-skill.txt"), "ok");
    writeFileSync(
      join(skillDir, "evals", "evals.json"),
      JSON.stringify({
        schema_version: "1.0",
        cases: [{ id: "skill-rel", kind: "file_exists", target: "marker-only-in-skill.txt" }],
      }),
    );

    const run = spawnSync(
      process.execPath,
      [join(kernelDir, "verify-floors.mjs"), "--json"],
      { encoding: "utf8", cwd: base },
    );
    assert.equal(run.status, 0, `${run.stdout}\n${run.stderr}`);
    const parsed = JSON.parse(run.stdout);
    assert.equal(parsed.ok, true);
    assert.equal(parsed.results[0].id, "skill-rel");
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});

test("JDC-01 R2: resolveConfinedTarget rejects . and ./ while allowing ..notes.txt", () => {
  const workdir = mkdtempSync(join(tmpdir(), "wc-floors-dotdot-"));
  try {
    const dotNotes = join(workdir, "..notes.txt");
    writeFileSync(dotNotes, "valid filename starting with double dot");

    for (const bad of [".", "./", ".\\", "./.\\", "sub/.."]) {
      assert.throws(() => resolveConfinedTarget(workdir, bad), /invalid target/, `expected rejection for ${JSON.stringify(bad)}`);
      const res = evaluateCase({ id: "dot", kind: "file_exists", target: bad }, workdir);
      assert.equal(res.pass, false);
    }

    const resolved = resolveConfinedTarget(workdir, "..notes.txt");
    assert.equal(resolved, dotNotes);
    const ok = evaluateCase({ id: "dotnotes", kind: "file_exists", target: "..notes.txt" }, workdir);
    assert.equal(ok.pass, true);
  } finally {
    rmSync(workdir, { recursive: true, force: true });
  }
});

test("v0.2.0: dual-mode skills/<slug>/ path remapping works in flattened skill-mode for files and command_exit_zero", () => {
  const workdir = mkdtempSync(join(tmpdir(), "wc-floors-dual-"));
  try {
    mkdirSync(join(workdir, "scripts"), { recursive: true });
    writeFileSync(join(workdir, "SKILL.md"), "---\nname: my-flow\ndescription: demo\n---\n");
    writeFileSync(join(workdir, "scripts", "check.mjs"), "process.exit(0);\n");
    writeFileSync(join(workdir, "output.json"), JSON.stringify({ ok: true }));

    const fileRes = evaluateCase(
      { id: "dm-file", kind: "file_exists", target: "skills/my-flow/output.json" },
      workdir,
    );
    assert.equal(fileRes.pass, true, fileRes.detail);

    const jsonRes = evaluateCase(
      { id: "dm-json", kind: "json_key_equals", target: "skills/my-flow/output.json", pattern: "ok", expected: true },
      workdir,
    );
    assert.equal(jsonRes.pass, true, jsonRes.detail);

    const cmdRes = evaluateCase(
      { id: "dm-cmd", kind: "command_exit_zero", cmd: [process.execPath, "skills/my-flow/scripts/check.mjs"] },
      workdir,
    );
    assert.equal(cmdRes.pass, true, cmdRes.detail);

    // Plugin-mode directory layout must NOT strip skills/<slug>/ when skills/<slug> exists.
    mkdirSync(join(workdir, "skills", "my-flow"), { recursive: true });
    const noStripRes = evaluateCase(
      { id: "dm-plugin", kind: "file_exists", target: "skills/my-flow/output.json" },
      workdir,
    );
    assert.equal(noStripRes.pass, false);
  } finally {
    rmSync(workdir, { recursive: true, force: true });
  }
});

test("v0.2.0: malformed JSON and invalid regex fail cleanly without throwing", () => {
  const workdir = mkdtempSync(join(tmpdir(), "wc-floors-bad-inputs-"));
  try {
    writeFileSync(join(workdir, "broken.json"), "{not valid json");
    writeFileSync(join(workdir, "notes.txt"), "hello world");

    const badJson = evaluateCase(
      { id: "bad-json", kind: "json_key_equals", target: "broken.json", pattern: "a", expected: 1 },
      workdir,
    );
    assert.equal(badJson.pass, false);
    assert.ok(badJson.detail.startsWith("invalid json:"), badJson.detail);

    const badRegex = evaluateCase(
      { id: "bad-regex", kind: "regex_absent", target: "notes.txt", pattern: "[unclosed" },
      workdir,
    );
    assert.equal(badRegex.pass, false);
    assert.ok(badRegex.detail.startsWith("invalid regex:"), badRegex.detail);
  } finally {
    rmSync(workdir, { recursive: true, force: true });
  }
});

test("v0.2.0: scrubSecretEnvVars strips credentials from command_exit_zero child env", () => {
  const scrubbed = scrubSecretEnvVars({
    PATH: "/usr/bin",
    SAFE_VAR: "keep",
    GEMINI_API_KEY: "secret",
    OPENAI_API_KEY: "secret",
    ANTHROPIC_API_KEY: "secret",
    GITHUB_TOKEN: "secret",
    GH_TOKEN: "secret",
    GOOGLE_APPLICATION_CREDENTIALS: "/path/key.json",
    AWS_ACCESS_KEY_ID: "secret",
    AZURE_CLIENT_ID: "secret",
    GCP_PROJECT: "secret",
    CUSTOM_API_KEY: "secret",
    MY_SECRET: "secret",
    SERVICE_TOKEN: "secret",
    DB_PASSWORD: "secret",
  });
  assert.deepEqual(scrubbed, { PATH: "/usr/bin", SAFE_VAR: "keep" });

  const workdir = mkdtempSync(join(tmpdir(), "wc-floors-env-"));
  const savedKeys = {
    GEMINI_API_KEY: process.env.GEMINI_API_KEY,
    AWS_SECRET_ACCESS_KEY: process.env.AWS_SECRET_ACCESS_KEY,
    MY_CUSTOM_TOKEN: process.env.MY_CUSTOM_TOKEN,
    SAFE_FLOOR_MARKER: process.env.SAFE_FLOOR_MARKER,
  };
  try {
    process.env.GEMINI_API_KEY = "leak-me";
    process.env.AWS_SECRET_ACCESS_KEY = "leak-me";
    process.env.MY_CUSTOM_TOKEN = "leak-me";
    process.env.SAFE_FLOOR_MARKER = "present";

    const check = evaluateCase(
      {
        id: "env-scrub",
        kind: "command_exit_zero",
        cmd: [
          process.execPath,
          "-e",
          "if (process.env.GEMINI_API_KEY || process.env.AWS_SECRET_ACCESS_KEY || process.env.MY_CUSTOM_TOKEN) process.exit(2); if (process.env.SAFE_FLOOR_MARKER !== 'present') process.exit(3);",
        ],
      },
      workdir,
    );
    assert.equal(check.pass, true, check.detail);
  } finally {
    for (const [k, v] of Object.entries(savedKeys)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
    rmSync(workdir, { recursive: true, force: true });
  }
});

test("JDR1-B01: cmd.exe metacharacters rejected, expanded secret scrubbing, BOM stripping, remapSkillModePath, spec.exe remap, and --workdir slug discovery", () => {
  // 1. hasUnsafeCmdBatchChars rejects all dangerous cmd.exe metacharacters.
  for (const bad of ["a&b", "a|b", "a<b", "a>b", "a^b", "a%VAR%b", "a!VAR!b", 'a"b', "a\nb", "a\rb", "a\0b"]) {
    assert.equal(hasUnsafeCmdBatchChars(bad), true, `expected unsafe for ${JSON.stringify(bad)}`);
  }
  assert.equal(hasUnsafeCmdBatchChars("safe/path/arg_1=2.txt"), false);

  // 2. Expanded secret env var scrubbing.
  const scrubbed = scrubSecretEnvVars({
    KEEP_ME: "yes",
    MY_SECRET_KEY: "no",
    SIGNING_PRIVATE_KEY: "no",
    STORAGE_ACCESS_KEY: "no",
    SERVICE_CREDENTIALS: "no",
    APP_AUTHTOKEN: "no",
    DATABASE_URL: "no",
    REDIS_URL: "no",
  });
  assert.deepEqual(scrubbed, { KEEP_ME: "yes" });

  const base = mkdtempSync(join(tmpdir(), "wc-floors-jdr1b01-"));
  const workdir = join(base, "work");
  const outside = join(base, "outside");
  mkdirSync(join(workdir, "scripts"), { recursive: true });
  mkdirSync(outside, { recursive: true });
  try {
    // 3. BOM stripping in json_key_equals, regex_absent, and runFloorVerification.
    writeFileSync(join(workdir, "SKILL.md"), "\uFEFF---\nname: target-slug\ndescription: demo\n---\n");
    writeFileSync(join(workdir, "bom.json"), "\uFEFF" + JSON.stringify({ ok: true }));
    writeFileSync(join(workdir, "bom.txt"), "\uFEFFclean content");
    writeFileSync(join(workdir, "target-only.txt"), "present");
    const evalsBom = join(workdir, "evals-bom.json");
    writeFileSync(
      evalsBom,
      "\uFEFF" +
        JSON.stringify({
          schema_version: "1.0",
          cases: [
            { id: "bom-json", kind: "json_key_equals", target: "bom.json", pattern: "ok", expected: true },
            { id: "bom-re", kind: "regex_absent", target: "bom.txt", pattern: "FORBIDDEN" },
            { id: "remap-target", kind: "file_exists", target: "./skills\\target-slug/target-only.txt" },
          ],
        }),
    );
    const bomRun = runFloorVerification({ workdir, evalsPath: evalsBom });
    assert.equal(bomRun.ok, true, JSON.stringify(bomRun.results));

    // 4. remapSkillModePath rejects traversal segments before probing outside workdir.
    writeFileSync(join(outside, "escape.txt"), "nope");
    assert.equal(
      remapSkillModePath(workdir, "target-slug", "skills/target-slug/../../outside/escape.txt"),
      "skills/target-slug/../../outside/escape.txt",
    );
    assert.equal(
      remapSkillModePath(workdir, "target-slug", "./skills\\target-slug/target-only.txt"),
      "target-only.txt",
    );

    // 5. CLI --workdir discovers target directory slug instead of forcing defaults.slug.
    const hostSkill = join(base, "default-slug");
    const kernelDir = join(hostSkill, "scripts", "_kernel");
    mkdirSync(kernelDir, { recursive: true });
    copyFileSync(resolve("templates/verify-floors.mjs"), join(kernelDir, "verify-floors.mjs"));
    writeFileSync(join(hostSkill, "plugin.json"), JSON.stringify({ name: "default-slug" }));
    const cliRun = spawnSync(
      process.execPath,
      [join(kernelDir, "verify-floors.mjs"), "--workdir", workdir, "--evals", evalsBom, "--json"],
      { encoding: "utf8" },
    );
    assert.equal(cliRun.status, 0, `${cliRun.stdout}\n${cliRun.stderr}`);
    assert.equal(JSON.parse(cliRun.stdout).ok, true);

    // 6. Windows .cmd metacharacter rejection & spec.exe remapping.
    if (process.platform === "win32") {
      writeFileSync(join(workdir, "scripts", "ok.cmd"), "@echo off\r\nexit /b 0\r\n");
      const badCmd = evaluateCase(
        { id: "cmd-meta", kind: "command_exit_zero", cmd: ["scripts\\ok.cmd", "a&echo pwn"] },
        workdir,
      );
      assert.equal(badCmd.pass, false);
      assert.ok(badCmd.detail.includes("unsafe cmd.exe metacharacter"), badCmd.detail);

      const badPercent = evaluateCase(
        { id: "cmd-pct", kind: "command_exit_zero", cmd: ["scripts\\ok.cmd", "%PATH%"] },
        workdir,
      );
      assert.equal(badPercent.pass, false);
      assert.ok(badPercent.detail.includes("unsafe cmd.exe metacharacter"), badPercent.detail);

      // spec.exe remapped in flattened skill-mode.
      const remappedExeRes = evaluateCase(
        { id: "exe-remap", kind: "command_exit_zero", cmd: ["skills/target-slug/scripts/ok.cmd", "safe_arg=1"] },
        workdir,
      );
      assert.equal(remappedExeRes.pass, true, remappedExeRes.detail);

      // Bare .cmd sitting only in workdir (not on PATH) fails closed.
      writeFileSync(join(workdir, "local_only.cmd"), "@echo off\r\nexit /b 0\r\n");
      const savedPath = process.env.PATH;
      process.env.PATH = "";
      try {
        const bareMissing = evaluateCase(
          { id: "bare-cmd-missing", kind: "command_exit_zero", cmd: ["local_only.cmd"] },
          workdir,
        );
        assert.equal(bareMissing.pass, false);
        assert.ok(bareMissing.detail.includes("not found on PATH"), bareMissing.detail);
      } finally {
        process.env.PATH = savedPath;
      }
    }
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});
