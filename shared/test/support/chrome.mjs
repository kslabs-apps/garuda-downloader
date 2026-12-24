// A real Chrome driven over its DevTools protocol against Vite, with Tauri's commands stood
// in by the page script `standIn`. Used by the real-browser tests (test/dialog/). Needs Chrome
// (`CHROME` names it); `skip` says why a test cannot run, except in CI. No extra dependency.
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

export const CHROME =
  process.env.CHROME ??
  ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "C:/Program Files/Google/Chrome/Application/chrome.exe", "/usr/bin/google-chrome"].find((p) => existsSync(p));
export const skip = !CHROME && !process.env.CI && "no Chrome here (set CHROME)";
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Starts Vite and Chrome; the page script `standIn` runs before every page's own scripts. */
export async function startChrome(standIn) {
  const viteCache = mkdtempSync(join(tmpdir(), "ksdm-vite-"));
  let server, chrome, profile;
  const cleanup = async () => {
    // Windows: kill() ends only the browser process; its helpers (GPU, renderers) would go on
    // using the CPU into the next test run (DM-026), so end the whole tree.
    if (chrome?.pid && process.platform === "win32") spawnSync("taskkill", ["/pid", String(chrome.pid), "/T", "/F"], { stdio: "ignore" });
    else chrome?.kill("SIGKILL");
    await server?.close();
    if (profile) rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
    rmSync(viteCache, { recursive: true, force: true, maxRetries: 5 });
  };
  try {
    server = await createServer({ root: fileURLToPath(new URL("../..", import.meta.url)), cacheDir: viteCache, logLevel: "error", server: { port: 0 } });
    await server.listen();
    const url = server.resolvedUrls.local[0];
    profile = mkdtempSync(join(tmpdir(), "ksdm-chrome-"));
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
    const cdp = (method, params = {}) =>
      new Promise((resolve, reject) => {
        const id = ++n;
        waiting.set(id, (m) => (m.error ? reject(new Error(m.error.message)) : resolve(m.result)));
        ws.send(JSON.stringify({ id, method, params }));
      });
    await cdp("Page.enable");
    await cdp("Page.addScriptToEvaluateOnNewDocument", { source: standIn });

    const js = async (expression) => (await cdp("Runtime.evaluate", { expression, returnByValue: true })).result.value;
    return {
      url,
      cdp,
      js,
      async until(expression) {
        for (let i = 0; i < 100; i++) {
          if (await js(expression)) return;
          await sleep(100);
        }
        assert.fail(`never: ${expression}`);
      },
      async clickAt(x, y) {
        for (const type of ["mousePressed", "mouseReleased"]) await cdp("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
        await sleep(300);
      },
      async key(k, extra = {}) {
        await cdp("Input.dispatchKeyEvent", { type: "keyDown", key: k, ...extra });
        await cdp("Input.dispatchKeyEvent", { type: "keyUp", key: k });
        await sleep(150);
      },
      stop: cleanup,
    };
  } catch (err) {
    await cleanup();
    throw err;
  }
}
