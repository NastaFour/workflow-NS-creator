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
const FLOAT_EPSILON = 1e-9;
const SKIP_DIRS = new Set([".git", "node_modules", "target"]);
const SUPPORTED_EXT_RE = /\.(luau|lua|rbxmx|json)$/i;
const ROOT_POSE_NAMES = new Set(["HumanoidRootPart", "RootPart", "Root"]);

function stripBom(text) {
  return String(text).replace(/^\uFEFF/, "");
}

function lineOfIndex(text, index) {
  let line = 1;
  for (let i = 0; i < index && i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) line += 1;
  }
  return line;
}

function matchLongBracketOpen(content, start) {
  if (content[start] !== "[") return -1;
  let eqCount = 0;
  let i = start + 1;
  while (i < content.length && content[i] === "=") {
    eqCount += 1;
    i += 1;
  }
  return i < content.length && content[i] === "[" ? eqCount : -1;
}

function findLongBracketClose(content, startAfterOpen, eqCount) {
  const closeToken = `]${"=".repeat(eqCount)}]`;
  const idx = content.indexOf(closeToken, startAfterOpen);
  return idx === -1 ? content.length : idx + closeToken.length;
}

function blankPreservingNewlines(slice) {
  let masked = "";
  for (let i = 0; i < slice.length; i += 1) {
    masked += slice[i] === "\n" ? "\n" : " ";
  }
  return masked;
}

/**
 * Produces comment-stripped source (`code`, keeping strings intact for
 * Instance.new("Model")) and comment+string-body-stripped source
 * (`codeNoStrings`) while preserving line numbers.
 * Handles single-line comments, leveled `--[=[...]=]` comments, quoted
 * strings, and leveled `[=[...]=]` / `[[...]]` long strings.
 */
function stripLuau(content) {
  let code = "";
  let codeNoStrings = "";
  let i = 0;
  const len = content.length;
  while (i < len) {
    const ch = content[i];
    const next = content[i + 1];

    // Comments (-- or --[=[ ... ]=])
    if (ch === "-" && next === "-") {
      const eqCount = matchLongBracketOpen(content, i + 2);
      let stop;
      if (eqCount >= 0) {
        stop = findLongBracketClose(content, i + 4 + eqCount, eqCount);
      } else {
        const end = content.indexOf("\n", i + 2);
        stop = end === -1 ? len : end;
      }
      const masked = blankPreservingNewlines(content.slice(i, stop));
      code += masked;
      codeNoStrings += masked;
      i = stop;
      continue;
    }

    // Long strings ([[ ... ]] or [=[ ... ]=])
    if (ch === "[") {
      const eqCount = matchLongBracketOpen(content, i);
      if (eqCount >= 0) {
        const openEnd = i + 2 + eqCount;
        const closeEnd = findLongBracketClose(content, openEnd, eqCount);
        const closeLen = closeEnd === len && !content.endsWith(`]${"=".repeat(eqCount)}]`) ? 0 : 2 + eqCount;
        const bodyEnd = closeEnd - closeLen;
        code += content.slice(i, closeEnd);
        codeNoStrings +=
          content.slice(i, openEnd) +
          blankPreservingNewlines(content.slice(openEnd, bodyEnd)) +
          content.slice(bodyEnd, closeEnd);
        i = closeEnd;
        continue;
      }
    }

    // Quoted strings ("..." or '...')
    if (ch === '"' || ch === "'") {
      const quote = ch;
      code += ch;
      codeNoStrings += ch;
      i += 1;
      while (i < len) {
        const sc = content[i];
        code += sc;
        i += 1;
        if (sc === "\\" && i < len) {
          const esc = content[i];
          code += esc;
          codeNoStrings += esc === "\n" ? " \n" : "  ";
          i += 1;
          continue;
        }
        if (sc === quote) {
          codeNoStrings += sc;
          break;
        }
        codeNoStrings += sc === "\n" ? "\n" : " ";
      }
      continue;
    }

    code += ch;
    codeNoStrings += ch;
    i += 1;
  }
  return { code, codeNoStrings };
}

