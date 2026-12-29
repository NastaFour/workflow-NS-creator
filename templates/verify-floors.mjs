#!/usr/bin/env node
/**
 * verify-floors.mjs — Zero-dependency deterministic floor evaluator.
 * Executes evals/evals.json assertions against a target workspace directory.
 *
 * Usage:
 *   node verify-floors.mjs [--workdir <dir>] [--evals <path>] [--config <path>] [--json]
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

function findDefaults() {
  const scriptDir = dirname(fileURLToPath(import.meta.url));
  const skillDir = resolve(scriptDir, "..", "..");
  const bundleRoot = resolve(skillDir, "..", "..");
  const skillEvals = join(skillDir, "evals", "evals.json");
  const bundleEvals = join(bundleRoot, "evals", "evals.json");
  if (existsSync(skillEvals)) {
    return {
      bundleRoot: skillDir,
      evalsPath: skillEvals,
      configPath: join(skillDir, "config.default.json"),
    };
  }
  return {
    bundleRoot,
    evalsPath: bundleEvals,
    configPath: join(skillDir, "config.default.json"),
  };
}

export function resolveConfinedTarget(workdir, target) {
  if (typeof target !== "string" || !target.trim()) {
    throw new Error("invalid target: empty or missing");
  }
  if (target.includes("\0")) {
    throw new Error("invalid target: NUL byte");
  }
  const trimmed = target.trim();
  if (
    target.startsWith("/") ||
    target.startsWith("\\") ||
    trimmed.startsWith("/") ||
    trimmed.startsWith("\\")
  ) {
    throw new Error(`invalid target: absolute path rejected (${target})`);
  }
  if (target.includes(":")) {
    throw new Error(`invalid target: drive or stream colon rejected (${target})`);
  }
  if (target.split(/[/\\]+/).includes("..")) {
    throw new Error(`invalid target: path traversal rejected (${target})`);
  }
  const parts = target.split(/[/\\]+/).filter((p) => p.length > 0 && p !== ".");
  if (parts.length === 0) {
    throw new Error(`invalid target path (escapes workdir): ${target}`);
  }
  const resolvedWorkdir = resolve(workdir);
  const candidate = resolve(resolvedWorkdir, target);
  const rel = relative(resolvedWorkdir, candidate);
  if (!rel || rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
    throw new Error(`invalid target: escapes workdir (${target})`);
  }
  if (existsSync(candidate) && existsSync(resolvedWorkdir)) {
    const realWorkdir = realpathSync(resolvedWorkdir);
    const realCandidate = realpathSync(candidate);
    const realRel = relative(realWorkdir, realCandidate);
    if (!realRel || realRel === ".." || realRel.startsWith(`..${sep}`) || isAbsolute(realRel)) {
      throw new Error(`invalid target: symlink escapes workdir (${target})`);
    }
  }
  return candidate;
}

function getByDotPath(obj, dotPath) {
  const parts = String(dotPath ?? "").split(".").filter(Boolean);
  let cur = obj;
  for (const part of parts) {
    if (cur === null || typeof cur !== "object" || !(part in cur)) {
      return { found: false, value: undefined };
    }
    cur = cur[part];
  }
  return { found: true, value: cur };
}

function parseCommandSpec(cmd) {
  if (Array.isArray(cmd) && cmd.length > 0 && cmd.every((x) => typeof x === "string")) {
    return { exe: cmd[0], args: cmd.slice(1) };
  }
  if (typeof cmd === "string" && cmd.trim()) {
    const parts = cmd.match(/(?:[^\s"]+|"[^"]*")+/g) ?? [];
    if (parts.length === 0) return null;
    const cleaned = parts.map((p) => (p.startsWith('"') && p.endsWith('"') ? p.slice(1, -1) : p));
    return { exe: cleaned[0], args: cleaned.slice(1) };
  }
  return null;
}

export function evaluateCase(evalCase, workdir) {
  const id = evalCase.id ?? "unnamed";
  const kind = evalCase.kind;
  const timeoutMs = (Number(evalCase.timeout_secs) > 0 ? Number(evalCase.timeout_secs) : 30) * 1000;

  if (kind === "file_exists" || kind === "json_key_equals" || kind === "regex_absent") {
    let targetPath;
    try {
      targetPath = resolveConfinedTarget(workdir, evalCase.target);
    } catch (err) {
      return { id, kind, pass: false, detail: err instanceof Error ? err.message : String(err) };
    }

    if (kind === "file_exists") {
      const pass = existsSync(targetPath);
      return { id, kind, pass, detail: pass ? "exists" : `missing: ${evalCase.target}` };
    }

    if (kind === "json_key_equals") {
      if (!existsSync(targetPath)) {
        return { id, kind, pass: false, detail: `missing: ${evalCase.target}` };
      }
      const parsed = JSON.parse(readFileSync(targetPath, "utf8"));
      const lookup = getByDotPath(parsed, evalCase.pattern);
      const pass = lookup.found && JSON.stringify(lookup.value) === JSON.stringify(evalCase.expected);
      return {
        id,
        kind,
        pass,
        detail: pass ? "matched" : `value mismatch at ${evalCase.pattern}`,
      };
    }

    if (!existsSync(targetPath)) {
      return { id, kind, pass: false, detail: `missing: ${evalCase.target}` };
    }
    const text = readFileSync(targetPath, "utf8");
    const re = new RegExp(String(evalCase.pattern ?? ""), "m");
    const matched = re.test(text);
    return { id, kind, pass: !matched, detail: matched ? `forbidden pattern matched: ${evalCase.pattern}` : "absent" };
  }

  if (kind === "command_exit_zero") {
    const spec = parseCommandSpec(evalCase.cmd);
    if (!spec) {
      return { id, kind, pass: false, detail: "invalid or empty cmd" };
    }
    const res = spawnSync(spec.exe, spec.args, {
      cwd: workdir,
      encoding: "utf8",
      timeout: timeoutMs,
      shell: false,
      windowsHide: true,
    });
    const pass = !res.error && res.status === 0;
    return {
      id,
      kind,
      pass,
      detail: pass ? "exit 0" : res.error ? res.error.message : `exit ${res.status}`,
    };
  }

  return { id, kind, pass: false, detail: `unsupported assertion kind: ${kind}` };
}

export function runFloorVerification({ workdir, evalsPath, configPath }) {
  const effectiveWorkdir = resolve(workdir);
  if (!existsSync(evalsPath)) {
    throw new Error(`evals file not found: ${evalsPath}`);
  }
  const spec = JSON.parse(readFileSync(evalsPath, "utf8"));
  const cases = Array.isArray(spec.cases) ? [...spec.cases] : [];

  if (configPath && existsSync(configPath)) {
    const cfg = JSON.parse(readFileSync(configPath, "utf8"));
    if (cfg.verify_cmd) {
      cases.push({
        id: "config_verify_cmd",
        kind: "command_exit_zero",
        cmd: cfg.verify_cmd,
        timeout_secs: 60,
      });
    }
  }

  const results = cases.map((c) => evaluateCase(c, effectiveWorkdir));
  const passed = results.filter((r) => r.pass).length;
  const total = results.length;
  return {
    passed,
    total,
    pass_rate: total === 0 ? 1 : passed / total,
    ok: passed === total,
    results,
  };
}

function parseArgs(argv) {
  const opts = { json: false };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--workdir") opts.workdir = argv[++i];
    else if (a === "--evals") opts.evals = argv[++i];
    else if (a === "--config") opts.config = argv[++i];
    else if (a === "--json") opts.json = true;
    else if (a === "--help" || a === "-h") opts.help = true;
    else throw new Error(`Unknown argument: ${a}`);
  }
  return opts;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url));
if (isMain) {
  try {
    const opts = parseArgs(process.argv.slice(2));
    if (opts.help) {
      process.stdout.write(
        "Usage: node verify-floors.mjs [--workdir <dir>] [--evals <path>] [--config <path>] [--json]\n",
      );
      process.exit(0);
    }
    const defaults = findDefaults();
    const summary = runFloorVerification({
      workdir: opts.workdir ?? defaults.bundleRoot,
      evalsPath: opts.evals ?? defaults.evalsPath,
      configPath: opts.config ?? defaults.configPath,
    });
    if (opts.json) {
      process.stdout.write(JSON.stringify(summary, null, 2) + "\n");
    } else {
      process.stdout.write(`Floors: ${summary.passed}/${summary.total} passed\n`);
      for (const r of summary.results) {
        if (!r.pass) process.stdout.write(`FAIL [${r.id}] ${r.detail}\n`);
      }
    }
    process.exit(summary.ok ? 0 : 1);
  } catch (err) {
    process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
    process.exit(1);
  }
}
