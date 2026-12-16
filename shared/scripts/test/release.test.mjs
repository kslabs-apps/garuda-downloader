import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { DEV_EXTENSION_ID, EXTENSION_ID, extensionId } from "../extension-id.mjs";
import { changelogSection, headingOf, macSigning, notes, FFMPEG } from "../release-notes.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");

test("the manifest key gives the extension ID the native host accepts", () => {
  const { key } = JSON.parse(readFileSync(join(root, "extension/manifest.json"), "utf8"));
  assert.equal(extensionId(key), EXTENSION_ID);
  // The same ID is the one the Rust side allows.
  assert.match(readFileSync(join(root, "src-tauri/src/handoff.rs"), "utf8"), new RegExp(`"${EXTENSION_ID}"`));
});

const CL = "# Changelog\n\n## [Unreleased]\n\n## [0.2.0] - 2027-01-01\n\n- two\n\n## [0.1.0] - 2026-11-21\n\n### Added\n\n- one\n";

test("the changelog section for a version is found, and a missing one fails", () => {
  assert.equal(changelogSection(CL, "0.1.0"), "### Added\n\n- one");
  assert.equal(changelogSection(CL, "0.2.0"), "- two");
  assert.throws(() => changelogSection(CL, "0.3.0"), /no section for 0\.3\.0/);
  assert.throws(() => changelogSection(CL, "0.1"), /no section/);
});

test("a CRLF changelog gives the same sections, with LF line ends", () => {
  const crlf = CL.replace(/\n/g, "\r\n");
  assert.equal(changelogSection(crlf, "0.1.0"), "### Added\n\n- one");
  assert.equal(changelogSection(crlf, "0.2.0"), "- two");
});

test("the notes match how the files were signed", () => {
  const adhoc = notes(CL, "0.1.0", "all", "ad-hoc");
  assert.match(adhoc, /not signed with an Apple Developer ID/);
  assert.match(adhoc, /Open Anyway/);
  assert.doesNotMatch(adhoc, /notarised by Apple/);
  assert.match(adhoc, /once a day/);
  const signed = notes(CL, "0.1.0", "all", "developer-id");
  assert.match(signed, /notarised by Apple/);
  assert.doesNotMatch(signed, /Open Anyway/);
  assert.throws(() => notes(CL, "0.1.0", "all", "maybe"), /unknown macOS signing/);
  assert.throws(() => notes(CL, "0.1.0", "linux"), /unknown platform/);
  for (const n of [adhoc, signed]) {
    assert.match(n, /windows-x64-setup\.exe/);
    assert.match(n, /extension-v0\.1\.0\.zip/);
    assert.doesNotMatch(n, /SHA256SUMS/);
    assert.match(n, /gh attestation verify <file> -R kslabs-apps\/garuda-downloader --signer-workflow kslabs-apps\/ks-utility\/\.github\/workflows\/tauri-app-release-publish\.yml/);
    assert.ok(n.includes(`built from ffmpeg ${FFMPEG.version}. Its exact source is attached as \`ffmpeg-${FFMPEG.version}.tar.xz\` (from ${FFMPEG.source}, SHA-256 \`${FFMPEG.sha256}\`)`));
  }
  // Apple silicon only; Windows is no longer labelled Beta (owner, 2026-12-06).
  for (const n of [adhoc, signed]) {
    assert.doesNotMatch(n, /macos-x64/);
    assert.match(n, /Windows 10 and 11\n/);
    assert.doesNotMatch(n, /Beta/);
  }
  // The real changelog has the section for the first release.
  assert.ok(changelogSection(readFileSync(join(root, "..", "CHANGELOG.md"), "utf8"), "0.1.2").length > 0);
});

test("a platform release has its own changelog heading and only its own files", () => {
  const cl = "## [Chrome 0.3.0] - 2027-02-01\n\n- ext\n\n## [macOS 0.2.1] - 2027-01-02\n\n- mac\n\n## [Windows 0.2.1] - 2027-01-02\n\n- win\n";
  assert.equal(headingOf("0.2.1", "mac"), "macOS 0.2.1");
  assert.equal(headingOf("0.2.1", "all"), "0.2.1");
  const mac = notes(cl, "0.2.1", "mac", "ad-hoc");
  assert.match(mac, /^- mac\n/);
  assert.match(mac, /macos-arm64\.dmg/);
  assert.match(mac, /ffmpeg-/);
  assert.doesNotMatch(mac, /Windows|Chrome extension/);
  const win = notes(cl, "0.2.1", "windows");
  assert.match(win, /^- win\n/);
  assert.match(win, /setup\.exe/);
  assert.match(win, /ffmpeg-/);
  assert.doesNotMatch(win, /macOS|\.dmg|Chrome extension/);
  const ext = notes(cl, "0.3.0", "chrome");
  assert.match(ext, /^- ext\n/);
  assert.match(ext, /extension-v0\.3\.0\.zip/);
  assert.doesNotMatch(ext, /\.dmg|\.exe|ffmpeg/);
});

