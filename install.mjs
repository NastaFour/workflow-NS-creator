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
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, platform } from "node:os";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const RECEIPT_FILENAME = ".install-receipt.json";
const MUTABLE_MEMORY_REL_PATHS = new Set([
  "memory/observations.jsonl",
  "memory/state.json",
]);
const SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const WINDOWS_RESERVED_SLUGS = new Set([
  "con", "prn", "aux", "nul",
  "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
  "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
]);
const isWindows = platform() === "win32";

export function isValidSlug(slug) {
  return (
    typeof slug === "string" &&
    slug.length >= 1 &&
    slug.length <= 64 &&
    SLUG_RE.test(slug) &&
    !WINDOWS_RESERVED_SLUGS.has(slug)
  );
}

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
    const dirs = readdirSync(skillsDir, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    if (dirs.length > 0) slug = dirs[0].name;
  }
  if (!slug) {
    throw new Error(`Could not determine bundle slug from ${bundleRoot}`);
  }
  if (!isValidSlug(slug)) {
    throw new Error(`Invalid bundle slug: ${slug}`);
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
  if (!isValidSlug(slug)) {
    throw new Error(`Invalid bundle slug: ${slug}`);
  }
  return join(receiptRoot, `.install-receipt.${slug}.json`);
}

function lstatOrNull(p) {
  try {
    return lstatSync(p);
  } catch {
    return null;
  }
}

function isPathInsideDir(candidatePath, rootDir) {
  const resolvedRoot = resolve(rootDir);
  const resolvedCandidate = resolve(candidatePath);
  const rel = relative(resolvedRoot, resolvedCandidate);
  return rel !== "" && !rel.startsWith("..") && !isAbsolute(rel);
}

function getAllowedInstallRoots(target, home) {
  if (target) {
    return [
      target,
      ...AGENT_TARGETS.map((agent) => agent.projectSkillsDir(target)),
    ];
  }
  return AGENT_TARGETS.map((agent) => agent.globalSkillsDir(home));
}

function isAllowedUninstallPath(entryPath, allowedRoots) {
  if (typeof entryPath !== "string" || !entryPath.trim() || entryPath.includes("\0")) {
    return false;
  }
  const resolvedEntry = resolve(entryPath);
  return allowedRoots.some((root) => {
    if (!isPathInsideDir(resolvedEntry, root)) return false;
    const resolvedRoot = resolve(root);
    const parentDir = dirname(resolvedEntry);
    if (existsSync(resolvedRoot) && existsSync(parentDir)) {
      try {
        const realRoot = realpathSync(resolvedRoot);
        const realParent = realpathSync(parentDir);
        const realRel = relative(realRoot, realParent);
        if (realRel.startsWith("..") || isAbsolute(realRel)) return false;
      } catch {
        return false;
      }
    }
    return true;
  });
}

function assertNoSymlinkAncestors(rootDir, targetPath) {
  const resolvedRoot = resolve(rootDir);
  const resolvedTarget = resolve(targetPath);
  const rel = relative(resolvedRoot, resolvedTarget);
  if (!rel || rel === ".." || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
    throw new Error(`Refusing to write outside destination root: ${targetPath}`);
  }
  const rootStat = lstatOrNull(resolvedRoot);
  if (rootStat && rootStat.isSymbolicLink()) {
    throw new Error(`Refusing to traverse symlinked directory: ${resolvedRoot}`);
  }
  const parentRel = relative(resolvedRoot, dirname(resolvedTarget));
  if (parentRel && parentRel !== ".") {
    let cur = resolvedRoot;
    for (const part of parentRel.split(sep).filter(Boolean)) {
      cur = join(cur, part);
      const st = lstatOrNull(cur);
      if (st && st.isSymbolicLink()) {
        throw new Error(`Refusing to traverse symlinked directory: ${cur}`);
      }
    }
  }
}

function mergeOwnedHashes(baseMap, entries) {
  const merged = new Map(baseMap);
  for (const entry of entries) {
    if (entry.kind === "file") {
      merged.set(resolve(entry.path), entry.sha256);
    }
  }
  return merged;
}

function prepareCopyDestDir(destDir, ownedPaths, rootDir = destDir) {
  if (resolve(rootDir) !== resolve(destDir)) {
    assertNoSymlinkAncestors(rootDir, destDir);
  }
  const existing = lstatOrNull(destDir);
  if (existing && existing.isSymbolicLink()) {
    if (ownedPaths.has(resolve(destDir))) {
      rmSync(destDir, { recursive: true, force: true });
    } else {
      throw new Error(`Refusing to overwrite unowned symlink: ${destDir}`);
    }
  }
}

function isMutableMemoryPath(dest, rootDir) {
  const rel = relative(resolve(rootDir), resolve(dest)).replaceAll("\\", "/");
  const key = isWindows ? rel.toLowerCase() : rel;
  return MUTABLE_MEMORY_REL_PATHS.has(key);
}

