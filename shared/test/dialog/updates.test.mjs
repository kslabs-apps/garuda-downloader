// The Updates section and the update pop-up in a real browser (specs/ui.md, "App updates"):
// the switch is off at first and saves at once, a check that finds a version opens the pop-up
// over Settings, the mouse and the keyboard work in it, and closing it keeps Settings open.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { skip, sleep, startChrome } from "../support/chrome.mjs";

// The stand-in plays Rust's appupdate.rs: ?hi Hindi, ?auto an automatic check found a version.
const STAND_IN = `
  const q = location.search;
  const settings = { maxActive: 3, totalConnections: 64, perDownload: 8, speedLimit: null, folders: {}, preferMp4: false, language: q.includes("hi") ? "hi" : "en", theme: "system", noticeSeen: !q.includes("first"), clipboardPrefill: false, keepAwake: false, notify: false };
  const found = { version: "0.9.0", summary: ["Faster lists", "<b>Plain</b> text only"] };
  let view = { version: "0.8.0", automatic: false, status: "idle", update: q.includes("auto") ? found : null, progress: null, message: null, rolledBack: q.includes("rolled") ? "0.8.5" : null };
  const listeners = [];
  const set = (change) => { view = { ...view, ...change }; for (const f of listeners) f({ event: "update:state", payload: view }); return view; };
  window.__set = set;
  window.__calls = [];
  const commands = {
    get_settings: () => ({ ...settings }), update_state: () => view, update_opened: () => q.includes("auto"),
    set_update_automatic: ({ on }) => set({ automatic: on }),
    check_for_update: () => set({ status: "available", update: found }),
    install_update: () => set({ progress: 42 }), update_not_now: () => set({ message: null }), dismiss_rolled_back: () => set({ rolledBack: null }),
    list_downloads: () => [], list_queues: () => [], default_folder: () => "/Users/x/Downloads", active_downloads: () => ({ running: 0, notResumable: 0 }), leftover_files: () => [],
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = { transformCallback: (f) => f, unregisterCallback() {}, metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    invoke: async (cmd, args) => { if (cmd === "plugin:event|listen" && args.event === "update:state") listeners.push(args.handler); window.__calls.push(cmd); return commands[cmd]?.(args) ?? null; } };`;

let b;
before(async () => {
  if (!skip) b = await startChrome(STAND_IN);
});
after(async () => {
  await b?.stop();
});

const called = (cmd) => b.js(`window.__calls.filter((c) => c === ${JSON.stringify(cmd)}).length`);
const popUp = () => b.js(`!!document.querySelector("dialog[open]")`);
const settingsOpen = () => b.js(`!!document.querySelector("[role=dialog]")`);
const text = (css) => b.js(`document.querySelector(${JSON.stringify(css)})?.textContent`);

async function open(search) {
  await b.cdp("Page.navigate", { url: `${b.url}?${search}` });
  await sleep(500);
  await b.until(`[...document.querySelectorAll("button")].some((x) => ["Settings", "सेटिंग्स"].includes(x.textContent.trim()) || x.getAttribute("aria-label") === "Settings")`);
}

async function openSettings(search = "") {
  await open(search);
  await b.js(`[...document.querySelectorAll("button")].find((x) => ["Settings", "सेटिंग्स"].includes(x.textContent.trim()) || x.getAttribute("aria-label") === "Settings").click()`);
  await b.until(`!!document.querySelector(".ks-update-check")`);
  await sleep(300);
}

