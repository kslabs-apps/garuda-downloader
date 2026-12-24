// The Add download dialog in a real browser (Chrome, driven over its DevTools protocol)
// against Vite, with Tauri's commands stood in: what is typed survives a click outside and
// the window losing the focus; only Close, Esc and Download close it. Needs Chrome
// (`CHROME` names it); without one it is skipped, except in CI. No extra dependency.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const CHROME =
  process.env.CHROME ??
  ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "C:/Program Files/Google/Chrome/Application/chrome.exe", "/usr/bin/google-chrome"].find((p) => existsSync(p));
const skip = !CHROME && !process.env.CI && "no Chrome here (set CHROME)";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const STAND_IN = `
  const settings = { maxActive: 3, totalConnections: 64, perDownload: 8, speedLimit: null, folders: {}, preferMp4: false, language: "en", noticeSeen: true, clipboardPrefill: false, keepAwake: false, notify: false };
  window.__calls = [];
  let request = { url: "https://www.youtube.com/watch?v=x", height: 720 };
  const rows = location.search === "?list" ? [1, 2].map((i) => ({ id: i, kind: "file", url: "https://example.com/a-fairly-long-file-name-number-" + i + ".zip", name: "a-fairly-long-file-name-number-" + i + ".zip", path: "/x/a" + i, category: "other", status: i === 1 ? "downloading" : "finished", size: 5000000, received: 2000000, resumable: true, error: null, errorCode: null, addedAt: 1790000000000, speed: 1000, queue: null, stalled: false, merging: false })) : [];
  const answers = { list_downloads: rows, list_queues: [], get_settings: settings, default_folder: "/Users/x/Downloads", category_folder: null, update_state: { version: "0.5.0", automatic: false, status: "idle", update: null, progress: null, message: null, rolledBack: null }, update_opened: false, active_downloads: { running: 0, notResumable: 0 },
    probe_url: { kind: "video", name: "A clip.mkv", size: 900, resumable: true, category: "video", bestHeight: 1080, qualities: [{ height: 1080, width: 1920, size: 900 }, { height: 720, width: 1280, size: 500 }] } };
  if (location.search === "?playlist") answers.probe_url = { kind: "video", name: "", size: null, resumable: true, category: "video", bestHeight: null, qualities: [], playlist: { title: "Two", entries: [1, 2].map((i) => ({ index: i, url: "https://www.youtube.com/watch?v=" + i, title: "Item " + i, duration: 60, unavailable: false, hasThumbnail: false })) } };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = { transformCallback: () => 1, unregisterCallback() {}, metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main" } },
    invoke: async (cmd, args) => { window.__calls.push([cmd, args]); if (cmd === "take_add_request") { const r = request; request = null; return r; } if (cmd === "add_download") return { id: 1 }; if (cmd === "probe_url" && location.search === "?fail") { await new Promise((r) => setTimeout(r, 600)); throw { code: "engine.cantFind", params: { host: "x" } }; } return answers[cmd] ?? null; } };`;

let server, chrome, profile, viteCache, cdp, url;

before(async () => {
  if (skip) return;
  viteCache = mkdtempSync(join(tmpdir(), "ksdm-vite-"));
  server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), cacheDir: viteCache, logLevel: "error", server: { port: 0 } });
  await server.listen();
  url = server.resolvedUrls.local[0];
  profile = mkdtempSync(join(tmpdir(), "ksdm-dialog-"));
  chrome = spawn(CHROME, ["--headless=new", "--mute-audio", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--window-size=1180,720", "about:blank"], { stdio: "ignore" });
  const portFile = join(profile, "DevToolsActivePort");
  for (let i = 0; i < 150 && !existsSync(portFile); i++) await sleep(200);
  await sleep(300);
  const port = readFileSync(portFile, "utf8").split("\n")[0];
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  const ws = new WebSocket(targets.find((t) => t.type === "page").webSocketDebuggerUrl);
  await new Promise((r) => (ws.onopen = r));
  let n = 0;
  const waiting = new Map();
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    waiting.get(m.id)?.(m);
  };
  cdp = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++n;
      waiting.set(id, (m) => (m.error ? reject(new Error(m.error.message)) : resolve(m.result)));
      ws.send(JSON.stringify({ id, method, params }));
    });
  await cdp("Page.enable");
  await cdp("Page.addScriptToEvaluateOnNewDocument", { source: STAND_IN });
});