test("the macOS signing is read from the build job's file", () => {
  const dir = mkdtempSync(join(tmpdir(), "ksdm-notes-"));
  try {
    assert.throws(() => macSigning(dir), /expected one signing-macos-arm64\.txt/);
    mkdirSync(join(dir, "mac-arm64"));
    writeFileSync(join(dir, "mac-arm64", "signing-macos-arm64.txt"), "ad-hoc\n");
    assert.equal(macSigning(dir), "ad-hoc");
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("the DEV build has its own identity everywhere, and production keeps its own", () => {
  const prod = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  const devConf = JSON.parse(readFileSync(join(root, "src-tauri/tauri.dev.conf.json"), "utf8"));
  const dev = JSON.parse(readFileSync(join(root, "extension/dev.json"), "utf8"));
  // Production never changes its identifiers.
  assert.equal(prod.identifier, "com.ks.downloadmanager");
  assert.equal(prod.productName, "Garuda Downloader");
  assert.equal(EXTENSION_ID, "ikplfdbdfikcokpegkapjdedlgifmkbe");
  // DEV: its own identifier, name, feature, icons, upgrade code and extension.
  assert.equal(devConf.identifier, "com.ks.downloadmanager.dev");
  assert.equal(devConf.productName, "Garuda Downloader DEV");
  assert.deepEqual(devConf.build.features, ["dev", "ks-selftest"]);
  assert.ok(devConf.bundle.icon.every((i) => i.startsWith("icons-dev/")));
  assert.match(devConf.bundle.windows.wix.upgradeCode, /^[0-9a-f-]{36}$/);
  assert.equal(dev.host, devConf.identifier);
  assert.equal(extensionId(dev.key), DEV_EXTENSION_ID);
  assert.notEqual(DEV_EXTENSION_ID, EXTENSION_ID);
  const rust = readFileSync(join(root, "src-tauri/src/handoff.rs"), "utf8");
  assert.match(rust, new RegExp(`feature = "dev"\\)\\]\\npub const EXTENSION_ID: &str = "${DEV_EXTENSION_ID}"`));
  assert.match(rust, new RegExp(`feature = "dev"\\)\\]\\npub const BUNDLE_ID: &str = "${devConf.identifier.replace(/\./g, "\\.")}"`));
});

test("the self-test is in DEV builds only", () => {
  for (const f of ["tauri.conf.json", "tauri.macos.conf.json", "tauri.windows.conf.json"]) {
    assert.equal(JSON.parse(readFileSync(join(root, "src-tauri", f), "utf8")).build?.features, undefined, f);
  }
  const cargo = readFileSync(join(root, "src-tauri/Cargo.toml"), "utf8");
  // The one place that names it: the app's own feature, off by default.
  assert.deepEqual(cargo.match(/^(?!#).*ks-selftest.*$/gm), ['ks-selftest = ["ks-utility/ks-selftest"]']);
  assert.doesNotMatch(cargo, /^default\s*=/m);
  assert.doesNotMatch(readFileSync(join(root, "src-tauri/engine/Cargo.toml"), "utf8"), /ks-selftest/);
  assert.match(readFileSync(join(root, "src-tauri/src/lib.rs"), "utf8"), /all\(feature = "ks-selftest", not\(feature = "dev"\)\)\)\]\ncompile_error!/);
});

test("no push or pull request starts a macOS job in CI", () => {
  const ci = readFileSync(join(root, "../.github/workflows/ci.yml"), "utf8");
  assert.match(ci, /^\s*branches:\s*\[main\]/m);
  assert.doesNotMatch(ci, /branches:\s*\[dev\]|refs\/heads\/dev/);
  assert.match(ci, /^  pull_request:/m);
  const jobs = ci.slice(ci.indexOf("\njobs:\n")).split(/\n(?=  [a-z-]+:\n)/).slice(1);
  const mac = jobs.filter((j) => /macos-/.test(j));
  assert.equal(mac.length, 2);
  for (const j of mac) assert.match(j, /^    if: github\.event_name == 'workflow_dispatch'$/m);
});

test("release callers use @release, production environment, verify-installer, verified and ci-passed-mac", () => {
  const rel = readFileSync(join(root, "../.github/workflows/release.yml"), "utf8");
  const bump = readFileSync(join(root, "../.github/workflows/ks-utility-bump.yml"), "utf8");
  for (const text of [rel, bump]) {
    const refs = [...text.matchAll(/kslabs-apps\/ks-utility\/\.github\/(?:workflows|actions)\/[^\s]+@([^\s]+)/g)].map((m) => m[1]);
    assert.ok(refs.length > 0);
    assert.ok(refs.every((r) => r === "release"), `expected @release only, got ${refs.join(", ")}`);
  }
  assert.match(rel, /tauri-app-release-approve\.yml@release/);
  assert.match(rel, /environment:\s*\$\{\{\s*needs\.check\.outputs\.rehearsal != 'true' && 'production' \|\| ''\s*\}\}/);
  assert.match(rel, /verify-installer@release/);
  assert.match(rel, /verified:\s*\$\{\{\s*needs\.mac\.outputs\.verified\s*\}\}\$\{\{\s*needs\.windows\.outputs\.verified\s*\}\}/);
  assert.equal((rel.match(/ci-passed-mac/g) ?? []).length, 4);
  assert.match(rel, /publish:[\s\S]*?secrets:\s*inherit/);
});

test("a DEV build's notes say so and name the DEV files", () => {
  const dev = notes(CL, "0.1.0", "all", "ad-hoc", { dev: true });
  assert.match(dev, /^\*\*DEV build 0\.1\.0\*\*/);
  assert.match(dev, /ks-download-manager-dev-v0\.1\.0-macos-arm64\.dmg/);
  assert.match(dev, /ks-download-manager-dev-v0\.1\.0-windows-x64-setup\.exe/);
  assert.match(dev, /ks-download-manager-dev-extension-v0\.1\.0\.zip/);
  assert.doesNotMatch(dev, /ks-download-manager-v0\.1\.0/);
  assert.doesNotMatch(notes(CL, "0.1.0", "all", "ad-hoc"), /DEV build|ks-download-manager-dev/);
  // The DEV files carry the DEV version with its commit, as ks-utility names them.
  const named = notes(CL, "0.1.0", "all", "ad-hoc", { dev: "0.1.0-dev+abc1234" });
  assert.match(named, /ks-download-manager-dev-0\.1\.0-dev\+abc1234-macos-arm64\.dmg/);
  assert.match(named, /ks-download-manager-dev-0\.1\.0-dev\+abc1234-windows-x64-setup\.exe/);
  assert.match(named, /ks-download-manager-dev-0\.1\.0-dev\+abc1234-extension\.zip/);
});

test("Windows production installer uninstalls the previous KS Download Manager install only", () => {
  const winConf = JSON.parse(readFileSync(join(root, "src-tauri/tauri.windows.conf.json"), "utf8"));
  const devConf = JSON.parse(readFileSync(join(root, "src-tauri/tauri.dev.conf.json"), "utf8"));
  assert.equal(winConf.bundle.windows.nsis.installerHooks, "../../desktop/windows/installer/hooks.nsh");
  assert.equal(devConf.bundle.windows.nsis.installerHooks, "../../desktop/windows/installer/hooks-dev.nsh");
  const prodHooks = readFileSync(join(root, "../desktop/windows/installer/hooks.nsh"), "utf8");
  const devHooks = readFileSync(join(root, "../desktop/windows/installer/hooks-dev.nsh"), "utf8");
  assert.match(prodHooks, /!macro NSIS_HOOK_PREINSTALL/);
  assert.match(prodHooks, /StrCmp "\$\{BUNDLEID\}" "com\.ks\.downloadmanager"/);
  assert.match(prodHooks, /HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\KS Download Manager" "UninstallString"/);
  assert.match(prodHooks, /\$LOCALAPPDATA\\KS Download Manager\\uninstall\.exe/);
  assert.match(prodHooks, /ExecWait '"\$1" \/S _\?=\$LOCALAPPDATA\\KS Download Manager'/);
  assert.doesNotMatch(devHooks, /NSIS_HOOK_PREINSTALL|KS Download Manager/);
  const prodNotes = notes(CL, "0.1.0", "all", "ad-hoc");
  assert.match(prodNotes, /upgrading from \*\*KS Download Manager\*\*/);
  assert.doesNotMatch(notes(CL, "0.1.0", "all", "ad-hoc", { dev: true }), /upgrading from \*\*KS Download Manager\*\*/);
});
