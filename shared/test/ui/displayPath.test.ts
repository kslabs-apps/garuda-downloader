import { test } from "node:test";
import assert from "node:assert/strict";
import { displayPath } from "../../src/features/downloads/displayPath.ts";

// issue: DM-008
test("the extended-length prefix is not shown", () => {
  assert.equal(displayPath("\\\\?\\C:\\Users\\a\\Downloads"), "C:\\Users\\a\\Downloads");
  assert.equal(displayPath("\\\\?\\UNC\\server\\share\\dl"), "\\\\server\\share\\dl");
  assert.equal(displayPath("C:\\Users\\a"), "C:\\Users\\a");
  assert.equal(displayPath("/Users/a/Downloads"), "/Users/a/Downloads");
});