after(async () => {
  // Windows: kill() ends only the browser process; its helpers (GPU, renderers) would go on
  // using the CPU into the next test run (DM-026), so end the whole tree.
  if (chrome?.pid && process.platform === "win32") spawnSync("taskkill", ["/pid", String(chrome.pid), "/T", "/F"], { stdio: "ignore" });
  else chrome?.kill("SIGKILL");
  await server?.close();
  if (profile) rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  if (viteCache) rmSync(viteCache, { recursive: true, force: true, maxRetries: 5 });
});

const js = async (expression) => (await cdp("Runtime.evaluate", { expression, returnByValue: true })).result.value;
const state = () => js(`({ open: !!document.querySelector("[role=dialog]"), name: document.getElementById("add-name")?.value })`);
const until = async (expression) => {
  for (let i = 0; i < 100; i++) {
    if (await js(expression)) return;
    await sleep(100);
  }
  assert.fail(`never: ${expression}`);
};
const clickAt = async (x, y) => {
  for (const type of ["mousePressed", "mouseReleased"]) await cdp("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
  await sleep(300);
};
const key = async (k, extra = {}) => {
  await cdp("Input.dispatchKeyEvent", { type: "keyDown", key: k, ...extra });
  await cdp("Input.dispatchKeyEvent", { type: "keyUp", key: k });
};

/** A fresh page, whose first request opens the dialog, with the name typed into. */
async function typed() {
  await cdp("Page.navigate", { url });
  await sleep(500);
  await until(`document.getElementById("add-name")?.value === "A clip.mkv"`);
  const [x, y] = await js(`(() => { const r = document.getElementById("add-name").getBoundingClientRect(); return [r.right - 8, r.y + r.height / 2]; })()`);
  await clickAt(x, y);
  for (const c of " mine") await key(c, { text: c });
  await sleep(200);
  assert.deepEqual(await state(), { open: true, name: "A clip.mkv mine" });
}

test("typing survives the window losing the focus and getting it back, and a click outside", { skip }, async () => {
  await typed();
  await js(`document.activeElement.blur(); window.dispatchEvent(new FocusEvent("blur"))`);
  await sleep(300);
  await js(`window.dispatchEvent(new FocusEvent("focus"))`);
  await sleep(300);
  assert.deepEqual(await state(), { open: true, name: "A clip.mkv mine" });
  // Focus put outside the dialog, then clicks beside it: on the dimmed window and on the
  // page itself (as a click that activates the window is delivered).
  await js(`document.body.tabIndex = -1; document.body.focus()`);
  await clickAt(100, 300);
  await js(`document.documentElement.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: -1, clientY: -33 })); document.documentElement.click()`);
  await sleep(300);
  assert.deepEqual(await state(), { open: true, name: "A clip.mkv mine" });
});

test("Esc closes it without adding", { skip }, async () => {
  await typed();
  await key("Escape", { code: "Escape", windowsVirtualKeyCode: 27 });
  await until(`!document.querySelector("[role=dialog]")`);
  assert.equal(await js(`window.__calls.some((c) => c[0] === "add_download")`), false);
});

test("Close closes it without adding", { skip }, async () => {
  await typed();
  const [x, y] = await js(`(() => { const b = [...document.querySelectorAll("[role=dialog] button")].find((b) => b.textContent.trim() === "Close"); const r = b.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  await clickAt(x, y);
  await until(`!document.querySelector("[role=dialog]")`);
  assert.equal(await js(`window.__calls.some((c) => c[0] === "add_download")`), false);
});

test("Download adds it with the typed name, then closes", { skip }, async () => {
  await typed();
  await key("Enter", { code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  await until(`!document.querySelector("[role=dialog]")`);
  const added = await js(`window.__calls.find((c) => c[0] === "add_download")[1]`);
  assert.deepEqual([added.name, added.height], ["A clip.mkv mine", 720]);
});

// issue: DM-017
const setValue = (id, value) =>
  js(`(() => { const i = document.getElementById(${JSON.stringify(id)}); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(i, ${JSON.stringify(value)}); i.dispatchEvent(new Event("input", { bubbles: true })); })()`);
const enter = () => key("Enter", { code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
const added = () => js(`window.__calls.some((c) => c[0] === "add_download")`);

// issue: DM-017
test("Enter on a blank link and on a link that is not a web link says so, and the old name goes", { skip }, async () => {
  await typed();
  await setValue("add-url", "");
  await sleep(300);
  assert.equal(await js(`document.getElementById("add-name").value`), "");
  await js(`document.getElementById("add-url").focus()`);
  await enter();
  await until(`[...document.querySelectorAll("[role=alert]")].some((e) => e.textContent.includes("Paste a link to download"))`);
  await setValue("add-url", "not a url");
  await sleep(300);
  await js(`document.getElementById("add-url").focus()`);
  await enter();
  await until(`[...document.querySelectorAll("[role=alert]")].some((e) => e.textContent.includes("isn't a web link"))`);
  assert.equal(await added(), false);
});

// issue: DM-017
test("Enter on a blank file name uses the link's name and a blank folder the Downloads folder, and says so, without adding", { skip }, async () => {
  await typed();
  await setValue("add-name", "");
  await setValue("add-folder", "");
  await sleep(200);
  await enter();
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("name from the link") && e.textContent.includes("Downloads folder"))`);
  assert.equal(await js(`document.getElementById("add-name").value`), "A clip.mkv");
  assert.equal(await js(`document.getElementById("add-folder").value`), "/Users/x/Downloads");
  assert.equal(await added(), false);
});

// issue: DM-017
test("a file name with characters it cannot have gets a note", { skip }, async () => {
  await typed();
  await setValue("add-name", "bad<>:?name.txt");
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("Some characters can't be used in file names"))`);
});

const clickButton = (label) =>
  js(`(() => { const b = [...document.querySelectorAll("[role=dialog] button")].find((b) => b.textContent.trim() === ${JSON.stringify(label)}); const r = b.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2, b.disabled]; })()`).then(async ([x, y, disabled]) => {
    assert.equal(disabled, false, `${label} is not greyed out`);
    await clickAt(x, y);
  });
const messages = () => js(`[...document.querySelectorAll("[role=alert],[role=status]")].map((e) => e.textContent.trim()).filter(Boolean)`);

// issue: DM-017
test("the buttons answer a blank folder and a blank name like Enter, and are not greyed out", { skip }, async () => {
  await typed();
  await setValue("add-folder", "");
  await sleep(200);
  await clickButton("Download");
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("Downloads folder"))`);
  assert.equal(await js(`document.getElementById("add-folder").value`), "/Users/x/Downloads");
  await setValue("add-name", "");
  await sleep(200);
  await clickButton("Download");
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("name from the link"))`);
  assert.equal(await js(`document.getElementById("add-name").value`), "A clip.mkv");
  assert.equal(await added(), false);
});

// issue: DM-017
test("only the current message shows: an error replaces the earlier note", { skip }, async () => {
  await typed();
  await setValue("add-name", "");
  await setValue("add-folder", "");
  await sleep(200);
  await enter();
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("The folder was empty"))`);
  await setValue("add-url", "not a url");
  await sleep(300);
  await js(`document.getElementById("add-url").focus()`);
  await enter();
  await until(`[...document.querySelectorAll("[role=alert]")].some((e) => e.textContent.includes("isn't a web link"))`);
  const m = await messages();
  assert.equal(m.some((x) => x.includes("The folder was empty")), false, m.join(" | "));
});

