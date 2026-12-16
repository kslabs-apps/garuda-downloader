// The DEV extension in a real, headless Chrome with a temporary profile, as a person loads it.
// Chrome ignores `--load-extension`; its DevTools command `Extensions.loadUnpacked` works over a
// pipe. A stand-in for the desktop app is registered in that profile only, so this covers the
// extension's half of the link; the app's half is the self-test's `extension-link` step.
// Windows keeps native messaging hosts in the registry, which is the user's: skipped there.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { CHROME, skip as noChrome, sleep } from "../support/chrome.mjs";

const skip = process.platform === "win32" ? "native messaging hosts are in the registry on Windows" : noChrome;
const root = fileURLToPath(new URL("../..", import.meta.url));
const dev = JSON.parse(readFileSync(join(root, "extension/dev.json"), "utf8"));
const en = JSON.parse(readFileSync(join(root, "extension/_locales/en/messages.json"), "utf8"));
const ORIGIN = "chrome-extension://mhgmalnfheamcgcongjgdmepagonmmbc/";

let chrome, server, dir, cdp, session, log, site, loaded;

before(async () => {
  if (skip) return;
  dir = mkdtempSync(join(tmpdir(), "ksdm-ext-"));
  log = join(dir, "host.log");
  // The stand-in app: notes the caller and each message, and says yes.
  const host = join(dir, "host.mjs");
  writeFileSync(
    host,
    `#!${process.execPath}
import { appendFileSync } from "node:fs";
let got = Buffer.alloc(0);
process.stdin.on("data", (d) => {
  got = Buffer.concat([got, d]);
  if (got.length < 4 || got.length < 4 + got.readUInt32LE(0)) return;
  appendFileSync(${JSON.stringify(log)}, JSON.stringify({ origin: process.argv[2], message: JSON.parse(got.subarray(4, 4 + got.readUInt32LE(0))) }) + "\\n");
  const answer = Buffer.from(JSON.stringify({ ok: true, v: 1, id: 1 }));
  const size = Buffer.alloc(4);
  size.writeUInt32LE(answer.length);
  process.stdout.write(Buffer.concat([size, answer]), () => process.exit(0));
});
`,
  );
  chmodSync(host, 0o755);
  const profile = join(dir, "profile");
  mkdirSync(join(profile, "NativeMessagingHosts"), { recursive: true });
  writeFileSync(join(profile, "NativeMessagingHosts", `${dev.host}.json`), JSON.stringify({ name: dev.host, description: "test", path: host, type: "stdio", allowed_origins: [ORIGIN] }));

  server = createServer((q, r) => {
    if (q.url === "/file.zip") r.writeHead(200, { "Content-Type": "application/zip", "Content-Disposition": "attachment", "Content-Length": 1 << 20 }).write(Buffer.alloc(1024));
    else r.writeHead(200, { "Content-Type": "text/html", "Set-Cookie": "seat=12" }).end("<a id=get href=/file.zip>file</a>");
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  site = `http://127.0.0.1:${server.address().port}`;

  chrome = spawn(CHROME, ["--headless=new", "--mute-audio", "--lang=en", `--user-data-dir=${profile}`, "--remote-debugging-pipe", "--enable-unsafe-extension-debugging", "--no-first-run", "about:blank"], {
    stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"],
  });
  let text = "";
  let n = 0;
  const waiting = new Map();
  chrome.stdio[4].on("data", (d) => {
    text += d;
    for (let i = text.indexOf("\0"); i >= 0; i = text.indexOf("\0")) {
      const m = JSON.parse(text.slice(0, i));
      text = text.slice(i + 1);
      waiting.get(m.id)?.(m);
    }
  });
  cdp = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const id = ++n;
      waiting.set(id, (m) => (m.error ? reject(new Error(`${method}: ${m.error.message}`)) : resolve(m.result)));
      chrome.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
    });
  loaded = (await cdp("Extensions.loadUnpacked", { path: join(root, "extension/dist") })).id;
  await cdp("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: join(dir, "downloads") });
});

after(async () => {
  if (!dir) return;
  if (chrome && chrome.exitCode === null) {
    const ended = new Promise((r) => chrome.once("exit", r));
    chrome.kill("SIGKILL");
    await ended;
  }
  server?.closeAllConnections();
  server?.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

async function open(url) {
  const { targetId } = await cdp("Target.createTarget", { url });
  session = (await cdp("Target.attachToTarget", { targetId, flatten: true })).sessionId;
}
const js = async (expression) => (await cdp("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }, session)).result.value;
const messages = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []);
async function until(what, ask) {
  for (let i = 0; i < 100; i++) {
    if (await ask()) return;
    await sleep(100);
  }
  assert.fail(`never: ${what}`);
}

test("the extension loads under its fixed ID, and its popup reaches the app", { skip, timeout: 60_000 }, async () => {
  assert.equal(`chrome-extension://${loaded}/`, ORIGIN);
  await open(`${ORIGIN}popup.html`);
  await until("connected", async () => (await js("document.getElementById('status')?.textContent")) === en.statusConnected.message);
  assert.equal(await js("[...document.querySelectorAll('[data-i18n]')].filter((e) => !e.textContent.trim()).length"), 0);
  assert.deepEqual(messages()[0], { origin: ORIGIN, message: { type: "ping", v: 1 } });
});

test("a download Chrome starts goes to the app with the site's cookie, and leaves Chrome", { skip, timeout: 60_000 }, async () => {
  await open(`${site}/`);
  await until("the page", () => js("document.getElementById('get') !== null"));
  await js("document.getElementById('get').click()");
  await until("the app got it", () => messages().some((m) => m.message.type === "add"));
  const { message } = messages().find((m) => m.message.type === "add");
  assert.equal(message.kind, "file");
  assert.equal(message.url, `${site}/file.zip`);
  assert.match(JSON.stringify(message.headers), /seat=12/);
  await open(`${ORIGIN}popup.html`);
  await until("Chrome dropped its copy", async () => (await js("chrome.downloads.search({}).then((d) => d.length)")) === 0);
  await until("the popup says so", async () => (await js("chrome.storage.local.get('lastHandOff').then((v) => v.lastHandOff?.code)")) === "sent");
});
