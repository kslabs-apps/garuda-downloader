// Settings choices in a real browser (Chrome over its DevTools protocol, Tauri's commands
// stood in; specs/ui.md, "Settings choices"): every setting with a choice of values is a
// drop-down that shows its current value; it opens and picks by mouse and keyboard, Esc
// closes it without a change and the focus returns to it, and it fits at every window size
// and scale. Needs Chrome (`CHROME` names it); without one it is skipped, except in CI.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { skip, sleep, startChrome } from "../support/chrome.mjs";

// The stand-in keeps the settings it is given, like Rust's settings.json.
const STAND_IN = `
  const settings = { maxActive: 3, totalConnections: 64, perDownload: 8, speedLimit: null, folders: {}, preferMp4: false, language: location.search === "?hi" ? "hi" : "system", theme: "system", noticeSeen: true, clipboardPrefill: false, keepAwake: false, notify: false, ledgerEnabled: false };
  window.__calls = [];
  const answers = { list_downloads: [], list_queues: [], default_folder: "/Users/x/Downloads", category_folder: null, update_state: { version: "0.5.0", automatic: false, status: "idle", update: null, progress: null, message: null, rolledBack: null }, update_opened: false, active_downloads: { running: 0, notResumable: 0 }, leftover_files: [] };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = { transformCallback: () => 1, unregisterCallback() {}, metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    invoke: async (cmd, args) => { window.__calls.push([cmd, args]); if (cmd === "get_settings") return { ...settings }; if (cmd === "set_settings") { Object.assign(settings, args.settings); return { ...settings }; } if (cmd === "take_add_request") return null; return answers[cmd] ?? null; } };`;

let b;
before(async () => {
  if (!skip) b = await startChrome(STAND_IN);
});
after(async () => {
  await b?.stop();
});

const IDS = ["set-language", "set-theme", "set-speed", "set-clipboard", "set-keep-awake", "set-notify", "set-prefer-mp4", "set-ledger-enabled"];

const shown = (id) => b.js(`document.getElementById(${JSON.stringify(id)})?.textContent.trim()`);
const focusedId = () => b.js(`document.activeElement?.id ?? document.activeElement?.tagName`);
const listbox = () => b.js(`!!document.querySelector("[role=listbox]")`);
const options = () => b.js(`[...document.querySelectorAll("[role=option]")].map((o) => ({ text: o.textContent.trim(), chosen: o.getAttribute("aria-selected") === "true", check: !!o.querySelector("svg") }))`);
const settingsOpen = () => b.js(`!!document.querySelector("[role=dialog]")`);