/** A real mouse click in the middle of the element. */
async function click(css) {
  const [x, y] = await b.js(`(() => { const e = document.querySelector(${JSON.stringify(css)}); e.scrollIntoView({ block: "center" }); const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await b.clickAt(x, y);
}

test("the switch is off at first and is saved at once, without Save", { skip }, async () => {
  await openSettings();
  assert.equal(await text(".ks-update-version"), "Version 0.8.0");
  assert.equal(await b.js(`document.querySelector(".ks-update-switch").checked`), false);
  assert.equal(await called("check_for_update"), 0);
  await click(".ks-update-switch");
  assert.equal(await b.js(`document.querySelector(".ks-update-switch").checked`), true);
  assert.equal(await called("set_update_automatic"), 1);
  assert.equal(await called("set_settings"), 0);
});

test("a check opens the pop-up over Settings; the mouse works in it and Settings stays open", { skip }, async () => {
  await openSettings();
  await click(".ks-update-check");
  assert.equal(await popUp(), true);
  assert.equal(await text(".ks-update-dialog-title"), "Version 0.9.0 is available");
  assert.deepEqual(await b.js(`[...document.querySelectorAll(".ks-update-item")].map((i) => i.textContent)`), ["Faster lists", "<b>Plain</b> text only"]);
  assert.equal(await b.js(`document.activeElement.className`), "ks-update-not-now", "a stray press never installs");
  await click(".ks-update-notes");
  assert.equal(await called("open_update_notes"), 1);
  assert.deepEqual([await popUp(), await settingsOpen()], [true, true]);
  await click(".ks-update-not-now");
  assert.deepEqual([await popUp(), await settingsOpen()], [false, true]);
  assert.equal(await text(".ks-update-available"), "Update available (v0.9.0)");
  // The line in Settings opens it again; Install shows the progress and cannot be pressed twice.
  await click(".ks-update-available");
  await click(".ks-update-install");
  assert.equal(await text(".ks-update-progress"), "Downloading… 42%");
  await click(".ks-update-install");
  assert.equal(await called("install_update"), 1);
  // A failure is said in the pop-up, and it can be tried again.
  await b.js(`window.__set({ progress: null, message: { key: "appUpdate.downloadsRunning", params: {}, failure: true } }) && 0`);
  assert.match(await text(".ks-update-failure"), /^Downloads that cannot be continued later are running/);
  assert.equal(await b.js(`document.querySelector(".ks-update-install").disabled`), false);
});

test("Escape in the pop-up is Not now and keeps Settings open; a second one closes Settings", { skip }, async () => {
  await openSettings();
  await click(".ks-update-check");
  await b.key("Escape", { code: "Escape", windowsVirtualKeyCode: 27 });
  assert.deepEqual([await popUp(), await settingsOpen()], [false, true]);
  assert.equal(await called("update_not_now"), 1);
  await b.key("Escape", { code: "Escape", windowsVirtualKeyCode: 27 });
  await b.until(`!document.querySelector("[role=dialog]")`);
});

test("an automatic check opens the pop-up over the list, and the closing line shows after Install", { skip }, async () => {
  await open("auto");
  await b.until(`!!document.querySelector("dialog[open]")`);
  await b.js(`window.__set({ progress: null, update: null, message: { key: "common.appUpdate.installing", params: { app: "Garuda Downloader" }, failure: false } }) && 0`);
  assert.equal(await popUp(), false);
  assert.match(await text("main [role=status]"), /^Installing the update\. Garuda Downloader will close/);
});

test("over another dialog the pop-up waits for the next start", { skip }, async () => {
  await open("auto&first");
  await b.until(`window.__calls.includes("update_later")`);
  assert.equal(await popUp(), false);
});

test("a rolled-back update is said once, and Hindi shows no key names", { skip }, async () => {
  await openSettings("rolled&hi");
  assert.match(await text(".ks-update-rolled-back-text"), /0\.8\.5.*[ऀ-ॿ]/);
  for (const css of [".ks-update-title", ".ks-update-auto-label", ".ks-update-check"]) assert.match(await text(css), /[ऀ-ॿ]/, css);
  await click(".ks-update-dismiss");
  assert.equal(await b.js(`document.querySelector(".ks-update-rolled-back").hidden`), true);
  assert.equal(await called("dismiss_rolled_back"), 1);
});

test("the section and the pop-up fit at every window size and scale, light and dark", { skip }, async () => {
  for (const [scheme, size] of [["light", { width: 820, height: 480 }], ["dark", { width: 410, height: 240 }], ["dark", { width: 1280, height: 800 }]]) {
    await b.cdp("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: scheme }] });
    await b.cdp("Emulation.setDeviceMetricsOverride", { ...size, deviceScaleFactor: 1, mobile: false });
    await openSettings("hi");
    await click(".ks-update-check");
    const fit = await b.js(`(() => {
      const d = document.querySelector("dialog[open]"), r = d.getBoundingClientRect(), s = document.querySelector("[role=dialog]");
      const color = (e, p) => getComputedStyle(e)[p];
      return { inside: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight, sideways: d.scrollWidth > d.clientWidth || s.scrollWidth > s.clientWidth, readable: color(d, "color") !== color(d, "backgroundColor") };
    })()`);
    assert.deepEqual(fit, { inside: true, sideways: false, readable: true }, JSON.stringify(size));
    if (process.env.KS_SHOT) {
      const { writeFileSync } = await import("node:fs");
      writeFileSync(`${process.env.KS_SHOT}-${scheme}-${size.width}.png`, Buffer.from((await b.cdp("Page.captureScreenshot")).data, "base64"));
    }
  }
  await b.cdp("Emulation.clearDeviceMetricsOverride");
});
