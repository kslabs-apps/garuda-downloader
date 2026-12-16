// The release asks for the self-test of the DEV build, and proves the released app has none
// (specs/self-test.md). The word lists and the DEV-only rules are also tested in release.test.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { selfTestIn } from "../check-no-selftest.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const workflow = (f) => readFileSync(join(root, "..", ".github", "workflows", f), "utf8").replace(/\r/g, "");

test("check-no-selftest finds the word in a name, a page and a program", () => {
  const dir = mkdtempSync(join(tmpdir(), "ksdm-noselftest-"));
  try {
    mkdirSync(join(dir, "assets"));
    writeFileSync(join(dir, "index.html"), "<p>hello</p>");
    assert.deepEqual(selfTestIn(dir), { found: [], read: 1 });
    writeFileSync(join(dir, "assets", "selftest-abc.js"), "x");
    writeFileSync(join(dir, "app.bin"), Buffer.concat([Buffer.from([0, 255, 254]), Buffer.from("KS_SELFTEST"), Buffer.from([0])]));
    assert.equal(selfTestIn(dir).found.length, 2);
    assert.equal(selfTestIn(join(dir, "app.bin")).found.length, 1);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("every self-test list step is a step the app reports", () => {
  const ids = JSON.parse(readFileSync(join(root, "..", "selftest-required.json"), "utf8"));
  assert.equal(new Set(ids).size, ids.length);
  const code = readFileSync(join(root, "src-tauri/src/selftest/mod.rs"), "utf8");
  for (const id of ids) assert.ok(code.includes(`"${id}"`), `${id} is not in the self-test code`);
});

test("a release asks for the self-test of the DEV build and proves the released app has none", () => {
  const wf = workflow("release.yml");
  const [mac, windows] = wf.split("\n  mac:\n")[1].split("\n  publish:\n")[0].split("\n  windows:\n");
  for (const [name, job, file] of [["mac", mac, "KSDM_SELFTEST_DMG"], ["windows", windows, "KSDM_SELFTEST_SETUP"]]) {
    assert.match(job, /verified: \$\{\{ steps\.verify\.outputs\.verified \}\}/, name);
    assert.match(job, /uses: kslabs-apps\/ks-utility\/\.github\/actions\/verify-installer@release/, name);
    assert.match(job, /self-test-app: ks-download-manager$/m, name);
    assert.match(job, new RegExp(`self-test-file: \\$\\{\\{ env\\.${file} && format\\('shared/\\{0\\}', env\\.${file}\\) \\|\\| '' \\}\\}`), name);
    assert.match(job, /self-test-timeout: "\d+"/, name);
    assert.match(job, /renamed-from: "KS Download Manager"/, name);
    assert.match(job, /check-no-selftest\.mjs dist /, name);
    assert.match(job, /No self-test in the production app\n\s+if: needs\.check\.outputs\.variant != 'dev'/, name);
    assert.ok(job.indexOf("check-no-selftest") < job.indexOf("Build the DEV"), `${name}: checked before the DEV build`);
    // Only a release builds the extra DEV app; the DEV config is on the same command.
    for (const line of job.split("\n").filter((l) => l.includes("tauri build") && l.includes("--bundles"))) {
      if (!line.includes("$KSDM_CONFIG")) assert.match(line, /tauri\.dev\.conf\.json/, line.trim());
    }
  }
  assert.match(wf, /verified: \$\{\{ needs\.mac\.outputs\.verified \}\}\$\{\{ needs\.windows\.outputs\.verified \}\}/);
  assert.match(wf, /require-self-test: \$\{\{ needs\.check\.outputs\.variant == 'prod' \}\}/);
  assert.match(wf, /^      renamed-from: "KS Download Manager"$/m);
  assert.equal((wf.match(/renamed-from: "KS Download Manager"/g) ?? []).length, 3);
});

test("no workflow turns the self-test on without the DEV configuration", () => {
  for (const f of ["ci.yml", "release.yml", "ks-utility-bump.yml"]) {
    for (const line of workflow(f).split("\n").filter((l) => /ks-selftest/.test(l) && !l.trim().startsWith("#"))) {
      assert.ok(/tauri\.dev\.conf\.json|features dev,ks-selftest/.test(line), `${f}: ${line.trim()}`);
    }
  }
});
