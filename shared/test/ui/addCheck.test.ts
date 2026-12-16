import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { hasReplacedChars, linkProblem, resolveBlanks } from "../../src/features/downloads/addCheck.ts";

const en = JSON.parse(readFileSync(new URL("../../src/locales/en.json", import.meta.url), "utf8"));
const hi = JSON.parse(readFileSync(new URL("../../src/locales/hi.json", import.meta.url), "utf8"));
const dialog = readFileSync(new URL("../../src/features/downloads/AddDownloadDialog.tsx", import.meta.url), "utf8");

const keys = ["add.needLink", "add.notALink", "add.nameFromLink", "add.folderDefault", "add.namesReplaced", "add.tickOne"];

// issue: DM-017
test("a blank link and a link that is not a web link each get a message key, not silence", () => {
  assert.equal(linkProblem(""), "add.needLink");
  assert.equal(linkProblem("   "), "add.needLink");
  assert.equal(linkProblem("not a url"), "add.notALink");
  assert.equal(linkProblem("ftp://example.com/a.zip"), "add.notALink");
  assert.equal(linkProblem("https://example.com/a.zip"), null);
});

// issue: DM-017
test("a blank file name takes the link's name and a blank folder takes Downloads, and both are announced", () => {
  const r = resolveBlanks("  ", "", { linkName: "a.zip", defaultFolder: "C:\\Users\\x\\Downloads" });
  assert.equal(r.name, "a.zip");
  assert.equal(r.folder, "C:\\Users\\x\\Downloads");
  assert.deepEqual(r.notes, ["add.nameFromLink", "add.folderDefault"]);
  const kept = resolveBlanks("mine.zip", "D:\\dl", { linkName: "a.zip", defaultFolder: "C:\\Downloads" });
  assert.deepEqual(kept, { name: "mine.zip", folder: "D:\\dl", notes: [] });
});

// issue: DM-017
test("characters a file name cannot have are announced", () => {
  assert.equal(hasReplacedChars("bad<>:?name.txt"), true);
  assert.equal(hasReplacedChars("fine name.txt"), false);
});

// issue: DM-017
test("every message exists in English and Hindi, and the dialog shows them and clears the old name", () => {
  for (const k of keys) {
    assert.ok(en[k] && hi[k], `${k} in both languages`);
    assert.notEqual(en[k], hi[k], `${k} is translated`);
  }
  assert.match(dialog, /showError\(t\(problem\)\)/);
  assert.match(dialog, /setNotes\(r\.notes\.map/);
  assert.match(dialog, /ticked\.size === 0\) \{\s+showError\(t\("add\.tickOne"\)\)/);
  assert.match(dialog, /hasReplacedChars\(name\)/);
  // The link effect empties the name, so the previous link's name does not stay.
  assert.match(dialog, /The previous link's name must not stay in the field \(DM-017\), but a name typed by hand does\./);
});

// issue: DM-017
test("the buttons are never greyed out for a blank field: they answer like Enter, and one message shows at a time", () => {
  // No button is disabled by what is filled in (only by a download in progress), and both buttons go through attempt().
  assert.doesNotMatch(dialog, /disabled=\{!ready\}/);
  assert.match(dialog, /variant="outline" disabled=\{busy\} onClick=\{\(\) => void attempt\(false\)\}/);
  assert.match(dialog, /onSubmit=\{\(e\) => \{\s+e\.preventDefault\(\);\s+void attempt\(true\)/);
  // An error clears the notes and every new attempt clears both, so old lines never stack.
  assert.match(dialog, /const showError = \(text: string\) => \{\s+setNotes\(\[\]\);\s+setError\(text\)/);
  assert.match(dialog, /const attempt = async[^]*?setNotes\(\[\]\);\s+setError\(null\)/);
  // The dialog scrolls inside the window at any size.
  assert.match(dialog, /max-h-\[calc\(100dvh-2rem\)\] overflow-y-auto/);
  // A name typed by hand is kept when the link changes, and a later look-up does not replace it.
  assert.match(dialog, /if \(!nameTypedNow\.current\) setName\(p\.name\)/);
});

// issue: DM-019
test("Enter presses Download wherever the focus is in the dialog, except on a button", () => {
  assert.match(dialog, /e\.key !== "Enter"/);
  assert.match(dialog, /target instanceof HTMLButtonElement \|\| target instanceof HTMLSelectElement/);
});

// issue: DM-019
test("network failures have plain messages in both languages", () => {
  for (const k of ["engine.cantFind", "engine.cantConnect", "engine.timeout"]) {
    assert.ok(en[k] && hi[k], `${k} in both languages`);
    assert.doesNotMatch(en[k], /detail|os error/);
  }
  assert.match(en["engine.cantFind"], /\{host\}/);
});
