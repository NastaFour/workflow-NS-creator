#!/usr/bin/env node
/**
 * install.mjs — Zero-dependency cross-agent skill installer (derived from skill-sync).
 * Auto-discovers the bundle slug from sibling plugin.json / skills/.
 *
 * Usage:
 *   node install.mjs [--target <dir>] [--tool <id>]... [--dry-run] [--symlink] [--uninstall]
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, platform } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const RECEIPT_FILENAME = ".install-receipt.json";
const isWindows = platform() === "win32";

export const AGENT_TARGETS = [
  {
    id: "antigravity-plugin",
    detect: (h) => existsSync(join(h, ".gemini", "config")),
    globalSkillsDir: (h) => join(h, ".gemini", "config", "plugins"),
    projectSkillsDir: (t) => join(t, ".gemini", "config", "plugins"),
    mode: "plugin",
  },
  {
    id: "antigravity",
    detect: (h) => existsSync(join(h, ".gemini", "antigravity")),
    globalSkillsDir: (h) => join(h, ".gemini", "antigravity", "skills"),
    projectSkillsDir: (t) => join(t, ".agents", "skills"),
    mode: "skill",
  },
  {
    id: "agents",
    detect: (h) => existsSync(join(h, ".agents")),
    globalSkillsDir: (h) => join(h, ".agents", "skills"),
    projectSkillsDir: (t) => join(t, ".agents", "skills"),
    mode: "skill",
  },
  {
    id: "claude-code",
    detect: (h) => existsSync(join(h, ".claude")),
    globalSkillsDir: (h) => join(h, ".claude", "skills"),
    projectSkillsDir: (t) => join(t, ".claude", "skills"),
    mode: "skill",
  },
  {
    id: "codex",
    detect: (h) => existsSync(join(h, ".codex")),
    globalSkillsDir: (h) => join(h, ".codex", "skills"),
    projectSkillsDir: (t) => join(t, ".codex", "skills"),
    mode: "skill",
  },
  {
    id: "cursor",
    detect: (h) => existsSync(join(h, ".cursor")),
    globalSkillsDir: (h) => join(h, ".cursor", "skills"),
    projectSkillsDir: (t) => join(t, ".cursor", "skills"),
    mode: "skill",
  },
  {
    id: "windsurf",
    detect: (h) => existsSync(join(h, ".codeium", "windsurf")),
    globalSkillsDir: (h) => join(h, ".codeium", "windsurf", "skills"),
    projectSkillsDir: (t) => join(t, ".windsurf", "skills"),
    mode: "skill",
  },
  {
    id: "copilot",
    detect: (h) => existsSync(join(h, ".copilot")),
    globalSkillsDir: (h) => join(h, ".copilot", "skills"),
    projectSkillsDir: (t) => join(t, ".github", "skills"),
    mode: "skill",
  },
  {
    id: "opencode",
    detect: (h) => existsSync(join(h, ".config", "opencode")),
    globalSkillsDir: (h) => join(h, ".config", "opencode", "skills"),
    projectSkillsDir: (t) => join(t, ".opencode", "skills"),
    mode: "skill",
  },
  {
    id: "gemini-cli",
    detect: (h) => existsSync(join(h, ".gemini")),
    globalSkillsDir: (h) => join(h, ".gemini", "skills"),
    projectSkillsDir: (t) => join(t, ".gemini", "skills"),
    mode: "skill",
  },
];

function sha256File(filePath) {
  return createHash("sha256").update(readFileSync(filePath)).digest("hex");
}

function collectFiles(rootDir, baseDir = rootDir) {
  const results = [];
  if (!existsSync(rootDir)) return results;
  for (const entry of readdirSync(rootDir, { withFileTypes: true })) {
    if (entry.name === ".git" || entry.name === "target" || entry.name === "node_modules") continue;
    const full = join(rootDir, entry.name);
    if (entry.isDirectory()) {
      results.push(...collectFiles(full, baseDir));
    } else if (entry.isFile()) {
      results.push({ full, rel: relative(baseDir, full) });
    }
  }
  return results;
}

export function discoverBundle(bundleRoot) {
  const pluginJsonPath = join(bundleRoot, "plugin.json");
  let slug = null;
  if (existsSync(pluginJsonPath)) {
    const parsed = JSON.parse(readFileSync(pluginJsonPath, "utf8"));
    if (typeof parsed.name === "string" && parsed.name.trim()) {
      slug = parsed.name.trim();
    }
  }
  const skillsDir = join(bundleRoot, "skills");
  if (!slug && existsSync(skillsDir)) {
    const dirs = readdirSync(skillsDir, { withFileTypes: true }).filter((d) => d.isDirectory());
    if (dirs.length > 0) slug = dirs[0].name;
  }
  if (!slug) {
    throw new Error(`Could not determine bundle slug from ${bundleRoot}`);
  }
  const skillSrc = join(skillsDir, slug);
  return { bundleRoot, slug, skillSrc };
}

function loadReceipt(receiptPath) {
  if (!existsSync(receiptPath)) {
    return { schema_version: "1.0", entries: [] };
  }
  return JSON.parse(readFileSync(receiptPath, "utf8"));
}

function saveReceipt(receiptPath, receipt) {
  mkdirSync(dirname(receiptPath), { recursive: true });
  writeFileSync(receiptPath, JSON.stringify(receipt, null, 2) + "\n", "utf8");
}

function receiptFilePath(receiptRoot, slug) {
  return join(receiptRoot, `.install-receipt.${slug}.json`);
}

function lstatOrNull(p) {
  try {
    return lstatSync(p);
  } catch {
    return null;
  }
}

function linkOrCopyDir(srcDir, destDir, useSymlink, dryRun, ownedEntries, ownedPaths = new Set()) {
  if (useSymlink) {
    if (dryRun) {
      return { strategy: "dry-run-symlink", files: 0 };
    }
    mkdirSync(dirname(destDir), { recursive: true });
    const existing = lstatOrNull(destDir);
    if (existing) {
      if (existing.isSymbolicLink()) {
        rmSync(destDir, { recursive: true, force: true });
      } else if (ownedPaths.has(destDir)) {
        rmSync(destDir, { recursive: true, force: true });
      } else {
        throw new Error(`Refusing to overwrite unowned directory: ${destDir}`);
      }
    }
    try {
      symlinkSync(srcDir, destDir, isWindows ? "junction" : "dir");
      ownedEntries.push({ path: destDir, kind: "link", sha256: null });
      return { strategy: isWindows ? "junction" : "symlink", files: 1 };
    } catch {
      // Fallback to recursive copy on EPERM or unsupported filesystems.
    }
  }

  const files = collectFiles(srcDir);
  if (dryRun) {
    return { strategy: "dry-run-copy", files: files.length };
  }
  for (const f of files) {
    const dest = join(destDir, f.rel);
    mkdirSync(dirname(dest), { recursive: true });
    copyFileSync(f.full, dest);
    ownedEntries.push({ path: dest, kind: "file", sha256: sha256File(dest) });
  }
  return { strategy: useSymlink ? "copy-fallback" : "copy", files: files.length };
}

function copyBundleEntries(bundleRoot, destDir, useSymlink, dryRun, ownedEntries, ownedPaths = new Set()) {
  if (useSymlink) {
    return linkOrCopyDir(bundleRoot, destDir, true, dryRun, ownedEntries, ownedPaths);
  }
  const allow = ["plugin.json", "rules", "AGENTS.md", "agents", "install.mjs", "assets", "skills", "evals", "memory", ".claude-plugin", ".codex-plugin"];
  let count = 0;
  for (const name of allow) {
    const src = join(bundleRoot, name);
    if (!existsSync(src)) continue;
    const st = lstatSync(src);
    if (st.isDirectory()) {
      const res = linkOrCopyDir(src, join(destDir, name), false, dryRun, ownedEntries, ownedPaths);
      count += res.files;
    } else if (st.isFile()) {
      count += 1;
      if (!dryRun) {
        const dest = join(destDir, name);
        mkdirSync(dirname(dest), { recursive: true });
        copyFileSync(src, dest);
        ownedEntries.push({ path: dest, kind: "file", sha256: sha256File(dest) });
      }
    }
  }
  return { strategy: dryRun ? "dry-run-copy" : "copy", files: count };
}

export function installBundle(options = {}) {
  const bundleRoot = resolve(options.bundleRoot ?? dirname(fileURLToPath(import.meta.url)));
  const target = options.target ? resolve(options.target) : null;
  const toolFilter = options.tools?.length ? new Set(options.tools) : null;
  const dryRun = Boolean(options.dryRun);
  const useSymlink = Boolean(options.symlink);
  const home = options.home ?? homedir();

  const { slug, skillSrc } = discoverBundle(bundleRoot);
  const receiptRoot = target ?? join(home, ".workflow-creator");
  const receiptPath = receiptFilePath(receiptRoot, slug);
  const existingReceipt = loadReceipt(receiptPath);
  const ownedPaths = new Set(existingReceipt.entries.map((e) => e.path));
  const ownedEntries = [];
  const results = [];

  if (target && !toolFilter) {
    const dest = join(target, slug);
    const res = copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths);
    results.push({ tool: "target", dest, ...res });
  } else {
    const selected = AGENT_TARGETS.filter((t) =>
      toolFilter ? toolFilter.has(t.id) : t.detect(home),
    );
    const seen = new Set();
    for (const agent of selected) {
      const baseDir = target ? agent.projectSkillsDir(target) : agent.globalSkillsDir(home);
      const dest = join(baseDir, slug);
      if (seen.has(dest)) continue;
      seen.add(dest);
      const res =
        agent.mode === "plugin"
          ? copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths)
          : existsSync(skillSrc)
            ? linkOrCopyDir(skillSrc, dest, useSymlink, dryRun, ownedEntries, ownedPaths)
            : copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths);
      results.push({ tool: agent.id, dest, ...res });
    }
  }

  if (!dryRun && ownedEntries.length > 0) {
    const existingByPath = new Map(existingReceipt.entries.map((e) => [e.path, e]));
    for (const entry of ownedEntries) {
      existingByPath.set(entry.path, entry);
    }
    saveReceipt(receiptPath, {
      schema_version: "1.0",
      slug,
      updated_at: new Date().toISOString(),
      entries: Array.from(existingByPath.values()),
    });
  }

  return { slug, receiptPath, dryRun, results };
}

function resolveUninstallReceiptPaths(receiptRoot, options) {
  if (options.slug) {
    return [receiptFilePath(receiptRoot, options.slug)];
  }
  if (options.bundleRoot) {
    try {
      const { slug } = discoverBundle(resolve(options.bundleRoot));
      const perSlug = receiptFilePath(receiptRoot, slug);
      if (existsSync(perSlug)) return [perSlug];
    } catch {
      // Fall back to scanning receipts in receiptRoot.
    }
  }
  const matches = [];
  if (existsSync(receiptRoot)) {
    for (const name of readdirSync(receiptRoot)) {
      if (name.startsWith(".install-receipt.") && name.endsWith(".json")) {
        matches.push(join(receiptRoot, name));
      }
    }
  }
  if (matches.length > 0) return matches.sort();
  const legacy = join(receiptRoot, RECEIPT_FILENAME);
  return existsSync(legacy) ? [legacy] : [];
}

export function uninstallBundle(options = {}) {
  const target = options.target ? resolve(options.target) : null;
  const home = options.home ?? homedir();
  const receiptRoot = target ?? join(home, ".workflow-creator");
  const dryRun = Boolean(options.dryRun);
  const receiptPaths = resolveUninstallReceiptPaths(receiptRoot, options).filter((p) => existsSync(p));

  if (receiptPaths.length === 0) {
    return { removed: [], retained: [], missingReceipt: true };
  }
  const removed = [];
  const retained = [];

  for (const receiptPath of receiptPaths) {
    const receipt = loadReceipt(receiptPath);
    const remaining = [];

    for (const entry of receipt.entries) {
      const st = lstatOrNull(entry.path);
      if (!st) {
        removed.push({ path: entry.path, reason: "already-absent" });
        continue;
      }
      if (entry.kind === "link" && st.isSymbolicLink()) {
        if (!dryRun) rmSync(entry.path, { recursive: true, force: true });
        removed.push({ path: entry.path, reason: "link-removed" });
        continue;
      }
      if (entry.kind === "file" && st.isFile()) {
        const currentHash = sha256File(entry.path);
        if (currentHash === entry.sha256) {
          if (!dryRun) rmSync(entry.path, { force: true });
          removed.push({ path: entry.path, reason: "owned-match" });
        } else {
          retained.push({ path: entry.path, reason: "user-modified" });
          remaining.push(entry);
        }
        continue;
      }
      retained.push({ path: entry.path, reason: "kind-mismatch" });
      remaining.push(entry);
    }

    if (!dryRun) {
      if (remaining.length === 0) {
        rmSync(receiptPath, { force: true });
      } else {
        saveReceipt(receiptPath, { ...receipt, entries: remaining });
      }
    }
  }
  return { removed, retained, missingReceipt: false };
}

function parseArgs(argv) {
  const opts = { tools: [], dryRun: false, symlink: false, uninstall: false, json: false };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === "--target") opts.target = argv[++i];
    else if (a === "--slug") opts.slug = argv[++i];
    else if (a === "--tool") opts.tools.push(argv[++i]);
    else if (a === "--dry-run") opts.dryRun = true;
    else if (a === "--symlink") opts.symlink = true;
    else if (a === "--uninstall") opts.uninstall = true;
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
        "Usage: node install.mjs [--target <dir>] [--tool <id>]... [--dry-run] [--symlink] [--uninstall] [--json]\n",
      );
      process.exit(0);
    }
    const out = opts.uninstall ? uninstallBundle(opts) : installBundle(opts);
    if (opts.json) {
      process.stdout.write(JSON.stringify(out, null, 2) + "\n");
    } else if (opts.uninstall) {
      process.stdout.write(`Removed: ${out.removed.length}, Retained: ${out.retained.length}\n`);
    } else {
      for (const r of out.results) {
        process.stdout.write(`[${r.strategy}] ${r.tool} -> ${r.dest} (${r.files} entries)\n`);
      }
    }
  } catch (err) {
    process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
    process.exit(1);
  }
}
