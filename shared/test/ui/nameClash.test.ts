import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// issue: DM-016
test("a finished entry whose file was deleted does not keep its name (the Rust test runs the real rule)", () => {
  const rust = readFileSync(new URL("../../src-tauri/src/manager.rs", import.meta.url), "utf8");
  assert.match(rust, /r\.status != Status::Finished/);
  assert.match(rust, /fn a_finished_entry_whose_file_was_deleted_does_not_keep_its_name/);
});
