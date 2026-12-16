import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const src = (f: string) => readFileSync(new URL(`../../src/components/ui/${f}`, import.meta.url), "utf8");

// The Delete dialog's title is "Delete <file name>?"; a name with no spaces (a long release name) is one unbreakable word.
// A grid column defaults to min-width:auto and grows to that word, so the box overflowed. The column must be allowed to
// shrink (minmax(0,1fr)) and the title and description must break anywhere (overflow-wrap:anywhere).
const NAME = "The.Gilded.Age.S04E05.Dinner.Is.Served.720p.WEB-DL.English.MSubs.MoviesMod.free.mkv";

function classOf(source: string, component: string): string {
  const at = source.indexOf(`function ${component}(`);
  assert.ok(at >= 0, `${component} exists`);
  const end = source.indexOf("\nfunction ", at + 1);
  return source.slice(at, end < 0 ? undefined : end);
}

// issue: DM-025
test("the alert dialog lets a long unbreakable file name wrap inside its box", () => {
  assert.ok(!NAME.includes(" "));
  const f = src("alert-dialog.tsx");
  assert.match(classOf(f, "AlertDialogContent"), /grid-cols-\[minmax\(0,1fr\)\]/);
  assert.match(classOf(f, "AlertDialogTitle"), /\[overflow-wrap:anywhere\]/);
  assert.match(classOf(f, "AlertDialogDescription"), /\[overflow-wrap:anywhere\]/);
});

// issue: DM-025
test("the other dialogs wrap long words the same way", () => {
  const f = src("dialog.tsx");
  assert.match(classOf(f, "DialogContent"), /grid-cols-\[minmax\(0,1fr\)\]/);
  assert.match(classOf(f, "DialogTitle"), /\[overflow-wrap:anywhere\]/);
  assert.match(classOf(f, "DialogDescription"), /\[overflow-wrap:anywhere\]/);
});