const scheme = (value) => b.cdp("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value }] });

async function openSettings(search = "", size = null) {
  await scheme("light");
  if (size) await b.cdp("Emulation.setDeviceMetricsOverride", { ...size, deviceScaleFactor: 1, mobile: false });
  await b.cdp("Page.navigate", { url: b.url + search });
  await sleep(500);
  await b.until(`!!document.querySelector("button[aria-label], button")`);
  await b.js(`[...document.querySelectorAll("button")].find((x) => x.textContent.trim() === "Settings" || x.textContent.trim() === "सेटिंग्स" || x.getAttribute("aria-label") === "Settings")?.click()`);
  await b.until(`!!document.getElementById("set-language")`);
  await sleep(300);
}

/** Moves the focus to a drop-down the way Tab would. */
const focusOn = (id) => b.js(`document.getElementById(${JSON.stringify(id)}).focus()`);

// issue: DM-029
test("every setting with a choice of values is a drop-down that shows its current value", { skip }, async () => {
  await openSettings();
  assert.deepEqual(
    await b.js(`[...document.querySelectorAll("[role=dialog] [role=combobox]")].map((c) => c.id)`),
    IDS,
  );
  // The suite's shared Updates section has a switch (D67). No row of pills, radio buttons, check boxes or browser selects is left among the choices (Radix keeps a hidden, aria-hidden select per drop-down for form posts).
  assert.deepEqual(await b.js(`({ radio: document.querySelectorAll("input[type=radio]").length, check: document.querySelectorAll("input[type=checkbox]:not([role=switch])").length, native: document.querySelectorAll("select:not([aria-hidden=true])").length })`), { radio: 0, check: 0, native: 0 });
  assert.deepEqual(
    Object.fromEntries(await Promise.all(IDS.map(async (id) => [id, await shown(id)]))),
    { "set-language": "System language (English)", "set-theme": "System default (Light)", "set-speed": "No limit", "set-clipboard": "Off", "set-keep-awake": "Off", "set-notify": "Off", "set-prefer-mp4": "Off", "set-ledger-enabled": "Off" },
  );
  // "System default" shows what the system says now, and follows it live.
  await scheme("dark");
  await b.until(`document.getElementById("set-theme").textContent.trim() === "System default (Dark)"`);
  await scheme("light");
  await b.until(`document.getElementById("set-theme").textContent.trim() === "System default (Light)"`);
  // Each has its label (the name a screen reader says) on the left of it; actions stay buttons.
  for (const id of IDS) {
    const row = await b.js(`(() => { const l = document.querySelector('label[for="${id}"]'), c = document.getElementById("${id}"); const a = l.getBoundingClientRect(), z = c.getBoundingClientRect(); return { label: l.textContent.trim().length > 0, left: a.right <= z.left + 1, role: c.getAttribute("role"), expanded: c.getAttribute("aria-expanded") }; })()`);
    assert.deepEqual(row, { label: true, left: true, role: "combobox", expanded: "false" }, id);
  }
  const buttons = await b.js(`[...document.querySelectorAll("[role=dialog] button:not([role=combobox])")].map((x) => x.textContent.trim()).filter(Boolean)`);
  assert.ok(buttons.includes("Check for updates") && buttons.includes("Save"), String(buttons));
  // Number and text fields stay inputs.
  assert.equal(await b.js(`document.querySelectorAll("[role=dialog] input[type=number]").length`), 3);
});

test("the mouse opens it, the open list checks the chosen value, a click picks, and the focus returns", { skip }, async () => {
  await openSettings();
  const [x, y] = await b.js(`(() => { const r = document.getElementById("set-language").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await b.clickAt(x, y);
  assert.equal(await listbox(), true);
  assert.deepEqual(await options(), [
    { text: "System language (English)", chosen: true, check: true },
    { text: "English", chosen: false, check: false },
    { text: "हिंदी", chosen: false, check: false },
  ]);
  const [ox, oy] = await b.js(`(() => { const r = [...document.querySelectorAll("[role=option]")][2].getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await b.clickAt(ox, oy);
  assert.equal(await listbox(), false);
  assert.equal(await shown("set-language"), "हिंदी");
  assert.equal(await focusedId(), "set-language");
  assert.equal(await settingsOpen(), true);
  // Save keeps it (the language redraws the window as before, DM-003).
  await b.js(`[...document.querySelectorAll("button")].find((x) => x.textContent.trim() === "Save").click()`);
  await b.until(`window.__calls.some(([c, a]) => c === "set_settings" && a.settings.language === "hi")`);
});

test("the keyboard opens it with Enter or Space, arrows move, Enter picks and applies at once, and the focus returns", { skip }, async () => {
  await openSettings();
  // Theme: applies and is saved at once, with no Save.
  await focusOn("set-theme");
  await b.key("Enter");
  assert.equal(await listbox(), true);
  await b.key("ArrowDown");
  await b.key("ArrowDown");
  await b.key("Enter", { text: "\r" });
  assert.equal(await listbox(), false);
  assert.equal(await shown("set-theme"), "Dark");
  assert.equal(await focusedId(), "set-theme");
  assert.equal(await b.js(`document.documentElement.getAttribute("data-theme")`), "dark");
  assert.ok(await b.js(`window.__calls.some(([c, a]) => c === "set_settings" && a.settings.theme === "dark")`));
  // An On/Off setting opened with Space, picked with Enter.
  await focusOn("set-keep-awake");
  await b.key(" ", { code: "Space", text: " " });
  assert.equal(await listbox(), true);
  assert.deepEqual((await options()).map((o) => [o.text, o.chosen]), [["On", false], ["Off", true]]);
  await b.key("ArrowUp");
  await b.key("Enter", { text: "\r" });
  assert.equal(await shown("set-keep-awake"), "On");
  assert.equal(await focusedId(), "set-keep-awake");
  // The speed limit: choosing "Set a limit" shows its KB/s field, "No limit" hides it again.
  assert.equal(await b.js(`!!document.getElementById("set-speed-kb")`), false);
  await focusOn("set-speed");
  await b.key("ArrowDown");
  await b.key("ArrowDown");
  await b.key("Enter", { text: "\r" });
  assert.equal(await shown("set-speed"), "Set a limit");
  assert.equal(await b.js(`!!document.getElementById("set-speed-kb")`), true);
});

test("Esc closes the list without a change, keeps Settings open and returns the focus", { skip }, async () => {
  await openSettings();
  await focusOn("set-notify");
  await b.key("Enter");
  assert.equal(await listbox(), true);
  await b.key("ArrowUp");
  await b.key("Escape");
  assert.equal(await listbox(), false);
  assert.equal(await shown("set-notify"), "Off");
  assert.equal(await focusedId(), "set-notify");
  assert.equal(await settingsOpen(), true, "Esc closes the list, not Settings");
  // A second Esc, with the list closed, closes Settings as before.
  await b.key("Escape");
  await b.until(`!document.querySelector("[role=dialog]")`);
});

test("Hindi: the choices show in Hindi and no key name leaks", { skip }, async () => {
  await openSettings("?hi");
  const texts = await Promise.all(IDS.map(shown));
  assert.deepEqual(texts.slice(3), ["बंद", "बंद", "बंद", "बंद", "बंद"]);
  for (const t of texts) assert.ok(!/^[a-z]+\.[a-zA-Z.]+$/.test(t) && /[ऀ-ॿ]/.test(t), t);
});

test("at every window size and scale the rows fit and the open list stays on screen", { skip }, async () => {
  // 820x480 is the window's minimum; 410x240 is that at 200% scale (Windows), 1280x800 a big window.
  for (const size of [{ width: 820, height: 480 }, { width: 410, height: 300 }, { width: 640, height: 400 }, { width: 1280, height: 800 }]) {
    await openSettings("", size);
    const fit = await b.js(`(() => {
      const bad = [];
      const dialog = document.querySelector("[role=dialog]").getBoundingClientRect();
      for (const id of ${JSON.stringify(IDS)}) {
        const l = document.querySelector('label[for="' + id + '"]').getBoundingClientRect(), c = document.getElementById(id);
        c.scrollIntoView({ block: "center" });
        const z = c.getBoundingClientRect();
        if (z.right > dialog.right + 1 || z.left < dialog.left - 1) bad.push(id + " outside the dialog");
        if (l.right > z.left + 1) bad.push(id + " label overlaps");
        if (z.width < 80) bad.push(id + " too narrow " + z.width);
      }
      const sd = document.querySelector("[role=dialog]");
      if (sd.scrollWidth > sd.clientWidth) bad.push("dialog scrolls sideways");
      return bad;
    })()`);
    assert.deepEqual(fit, [], JSON.stringify(size));
    for (const id of ["set-language", "set-keep-awake"]) {
      await b.js(`document.getElementById(${JSON.stringify(id)}).scrollIntoView({ block: "center" })`);
      await focusOn(id);
      await b.key("Enter");
      const where = await b.js(`(() => { const r = document.querySelector("[role=listbox]").getBoundingClientRect(); return { inside: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight, high: r.height > 0 }; })()`);
      assert.deepEqual(where, { inside: true, high: true }, `${id} at ${JSON.stringify(size)}`);
      await b.key("Escape");
    }
  }
  await b.cdp("Emulation.clearDeviceMetricsOverride");
});
