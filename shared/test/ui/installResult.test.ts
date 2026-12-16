import { test } from "node:test";
import assert from "node:assert/strict";
import { quitDelay, storeResult } from "../../src/features/update/installResult.ts";

// issue: DM-002
test("Rust's results become the store's words", () => {
  assert.equal(storeResult({ result: "windows" }), "windows");
  assert.equal(storeResult({ result: "macCloses" }), "macos-closes");
  assert.equal(storeResult({ result: "installing" }), "installing");
  assert.equal(storeResult({ result: "refused" }), "refused");
});

// issue: DM-002
test("the window quits at the right moment, and stays when the update was refused", () => {
  const after = { mac: 6000, install: 1500 };
  assert.equal(quitDelay("windows", after), 0);
  assert.equal(quitDelay("macos-closes", after), 6000);
  assert.equal(quitDelay("installing", after), 1500);
  assert.equal(quitDelay("refused", after), null, "nothing was changed, so the app keeps running");
});
