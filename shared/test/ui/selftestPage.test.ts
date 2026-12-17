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
  const context = { window: {} as Record<string, unknown>, document };
  assert.throws(() => runInNewContext(page, context), /the page has not loaded yet/);
  assert.equal(context.window.__ksSelftest, undefined);
  document.head = { append: (e: unknown) => added.push(e) };
  document.body = {};
  runInNewContext(page, context);
  assert.ok(context.window.__ksSelftest);
  assert.equal(added.length, 1, "the style that stops animations is in the page");
});
