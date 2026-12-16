// Proves that a production build holds nothing of the built-in self-test (specs/self-test.md): the
// word is in no file name and no byte of the built interface, nor of the program. The interface is
// compressed inside the program, so its folder is read as well.
//
//   node scripts/check-no-selftest.mjs <dist> [<the app's executable>]
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

/** Every file of `path` (a folder or one file) that names the self-test, and how many were read. */
export function selfTestIn(path) {
  const files = statSync(path).isDirectory() ? readdirSync(path, { recursive: true }).map((f) => join(path, f)).filter((f) => statSync(f).isFile()) : [path];
  // latin1: one character for each byte, so a program is searched as it is.
  const found = files.filter((f) => /self[-_]?test/i.test(f.slice(path.length)) || /selftest/i.test(readFileSync(f, "latin1")));
  return { found, read: files.length };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const paths = process.argv.slice(2);
  if (!paths.length) {
    console.error("usage: node scripts/check-no-selftest.mjs <dist> [executable]");
    process.exit(2);
  }
  const results = paths.map(selfTestIn);
  const found = results.flatMap((r) => r.found);
  for (const f of found) console.error(`::error::the self-test is in ${f}`);
  // An empty folder proves nothing.
  if (found.length || results.some((r) => r.read === 0)) process.exit(1);
  console.log(`no self-test in ${results.reduce((n, r) => n + r.read, 0)} files`);
}
