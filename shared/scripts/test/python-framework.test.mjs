import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { pruneMacosPythonFramework } from "../sidecars.mjs";

const scriptsDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const sidecarsSrc = readFileSync(join(scriptsDir, "sidecars.mjs"), "utf8");
const signScript = join(scriptsDir, "sign-macos.sh");

function makeFakeYtDlpLayout(ytDir) {
  const internal = join(ytDir, "_internal");
  const ver = join(internal, "Python.framework", "Versions", "3.14");
  mkdirSync(ver, { recursive: true });
  writeFileSync(join(internal, "Python.framework", "Python"), "spare");
  writeFileSync(join(ver, "Python"), "spare");
  writeFileSync(join(internal, "Python"), "runtime");
  writeFileSync(join(ytDir, "yt-dlp_macos"), "bin");
}

test("sidecars.mjs prunes _internal/Python.framework on macOS and preserves runtime files", () => {
  assert.match(sidecarsSrc, /if\s*\(!windows\)\s*\{?\s*pruneMacosPythonFramework\(join\(out,\s*"yt-dlp"\)\)/);

  const dir = mkdtempSync(join(tmpdir(), "ks-sidecars-prune-"));
  try {
    makeFakeYtDlpLayout(dir);
    pruneMacosPythonFramework(dir);
    assert.equal(existsSync(join(dir, "_internal", "Python.framework")), false);
    assert.equal(readFileSync(join(dir, "_internal", "Python"), "utf8"), "runtime");
    assert.equal(readFileSync(join(dir, "yt-dlp_macos"), "utf8"), "bin");

    // Idempotent when already absent.
    pruneMacosPythonFramework(dir);
    assert.equal(existsSync(join(dir, "_internal", "Python.framework")), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("sign-macos.sh removes _internal/Python.framework unconditionally for ad-hoc and real identities", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-sign-prune-"));
  try {
    const fakeBin = join(dir, "bin");
    mkdirSync(fakeBin, { recursive: true });
    const mockCodesign = join(fakeBin, "codesign");
    writeFileSync(mockCodesign, "#!/bin/sh\nexit 0\n");
    chmodSync(mockCodesign, 0o755);

    const env = { ...process.env, PATH: `${fakeBin}:${process.env.PATH}` };

    for (const identity of ["-", "Developer ID Application: Test (TEAM123456)"]) {
      const app = join(dir, `Garuda-${identity === "-" ? "adhoc" : "devid"}.app`);
      const yt = join(app, "Contents", "Resources", "yt-dlp");
      const macos = join(app, "Contents", "MacOS");
      makeFakeYtDlpLayout(yt);
      mkdirSync(macos, { recursive: true });
      writeFileSync(join(macos, "deno"), "bin");
      writeFileSync(join(macos, "ffmpeg"), "bin");
      writeFileSync(join(macos, "ffprobe"), "bin");

      const out = execFileSync("sh", [signScript, app, identity], { env, encoding: "utf8" });
      assert.equal(existsSync(join(yt, "_internal", "Python.framework")), false);
      assert.equal(existsSync(join(yt, "_internal", "Python")), true);
      assert.equal(existsSync(join(yt, "yt-dlp_macos")), true);
      assert.match(out, /files that could not be signed: 0/);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
