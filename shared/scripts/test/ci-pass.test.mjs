import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const ciPath = join(here, "..", "..", "..", ".github", "workflows", "ci.yml");
const ciYaml = readFileSync(ciPath, "utf8").replace(/\r/g, "");

const expectedOtherJobs = [
  "check",
  "ffmpeg-windows",
  "check-windows",
  "installer-windows",
  "bench",
];

function getJobNames(yaml) {
  const jobsIdx = yaml.indexOf("\njobs:\n");
  assert.notEqual(jobsIdx, -1, "ci.yml must contain a jobs: section");
  const afterJobs = yaml.slice(jobsIdx + "\njobs:\n".length);
  const names = [];
  for (const line of afterJobs.split("\n")) {
    const m = /^  ([a-zA-Z0-9_-]+):\s*$/.exec(line);
    if (m) names.push(m[1]);
  }
  return names;
}

function getCiPassBlock(yaml) {
  const marker = "\n  ci-pass:\n";
  const start = yaml.indexOf(marker);
  assert.notEqual(start, -1, "ci.yml must contain a ci-pass job");
  const rest = yaml.slice(start + 1);
  const nextJob = rest.slice(1).search(/\n  [a-zA-Z0-9_-]+:\s*\n/);
  return nextJob === -1 ? rest : rest.slice(0, nextJob + 1);
}

function extractCiPassScript(yaml) {
  const block = getCiPassBlock(yaml);
  const begin = "# ci-pass script: begin";
  const end = "# ci-pass script: end";
  const bIdx = block.indexOf(begin);
  const eIdx = block.indexOf(end);
  assert.notEqual(bIdx, -1, "ci-pass script must have begin marker");
  assert.notEqual(eIdx, -1, "ci-pass script must have end marker");
  assert.ok(eIdx > bIdx, "ci-pass script end marker must follow begin marker");
  const raw = block.slice(bIdx + begin.length, eIdx);
  const lines = raw.split("\n").filter((l, i) => !(i === 0 && l.trim() === ""));
  const indents = lines
    .filter((l) => l.trim() !== "")
    .map((l) => l.match(/^ */)[0].length);
  const minIndent = Math.min(...indents);
  return lines.map((l) => l.slice(minIndent)).join("\n");
}

function runCiPass(envOverrides) {
  const script = extractCiPassScript(ciYaml);
  return spawnSync("bash", ["-c", script], {
    env: {
      PATH: process.env.PATH,
      EVENT_NAME: "pull_request",
      CHECK_RESULT: "skipped",
      FFMPEG_WINDOWS_RESULT: "success",
      CHECK_WINDOWS_RESULT: "success",
      INSTALLER_WINDOWS_RESULT: "success",
      BENCH_RESULT: "skipped",
      ...envOverrides,
    },
    encoding: "utf8",
  });
}

test("ci-pass keeps every existing job and depends on all of them with if: always()", () => {
  const allJobs = getJobNames(ciYaml);
  assert.ok(allJobs.includes("ci-pass"), "ci-pass job must exist");
  for (const job of expectedOtherJobs) {
    assert.ok(allJobs.includes(job), `existing job '${job}' must remain in ci.yml`);
  }

  const otherJobs = allJobs.filter((j) => j !== "ci-pass");
  assert.deepEqual(otherJobs, expectedOtherJobs);

  const ciPass = getCiPassBlock(ciYaml);
  assert.match(ciPass, /^    if: always\(\)$/m);
  assert.match(ciPass, /^    runs-on: ubuntu-24\.04$/m);

  const needsMatch = /^    needs: \[([^\]]+)\]$/m.exec(ciPass);
  assert.ok(needsMatch, "ci-pass must declare needs: [...]");
  const needs = needsMatch[1].split(",").map((s) => s.trim());
  assert.deepEqual(needs, otherJobs);

  assert.match(ciPass, /EVENT_NAME: \$\{\{ github\.event_name \}\}/);
  for (const job of otherJobs) {
    assert.match(
      ciPass,
      new RegExp(`\\$\\{\\{ needs\\.${job}\\.result \\}\\}`),
      `ci-pass env must include needs.${job}.result`,
    );
  }
});

test("scenario 1: PR/push with Windows success and macOS check/bench skipped exits 0", () => {
  for (const EVENT_NAME of ["pull_request", "push"]) {
    const res = runCiPass({ EVENT_NAME });
    assert.equal(res.status, 0, `${EVENT_NAME}: ${res.stdout}\n${res.stderr}`);
  }
});

test("scenario 2: workflow_dispatch with all 5 jobs success exits 0", () => {
  const res = runCiPass({
    EVENT_NAME: "workflow_dispatch",
    CHECK_RESULT: "success",
    BENCH_RESULT: "success",
  });
  assert.equal(res.status, 0, `${res.stdout}\n${res.stderr}`);
});

test("scenario 3: workflow_dispatch with check skipped exits 1", () => {
  const res = runCiPass({
    EVENT_NAME: "workflow_dispatch",
    CHECK_RESULT: "skipped",
    BENCH_RESULT: "success",
  });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /check/);
});

test("scenario 4: workflow_dispatch with bench skipped exits 1", () => {
  const res = runCiPass({
    EVENT_NAME: "workflow_dispatch",
    CHECK_RESULT: "success",
    BENCH_RESULT: "skipped",
  });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /bench/);
});

test("scenario 5: ffmpeg-windows failure exits 1", () => {
  const res = runCiPass({ FFMPEG_WINDOWS_RESULT: "failure" });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /ffmpeg-windows/);
});

test("scenario 6: check-windows failure exits 1", () => {
  const res = runCiPass({ CHECK_WINDOWS_RESULT: "failure" });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /check-windows/);
});

test("scenario 7: installer-windows cancelled exits 1", () => {
  const res = runCiPass({ INSTALLER_WINDOWS_RESULT: "cancelled" });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /installer-windows/);
});

test("scenario 8: check-windows skipped on PR exits 1", () => {
  const res = runCiPass({
    EVENT_NAME: "pull_request",
    CHECK_WINDOWS_RESULT: "skipped",
  });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /check-windows/);
});

test("scenario 9: check failure on PR exits 1", () => {
  const res = runCiPass({
    EVENT_NAME: "pull_request",
    CHECK_RESULT: "failure",
  });
  assert.notEqual(res.status, 0);
  assert.match(res.stdout + res.stderr, /check/);
});