function isInlineIfExpr(code, ifIndex) {
  const before = code.slice(Math.max(0, ifIndex - 32), ifIndex).trimEnd();
  if (!before) return false;
  if (/(?:[=(,\{\+\-\*\/%\^~]|\.\.|[<>]=?|==)$/.test(before)) {
    return true;
  }
  return /\b(?:return|and|or|not)$/.test(before);
}

function findLoopBodyEnd(code, bodyStart) {
  const tokenRe = /\b(?:repeat|until|function|do|if|elseif|then|end)\b/g;
  tokenRe.lastIndex = bodyStart;
  const stack = ["end"];
  const ifModes = [];
  let m;
  while ((m = tokenRe.exec(code)) !== null) {
    const word = m[0];
    if (word === "repeat") {
      stack.push("repeat");
    } else if (word === "until") {
      if (stack.length > 0 && stack[stack.length - 1] === "repeat") {
        stack.pop();
      }
    } else if (word === "function" || word === "do") {
      stack.push("end");
    } else if (word === "if") {
      ifModes.push(isInlineIfExpr(code, m.index) ? "expr" : "stmt");
    } else if (word === "elseif") {
      ifModes.push("elseif");
    } else if (word === "then") {
      const mode = ifModes.length > 0 ? ifModes.pop() : "stmt";
      if (mode === "stmt") {
        stack.push("end");
      }
    } else if (word === "end") {
      if (stack.length > 0 && stack[stack.length - 1] === "end") {
        stack.pop();
        if (stack.length === 0) return m.index;
      }
    }
  }
  return code.length;
}

export function checkLuauFile(rel, content) {
  const findings = [];
  const { code, codeNoStrings } = stripLuau(content);

  const depRe = /(?<![.\w:])(?:wait|spawn|delay)\s*\(/g;
  let dm;
  while ((dm = depRe.exec(codeNoStrings)) !== null) {
    const prefix = codeNoStrings.slice(Math.max(0, dm.index - 20), dm.index);
    if (/\bfunction\s+$/.test(prefix)) continue;
    findings.push({
      rule_id: "RBX3D-DEPRECATED-GLOBAL",
      file: rel,
      line: lineOfIndex(codeNoStrings, dm.index),
      message: "Use task.wait / task.spawn / task.delay instead of deprecated global scheduler.",
    });
  }

  const loopRe = /\bwhile\s+true\s+do\b/g;
  let loopMatch;
  while ((loopMatch = loopRe.exec(codeNoStrings)) !== null) {
    const bodyStart = loopMatch.index + loopMatch[0].length;
    const bodyEnd = findLoopBodyEnd(codeNoStrings, bodyStart);
    const body = codeNoStrings.slice(bodyStart, bodyEnd);
    if (!/\btask\.wait\s*\(|\bbreak\b|Heartbeat\s*:\s*Wait|RenderStepped\s*:\s*Wait/.test(body)) {
      findings.push({
        rule_id: "RBX3D-UNYIELDED-LOOP",
        file: rel,
        line: lineOfIndex(codeNoStrings, loopMatch.index),
        message: "Contains `while true do` without `task.wait()` or `break`.",
      });
    }
  }

  const modelMatch = /Instance\.new\s*\(\s*["']Model["']\s*\)/.exec(code);
  if (modelMatch && !/\.PrimaryPart\s*=/.test(codeNoStrings)) {
    findings.push({
      rule_id: "RBX3D-MISSING-PRIMARYPART",
      file: rel,
      line: lineOfIndex(code, modelMatch.index),
      message: 'Creates Instance.new("Model") without assigning .PrimaryPart in the same file.',
    });
  }

  const hasGlass = /\bMaterial\.Glass\b/.test(codeNoStrings);
  const hasNeon = /\bMaterial\.Neon\b/.test(codeNoStrings);
  if (hasGlass && hasNeon && !/\bSmoothPlastic\b/.test(codeNoStrings)) {
    const neonMatch = /\bMaterial\.Neon\b/.exec(codeNoStrings);
    findings.push({
      rule_id: "RBX3D-GLASS-NEON-OCCLUSION",
      file: rel,
      line: neonMatch ? lineOfIndex(codeNoStrings, neonMatch.index) : 1,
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

function extractXmlText(raw) {
  const trimmed = raw.trim();
  const cdata = /^<!\[CDATA\[([\s\S]*?)\]\]>$/.exec(trimmed);
  if (cdata) return cdata[1].trim();
  return decodeXmlEntities(trimmed);
}

function extractStringProp(propsXml, propName) {
  const re = new RegExp(
    `<string\\s+name=["']${propName}["']\\s*>((?:<!\\[CDATA\\[[\\s\\S]*?\\]\\]>|[^<])*)<\\/string>`,
    "i",
  );
  const match = re.exec(propsXml);
  return match ? extractXmlText(match[1]) : null;
}

function extractRefOrStringProp(propsXml, propName) {
  const re = new RegExp(
    `<(?:Ref|string)\\s+name=["']${propName}["']\\s*>((?:<!\\[CDATA\\[[\\s\\S]*?\\]\\]>|[^<])*)<\\/(?:Ref|string)>`,
    "i",
  );
  const match = re.exec(propsXml);
  return match ? extractXmlText(match[1]) : null;
}

function findRootPoseIndices(content) {
  const stack = [];
  const rootPoseIndices = new Set();
  const tagRe = /<!--[\s\S]*?-->|<\/Item>|<Item\b([^>]*?)(\/?)>/gi;
  let tm;
  while ((tm = tagRe.exec(content)) !== null) {
    if (tm[0].startsWith("<!--")) continue;
    if (tm[0].toLowerCase() === "</item>") {
      stack.pop();
    } else {
      const attrs = tm[1] ?? "";
      const selfClosing = tm[2] === "/";
      const cls = (/\bclass=["']([^"']+)["']/i.exec(attrs) ?? [])[1] ?? "";
      const parentCls = stack.length > 0 ? stack[stack.length - 1] : null;
      if (cls === "Pose" && parentCls === "Keyframe") {
        rootPoseIndices.add(tm.index);
      }
      if (!selfClosing) stack.push(cls);
    }
  }
  return rootPoseIndices;
}

export function checkRbxmxFile(rel, content) {
  const findings = [];
  const xmlNoComments = content.replace(/<!--[\s\S]*?-->/g, (m) => m.replace(/[^\r\n]/g, " "));
  const rootPoseIndices = findRootPoseIndices(xmlNoComments);
  const itemRe = /<Item\b([^>]*)>\s*<Properties>([\s\S]*?)<\/Properties>/gi;

  const referentToName = new Map();
  const motorItems = [];
  const poseItems = [];

  let match;
  while ((match = itemRe.exec(xmlNoComments)) !== null) {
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
        index: match.index,
        line: lineOfIndex(content, match.index),
      });
    }
  }

  const motorPart1Targets = new Set();
  for (const motor of motorItems) {
    let resolvedPart1 = null;
    if (motor.part1Raw && motor.part1Raw.toLowerCase() !== "null") {
      if (referentToName.has(motor.part1Raw)) {
        resolvedPart1 = referentToName.get(motor.part1Raw);
      } else if (!/^RBX[0-9A-Fa-f-]+$/i.test(motor.part1Raw)) {
        resolvedPart1 = motor.part1Raw;
      }
    }
    if (resolvedPart1) {
      motorPart1Targets.add(resolvedPart1);
    }
  }

  if (motorPart1Targets.size === 0) {
    return findings;
  }

  for (const pose of poseItems) {
    if (rootPoseIndices.has(pose.index) || ROOT_POSE_NAMES.has(pose.name)) {
      continue;
    }
    if (!motorPart1Targets.has(pose.name)) {
      findings.push({
        rule_id: "RBX3D-POSE-MOTOR-MISMATCH",
        file: rel,
        line: pose.line,
        message: `Pose "${pose.name}" does not match any Motor6D.Part1.Name (${Array.from(motorPart1Targets).join(", ")}).`,
      });
    }
  }

  return findings;
}

function isNeonMaterial(material) {
  if (typeof material !== "string") return false;
  const norm = material.trim().toLowerCase();
  return norm === "neon" || norm === "enum.material.neon";
}

export function checkBlueprintJson(rel, content) {
  let data;
  try {
    data = JSON.parse(stripBom(content));
  } catch (err) {
    if (/blueprint/i.test(basename(rel))) {
      return [
        {
          rule_id: "RBX3D-INVALID-JSON",
          file: rel,
          line: 1,
          message: `Invalid blueprint JSON: ${err instanceof Error ? err.message : String(err)}`,
        },
      ];
    }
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

  if (hasScale) {
    if (
      typeof data.meters_per_stud !== "number" ||
      !Number.isFinite(data.meters_per_stud) ||
      Math.abs(data.meters_per_stud - STUD_METERS) > STUD_TOLERANCE + FLOAT_EPSILON
    ) {
      findings.push({
        rule_id: "RBX3D-STUD-SCALE",
        file: rel,
        line: 1,
        message: `meters_per_stud=${JSON.stringify(data.meters_per_stud)} deviates from 0.28 m/stud (+/- ${STUD_TOLERANCE}).`,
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
      .filter(
        ({ role }) =>
          role !== null &&
          typeof role === "object" &&
          (role.emissive === true || isNeonMaterial(role.material)),
      )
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