function isProtectedMutableMemoryEntry(entryPath, allowedRoots) {
  const resolvedEntry = resolve(entryPath);
  for (const root of allowedRoots) {
    if (!isPathInsideDir(resolvedEntry, root)) continue;
    if (isMutableMemoryPath(resolvedEntry, root)) return true;
    const rel = relative(resolve(root), resolvedEntry).replaceAll("\\", "/");
    const parts = rel.split("/");
    if (parts.length === 3) {
      const tail = `${parts[1]}/${parts[2]}`;
      const key = isWindows ? tail.toLowerCase() : tail;
      if (MUTABLE_MEMORY_REL_PATHS.has(key)) return true;
    }
  }
  return false;
}

function safeCopyFile(src, dest, rootDir, ownedEntries, ownedHashByPath) {
  assertNoSymlinkAncestors(rootDir, dest);
  const resolvedDest = resolve(dest);
  const existing = lstatOrNull(resolvedDest);
  const mutableMem = isMutableMemoryPath(resolvedDest, rootDir);
  if (existing) {
    if (existing.isSymbolicLink()) {
      throw new Error(`Refusing to overwrite symlink: ${dest}`);
    }
    if (!existing.isFile()) {
      throw new Error(`Refusing to overwrite non-file entry: ${dest}`);
    }
    if (mutableMem) {
      // Preserve mutable runtime memory untouched even if a legacy v0.1.0 receipt tracked it.
      return;
    }
    if (!ownedHashByPath.has(resolvedDest)) {
      throw new Error(`Refusing to overwrite unowned file: ${dest}`);
    }
    const recordedHash = ownedHashByPath.get(resolvedDest);
    const currentHash = sha256File(resolvedDest);
    if (currentHash !== recordedHash && currentHash !== sha256File(src)) {
      throw new Error(`Refusing to overwrite user-modified file: ${dest}`);
    }
  }
  const parentDir = dirname(resolvedDest);
  mkdirSync(parentDir, { recursive: true });
  const realRoot = realpathSync(resolve(rootDir));
  const realParent = realpathSync(parentDir);
  const realRel = relative(realRoot, realParent);
  if (realRel === ".." || realRel.startsWith(`..${sep}`) || isAbsolute(realRel)) {
    throw new Error(`Refusing to write through directory escaping root: ${dest}`);
  }
  copyFileSync(src, resolvedDest);
  if (!mutableMem) {
    ownedEntries.push({ path: resolvedDest, kind: "file", sha256: sha256File(resolvedDest) });
  }
}

function linkOrCopyDir(srcDir, destDir, useSymlink, dryRun, ownedEntries, ownedPaths = new Set(), ownedHashByPath = new Map(), rootDir = destDir) {
  if (useSymlink) {
    if (dryRun) {
      return { strategy: "dry-run-symlink", files: 0 };
    }
    mkdirSync(dirname(destDir), { recursive: true });
    const existing = lstatOrNull(destDir);
    if (existing) {
      if (existing.isSymbolicLink()) {
        rmSync(destDir, { recursive: true, force: true });
      } else if (ownedPaths.has(resolve(destDir))) {
        rmSync(destDir, { recursive: true, force: true });
      } else {
        throw new Error(`Refusing to overwrite unowned directory: ${destDir}`);
      }
    }
    try {
      symlinkSync(srcDir, destDir, isWindows ? "junction" : "dir");
      ownedEntries.push({ path: resolve(destDir), kind: "link", sha256: null });
      return { strategy: isWindows ? "junction" : "symlink", files: 1 };
    } catch {
      // Fallback to recursive copy on EPERM or unsupported filesystems.
    }
  }

  const files = collectFiles(srcDir);
  if (dryRun) {
    return { strategy: "dry-run-copy", files: files.length };
  }
  prepareCopyDestDir(destDir, ownedPaths, rootDir);
  for (const f of files) {
    const dest = join(destDir, f.rel);
    safeCopyFile(f.full, dest, rootDir, ownedEntries, ownedHashByPath);
  }
  return { strategy: useSymlink ? "copy-fallback" : "copy", files: files.length };
}

function installSkillDir(bundleRoot, skillSrc, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath) {
  const res = linkOrCopyDir(skillSrc, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath, dest);
  if (res.strategy === "copy" || res.strategy === "copy-fallback" || res.strategy === "dry-run-copy") {
    let extraFiles = 0;
    const evalsSrc = join(bundleRoot, "evals");
    if (existsSync(evalsSrc) && lstatOrNull(evalsSrc)?.isDirectory()) {
      const evalsOwnedPaths = new Set([...ownedPaths, ...ownedEntries.map((e) => resolve(e.path))]);
      const evalsOwnedHashes = mergeOwnedHashes(ownedHashByPath, ownedEntries);
      const evalsRes = linkOrCopyDir(evalsSrc, join(dest, "evals"), false, dryRun, ownedEntries, evalsOwnedPaths, evalsOwnedHashes, dest);
      extraFiles += evalsRes.files;
    }
    const memorySrc = join(bundleRoot, "memory");
    if (existsSync(memorySrc) && lstatOrNull(memorySrc)?.isDirectory()) {
      const memOwnedPaths = new Set([...ownedPaths, ...ownedEntries.map((e) => resolve(e.path))]);
      const memOwnedHashes = mergeOwnedHashes(ownedHashByPath, ownedEntries);
      const memRes = linkOrCopyDir(memorySrc, join(dest, "memory"), false, dryRun, ownedEntries, memOwnedPaths, memOwnedHashes, dest);
      extraFiles += memRes.files;
    }
    const pluginSrc = join(bundleRoot, "plugin.json");
    if (existsSync(pluginSrc) && lstatOrNull(pluginSrc)?.isFile()) {
      extraFiles += 1;
      if (!dryRun) {
        const pluginOwnedHashes = mergeOwnedHashes(ownedHashByPath, ownedEntries);
        safeCopyFile(pluginSrc, join(dest, "plugin.json"), dest, ownedEntries, pluginOwnedHashes);
      }
    }
    return { ...res, files: res.files + extraFiles };
  }
  return res;
}

