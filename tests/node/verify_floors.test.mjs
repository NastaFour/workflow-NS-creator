import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { runFloorVerification } from "../../templates/verify-floors.mjs";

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
