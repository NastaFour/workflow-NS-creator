#!/usr/bin/env node
/**
 * check-luau-floors.mjs — Zero-dependency deterministic Roblox VFX Luau checker.
 * Validates cleanup, task.* scheduling, loop yielding, and path hygiene.
 *
 * Usage:
 *   node check-luau-floors.mjs [--workdir <dir>] [--json]
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

function collectLuauFiles(root, dir = root, out = []) {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === ".git" || entry.name === "node_modules" || entry.name === "target") continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      collectLuauFiles(root, full, out);
    } else if (entry.isFile() && /\.(luau|lua)$/i.test(entry.name)) {
      out.push({ full, rel: relative(root, full).replace(/\\/g, "/") });
    }
  }
  return out;
}

function hasHostPath(text) {
  return /[A-Za-z]:[\\/]Users[\\/]/i.test(text) || /(?:^|[\s"'`=])(?:\/Users\/|\/home\/)/.test(text);
}

export function checkLuauFile(rel, content) {
  const findings = [];
  const lines = content.split(/\r?\n/);

  const createsInstances = /Instance\.new\s*\(/.test(content);
  const hasCleanup = /Debris\s*:\s*AddItem|:Destroy\s*\(/.test(content);
  if (createsInstances && !hasCleanup) {
    findings.push({
      rule_id: "LUAU-CLEANUP-MISSING",
      file: rel,
      line: 1,
      message: "Creates instances with Instance.new() without Debris:AddItem or :Destroy() cleanup.",
    });
  }

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    const trimmed = line.trim();
    if (trimmed.startsWith("--")) continue;

    if (/(?<![.\w])(?:wait|spawn|delay)\s*\(/.test(line)) {
      findings.push({
        rule_id: "LUAU-DEPRECATED-GLOBAL",
        file: rel,
        line: i + 1,
        message: "Use task.wait / task.spawn / task.delay instead of deprecated global scheduler.",
      });
    }
  }

  if (/while\s+true\s+do\b/.test(content) && !/task\.wait\s*\(|Heartbeat\s*:\s*Wait|RenderStepped\s*:\s*Wait/.test(content)) {
    findings.push({
      rule_id: "LUAU-UNYIELDED-LOOP",
      file: rel,
      line: 1,
      message: "Contains `while true do` without an explicit task.wait() or frame yield.",
    });
  }

  if (hasHostPath(content)) {
    findings.push({
      rule_id: "LUAU-HOST-PATH",
      file: rel,
      line: 1,
      message: "Contains host-specific absolute user path.",
    });
  }

  return findings;
}

export function checkLuauDirectory(workdir) {
  const root = resolve(workdir);
  const files = collectLuauFiles(root);
  const findings = [];
  for (const f of files) {
    const text = readFileSync(f.full, "utf8");
    findings.push(...checkLuauFile(f.rel, text));
  }
  return {
    ok: findings.length === 0,
    files_checked: files.length,
    findings,
  };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url));
if (isMain) {
  const args = process.argv.slice(2);
  const wdIdx = args.indexOf("--workdir");
  const workdir = wdIdx >= 0 && args[wdIdx + 1] ? args[wdIdx + 1] : ".";
  const asJson = args.includes("--json");
  const result = checkLuauDirectory(workdir);
  if (asJson) {
    process.stdout.write(JSON.stringify(result, null, 2) + "\n");
  } else {
    process.stdout.write(
      `Luau Floors: ${result.ok ? "PASS" : "FAIL"} (${result.files_checked} files, ${result.findings.length} findings)\n`,
    );
    for (const f of result.findings) {
      process.stdout.write(`  [${f.rule_id}] ${f.file}:${f.line} — ${f.message}\n`);
    }
  }
  process.exit(result.ok ? 0 : 1);
}
