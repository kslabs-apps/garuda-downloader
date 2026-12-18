import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

// issue: DM-030
// A self-test that fails before the page has loaded must say so, not "Cannot read properties of null".
const page = readFileSync(new URL("../../src-tauri/src/selftest/page.js", import.meta.url), "utf8");

test("asked before the page has loaded, the self-test's page script says so and tries again later", () => {
  const added: unknown[] = [];
  const document = { head: null as object | null, body: null as object | null, createElement: () => ({}) };
  const context = { window: { addEventListener: () => {} } as Record<string, unknown>, document };
  assert.throws(() => runInNewContext(page, context), /the page has not loaded yet/);
  assert.equal(context.window.__ksSelftest, undefined);
  document.head = { append: (e: unknown) => added.push(e) };
  document.body = {};
  runInNewContext(page, context);
  assert.ok(context.window.__ksSelftest);
  assert.equal(added.length, 1, "the style that stops animations is in the page");
});

// issue: DM-031
// A drop-down that closed by itself after a click: the test says what the window did meanwhile.
test("the self-test's page script notes the window's blur, focus and size, and empties the note when read", () => {
  const listeners = new Map<string, () => void>();
  const window: Record<string, unknown> = { addEventListener: (type: string, f: () => void) => listeners.set(type, f) };
  const document = { head: { append: () => {} }, body: {}, createElement: () => ({}) };
  const context = { window, document, performance: { now: () => 1234.4 }, innerWidth: 1180, innerHeight: 720 };
  runInNewContext(page, context);
  assert.deepEqual([...listeners.keys()].sort(), ["blur", "focus", "resize"]);
  listeners.get("blur")!();
  listeners.get("resize")!();
  const T = window.__ksSelftest as { events: () => string[] };
  assert.deepEqual([...T.events()], ["1234 ms blur", "1234 ms resize 1180x720"]);
  assert.deepEqual([...T.events()], []);
});
