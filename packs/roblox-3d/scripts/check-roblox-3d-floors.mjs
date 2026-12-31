#!/usr/bin/env node
/**
 * check-roblox-3d-floors.mjs — Zero-dependency deterministic Roblox 3D & Rig checker.
 * Validates Luau hygiene, PrimaryPart setup, Glass/Neon occlusion, .rbxmx Pose/Motor6D
 * parity, and blueprint JSON stud scale / emissive role floors.
 *
 * Usage:
 *   node check-roblox-3d-floors.mjs <file-or-dir> [--json]
 *
 * Exit codes:
 *   0 — Pass (no findings)
 *   1 — Findings detected
 *   2 — Usage error or missing target
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { basename, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const STUD_METERS = 0.28;
const STUD_TOLERANCE = 0.005;
const SKIP_DIRS = new Set([".git", "node_modules", "target"]);
const SUPPORTED_EXT_RE = /\.(luau|lua|rbxmx|json)$/i;

function lineOfIndex(text, index) {
  let line = 1;
  for (let i = 0; i < index && i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) line += 1;
  }
  return line;
}

/**
 * Replaces Luau single-line and block comments with spaces while preserving
 * newlines so line numbers remain exact and string literals stay intact.
 */
function stripLuauComments(content) {
  let out = "";
  let i = 0;
  const len = content.length;
  while (i < len) {
    const ch = content[i];
    const next = content[i + 1];

    // Quoted strings ("..." or '...')
    if (ch === '"' || ch === "'") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < len) {
        const sc = content[i];
        out += sc;
        i += 1;
        if (sc === "\\" && i < len) {
          out += content[i];
          i += 1;
          continue;
        }
        if (sc === quote) break;
      }
      continue;
    }

    // Comments (-- or --[[ ... ]])
    if (ch === "-" && next === "-") {
      if (content.startsWith("--[[", i)) {
        const end = content.indexOf("]]", i + 4);
        const stop = end === -1 ? len : end + 2;
        for (let k = i; k < stop; k += 1) {
          out += content[k] === "\n" ? "\n" : " ";
        }
        i = stop;
      } else {
        const end = content.indexOf("\n", i + 2);
        const stop = end === -1 ? len : end;
        for (let k = i; k < stop; k += 1) {
          out += " ";
        }
        i = stop;
      }
      continue;
    }

    out += ch;
    i += 1;
  }
  return out;
}

