// Regression checks for Garuda v0.10.0 sidecar slimming: quickjs-ng replaces deno,
// ffprobe is dropped (pure-Rust ks_utility::media::probe_file), and ffmpeg is mux-only.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const scriptsDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const sharedDir = join(scriptsDir, "..");
const repoDir = join(sharedDir, "..");

test("sidecars.json pins quickjs-ng v0.19.0 with SHA-256 checksums and drops deno", () => {
  const pins = JSON.parse(readFileSync(join(sharedDir, "src-tauri/sidecars.json"), "utf8"));
  assert.equal(pins.deno, undefined);
  assert.equal(pins.quickjs.version, "0.19.0");
  for (const key of ["license", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]) {
    assert.match(pins.quickjs[key].url, /^https:\/\//);
    assert.match(pins.quickjs[key].sha256, /^[0-9a-f]{64}$/);
  }
  assert.equal(existsSync(join(scriptsDir, "deno-notices.mjs")), false);
  assert.equal(existsSync(join(repoDir, "desktop/mac/signing/deno.entitlements.plist")), false);
});

test("tauri.conf.json bundles only qjs and ffmpeg as externalBin", () => {
  const conf = JSON.parse(readFileSync(join(sharedDir, "src-tauri/tauri.conf.json"), "utf8"));
  assert.deepEqual(conf.bundle.externalBin, ["binaries/qjs", "binaries/ffmpeg"]);
});

test("build-ffmpeg.sh configures an LGPL mux-only static ffmpeg without ffprobe", () => {
  const sh = readFileSync(join(scriptsDir, "build-ffmpeg.sh"), "utf8");
  assert.match(sh, /--disable-everything/);
  assert.match(sh, /--disable-ffprobe/);
  assert.match(sh, /--enable-ffmpeg/);
  assert.match(sh, /--disable-gpl --disable-nonfree/);
  assert.match(sh, /--enable-bsf=.*aac_adtstoasc/);
  assert.match(sh, /--enable-protocol=.*https.*tls/);
  assert.match(sh, /--enable-decoder=.*h264.*aac/);
  assert.match(sh, /CONFIG_FFMPEG 1/);
  assert.match(sh, /for flag in GPL NONFREE FFPROBE/);
  assert.doesNotMatch(sh, /--enable-ffprobe/);
  assert.doesNotMatch(sh, /ffprobe\.exe/);
});

test("scripts and workflows replace deno and ffprobe references with qjs and quickjs-LICENSE.txt", () => {
  const sidecars = readFileSync(join(scriptsDir, "sidecars.mjs"), "utf8");
  const sign = readFileSync(join(scriptsDir, "sign-macos.sh"), "utf8");
  const winTest = readFileSync(join(scriptsDir, "test-windows-installer.sh"), "utf8");
  const relNotes = readFileSync(join(scriptsDir, "release-notes.mjs"), "utf8");
  const ci = readFileSync(join(repoDir, ".github/workflows/ci.yml"), "utf8");
  const rel = readFileSync(join(repoDir, ".github/workflows/release.yml"), "utf8");

  for (const [name, src] of [["sidecars.mjs", sidecars], ["sign-macos.sh", sign], ["test-windows-installer.sh", winTest], ["ci.yml", ci], ["release.yml", rel]]) {
    assert.doesNotMatch(src, /deno-notices\.mjs|deno-THIRD-PARTY\.txt|deno-LICENSE\.md|deno\.entitlements\.plist/, name);
    assert.doesNotMatch(src, /\/deno\b|deno-x86_64|deno\.exe|ffprobe-x86_64|ffprobe\.exe|\/ffprobe\b/, name);
  }
  assert.match(sidecars, /quickjs-LICENSE\.txt/);
  assert.match(sign, /Contents\/MacOS\/qjs/);
  assert.doesNotMatch(sign, /--entitlements[^\n]*qjs/);
  assert.match(winTest, /quickjs-LICENSE\.txt/);
  assert.match(winTest, /qjs\.exe/);
  assert.doesNotMatch(relNotes, /ffprobe/);
  assert.match(rel, /quickjs-LICENSE\.txt/);
});