function copyBundleEntries(bundleRoot, destDir, useSymlink, dryRun, ownedEntries, ownedPaths = new Set(), ownedHashByPath = new Map()) {
  if (useSymlink) {
    return linkOrCopyDir(bundleRoot, destDir, true, dryRun, ownedEntries, ownedPaths, ownedHashByPath, destDir);
  }
  if (!dryRun) {
    prepareCopyDestDir(destDir, ownedPaths);
  }
  const allow = ["plugin.json", "rules", "AGENTS.md", "agents", "install.mjs", "assets", "skills", "evals", "memory", ".claude-plugin", ".codex-plugin"];
  let count = 0;
  for (const name of allow) {
    const src = join(bundleRoot, name);
    if (!existsSync(src)) continue;
    const st = lstatSync(src);
    if (st.isDirectory()) {
      const res = linkOrCopyDir(src, join(destDir, name), false, dryRun, ownedEntries, ownedPaths, ownedHashByPath, destDir);
      count += res.files;
    } else if (st.isFile()) {
      count += 1;
      if (!dryRun) {
        safeCopyFile(src, join(destDir, name), destDir, ownedEntries, ownedHashByPath);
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
  const ownedPaths = new Set(existingReceipt.entries.map((e) => resolve(e.path)));
  const ownedHashByPath = new Map(
    existingReceipt.entries
      .filter((e) => e.kind === "file")
      .map((e) => [resolve(e.path), e.sha256]),
  );
  const ownedEntries = [];
  const results = [];

  if (target && !toolFilter) {
    const dest = join(target, slug);
    const res = copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath);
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
          ? copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath)
          : existsSync(skillSrc)
            ? installSkillDir(bundleRoot, skillSrc, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath)
            : copyBundleEntries(bundleRoot, dest, useSymlink, dryRun, ownedEntries, ownedPaths, ownedHashByPath);
      results.push({ tool: agent.id, dest, ...res });
    }
  }

  if (!dryRun && ownedEntries.length > 0) {
    const existingByPath = new Map(existingReceipt.entries.map((e) => [e.path, e]));
    for (const r of results) {
      if (r.strategy === "copy" || r.strategy === "copy-fallback") {
        const prev = existingByPath.get(r.dest);
        if (prev && prev.kind === "link") {
          existingByPath.delete(r.dest);
        }
        // Drop legacy receipt ownership of mutable runtime memory so upgrades and uninstalls preserve it.
        for (const existingPath of Array.from(existingByPath.keys())) {
          if (isMutableMemoryPath(existingPath, r.dest)) {
            existingByPath.delete(existingPath);
          }
        }
      }
    }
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
  if (options.slug !== undefined) {
    if (!isValidSlug(options.slug)) {
      throw new Error(`Invalid bundle slug: ${options.slug}`);
    }
    return [receiptFilePath(receiptRoot, options.slug)];
  }
  if (options.bundleRoot) {
    let slug;
    try {
      ({ slug } = discoverBundle(resolve(options.bundleRoot)));
    } catch (err) {
      if (err instanceof Error && err.message.startsWith("Invalid bundle slug:")) {
        throw err;
      }
      return [];
    }
    const perSlug = receiptFilePath(receiptRoot, slug);
    return existsSync(perSlug) ? [perSlug] : [];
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
  const allowedRoots = getAllowedInstallRoots(target, home);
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
      if (!isAllowedUninstallPath(entry.path, allowedRoots)) {
        retained.push({ path: entry.path, reason: "outside-allowed-root" });
        remaining.push(entry);
        continue;
      }
      if (isProtectedMutableMemoryEntry(entry.path, allowedRoots)) {
        retained.push({ path: entry.path, reason: "mutable-memory" });
        continue;
      }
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
        "Usage: node install.mjs [--target <dir>] [--slug <slug>] [--tool <id>]... [--dry-run] [--symlink] [--uninstall] [--json]\n",
      );
      process.exit(0);
    }
    const out = opts.uninstall
      ? uninstallBundle({ ...opts, bundleRoot: opts.bundleRoot ?? dirname(fileURLToPath(import.meta.url)) })
      : installBundle(opts);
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
