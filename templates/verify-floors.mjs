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
import { existsSync, readFileSync, realpathSync, statSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const WINDOWS_RESERVED_SLUGS = new Set([
  "con", "prn", "aux", "nul",
  "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
  "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
]);
const SECRET_ENV_EXACT = new Set([
  "GEMINI_API_KEY",
  "OPENAI_API_KEY",
  "ANTHROPIC_API_KEY",
  "GITHUB_TOKEN",
  "GH_TOKEN",
  "GOOGLE_APPLICATION_CREDENTIALS",
  "DATABASE_URL",
  "REDIS_URL",
]);
const SECRET_ENV_PREFIXES = ["AWS_", "AZURE_", "GCP_"];
const SECRET_ENV_SUFFIXES = [
  "_API_KEY",
  "_SECRET",
  "_SECRET_KEY",
  "_PRIVATE_KEY",
  "_ACCESS_KEY",
  "_CREDENTIALS",
  "_AUTHTOKEN",
  "_TOKEN",
  "_PASSWORD",
];

function stripBom(text) {
  return String(text).replace(/^\uFEFF/, "");
}

function isValidSlug(slug) {
  return (
    typeof slug === "string" &&
    slug.length >= 1 &&
    slug.length <= 64 &&
    SLUG_RE.test(slug) &&
    !WINDOWS_RESERVED_SLUGS.has(slug)
  );
}

function readSkillSlugFromDir(skillDir) {
  if (!skillDir || !existsSync(skillDir)) return null;
  const pluginJsonPath = join(skillDir, "plugin.json");
  if (existsSync(pluginJsonPath)) {
    try {
      const parsed = JSON.parse(stripBom(readFileSync(pluginJsonPath, "utf8")));
      const candidate = typeof parsed.name === "string" ? parsed.name.trim() : "";
      if (isValidSlug(candidate)) return candidate;
    } catch {
      // Fall through to SKILL.md or directory name.
    }
  }
  const skillMdPath = join(skillDir, "SKILL.md");
  if (existsSync(skillMdPath)) {
    try {
      const raw = stripBom(readFileSync(skillMdPath, "utf8"));
      const fm = raw.match(/^---\r?\n([\s\S]*?)\r?\n---/);
      if (fm) {
        const nameMatch = fm[1].match(/^name:\s*["']?([^"'\r\n]+?)["']?\s*$/m);
        const candidate = nameMatch ? nameMatch[1].trim() : "";
        if (isValidSlug(candidate)) return candidate;
      }
    } catch {
      // Fall through to directory name.
    }
  }
  const dirName = basename(resolve(skillDir));
  return isValidSlug(dirName) ? dirName : null;
}

export function scrubSecretEnvVars(env = process.env) {
  const out = {};
  for (const [key, value] of Object.entries(env)) {
    const upper = key.toUpperCase();
    if (SECRET_ENV_EXACT.has(upper)) continue;
    if (SECRET_ENV_PREFIXES.some((p) => upper.startsWith(p))) continue;
    if (SECRET_ENV_SUFFIXES.some((s) => upper.endsWith(s))) continue;
    out[key] = value;
  }
  return out;
}

export function remapSkillModePath(workdir, slug, rawTarget) {
  if (typeof rawTarget !== "string" || !slug || !isValidSlug(slug)) return rawTarget;
  const resolvedWorkdir = resolve(workdir);
  // Only remap in flattened skill-mode (SKILL.md at workdir root and no skills/<slug>/ dir).
  if (!existsSync(join(resolvedWorkdir, "SKILL.md")) || existsSync(join(resolvedWorkdir, "skills", slug))) {
    return rawTarget;
  }
  const normalized = rawTarget.replace(/\\/g, "/").replace(/^(?:\.\/)+/, "");
  const prefix = `skills/${slug}/`;
  if (!normalized.startsWith(prefix)) return rawTarget;
  const stripped = normalized.slice(prefix.length);
  if (!stripped) return rawTarget;
  // Reject traversal or unsafe segments before probing the filesystem.
  if (
    normalized.split("/").includes("..") ||
    stripped.split("/").includes("..") ||
    stripped.startsWith("/") ||
    stripped.includes(":") ||
    stripped.includes("\0")
  ) {
    return rawTarget;
  }
  let confinedRaw;
  let confinedStripped;
  try {
    confinedRaw = resolveConfinedTarget(resolvedWorkdir, normalized);
    confinedStripped = resolveConfinedTarget(resolvedWorkdir, stripped);
  } catch {
    return rawTarget;
  }
  if (!existsSync(confinedRaw) && existsSync(confinedStripped)) {
    return stripped;
  }
  return rawTarget;
}

function hasPathSeparator(p) {
  return p.includes("/") || p.includes("\\");
}

function isRegularFile(p) {
  try {
    return statSync(p).isFile();
  } catch {
    return false;
  }
}

export function hasUnsafeCmdBatchChars(s) {
  return /[\0\r\n"%!&|<>^]/.test(String(s));
}

function resolveWindowsBatchPath(exe, workdir, env) {
  if (process.platform !== "win32") return null;
  const lower = exe.toLowerCase();
  const pathKey = Object.keys(env).find((k) => k.toUpperCase() === "PATH");
  const pathEnv = pathKey ? String(env[pathKey] ?? "") : "";
  const pathDirs = pathEnv
    .split(";")
    .map((dir) => dir.trim().replace(/^"(.*)"$/, "$1").trim())
    .filter(Boolean);

  if (lower.endsWith(".cmd") || lower.endsWith(".bat")) {
    if (hasPathSeparator(exe) || exe.includes(":")) {
      if (exe.includes(":") && !isAbsolute(exe)) {
        throw new Error(`drive-relative batch target rejected: ${exe}`);
      }
      return resolve(workdir, exe);
    }
    for (const dir of pathDirs) {
      const candidate = join(dir, exe);
      if (isRegularFile(candidate)) return candidate;
    }
    throw new Error(`bare batch command not found on PATH: ${exe}`);
  }
  if (lower.endsWith(".exe") || lower.endsWith(".com")) {
    return null;
  }
  const exts = [".exe", ".com", ".cmd", ".bat"];
  const findFirstInDir = (dir) => {
    for (const ext of exts) {
      const candidate = join(dir, exe + ext);
      if (isRegularFile(candidate)) {
        return { ext, path: candidate };
      }
    }
    return null;
  };
  if (hasPathSeparator(exe)) {
    const base = resolve(workdir, exe);
    for (const ext of exts) {
      if (isRegularFile(base + ext)) {
        return ext === ".cmd" || ext === ".bat" ? base + ext : null;
      }
    }
    return null;
  }
  for (const dir of pathDirs) {
    const hit = findFirstInDir(dir);
    if (hit) {
      return hit.ext === ".cmd" || hit.ext === ".bat" ? hit.path : null;
    }
  }
  return null;
}

function quoteCmdBatchToken(arg) {
  const s = String(arg);
  if (hasUnsafeCmdBatchChars(s)) {
    throw new Error("unsafe cmd.exe metacharacter in batch invocation");
  }
  return `"${s.replace(/\\+$/, (m) => m + m)}"`;
}

function buildSpawnInvocation(exe, args, workdir, env) {
  const batchTarget = resolveWindowsBatchPath(exe, workdir, env);
  if (!batchTarget) {
    return { exe, args, windowsVerbatimArguments: false };
  }
  const comspec = env.ComSpec || env.COMSPEC || process.env.ComSpec || "cmd.exe";
  const line = [quoteCmdBatchToken(batchTarget), ...args.map(quoteCmdBatchToken)].join(" ");
  return {
    exe: comspec,
    args: ["/d", "/v:off", "/s", "/c", `"${line}"`],
    windowsVerbatimArguments: true,
  };
}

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
      slug: readSkillSlugFromDir(skillDir),
    };
  }
  return {
    bundleRoot,
    evalsPath: bundleEvals,
    configPath: join(skillDir, "config.default.json"),
    slug: readSkillSlugFromDir(bundleRoot) ?? readSkillSlugFromDir(skillDir),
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

export function evaluateCase(evalCase, workdir, options = {}) {
  const id = evalCase.id ?? "unnamed";
  const kind = evalCase.kind;
  const timeoutMs = (Number(evalCase.timeout_secs) > 0 ? Number(evalCase.timeout_secs) : 30) * 1000;
  const slug = options.slug ?? readSkillSlugFromDir(workdir);

  if (kind === "file_exists" || kind === "json_key_equals" || kind === "regex_absent") {
    let targetPath;
    try {
      const effectiveTarget = remapSkillModePath(workdir, slug, evalCase.target);
      targetPath = resolveConfinedTarget(workdir, effectiveTarget);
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
      let parsed;
      try {
        parsed = JSON.parse(stripBom(readFileSync(targetPath, "utf8")));
      } catch (err) {
        return {
          id,
          kind,
          pass: false,
          detail: `invalid json: ${err instanceof Error ? err.message : String(err)}`,
        };
      }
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
    const text = stripBom(readFileSync(targetPath, "utf8"));
    let re;
    try {
      re = new RegExp(String(evalCase.pattern ?? ""), "m");
    } catch (err) {
      return {
        id,
        kind,
        pass: false,
        detail: `invalid regex: ${err instanceof Error ? err.message : String(err)}`,
      };
    }
    const matched = re.test(text);
    return { id, kind, pass: !matched, detail: matched ? `forbidden pattern matched: ${evalCase.pattern}` : "absent" };
  }

  if (kind === "command_exit_zero") {
    const spec = parseCommandSpec(evalCase.cmd);
    if (!spec) {
      return { id, kind, pass: false, detail: "invalid or empty cmd" };
    }
    let remappedExe = remapSkillModePath(workdir, slug, spec.exe);
    if (remappedExe !== spec.exe) {
      try {
        resolveConfinedTarget(workdir, remappedExe);
      } catch (err) {
        return { id, kind, pass: false, detail: err instanceof Error ? err.message : String(err) };
      }
      if (!hasPathSeparator(remappedExe)) {
        remappedExe = `./${remappedExe}`;
      }
    }
    const remappedArgs = [];
    for (const arg of spec.args) {
      if (typeof arg === "string" && !arg.startsWith("-")) {
        const remapped = remapSkillModePath(workdir, slug, arg);
        if (remapped !== arg) {
          try {
            resolveConfinedTarget(workdir, remapped);
          } catch (err) {
            return { id, kind, pass: false, detail: err instanceof Error ? err.message : String(err) };
          }
        }
        remappedArgs.push(remapped);
      } else {
        remappedArgs.push(arg);
      }
    }
    const cleanEnv = scrubSecretEnvVars(process.env);
    if (process.platform === "win32") {
      cleanEnv.NoDefaultCurrentDirectoryInExePath = "1";
    }
    let invocation;
    try {
      invocation = buildSpawnInvocation(remappedExe, remappedArgs, workdir, cleanEnv);
    } catch (err) {
      return { id, kind, pass: false, detail: err instanceof Error ? err.message : String(err) };
    }
    const res = spawnSync(invocation.exe, invocation.args, {
      cwd: workdir,
      env: cleanEnv,
      encoding: "utf8",
      timeout: timeoutMs,
      shell: false,
      windowsHide: true,
      windowsVerbatimArguments: invocation.windowsVerbatimArguments,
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

export function runFloorVerification({ workdir, evalsPath, configPath, slug }) {
  const effectiveWorkdir = resolve(workdir);
  if (!existsSync(evalsPath)) {
    throw new Error(`evals file not found: ${evalsPath}`);
  }
  const spec = JSON.parse(stripBom(readFileSync(evalsPath, "utf8")));
  const cases = Array.isArray(spec.cases) ? [...spec.cases] : [];

  if (configPath && existsSync(configPath)) {
    const cfg = JSON.parse(stripBom(readFileSync(configPath, "utf8")));
    if (cfg.verify_cmd) {
      cases.push({
        id: "config_verify_cmd",
        kind: "command_exit_zero",
        cmd: cfg.verify_cmd,
        timeout_secs: 60,
      });
    }
  }

  const effectiveSlug = slug ?? readSkillSlugFromDir(effectiveWorkdir);
  const results = cases.map((c) => evaluateCase(c, effectiveWorkdir, { slug: effectiveSlug }));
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
      slug: opts.workdir ? undefined : defaults.slug,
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