export function checkLuauFile(rel, content) {
  const findings = [];
  const code = stripLuauComments(content);
  const lines = code.split(/\r?\n/);

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (/(?<![.\w:])(?:wait|spawn|delay)\s*\(/.test(line)) {
      findings.push({
        rule_id: "RBX3D-DEPRECATED-GLOBAL",
        file: rel,
        line: i + 1,
        message: "Use task.wait / task.spawn / task.delay instead of deprecated global scheduler.",
      });
    }
  }

  const loopMatch = /\bwhile\s+true\s+do\b/.exec(code);
  if (
    loopMatch &&
    !/\btask\.wait\s*\(|\bbreak\b|Heartbeat\s*:\s*Wait|RenderStepped\s*:\s*Wait/.test(code)
  ) {
    findings.push({
      rule_id: "RBX3D-UNYIELDED-LOOP",
      file: rel,
      line: lineOfIndex(code, loopMatch.index),
      message: "Contains `while true do` without `task.wait()` or `break`.",
    });
  }

  const modelMatch = /Instance\.new\s*\(\s*["']Model["']\s*\)/.exec(code);
  if (modelMatch && !/\.PrimaryPart\s*=/.test(code)) {
    findings.push({
      rule_id: "RBX3D-MISSING-PRIMARYPART",
      file: rel,
      line: lineOfIndex(code, modelMatch.index),
      message: 'Creates Instance.new("Model") without assigning .PrimaryPart in the same file.',
    });
  }

  const hasGlass = /\bMaterial\.Glass\b/.test(code);
  const hasNeon = /\bMaterial\.Neon\b/.test(code);
  if (hasGlass && hasNeon && !/\bSmoothPlastic\b/.test(content)) {
    const neonMatch = /\bMaterial\.Neon\b/.exec(code);
    findings.push({
      rule_id: "RBX3D-GLASS-NEON-OCCLUSION",
      file: rel,
      line: neonMatch ? lineOfIndex(code, neonMatch.index) : 1,
      message:
        "Sets both Material.Glass and Material.Neon without a SmoothPlastic override or note.",
    });
  }

  return findings;
}

function decodeXmlEntities(value) {
  return value
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&amp;/g, "&");
}

function extractStringProp(propsXml, propName) {
  const re = new RegExp(`<string\\s+name=["']${propName}["']\\s*>([^<]*)</string>`, "i");
  const match = re.exec(propsXml);
  return match ? decodeXmlEntities(match[1].trim()) : null;
}

function extractRefOrStringProp(propsXml, propName) {
  const re = new RegExp(
    `<(?:Ref|string)\\s+name=["']${propName}["']\\s*>([^<]*)</(?:Ref|string)>`,
    "i",
  );
  const match = re.exec(propsXml);
  return match ? decodeXmlEntities(match[1].trim()) : null;
}

export function checkRbxmxFile(rel, content) {
  const findings = [];
  const itemRe = /<Item\b([^>]*)>\s*<Properties>([\s\S]*?)<\/Properties>/gi;

  const referentToName = new Map();
  const motorItems = [];
  const poseItems = [];

  let match;
  while ((match = itemRe.exec(content)) !== null) {
    const attrs = match[1];
    const propsXml = match[2];
    const classMatch = /\bclass=["']([^"']+)["']/i.exec(attrs);
    const refMatch = /\breferent=["']([^"']+)["']/i.exec(attrs);
    const className = classMatch ? classMatch[1] : "";
    const referent = refMatch ? refMatch[1] : null;
    const itemName = extractStringProp(propsXml, "Name");

    if (referent && itemName) {
      referentToName.set(referent, itemName);
    }

    if (className === "Motor6D") {
      motorItems.push({
        name: itemName,
        part1Raw: extractRefOrStringProp(propsXml, "Part1"),
      });
    } else if (className === "Pose" && itemName) {
      poseItems.push({
        name: itemName,
        line: lineOfIndex(content, match.index),
      });
    }
  }

  const pivotBones = new Set();
  for (const motor of motorItems) {
    if (motor.name && motor.name.startsWith("Pivot_")) {
      const bone = motor.name.slice("Pivot_".length);
      if (bone) pivotBones.add(bone);
    }
    if (motor.part1Raw) {
      const resolved = referentToName.get(motor.part1Raw) ?? motor.part1Raw;
      if (resolved.startsWith("Pivot_")) {
        const bone = resolved.slice("Pivot_".length);
        if (bone) pivotBones.add(bone);
      }
    }
  }

  for (const pose of poseItems) {
    if (!pose.name.startsWith("Pivot_") && pivotBones.has(pose.name)) {
      findings.push({
        rule_id: "RBX3D-POSE-MOTOR-MISMATCH",
        file: rel,
        line: pose.line,
        message: `Pose "${pose.name}" mismatches Motor6D target "Pivot_${pose.name}" (Pose.Name must equal Motor6D.Part1.Name).`,
      });
    }
  }

  return findings;
}

export function checkBlueprintJson(rel, content) {
  let data;
  try {
    data = JSON.parse(content);
  } catch {
    return [];
  }

  if (data === null || typeof data !== "object" || Array.isArray(data)) {
    return [];
  }

  const hasRoles = Object.prototype.hasOwnProperty.call(data, "roles");
  const hasScale = Object.prototype.hasOwnProperty.call(data, "meters_per_stud");
  if (!hasRoles && !hasScale) {
    return [];
  }

  const findings = [];

  if (typeof data.meters_per_stud === "number") {
    if (!Number.isFinite(data.meters_per_stud) || Math.abs(data.meters_per_stud - STUD_METERS) > STUD_TOLERANCE) {
      findings.push({
        rule_id: "RBX3D-STUD-SCALE",
        file: rel,
        line: 1,
        message: `meters_per_stud=${data.meters_per_stud} deviates from 0.28 m/stud (+/- ${STUD_TOLERANCE}).`,
      });
    }
  }

  if (hasRoles && data.allow_multi_emissive !== true) {
    const entries = Array.isArray(data.roles)
      ? data.roles.map((role, idx) => ({ key: role?.name ?? String(idx), role }))
      : data.roles !== null && typeof data.roles === "object"
        ? Object.entries(data.roles).map(([key, role]) => ({ key, role }))
        : [];

    const emissiveRoles = entries
      .filter(({ role }) => role !== null && typeof role === "object" && (role.emissive === true || role.material === "Neon"))
      .map(({ key }) => key);

    if (emissiveRoles.length > 1) {
      findings.push({
        rule_id: "RBX3D-MULTI-GLOW",
        file: rel,
        line: 1,
        message: `Blueprint defines ${emissiveRoles.length} emissive/Neon roles (${emissiveRoles.join(", ")}); set allow_multi_emissive: true to opt in.`,
      });
    }
  }

  return findings;
}

export function checkFile(rel, content) {
  if (/\.(luau|lua)$/i.test(rel)) return checkLuauFile(rel, content);
  if (/\.rbxmx$/i.test(rel)) return checkRbxmxFile(rel, content);
  if (/\.json$/i.test(rel)) return checkBlueprintJson(rel, content);
  return [];
}

function collectSupportedFiles(root, dir = root, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (SKIP_DIRS.has(entry.name)) continue;
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      collectSupportedFiles(root, full, out);
    } else if (entry.isFile() && SUPPORTED_EXT_RE.test(entry.name)) {
      out.push({ full, rel: relative(root, full).replace(/\\/g, "/") });
    }
  }
  return out;
}

