import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const sharedDir = join(here, "..", "..");
const testDir = join(sharedDir, "test");

function collectMjsFiles(dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...collectMjsFiles(full));
    else if (entry.name.endsWith(".mjs")) out.push(full);
  }
  return out;
}

test("every Vite createServer call in shared/test/ uses an isolated temp cacheDir and removes it", () => {
  const viteFiles = collectMjsFiles(testDir).filter((file) => {
    const src = readFileSync(file, "utf8");
    return /from\s+["']vite["']/.test(src) && src.includes("createServer(");
  });

  assert.ok(viteFiles.length >= 2, `expected at least 2 Vite test files, found ${viteFiles.length}`);

  for (const file of viteFiles) {
    const rel = relative(sharedDir, file);
    const src = readFileSync(file, "utf8");
    assert.match(src, /mkdtempSync\(join\(tmpdir\(\),\s*["']ksdm-vite-["']\)\)/, `${rel} must create a unique temp Vite cacheDir`);
    assert.match(src, /createServer\(\{[\s\S]*?\bcacheDir\s*:\s*viteCache\b/, `${rel} must pass cacheDir: viteCache to createServer`);
    assert.match(src, /rmSync\(\s*viteCache\s*,\s*\{\s*recursive:\s*true\s*,\s*force:\s*true/, `${rel} must remove viteCache on cleanup`);
  }
});

test("startChrome cleans up viteCache if startup fails before returning", () => {
  const chromeHelper = join(testDir, "support", "chrome.mjs");
  assert.ok(existsSync(chromeHelper));
  const src = readFileSync(chromeHelper, "utf8");
  assert.match(src, /const cleanup = async \(\) => \{[\s\S]*rmSync\(viteCache,/, "cleanup must remove viteCache");
  assert.match(src, /catch\s*\([^)]*\)\s*\{\s*await cleanup\(\);\s*throw\s+/, "startChrome must run cleanup when startup throws");
});
