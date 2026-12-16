import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// issue: DM-028
// The Windows checks script must end its status file with a run-bound final line, {"runId":"...","result":"PASS|FAIL"}, written through
// <path>.tmp and moved into place, even when a check throws. The script runs on Windows only, so the wiring is checked here.
const script = readFileSync(new URL("../../../scripts/windows/dm-checks.ps1", import.meta.url), "utf8");

test("the checks script writes a run-bound final status line through a tmp file, even after a crash", () => {
  assert.match(script, /\[string\]\$RunId = 'manual'/);
  assert.ok(script.includes("runId = $RunId; result = $result"));
  assert.ok(script.includes("'FAIL'") && script.includes("'PASS'"));
  assert.ok(script.includes('$tmp = "$StatusFile.tmp"'));
  assert.ok(script.includes("Move-Item -LiteralPath $tmp -Destination $StatusFile -Force"));
  assert.ok(script.includes("finally { Write-Status }"));
  assert.ok(script.indexOf("WriteAllLines") < script.indexOf("Move-Item"));
  const last = script.trimEnd().split("\n").slice(-2)[0];
  assert.ok(last.startsWith("finally { Write-Status }"), "nothing but the exit follows the final status write");
});
