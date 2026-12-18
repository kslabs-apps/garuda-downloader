---
type: Specification
title: Built-in self-test
description: What the DEV build tests by itself in its real window (KS_SELFTEST=1), how it is kept out of production and away from the user's files, and how to run it.
tags: [testing, self-test, ci, tauri]
---

# Built-in self-test

Started with `KS_SELFTEST=1`, a DEV build drives its own window, list and download engine, writes one result line and ends. The contract (variables, result line, exit codes) is ks-utility's [self-test helpers](https://github.com/kslabs-apps/ks-utility/blob/main/specs/self-test.md); the steps are in `shared/src-tauri/src/selftest/`.

## Run it on a Mac

```bash
cd shared
npm run tauri build -- --bundles app --config src-tauri/tauri.dev.conf.json   # a DEV build
npm run selftest -- "src-tauri/target/release/bundle/macos/Garuda Downloader DEV.app/Contents/MacOS/ks-download-manager"
```

It prints `KS_SELFTEST ks-download-manager PASS …` and exits 0, or says which step failed and why. A failure's output holds the texts on the page; with `--shots <folder>` the page is also saved there as `page.html`.

## Steps

All are in `selftest-required.json`: a run that skips one fails.

| Step | What it proves |
|---|---|
| `start` | The window draws its toolbar and list |
| `u4-upgrade` | The list, queue and settings saved by 0.7.0 are read in full, a copy of the list is kept, nothing is set aside |
| `u1-language` | English to हिंदी and back in Settings: no English text or key name stays, no text is cut off, the choice is saved |
| `u2-theme` | Dark and Light apply at once, are saved, reach the window's frame, and the text stays readable |
| `u3-window-size` | Toolbar, list, Settings and Add download fit at 820 x 480 and at a large size; a smaller window grows back |
| `download` | A file added in the Add dialog arrives over several connections with the right SHA-256, and no work file stays |
| `pause-resume` | Pause stops every connection; Resume asks only for the missing part; the SHA-256 is right |
| `cancel` | Deleting a running download ends its connections and leaves no file |
| `retry-503` | Three answers of 503 with `Retry-After` are retried and the file arrives |
| `server-error` | 403 fails the download with a reason; a server that is not there is said in the Add dialog |
| `queue` | With one download at a time (set in Settings), the second waits for the first |
| `speed-limit` | 4 MiB at 1 MiB/s takes longer than 2 s |
| `extension-link` | The program and caller in the browser manifest, started as the browser does: ping, an unknown message, a download; another extension is refused |
| `cleanup` | The temporary folder is gone |

The test ends at once, as failed, if the app comes to the front at any moment. The system is asked ten times a second which app is in front (macOS: `lsappinfo`; Windows: the process of `GetForegroundWindow`), because an app can be in front without a window that has the focus. A focus event of the window fails the test on macOS too; on Windows it only makes the test ask the system at once, because there a window can be the active one of its own program while another program is in front and gets the keys ([DM-030](issues.md)).

## In a release

`release.yml` (the `mac` and `windows` jobs) builds the production app, proves with `scripts/check-no-selftest.mjs` that neither the built interface nor the program holds any self-test text, then builds the DEV app of the same commit (`tauri.dev.conf.json`, in `release-dev/`, never uploaded). `verify-installer` installs the released file (start, clean exit, uninstall) and runs the DEV build's self-test; `publish` has `require-self-test` and drafts nothing unless both systems passed. A DEV rehearsal tests its own installer. The first Windows run in a rehearsal (2026-12-17) failed at its first step ([DM-030](issues.md)); with the fix the whole self-test passes on a Windows 11 PC with a program cross-built for Windows (GNU), and the next rehearsal proves it for the installer.

A drop-down that closes again by itself after the test's click is clicked again, up to three times, and the test writes `self-test note:` lines to its error output with what the window did (blur, focus, size, the list opening and closing). On Windows a change of language replaces the menu bar and so resizes the page twice, and Radix closes an open list on every resize ([DM-031](issues.md)).

## Rules

- **Not in production.** The Cargo feature `ks-selftest` is turned on only by `tauri.dev.conf.json`, together with `dev`; without `dev` the app does not compile (`lib.rs`). A production binary holds no `KS_SELFTEST` text.
- **Nothing of the user is touched.** The data folder, the save folder and the extension's socket (Windows: a pipe of its own) are in one temporary folder, removed at the end. The browsers' registration, the clipboard, notifications and the update check are left alone, and the web view stores nothing of a page. (macOS itself notes the DEV app in `~/Library/Preferences` and `~/Library/WebKit`, as for any app it starts.) Every download comes from a server the test starts on 127.0.0.1 (the engine tests' own, `engine/tests/common/`).
- **No focus.** The window is below all others and cannot take the focus; on macOS the app runs with the activation policy "prohibited", which the system never activates. On Windows the window is created visible: shown later, as the app does for a person, it would be activated (DM-030). On macOS an accessory app is not enough: the window library (tao) asks for activation at every start, and macOS sometimes agrees.

## Not covered

- The Chrome extension's half of the link: `npm run test:browser` tests it in a headless Chrome (the popup, and a download handed over). Its buttons on pages are tested by hand.
- Video sites (yt-dlp, ffmpeg): they need the internet.