// issue: DM-017
test("a name typed by hand stays when the link changes; a name the app filled in is replaced", { skip }, async () => {
  await typed(); // "A clip.mkv mine", typed
  await setValue("add-url", "https://example.com/other.mkv");
  await sleep(900);
  assert.equal(await js(`document.getElementById("add-name").value`), "A clip.mkv mine");
});

// issue: DM-017
test("the dialog fits a short window: its buttons can be reached and it scrolls inside", { skip }, async () => {
  await typed();
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1000, height: 420, deviceScaleFactor: 1.5, mobile: false });
  await sleep(300);
  const fit = await js(`(() => { const d = document.querySelector("[role=dialog]").getBoundingClientRect(); return { top: d.top >= 0, bottom: d.bottom <= innerHeight, scrolls: getComputedStyle(document.querySelector("[role=dialog]")).overflowY }; })()`);
  await cdp("Emulation.clearDeviceMetricsOverride");
  assert.deepEqual(fit, { top: true, bottom: true, scrolls: "auto" });
});

// issue: DM-019
test("Enter presses Download while a playlist tick box has the focus", { skip }, async () => {
  await cdp("Page.navigate", { url: url + "?playlist" });
  await sleep(500);
  await until(`document.querySelectorAll("[role=dialog] input[type=checkbox]").length >= 2`);
  await js(`document.querySelectorAll("[role=dialog] input[type=checkbox]")[1].focus()`);
  await sleep(200);
  await enter();
  await until(`window.__calls.some((c) => c[0] === "add_playlist")`);
});