export function checkTarget(targetPath) {
  const abs = resolve(targetPath);
  const st = statSync(abs);
  const files = st.isDirectory()
    ? collectSupportedFiles(abs)
    : st.isFile()
      ? [{ full: abs, rel: basename(abs) }]
      : [];

  const findings = [];
  for (const f of files) {
    const text = readFileSync(f.full, "utf8");
    findings.push(...checkFile(f.rel, text));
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
  let asJson = false;
  const positional = [];

  for (const arg of args) {
    if (arg === "--json") {
      asJson = true;
    } else if (arg.startsWith("-")) {
      process.stderr.write(`Usage: node check-roblox-3d-floors.mjs <file-or-dir> [--json]\n`);
      process.exit(2);
    } else {
      positional.push(arg);
    }
  }

  if (positional.length !== 1) {
    process.stderr.write(`Usage: node check-roblox-3d-floors.mjs <file-or-dir> [--json]\n`);
    process.exit(2);
  }

  const target = positional[0];
  if (!existsSync(target)) {
    process.stderr.write(`Error: target does not exist: ${target}\n`);
    process.exit(2);
  }

  const result = checkTarget(target);
  if (asJson) {
    process.stdout.write(JSON.stringify(result, null, 2) + "\n");
  } else {
    process.stdout.write(
      `Roblox 3D Floors: ${result.ok ? "PASS" : "FAIL"} (${result.files_checked} files, ${result.findings.length} findings)\n`,
    );
    for (const f of result.findings) {
      process.stdout.write(`  [${f.rule_id}] ${f.file}:${f.line} — ${f.message}\n`);
    }
  }
  process.exit(result.ok ? 0 : 1);
}
