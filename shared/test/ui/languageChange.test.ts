import { test } from "node:test";
import assert from "node:assert/strict";
import { languageChanged } from "../../src/features/settings/languageChange.ts";

// issue: DM-003
test("choosing another language in Settings redraws the window, and the same one does not", () => {
  assert.equal(languageChanged("system", "hi"), true);
  assert.equal(languageChanged("en", "hi"), true);
  assert.equal(languageChanged("hi", "en"), true);
  assert.equal(languageChanged("hi", "hi"), false);
});
