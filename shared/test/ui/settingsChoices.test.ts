import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fromOnOff, fromSpeedMode, toOnOff, toSpeedMode } from "../../src/features/settings/choices.ts";

const read = (p: string) => readFileSync(new URL(p, import.meta.url), "utf8");
const dialog = read("../../src/features/settings/SettingsDialog.tsx");

// issue: DM-029
test("On/Off and the speed limit turn into drop-down values and back", () => {
  for (const on of [true, false]) assert.equal(fromOnOff(toOnOff(on)), on);
  for (const limited of [true, false]) assert.equal(fromSpeedMode(toSpeedMode(limited)), limited);
  assert.equal(toOnOff(true), "on");
  assert.equal(toOnOff(false), "off");
  assert.equal(toSpeedMode(false), "none");
});

// issue: DM-029
test("Settings has no radio buttons, pills or browser selects: every choice goes through the drop-down row", () => {
  assert.ok(!/type="radio"/.test(dialog), "a radio button");
  assert.ok(!/<select[\s>]/.test(dialog), "a browser select");
  assert.ok(!/role="radiogroup"/.test(dialog), "a row of pills");
  // The only check boxes left tick the leftover files to remove (an action's list, not a setting).
  assert.equal((dialog.match(/type="checkbox"/g) ?? []).length, 1);
  assert.match(dialog, /type="checkbox"\s+checked=\{ticked\.has/);
  for (const id of ["set-language", "set-theme", "set-speed", "set-clipboard", "set-keep-awake", "set-notify", "set-prefer-mp4", "set-update-check"]) {
    assert.ok(dialog.includes(`id="${id}"`), id);
  }
});

// issue: DM-029
test("the drop-down texts are in both language files", () => {
  const en = JSON.parse(read("../../src/locales/en.json"));
  const hi = JSON.parse(read("../../src/locales/hi.json"));
  for (const key of ["settings.on", "settings.off", "settings.languageSystemNow", "settings.themeSystemNow", "speedLimitSet", "speedLimitKb"]) {
    assert.ok(en[key] && hi[key], key);
  }
  assert.ok(en["settings.languageSystemNow"].includes("{language}") && hi["settings.languageSystemNow"].includes("{language}"));
  assert.ok(en["settings.themeSystemNow"].includes("{theme}") && hi["settings.themeSystemNow"].includes("{theme}"));
});
