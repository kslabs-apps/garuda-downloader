import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (p: string) => readFileSync(new URL(p, import.meta.url), "utf8");

// issue: DM-011
test("Check for updates is in Settings and in the app menu on macOS and Windows", () => {
  assert.match(read("../../src/features/settings/SettingsDialog.tsx"), /<UpdatesPanel \/>/);
  assert.match(read("../../src/features/update/UpdatesPanel.tsx"), /mountUpdatesSection\(/);
  const labels = read("../../src/features/menu/appMenu.ts");
  assert.match(labels, /checkUpdates: .*common\.appUpdate\.checkButton/);
  for (const os of ["mac", "windows"]) {
    assert.match(read(`../../../desktop/${os}/src/menu.rs`), /"checkUpdates"/, os);
  }
  assert.match(read("../../src/App.tsx"), /case "checkUpdates":/);
});

const json = (p: string) => JSON.parse(read(p)) as Record<string, string>;

// issue: DM-012
test("the menu's Check for updates scrolls Settings to the Updates section and presses its button", () => {
  assert.match(read("../../src/features/update/UpdatesPanel.tsx"), /id="app-updates"/);
  assert.match(read("../../src/App.tsx"), /getElementById\("app-updates"\)[\s\S]*scrollIntoView[\s\S]*ks-update-check[\s\S]*click\(\)/);
});

// issue: DM-013
test("a DEV build answers every press with a visible 'Checked just now' line, in both languages", () => {
  assert.match(json("../../src/locales/en.json")["appUpdate.devBuild"], /^Checked just now: DEV builds don't look for production versions/);
  assert.match(json("../../src/locales/hi.json")["appUpdate.devBuild"], /^अभी जांचा: DEV बिल्ड/);
});

// issue: DM-014
test("a DEV build shows its full version, with the commit", () => {
  const rust = read("../../src-tauri/src/lib.rs");
  assert.match(rust, /KSDM_BUILD_VERSION/);
  assert.match(read("../../../.github/workflows/release.yml"), /KSDM_BUILD_VERSION: \$\{\{ needs\.check\.outputs\.dev-version \}\}/);
});

// issue: DM-015
test("the automatic-check label is whole in both languages", () => {
  const en = json("../../node_modules/ks-utility/lang/common/en.json");
  const hi = json("../../node_modules/ks-utility/lang/common/hi.json");
  assert.equal(en["common.appUpdate.auto"], "Check for updates automatically");
  assert.match(hi["common.appUpdate.auto"], /अपडेट की अपने आप जांच करें/);
});
