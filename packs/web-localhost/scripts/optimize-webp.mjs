#!/usr/bin/env node
/**
 * optimize-webp.mjs — Optional Compile-Mode helper for Web assets.
 * Detects a local Chromium/Edge binary and reports whether optional .webp
 * transcoding is available; gracefully retains .png/.svg when unavailable.
 *
 * Node v20.12+ / v22 LTS standard library only.
 */

import { existsSync } from "node:fs";
import { readdirSync } from "node:fs";
import { join, resolve } from "node:path";

function detectBrowser() {
  const candidates =
    process.platform === "win32"
      ? [
          "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
          "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        ]
      : process.platform === "darwin"
        ? [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
          ]
        : ["/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome"];

  return candidates.find((p) => existsSync(p)) ?? null;
}

function listAssets(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isFile() && /\.(png|svg|jpe?g|webp)$/i.test(d.name))
    .map((d) => join(dir, d.name));
}

const args = process.argv.slice(2);
const dirIdx = args.indexOf("--dir");
const targetDir = resolve(dirIdx >= 0 && args[dirIdx + 1] ? args[dirIdx + 1] : ".");
const browser = detectBrowser();
const assets = listAssets(targetDir);

const report = {
  target_dir: targetDir,
  browser_detected: Boolean(browser),
  mode: browser ? "browser_available_retain_or_transcode" : "fallback_retain_png_svg",
  assets_found: assets.length,
  retained_files: assets,
};

process.stdout.write(JSON.stringify(report, null, 2) + "\n");
