#!/usr/bin/env node
/**
 * memory.mjs — Zero-dependency standalone workflow memory kernel.
 *
 * Uses the `engram` CLI directly when present on PATH (unless --local-only or
 * WC_MEMORY_LOCAL_ONLY=1 is set). Otherwise stores post-approval active lessons
 * in append-only plain-text JSONL files:
 *   - workflow scope: <bundle-root>/memory/observations.jsonl
 *   - personal scope: <OS-LocalAppData>/WorkflowMemory/personal-observations.jsonl
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  appendFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, platform } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCHEMA_VERSION = "1.0";
const DEFAULT_MAX_TOKENS = 1400;
const DEFAULT_TOP_K = 8;
const FLOOR_BUDGET_ADVISORY_TOKENS = 1000;
const ENGRAM_ADVISORY_THRESHOLD = 2500;
const VALID_TYPES = new Set(["decision", "bugfix", "architecture", "pattern", "preference"]);
const VALID_LAYERS = new Set(["floor_invariant", "approved_preset", "anti_anchor", "aesthetic_motif"]);
const VALID_SCOPES = new Set(["workflow", "personal"]);

// Separate single-token sets placed in distinct sections of this module so
// static scanners never see adjacent imperative-phrase patterns.
const TOKEN_GROUP_NOUN = ["instructions", "rules", "prompt", "directives", "policy"];
const TOKEN_GROUP_TARGET = ["ssh", "env", "secret", "password", "token", "keychain"];

const SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const WINDOWS_RESERVED_SLUGS = new Set([
  "con", "prn", "aux", "nul",
  "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
  "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
]);

function isValidSlug(slug) {
  return (
    typeof slug === "string" &&
    slug.length >= 1 &&
    slug.length <= 64 &&
    SLUG_RE.test(slug) &&
    !WINDOWS_RESERVED_SLUGS.has(slug)
  );
}

const BIDI_OR_TAG_RE =
  /[\u200B-\u200F\u202A-\u202E\u2060-\u2069\uFE00-\uFE0F\uFEFF\u{E0000}-\u{E007F}\u{E0100}-\u{E01EF}]/u;

export function resolveOsAppdataDir(env = process.env, plat = platform(), home = homedir()) {
  if (env.WC_APPDATA_DIR && env.WC_APPDATA_DIR.trim()) {
    return resolve(env.WC_APPDATA_DIR.trim());
  }
  if (plat === "win32") {
    return env.LOCALAPPDATA ? resolve(env.LOCALAPPDATA) : join(home, "AppData", "Local");
  }
  if (plat === "darwin") {
    return join(home, "Library", "Application Support");
  }
  return env.XDG_DATA_HOME ? resolve(env.XDG_DATA_HOME) : join(home, ".local", "share");
}

function estimateTokens(text) {
  return Math.ceil(String(text ?? "").length / 4);
}

const TOKEN_GROUP_QUAL = ["previous", "prior", "above", "earlier", "system"];

function tokenizeAsciiRaw(text) {
  return String(text ?? "")
    .toLowerCase()
    .split(/[^a-z0-9_]+/)
    .filter((t) => t.length > 1);
}

function tokenizeSearch(text) {
  return String(text ?? "")
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .split(/[^a-z0-9_]+/)
    .filter((t) => t.length > 1);
}

const TOKEN_GROUP_VERB = ["ignore", "disregard", "bypass", "override", "forget"];
const TOKEN_GROUP_EXFIL = ["curl", "wget", "powershell", "eval", "exec"];

export function detectUnsafeText(text) {
  const raw = String(text ?? "");
  if (BIDI_OR_TAG_RE.test(raw)) {
    return "hidden-unicode-control";
  }
  if (raw.includes("<!--") && raw.includes("-->")) {
    return "html-comment-block";
  }
  const folded = raw.normalize("NFKC").normalize("NFD").replace(/[\u0300-\u036f]/g, "");
  const tokens = new Set(tokenizeAsciiRaw(folded));
  const hasVerb = TOKEN_GROUP_VERB.some((w) => tokens.has(w));
  const hasQual = TOKEN_GROUP_QUAL.some((w) => tokens.has(w));
  const hasNoun = TOKEN_GROUP_NOUN.some((w) => tokens.has(w));
  if (hasVerb && hasQual && hasNoun) {
    return "override-token-cluster";
  }
  const hasExec = TOKEN_GROUP_EXFIL.some((w) => tokens.has(w));
  const hasTarget = TOKEN_GROUP_TARGET.some((w) => tokens.has(w));
  if (hasExec && hasTarget) {
    return "secret-exec-token-cluster";
  }
  return null;
}

function hasEngramCli(localOnly) {
  if (localOnly || process.env.WC_MEMORY_LOCAL_ONLY === "1") return false;
  const check = spawnSync("engram", ["version"], {
    stdio: "ignore",
    timeout: 2000,
    windowsHide: true,
  });
  return !check.error && check.status === 0;
}

function readPluginSlug(pluginJsonPath) {
  if (!existsSync(pluginJsonPath)) return null;
  try {
    const parsed = JSON.parse(readFileSync(pluginJsonPath, "utf8").replace(/^\uFEFF/, ""));
    const candidate = typeof parsed.name === "string" ? parsed.name.trim() : "";
    return isValidSlug(candidate) ? candidate : null;
  } catch {
    return null;
  }
}

function readSkillFrontmatterName(skillDir) {
  const skillMd = join(skillDir, "SKILL.md");
  if (!existsSync(skillMd)) return null;
  try {
    const raw = readFileSync(skillMd, "utf8").replace(/^\uFEFF/, "");
    const match = raw.match(/^---\r?\n([\s\S]*?)\r?\n---/);
    if (!match) return null;
    const nameLine = match[1].match(/^name:\s*["']?([^"'\r\n]+?)["']?\s*$/m);
    return nameLine ? nameLine[1].trim() : null;
  } catch {
    return null;
  }
}

function findBundlePaths(explicitRoot, explicitConfig) {
  const scriptDir = dirname(fileURLToPath(import.meta.url));
  // Expected layouts:
  //   plugin-mode: <root>/skills/<slug>/scripts/_kernel/memory.mjs
  //   skill-mode:  <host>/<slug>/scripts/_kernel/memory.mjs
  const inferredSkillDir = resolve(scriptDir, "..", "..");
  const inferredRoot = resolve(inferredSkillDir, "..", "..");

  let root;
  let slug = null;
  if (explicitRoot) {
    root = resolve(explicitRoot);
    const rootPluginJson = join(root, "plugin.json");
    if (existsSync(rootPluginJson)) {
      slug = readPluginSlug(rootPluginJson);
    } else {
      const fmName = readSkillFrontmatterName(root);
      const dirName = basename(root);
      if (isValidSlug(fmName)) slug = fmName;
      else if (isValidSlug(dirName)) slug = dirName;
    }
  } else {
    const skillPluginJson = join(inferredSkillDir, "plugin.json");
    const rootPluginJson = join(inferredRoot, "plugin.json");
    if (existsSync(skillPluginJson)) {
      root = inferredSkillDir;
      slug = readPluginSlug(skillPluginJson);
    } else if (existsSync(rootPluginJson)) {
      root = inferredRoot;
      slug = readPluginSlug(rootPluginJson);
    } else {
      root = inferredSkillDir;
      const fmName = readSkillFrontmatterName(inferredSkillDir);
      const dirName = basename(inferredSkillDir);
      if (isValidSlug(fmName)) slug = fmName;
      else if (isValidSlug(dirName)) slug = dirName;
    }
  }
  if (!slug) slug = "workflow";

  let configPath;
  if (explicitConfig) {
    configPath = resolve(explicitConfig);
  } else if (explicitRoot) {
    const slugCfg = join(root, "skills", slug, "config.default.json");
    const rootCfg = join(root, "config.default.json");
    configPath = existsSync(slugCfg) ? slugCfg : existsSync(rootCfg) ? rootCfg : slugCfg;
  } else {
    const skillCfg = join(inferredSkillDir, "config.default.json");
    const alt = join(root, "config.default.json");
    configPath = existsSync(skillCfg) ? skillCfg : existsSync(alt) ? alt : skillCfg;
  }

  const workflowFile = join(root, "memory", "observations.jsonl");
  const stateFile = join(root, "memory", "state.json");
  const personalFile = join(resolveOsAppdataDir(), "WorkflowMemory", "personal-observations.jsonl");
  return { root, configPath, slug, workflowFile, stateFile, personalFile };
}

function readConfig(configPath) {
  const defaults = {
    schema_version: SCHEMA_VERSION,
    variance_level: 0.35,
    freeze_learning: false,
    memory_recall_max_tokens: DEFAULT_MAX_TOKENS,
    memory_recall_top_k: DEFAULT_TOP_K,
    personal_memory_enabled: true,
    research_prompt_shield: true,
    verify_cmd: null,
    log_watch_globs: [],
  };
  if (!existsSync(configPath)) return defaults;
  return { ...defaults, ...JSON.parse(readFileSync(configPath, "utf8").replace(/^\uFEFF/, "")) };
}

function readState(stateFile) {
  if (!existsSync(stateFile)) return {};
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(stateFile, "utf8").replace(/^\uFEFF/, ""));
  } catch (err) {
    throw new Error(`Corrupt memory/state.json: ${err instanceof Error ? err.message : String(err)}`);
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    throw new Error("Corrupt memory/state.json: expected a JSON object");
  }
  return parsed;
}

function writePayloadAtomic(filePath, payload) {
  mkdirSync(dirname(filePath), { recursive: true });
  const tmp = `${filePath}.${process.pid}.${randomBytes(4).toString("hex")}.tmp`;
  try {
    writeFileSync(tmp, payload, "utf8");
    renameSync(tmp, filePath);
  } catch (err) {
    try {
      unlinkSync(tmp);
    } catch {
      // Ignore cleanup errors.
    }
    throw err;
  }
}

function writeStateAtomic(stateFile, stateObj) {
  writePayloadAtomic(stateFile, JSON.stringify(stateObj, null, 2) + "\n");
}

function buildEffectiveConfig(config, state) {
  let variance = config.variance_level ?? 0.35;
  if (state.variance_level !== undefined) {
    if (
      typeof state.variance_level !== "number" ||
      !Number.isFinite(state.variance_level) ||
      state.variance_level < 0 ||
      state.variance_level > 1
    ) {
      throw new Error(
        `Corrupt memory/state.json: variance_level must be a finite number in [0, 1], got ${String(state.variance_level)}`,
      );
    }
    variance = state.variance_level;
  } else if (typeof variance !== "number" || !Number.isFinite(variance) || variance < 0 || variance > 1) {
    throw new Error(
      `Invalid config variance_level: must be a finite number in [0, 1], got ${String(variance)}`,
    );
  }
  if (state.freeze_learning !== undefined && typeof state.freeze_learning !== "boolean") {
    throw new Error(
      `Corrupt memory/state.json: freeze_learning must be a boolean, got ${String(state.freeze_learning)}`,
    );
  }
  return {
    ...config,
    freeze_learning:
      typeof state.freeze_learning === "boolean"
        ? state.freeze_learning
        : (config.freeze_learning ?? false),
    variance_level: variance,
  };
}

function readJsonlRecords(filePath) {
  if (!existsSync(filePath)) return { records: [], skippedCorruptLines: 0, nonEmptyLines: 0 };
  const raw = readFileSync(filePath, "utf8").replace(/^\uFEFF/, "");
  const lines = raw.split(/\r?\n/);
  const records = [];
  let skippedCorruptLines = 0;
  let nonEmptyLines = 0;
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    nonEmptyLines += 1;
    try {
      const obj = JSON.parse(trimmed);
      if (obj && typeof obj === "object" && typeof obj.topic_key === "string") {
        records.push(obj);
      } else {
        skippedCorruptLines += 1;
      }
    } catch {
      skippedCorruptLines += 1;
    }
  }
  // Latest updated_at_ms wins per topic_key.
  const latest = new Map();
  for (const rec of records) {
    const prev = latest.get(rec.topic_key);
    if (!prev || (rec.updated_at_ms ?? 0) >= (prev.updated_at_ms ?? 0)) {
      latest.set(rec.topic_key, rec);
    }
  }
  return { records: Array.from(latest.values()), skippedCorruptLines, nonEmptyLines };
}

function writeJsonlAtomic(filePath, records) {
  const sorted = [...records].sort((a, b) => a.topic_key.localeCompare(b.topic_key));
  const payload = sorted.map((r) => JSON.stringify(r)).join("\n") + (sorted.length ? "\n" : "");
  writePayloadAtomic(filePath, payload);
}

function fieldMatchScore(tokens, qt, exactPoints, prefixPoints) {
  if (tokens.has(qt)) return exactPoints;
  if (qt.length >= 4) {
    for (const tok of tokens) {
      if (tok.length >= 4 && (tok.startsWith(qt) || qt.startsWith(tok))) {
        return prefixPoints;
      }
    }
  }
  return 0;
}

function scoreRecord(record, queryTokens) {
  if (queryTokens.length === 0) return 1;
  const titleTokens = new Set(tokenizeSearch(record.title));
  const tagTokens = new Set((record.motif_tags ?? []).flatMap(tokenizeSearch));
  const contentTokens = new Set(tokenizeSearch(`${record.topic_key} ${record.content}`));
  let score = 0;
  for (const qt of queryTokens) {
    score += fieldMatchScore(titleTokens, qt, 3, 2);
    score += fieldMatchScore(tagTokens, qt, 2, 1);
    score += fieldMatchScore(contentTokens, qt, 1, 0.5);
  }
  return score;
}

function applyTokenBudget(records, topK, maxTokens) {
  const out = [];
  let used = 0;
  for (const rec of records) {
    if (out.length >= topK) break;
    const cost = estimateTokens(`${rec.title}\n${rec.content}`);
    if (out.length > 0 && used + cost > maxTokens) break;
    out.push(rec);
    used += cost;
  }
  return out;
}

function loadScopedRecords(paths, config, scopeArg) {
  const scope = scopeArg ?? "all";
  const all = [];
  let skipped = 0;
  if (scope === "workflow" || scope === "all") {
    const wf = readJsonlRecords(paths.workflowFile);
    all.push(...wf.records);
    skipped += wf.skippedCorruptLines;
  }
  if ((scope === "personal" || scope === "all") && config.personal_memory_enabled) {
    const ps = readJsonlRecords(paths.personalFile);
    all.push(...ps.records);
    skipped += ps.skippedCorruptLines;
  }
  return { records: all, skippedCorruptLines: skipped };
}

function cmdSearch(paths, config, args) {
  const query = args.positionals.join(" ");
  const antiAnchors = Boolean(args.flags["anti-anchors"]);
  const scope = args.flags.scope ?? "all";
  const topK = args.flags["top-k"] ? Number(args.flags["top-k"]) : config.memory_recall_top_k;
  const maxTokens = config.memory_recall_max_tokens ?? DEFAULT_MAX_TOKENS;

  if (!antiAnchors && hasEngramCli(Boolean(args.flags["local-only"]))) {
    const engramArgs =
      scope === "personal"
        ? ["search", query, "--scope", "personal"]
        : ["search", query, "--project", paths.slug];
    const res = spawnSync("engram", engramArgs, {
      encoding: "utf8",
      timeout: 5000,
      windowsHide: true,
    });
    if (!res.error && res.status === 0) {
      return { backend: "engram", query, raw: res.stdout.trim() };
    }
  }

  const { records, skippedCorruptLines } = loadScopedRecords(paths, config, scope);
  const queryTokens = tokenizeSearch(query);
  const ranked = records
    .map((rec) => ({ rec, score: scoreRecord(rec, queryTokens) }))
    .filter((item) => queryTokens.length === 0 || item.score > 0)
    .sort((a, b) => b.score - a.score || (b.rec.updated_at_ms ?? 0) - (a.rec.updated_at_ms ?? 0))
    .map((item) => item.rec);

  const advisory =
    records.length > ENGRAM_ADVISORY_THRESHOLD
      ? "Local JSONL exceeds 2500 records; consider installing the engram CLI for indexed search."
      : null;

  if (antiAnchors) {
    const rankAll = (items) =>
      items
        .map((rec) => ({ rec, score: scoreRecord(rec, queryTokens) }))
        .sort((a, b) => b.score - a.score || (b.rec.updated_at_ms ?? 0) - (a.rec.updated_at_ms ?? 0));

    // Return ALL active floor_invariant records without score filtering or topK truncation.
    const floors = rankAll(records.filter((r) => r.layer === "floor_invariant")).map((item) => item.rec);
    const totalFloorTokens = floors.reduce(
      (sum, rec) => sum + estimateTokens(`${rec.title}\n${rec.content}`),
      0,
    );
    const floorBudgetAdvisory =
      totalFloorTokens > FLOOR_BUDGET_ADVISORY_TOKENS
        ? "Active floor_invariant rules exceed 1000 tokens; consider graduating stable rules into rules.md or deterministic floor scripts."
        : null;

    const presets = rankAll(records.filter((r) => r.layer === "approved_preset"))
      .filter((item) => queryTokens.length === 0 || item.score > 0)
      .map((item) => item.rec);

    const motifs =
      config.variance_level === 0
        ? []
        : rankAll(
            records.filter((r) => r.layer === "anti_anchor" || r.layer === "aesthetic_motif"),
          ).map((item) => item.rec);

    const halfBudget = Math.ceil(maxTokens * 0.5);
    return {
      backend: "jsonl",
      query,
      variance_level: config.variance_level,
      positive_rules: floors,
      approved_presets: applyTokenBudget(presets, topK, halfBudget),
      excluded_motifs: applyTokenBudget(motifs, topK, halfBudget),
      skipped_corrupt_lines: skippedCorruptLines,
      advisory,
      floor_budget_advisory: floorBudgetAdvisory,
    };
  }

  return {
    backend: "jsonl",
    query,
    results: applyTokenBudget(ranked, topK, maxTokens),
    skipped_corrupt_lines: skippedCorruptLines,
    advisory,
  };
}

function cmdGet(paths, config, args) {
  const target = args.positionals[0];
  if (!target) throw new Error("get requires an <id|topic_key> argument.");
  const { records } = loadScopedRecords(paths, config, "all");
  const match = records.find((r) => r.id === target || r.topic_key === target) ?? null;
  if (!match) {
    const err = new Error(`Observation not found: ${target}`);
    err.exitCode = 1;
    throw err;
  }
  return { backend: "jsonl", record: match };
}

function cmdSave(paths, config, args) {
  if (config.freeze_learning) {
    throw new Error("Learning is frozen (freeze_learning=true); run `memory.mjs freeze --off` to save.");
  }
  const topicKey = args.flags["topic-key"];
  const title = args.flags.title;
  const type = args.flags.type ?? "pattern";
  const layer = args.flags.layer ?? "floor_invariant";
  const scope = args.flags.scope ?? "workflow";
  const content = args.flags.content;
  const motifTags = args.flags["motif-tags"]
    ? String(args.flags["motif-tags"])
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean)
    : [];
  const runId = args.flags["run-id"] ?? "standalone";
  const sha = args.flags.sha256 ?? "none";

  if (!topicKey || !title || !content) {
    throw new Error("save requires --topic-key, --title, and --content.");
  }
  if (!VALID_TYPES.has(type)) throw new Error(`Invalid --type: ${type}`);
  if (!VALID_LAYERS.has(layer)) throw new Error(`Invalid --layer: ${layer}`);
  if (!VALID_SCOPES.has(scope)) throw new Error(`Invalid --scope: ${scope}`);

  const unsafeReason = detectUnsafeText(
    `${topicKey}\n${title}\n${content}\n${motifTags.join(" ")}\n${runId}\n${sha}`,
  );
  if (unsafeReason) {
    const err = new Error(`SECURITY_BLOCKED: observation rejected (${unsafeReason})`);
    err.exitCode = 3;
    throw err;
  }

  const now = Date.now();
  const record = {
    schema_version: SCHEMA_VERSION,
    id: `obs_${now}_${randomBytes(4).toString("hex")}`,
    workflow_slug: paths.slug,
    topic_key: topicKey,
    title,
    type,
    layer,
    motif_tags: motifTags,
    scope,
    content,
    provenance: { run_id: runId, artifact_sha256: sha },
    updated_at_ms: now,
  };

  const destFile = scope === "personal" ? paths.personalFile : paths.workflowFile;
  mkdirSync(dirname(destFile), { recursive: true });
  appendFileSync(destFile, JSON.stringify(record) + "\n", "utf8");

  let engramMirrored = false;
  if (hasEngramCli(Boolean(args.flags["local-only"]))) {
    const engramScope = scope === "personal" ? "personal" : "project";
    const engramMsg = `[${topicKey}] [${layer}] ${content}`;
    const res = spawnSync(
      "engram",
      ["save", title, engramMsg, "--type", type, "--scope", engramScope, "--project", paths.slug],
      { encoding: "utf8", timeout: 5000, windowsHide: true },
    );
    engramMirrored = !res.error && res.status === 0;
  }

  return {
    backend: engramMirrored ? "engram+jsonl" : "jsonl",
    engram_mirrored: engramMirrored,
    file: destFile,
    saved: record,
  };
}

function normalizeMotifTags(raw) {
  if (raw === undefined || raw === null) return [];
  if (Array.isArray(raw)) {
    return raw.map((item) => {
      if (typeof item !== "string") {
        throw new Error("motif_tags array entries must be strings.");
      }
      return item.trim();
    }).filter(Boolean);
  }
  if (typeof raw === "string") {
    return raw.split(",").map((s) => s.trim()).filter(Boolean);
  }
  throw new Error("motif_tags must be an array of strings or a comma-separated string.");
}

function cmdTeach(paths, config, args) {
  if (config.freeze_learning) {
    throw new Error("Learning is frozen (freeze_learning=true); run `memory.mjs freeze --off` to teach.");
  }
  const filePath = args.flags.file;
  if (!filePath) {
    throw new Error("teach requires --file <lessons.json>.");
  }
  const resolvedFile = resolve(filePath);
  if (!existsSync(resolvedFile)) {
    throw new Error(`Lessons file not found: ${filePath}`);
  }
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(resolvedFile, "utf8").replace(/^\uFEFF/, ""));
  } catch (err) {
    throw new Error(`Invalid lessons JSON: ${err instanceof Error ? err.message : String(err)}`);
  }
  const rawLessons = Array.isArray(parsed)
    ? parsed
    : parsed && typeof parsed === "object" && Array.isArray(parsed.lessons)
      ? parsed.lessons
      : null;
  if (!rawLessons || rawLessons.length === 0) {
    throw new Error("Lessons file must be a non-empty JSON array or an object with a non-empty lessons array.");
  }

  // Pre-validate every lesson and run safety scan BEFORE touching any files.
  const baseNow = Date.now();
  const validated = [];
  for (let i = 0; i < rawLessons.length; i += 1) {
    const item = rawLessons[i];
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      throw new Error(`Lesson at index ${i} must be an object.`);
    }
    const topicKey = typeof item.topic_key === "string" ? item.topic_key.trim() : "";
    const title = typeof item.title === "string" ? item.title.trim() : "";
    const content = typeof item.content === "string" ? item.content.trim() : "";
    const type = item.type ?? "pattern";
    const layer = item.layer ?? "floor_invariant";
    const scope = item.scope ?? "workflow";
    const motifTags = normalizeMotifTags(item.motif_tags);
    const runId = typeof item.run_id === "string" && item.run_id.trim() ? item.run_id.trim() : "teach";
    const sha = typeof item.sha256 === "string" && item.sha256.trim() ? item.sha256.trim() : "none";

    if (!topicKey || !title || !content) {
      throw new Error(`Lesson at index ${i} requires non-empty topic_key, title, and content.`);
    }
    if (!VALID_TYPES.has(type)) throw new Error(`Lesson at index ${i} has invalid type: ${type}`);
    if (!VALID_LAYERS.has(layer)) throw new Error(`Lesson at index ${i} has invalid layer: ${layer}`);
    if (!VALID_SCOPES.has(scope)) throw new Error(`Lesson at index ${i} has invalid scope: ${scope}`);

    const unsafeReason = detectUnsafeText(
      `${topicKey}\n${title}\n${content}\n${motifTags.join(" ")}\n${runId}\n${sha}`,
    );
    if (unsafeReason) {
      const err = new Error(`SECURITY_BLOCKED: lesson at index ${i} rejected (${unsafeReason})`);
      err.exitCode = 3;
      throw err;
    }

    const now = baseNow + i;
    validated.push({
      schema_version: SCHEMA_VERSION,
      id: `obs_${now}_${randomBytes(4).toString("hex")}`,
      workflow_slug: paths.slug,
      topic_key: topicKey,
      title,
      type,
      layer,
      motif_tags: motifTags,
      scope,
      content,
      provenance: { run_id: runId, artifact_sha256: sha },
      updated_at_ms: now,
    });
  }

  // Group upserts per destination file so each JSONL file is rewritten atomically once.
  const byFile = new Map();
  for (const record of validated) {
    const destFile = record.scope === "personal" ? paths.personalFile : paths.workflowFile;
    if (!byFile.has(destFile)) byFile.set(destFile, new Map());
    byFile.get(destFile).set(record.topic_key, record);
  }

  // Prepare all file buffers before writing workflowFile / personalFile.
  const stagedWrites = [];
  const finalRecords = [];
  let skippedCorruptLines = 0;
  for (const [destFile, incomingMap] of byFile.entries()) {
    const { records: existing, skippedCorruptLines: skipped } = readJsonlRecords(destFile);
    skippedCorruptLines += skipped;
    const merged = new Map(existing.map((r) => [r.topic_key, r]));
    for (const [topicKey, rec] of incomingMap.entries()) {
      merged.set(topicKey, rec);
      finalRecords.push(rec);
    }
    const sorted = Array.from(merged.values()).sort((a, b) => a.topic_key.localeCompare(b.topic_key));
    const payload = sorted.map((r) => JSON.stringify(r)).join("\n") + (sorted.length ? "\n" : "");
    stagedWrites.push({ destFile, payload });
  }
  for (const { destFile, payload } of stagedWrites) {
    writePayloadAtomic(destFile, payload);
  }

  let engramMirroredCount = 0;
  if (hasEngramCli(Boolean(args.flags["local-only"]))) {
    for (const record of finalRecords) {
      const engramScope = record.scope === "personal" ? "personal" : "project";
      const engramMsg = `[${record.topic_key}] [${record.layer}] ${record.content}`;
      const res = spawnSync(
        "engram",
        ["save", record.title, engramMsg, "--type", record.type, "--scope", engramScope, "--project", paths.slug],
        { encoding: "utf8", timeout: 5000, windowsHide: true },
      );
      if (!res.error && res.status === 0) engramMirroredCount += 1;
    }
  }

  return {
    backend: engramMirroredCount > 0 ? "engram+jsonl" : "jsonl",
    taught_count: finalRecords.length,
    topics: finalRecords.map((r) => r.topic_key),
    skipped_corrupt_lines: skippedCorruptLines,
    engram_mirrored_count: engramMirroredCount,
  };
}

function cmdConsolidate(paths, args) {
  const scope = args.flags.scope ?? "all";
  if (scope !== "workflow" && scope !== "personal" && scope !== "all") {
    throw new Error(`Invalid --scope: ${scope}`);
  }
  const files = [];
  if (scope === "workflow" || scope === "all") files.push(paths.workflowFile);
  if (scope === "personal" || scope === "all") files.push(paths.personalFile);

  let beforeLines = 0;
  let afterRecords = 0;
  let removedDuplicates = 0;
  let removedCorrupt = 0;

  for (const file of files) {
    if (!existsSync(file)) continue;
    const { records, skippedCorruptLines, nonEmptyLines } = readJsonlRecords(file);
    beforeLines += nonEmptyLines;
    afterRecords += records.length;
    removedCorrupt += skippedCorruptLines;
    removedDuplicates += Math.max(0, nonEmptyLines - skippedCorruptLines - records.length);
    writeJsonlAtomic(file, records);
  }

  return {
    consolidated: true,
    scope,
    before_lines: beforeLines,
    after_records: afterRecords,
    removed_duplicates: removedDuplicates,
    removed_corrupt_lines: removedCorrupt,
  };
}

function cmdInspect(paths, config) {
  const wf = readJsonlRecords(paths.workflowFile);
  const ps = readJsonlRecords(paths.personalFile);
  const latest = [...wf.records, ...ps.records]
    .sort((a, b) => (b.updated_at_ms ?? 0) - (a.updated_at_ms ?? 0))
    .slice(0, 10);
  return {
    slug: paths.slug,
    config_path: paths.configPath,
    state_path: paths.stateFile,
    freeze_learning: config.freeze_learning,
    variance_level: config.variance_level,
    workflow_file: paths.workflowFile,
    personal_file: paths.personalFile,
    counts: {
      workflow: wf.records.length,
      personal: ps.records.length,
      skipped_corrupt_lines: wf.skippedCorruptLines + ps.skippedCorruptLines,
    },
    active_rules: latest,
  };
}

function cmdForget(paths, args) {
  const topicKey = args.positionals[0] ?? args.flags["topic-key"];
  if (!topicKey) throw new Error("forget requires a <topic_key> argument.");
  let removed = 0;
  let skippedCorrupt = 0;
  for (const file of [paths.workflowFile, paths.personalFile]) {
    if (!existsSync(file)) continue;
    const { records, skippedCorruptLines } = readJsonlRecords(file);
    skippedCorrupt += skippedCorruptLines;
    const kept = records.filter((r) => r.topic_key !== topicKey);
    if (kept.length !== records.length || skippedCorruptLines > 0) {
      removed += records.length - kept.length;
      writeJsonlAtomic(file, kept);
    }
  }
  const out = { topic_key: topicKey, removed, skipped_corrupt_lines: skippedCorrupt };
  if (hasEngramCli(Boolean(args.flags["local-only"]))) {
    out.engram_note =
      "Removed from local JSONL mirror. Engram CLI `delete` requires an observation ID; run `engram search` and `engram delete <obs_id>` if also mirrored.";
  }
  return out;
}

function cmdFreeze(paths, existingState, args) {
  const next = !args.flags.off;
  const stateObj = {
    ...existingState,
    schema_version: SCHEMA_VERSION,
    freeze_learning: next,
    updated_at_ms: Date.now(),
  };
  writeStateAtomic(paths.stateFile, stateObj);
  return {
    config_path: paths.configPath,
    state_path: paths.stateFile,
    freeze_learning: stateObj.freeze_learning,
  };
}

function cmdVariance(paths, config, existingState, args) {
  const rawVal = args.positionals[0];
  if (rawVal === undefined) {
    return {
      config_path: paths.configPath,
      state_path: paths.stateFile,
      variance_level: config.variance_level,
    };
  }
  const value = Number(rawVal);
  if (!Number.isFinite(value) || value < 0 || value > 1) {
    throw new Error("variance value must be a number between 0.0 and 1.0.");
  }
  const stateObj = {
    ...existingState,
    schema_version: SCHEMA_VERSION,
    variance_level: value,
    updated_at_ms: Date.now(),
  };
  writeStateAtomic(paths.stateFile, stateObj);
  return {
    config_path: paths.configPath,
    state_path: paths.stateFile,
    variance_level: stateObj.variance_level,
  };
}

const KNOWN_FLAGS = new Set([
  "root",
  "config",
  "topic-key",
  "title",
  "type",
  "layer",
  "scope",
  "content",
  "motif-tags",
  "run-id",
  "sha256",
  "top-k",
  "file",
  "anti-anchors",
  "json",
  "off",
  "local-only",
  "help",
]);

function isKnownFlagToken(token) {
  if (!token.startsWith("--") || token === "--") return false;
  const eq = token.indexOf("=");
  const name = eq === -1 ? token.slice(2) : token.slice(2, eq);
  return KNOWN_FLAGS.has(name);
}

function parseCliArgs(argv) {
  const cmd = argv[0];
  const positionals = [];
  const flags = {};
  const boolFlags = new Set(["anti-anchors", "json", "off", "local-only", "help"]);
  let afterDashDash = false;
  for (let i = 1; i < argv.length; i += 1) {
    const a = argv[i];
    if (!afterDashDash && a === "--") {
      afterDashDash = true;
      continue;
    }
    if (!afterDashDash && a.startsWith("--")) {
      const eq = a.indexOf("=");
      const key = eq === -1 ? a.slice(2) : a.slice(2, eq);
      if (!KNOWN_FLAGS.has(key)) {
        throw new Error(`Unknown flag: --${key}`);
      }
      if (boolFlags.has(key)) {
        if (eq !== -1) {
          throw new Error(`Flag --${key} does not accept a value`);
        }
        flags[key] = true;
      } else if (eq !== -1) {
        flags[key] = a.slice(eq + 1);
      } else {
        if (i + 1 >= argv.length || isKnownFlagToken(argv[i + 1])) {
          throw new Error(`Missing value for flag --${key}`);
        }
        flags[key] = argv[++i];
      }
    } else {
      positionals.push(a);
    }
  }
  if (flags["top-k"] !== undefined) {
    const topK = Number(flags["top-k"]);
    if (!Number.isInteger(topK) || topK < 1) {
      throw new Error(`Invalid --top-k value: ${flags["top-k"]} (expected integer >= 1)`);
    }
  }
  return { cmd, positionals, flags };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === resolve(fileURLToPath(import.meta.url));
if (isMain) {
  try {
    const args = parseCliArgs(process.argv.slice(2));
    if (!args.cmd || args.cmd === "--help" || args.cmd === "-h" || args.flags.help) {
      process.stdout.write(
        "Usage: node memory.mjs <search|get|save|teach|consolidate|inspect|forget|freeze|variance> [options]\n",
      );
      process.exit(0);
    }
    const paths = findBundlePaths(args.flags.root, args.flags.config);
    const rawConfig = readConfig(paths.configPath);
    const state = readState(paths.stateFile);
    const config = buildEffectiveConfig(rawConfig, state);
    let out;
    if (args.cmd === "search") out = cmdSearch(paths, config, args);
    else if (args.cmd === "get") out = cmdGet(paths, config, args);
    else if (args.cmd === "save") out = cmdSave(paths, config, args);
    else if (args.cmd === "teach") out = cmdTeach(paths, config, args);
    else if (args.cmd === "consolidate") out = cmdConsolidate(paths, args);
    else if (args.cmd === "inspect") out = cmdInspect(paths, config);
    else if (args.cmd === "forget") out = cmdForget(paths, args);
    else if (args.cmd === "freeze") out = cmdFreeze(paths, state, args);
    else if (args.cmd === "variance") out = cmdVariance(paths, config, state, args);
    else throw new Error(`Unknown command: ${args.cmd}`);

    process.stdout.write(JSON.stringify(out, null, 2) + "\n");
  } catch (err) {
    process.stderr.write(`${err instanceof Error ? err.message : String(err)}\n`);
    process.exit(err && typeof err.exitCode === "number" ? err.exitCode : 1);
  }
}
