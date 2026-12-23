import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const script = path.resolve(here, "../test-windows-installer.sh");
const tauriConf = JSON.parse(
  fs.readFileSync(path.resolve(here, "../../src-tauri/tauri.conf.json"), "utf8"),
);

function makeSandbox() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "garuda-guard-test-"));
  const localAppData = path.join(root, "LocalAppData");
  const appData = path.join(root, "AppData");
  const programFiles = path.join(root, "ProgramFiles");
  fs.mkdirSync(localAppData, { recursive: true });
  fs.mkdirSync(appData, { recursive: true });
  fs.mkdirSync(programFiles, { recursive: true });
  const marker = path.join(root, "installer-ran.txt");
  const fakeSetup = path.join(root, "fake-setup.sh");
  fs.writeFileSync(fakeSetup, `#!/bin/sh\necho ran > "${marker}"\n`, { mode: 0o755 });
  return { root, localAppData, appData, programFiles, marker, fakeSetup };
}

function escapeRe(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function toPosixLike(p) {
  if (process.platform === "win32") {
    const cyg = spawnSync("cygpath", ["-u", p], { encoding: "utf8" });
    if (cyg.status === 0 && cyg.stdout.trim()) return cyg.stdout.trim();
  }
  return p;
}

test("refuses when an existing install directory is present in LOCALAPPDATA", () => {
  const sb = makeSandbox();
  try {
    const conflict = path.join(sb.localAppData, tauriConf.productName);
    fs.mkdirSync(conflict, { recursive: true });
    const res = spawnSync("bash", [script, sb.fakeSetup], {
      env: {
        ...process.env,
        LOCALAPPDATA: sb.localAppData,
        APPDATA: sb.appData,
        PROGRAMFILES: sb.programFiles,
      },
      encoding: "utf8",
    });
    assert.notEqual(res.status, 0);
    assert.match(res.stderr, new RegExp(escapeRe(toPosixLike(conflict))));
    assert.equal(fs.existsSync(sb.marker), false, "installer must not run");
  } finally {
    fs.rmSync(sb.root, { recursive: true, force: true });
  }
});

test("refuses when an existing app data directory is present in APPDATA", () => {
  const sb = makeSandbox();
  try {
    const conflict = path.join(sb.appData, tauriConf.identifier);
    fs.mkdirSync(conflict, { recursive: true });
    const res = spawnSync("bash", [script, sb.fakeSetup], {
      env: {
        ...process.env,
        LOCALAPPDATA: sb.localAppData,
        APPDATA: sb.appData,
        PROGRAMFILES: sb.programFiles,
      },
      encoding: "utf8",
    });
    assert.notEqual(res.status, 0);
    assert.match(res.stderr, new RegExp(escapeRe(toPosixLike(conflict))));
    assert.equal(fs.existsSync(sb.marker), false, "installer must not run");
  } finally {
    fs.rmSync(sb.root, { recursive: true, force: true });
  }
});