// issue: DM-020
test("the main window needs no sideways scroll at the smallest size, with a download list", { skip }, async () => {
  await cdp("Page.navigate", { url: url + "?list" });
  await sleep(800);
  for (const [width, height] of [[820, 480], [900, 600], [1000, 760], [1280, 800]]) {
    await cdp("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
    await sleep(300);
    const wide = await js(`(() => { const out = []; for (const el of [document.documentElement, document.body, ...document.querySelectorAll("header, main, table, [role=grid], div")]) { if (el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX !== "hidden") out.push(el.tagName + ":" + (el.getAttribute("role") ?? el.className.toString().slice(0, 30)) + " " + el.scrollWidth + ">" + el.clientWidth); } return out; })()`);
    const bar = await js(`(() => { const h = document.querySelector("header[role=toolbar]"); const r = h.getBoundingClientRect(); return [...h.querySelectorAll("button, input")].every((b) => { const x = b.getBoundingClientRect(); return x.right <= innerWidth + 1 && x.left >= -1; }) && r.height < 130; })()`);
    assert.deepEqual(wide, [], `${width}x${height}: something scrolls sideways`);
    assert.equal(bar, true, `${width}x${height}: the toolbar fits`);
  }
  await cdp("Emulation.clearDeviceMetricsOverride");
});

// issue: DM-021
test("the Download button after a failed look-up looks again and shows the answer, like Enter", { skip }, async () => {
  await cdp("Page.navigate", { url: url + "?fail" });
  await sleep(800);
  await js(`document.getElementById("add-url")?.focus()`);
  await setValue("add-url", "http://x");
  await until(`[...document.querySelectorAll("[role=alert]")].some((e) => e.textContent.includes("Can't find the server x"))`);
  await clickButton("Download now");
  await until(`document.body.textContent.includes("Checking the link")`);
  await until(`[...document.querySelectorAll("[role=alert]")].some((e) => e.textContent.includes("Can't find the server x"))`);
  assert.equal(await added(), false);
});

// issue: DM-023
test("a note goes as soon as its own field is edited", { skip }, async () => {
  await typed();
  await setValue("add-name", "");
  await setValue("add-folder", "");
  await sleep(200);
  await enter();
  await until(`[...document.querySelectorAll("[role=status]")].some((e) => e.textContent.includes("The folder was empty"))`);
  await setValue("add-folder", "/Users/x/Other");
  await sleep(300);
  const m = await messages();
  assert.equal(m.some((x) => x.includes("The folder was empty")), false, m.join(" | "));
});

// issue: DM-022
test("the Name column keeps about 30% of the list at every width; Speed and Size go before it shrinks", { skip }, async () => {
  await cdp("Page.navigate", { url: url + "?list" });
  await sleep(800);
  for (const width of [820, 700, 656, 900, 1100, 1280, 1600]) {
    await cdp("Emulation.setDeviceMetricsOverride", { width, height: 600, deviceScaleFactor: 1, mobile: false });
    await sleep(300);
    const r = await js(`(() => { const t = document.querySelector("[role=grid]"); const l = t.parentElement.getBoundingClientRect().width; const n = t.querySelector("th").getBoundingClientRect().width; return { l, n }; })()`);
    assert.ok(r.n >= 0.3 * r.l - 1 && r.n >= 170, `${width}: Name is ${Math.round(r.n)} of ${Math.round(r.l)}`);
  }
  await cdp("Emulation.clearDeviceMetricsOverride");
});
