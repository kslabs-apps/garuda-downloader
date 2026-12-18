---
type: Plan
title: Progress
description: "The app's checkpoint: the current cycle, what was found, what is verified and what is open."
tags: [plan, progress]
---

# Progress

## 0.7.0 release prep (2026-12-18)

- DM-031 (the Theme list once not open after the self-test's click on Windows): the self-test's own timing, not a product fault; see [issues](issues.md). The self-test now clicks again and notes the window's events. Changelog section `[0.7.0] - 2026-12-18`.
- Next step: tag `v0.7.0` once the DEV build of this change has passed its self-test on the real Mac and Windows 11 PC.

## Next step (2026-12-16, on `dev`)

1. **Built-in self-test** ([self-test](self-test.md)): done (`watch_front` verified on a Mac with zero focus steal, `KS_SELFTEST ks-download-manager PASS` in 30.4 s; Rust tests & Clippy green across all three feature sets; `x86_64-pc-windows-gnu` check green; production binary holds no `KS_SELFTEST` text).
2. **Rename the visible product to "Garuda Downloader"** (DEV: "Garuda Downloader DEV"): done (display names, UI EN/HI, Chrome ext display strings, `docs/hindi-review.md`, and PROD-only `NSIS_HOOK_PREINSTALL` migration hook in `desktop/windows/installer/hooks.nsh` + `hooks-dev.nsh` for DEV, keeping `com.ks.downloadmanager`, data folders, Chrome extension ID, native messaging host, and release asset names unchanged).
3. **Trunk**: `ci.yml` and `ks-utility-bump.yml` updated to `main` + PRs (no `dev`, zero Mac CI on push/PR); `release.yml` and `ks-utility-bump.yml` call `@release` with `approve`, `environment: production`, `secrets: inherit`, `verify-installer`, `verified`, and `ci-passed-mac`.
4. **ks-utility `v0.32.0`** (`c0870a7`): pinned in `package.json`, both `Cargo.toml` and both lock files (done 2026-12-16).
5. **Self-test gate in the release** (done, not yet run in CI): `release.yml` builds the DEV app of the same commit in the `mac` and `windows` jobs (`release-dev/`, not uploaded), `verify-installer` runs its self-test (`self-test-app/file/timeout`, `renamed-from`), `publish` has `require-self-test` and `renamed-from`; `scripts/check-no-selftest.mjs` proves the production app has none. Verified locally on a Mac: DEV self-test PASS in 30 s without taking the focus; the production app holds no self-test text; Rust (three feature sets), clippy (also `x86_64-pc-windows-gnu`, whole workspace), JS and script tests, language check and suite-check green. Not verified: the self-test on Windows (compiles and lints only), the workflow itself (no run; the orchestrator pushes).
6. **Hindi**: the product name stays Latin, "Garuda Downloader", in the Hindi interface (owner, 2026-12-16): texts, `docs/hindi-review.md` and the self-test's English check agree.
7. The one failure of `manager::tests::waiting_downloads_start_in_queue_order_within_the_cap` was a fault in the test, not in the manager: it resumed the three downloads one by one, and the first (refused at once) could finish before the second and third were asked for, so the order was 1, 2, 3 instead of 1, 3, 2. The manager picks under one lock (queue order, date added, id) and never exceeded the cap. The test now restores late: all three wait, then one `schedule()` hands out the slots (3, 2, then 1 of the queue "Later"). 200 runs under load and three full `cargo test` runs pass.
8. First CI run, Windows `check-windows` (DEV feature set): two `cfg(windows)` handoff tests expected the production identity (now `IDENTITY`, literal per variant), and the queue-order test's refused port took about 2 s per try on Windows (`refused()` now points at a 404 server of the test's own, so downloads fail at once on every system). Searched every `cfg(windows)` test and every test naming an identity, path or timing: no other fault; clippy and `cargo test --no-run` for `x86_64-pc-windows-gnu` are clean in all three feature sets. Engine tests that connect to `127.0.0.1:1` (`engine/tests/engine.rs`) are not run by CI's Windows job.

## 0.6.5 released (2026-12-14)

- `mac-v0.6.5` ([run 49229353692](https://github.com/kslabs-apps/garuda-downloader/actions/runs/49229353692)) and `windows-v0.6.5` ([run 49229352603](https://github.com/kslabs-apps/garuda-downloader/actions/runs/49229352603)), owner-approved, ks-utility `v0.28.0`; includes DM-024 and DM-006.
- Why 0.6.5 and not 0.6.4: the `mac-v0.6.4` and `windows-v0.6.4` tags were pushed but never published, because the release runs stopped at the changelog check. A pushed tag is never moved, so the fixed changelog went out under new tags 0.6.5.
- Verified: both releases published (not draft), not Latest (plain `v0.6.2` stays Latest); assets present and `SHA256SUMS` matches the downloaded files.
- Windows laptop: per-user installer run as an upgrade of 0.6.3, now `0.6.5`, one entry in Apps & features, no scheduled tasks left. Mac: `/Applications/KS Download Manager.app` stays `0.6.3` (no safe production install script; it takes the update through "Check for updates"). DEV app left: `KS Download Manager DEV 0.6.4` on Windows.

## Unreleased (after 0.6.5)

- `DM-024`: `progress_reports_every_connection` in `shared/src-tauri/engine/tests/engine.rs` now waits deterministically for every connection's final transferred byte count before asserting `snap.per_connection`.
- `DM-006`: the Chrome extension's **Download video** button (`shared/extension/src/video-idle.ts`, `shared/extension/src/video.ts`) stays visible while keyboard-focused (`focusin`/`focusout`, `:focus`/`:focus-visible`) and resets its 3 s idle timer on `keydown` and `focusin`; regression test in `shared/extension/test/video.test.ts`.
- `ks-utility` pin moved from `v0.26.0` to `v0.28.0` (`19f6de1`) in `shared/package.json`, `shared/src-tauri/Cargo.toml`, `shared/src-tauri/engine/Cargo.toml`, `shared/package-lock.json`, and `shared/src-tauri/Cargo.lock`.

## 0.6.3: DM-025, the Delete dialog and long file names (2026-12-12)

- Fix `960275b` on `dev`: every dialog column can shrink and breaks long words (`alert-dialog.tsx`, `dialog.tsx`); test `shared/test/ui/dialogOverflow.test.ts`.
- macOS: `mac-v0.6.3` released 2026-12-11 (ks-utility v0.26.0; Release run 48816776118); checked on the Mac in the DEV build at the default, smallest and full-screen sizes.
- Windows: DEV build of `ac86652` (Release run 48900097460) passed every check on the owner's real Windows 11 laptop on 2026-12-12: installed next to production, the Delete dialog with a long name without spaces fits at the default window, the smallest window and 150% scale, and the standard checks a to g passed (d for Windows dark only). Release `windows-v0.6.3` follows with the owner's approval. No Chrome release (the extension is unchanged since 0.6.2).

## Next (after 0.6.1)

- **Windows hands-on pass: 2026-12-06**, by the owner on the real Windows 11 laptop (DEV builds, rounds 1 to 4); Windows is no longer a Beta from 0.6.2 (owner: "Yes, drop Beta"). The installer is `…-windows-x64-setup.exe` (no `-beta`); the updater picks an installer by platform, `x64` and `setup`, so 0.6.1 and 0.6.0 find it (test `an_installer_without_beta_in_its_name_is_offered_to_older_versions`). Release notes list DM-008, DM-009 and DM-007.

- `DM-007` (the downloaded update stays after an in-place install) is fixed on `dev` with the app's own `remove_installed_updates` in `appupdate.rs`. ks-utility adds the generic `app_update::remove_installed_downloads` (KU-037) for its next tag: after the pin moves to that tag, replace our clean-up with the ks-utility call and keep the regression test `a_downloaded_update_is_deleted_once_that_version_runs`, which must still pass.
- ks-utility KU-038 (`35bb707`, in the same tag) adds `Why::QuarantineRemains` (the quarantine could not be stripped, so the update goes to the hand-off). After the pin moves: map it in `appupdate.rs` and the interface to text in English and Hindi (`en.json`, `hi.json` or ks-utility's `common.*` catalogue if it ships the key; Hindi per its style guide), with a test.
- Also on `dev`, unreleased: the engine crate carries the release version (User-Agent), and a test runs the real v0.6.1 asset list through the updater's matcher.

## 0.6.1 released 2026-12-05 (tag `v0.6.1` on `3c12cd0`, ks-utility `v0.25.0`, run 47504914066; owner approved, SHA256SUMS.sig verified with the suite key; first release 0.6.0 installs update to in place)

Pinned to ks-utility `dev` `3318c4f` (callers at `@dev`), so it waits for the next ks-utility tag. Warm DEV build (run [47482767782](https://github.com/kslabs-apps/garuda-downloader/actions/runs/47482767782), second run on the same commit `df49669`): **6 min 31 s** start to finish; the installers are ready sooner (Mac 2 min 33 s, Windows about 4 min 25 s after the start), the rest is ks-utility's draft and verify jobs (about 2 min). Slowest job: Windows 231 s; Mac 138 s. Cold run (new cache keys): 18 min. Target of 5 minutes to installable files is met; the 5 minutes for the whole run is not. Before: 7 min 33 s (0.5.0 DEV).

Done: `scripts/prepush.sh` (+ `prepush.config.sh`), shared `tauri-dev-cache` action (replaces our own cache steps), `paths-ignore` on CI pushes, the `production-commit` input (production rehearsal; not run: it waits for the owner's approval in `production`), DEV file names `ks-download-manager-dev-<X.Y.Z>-dev+<commit>-…`, release notes without the empty bullet or the second Windows Beta line (checked in the run's notes artifact). Not done on purpose: `ci-workflow` and skipping tests on `ci-passed`, because our DEV build jobs run no tests (CI runs them), so nothing is skipped.

Video button: **Vimeo** player page: button present and working (stand-in host). **Vimeo watch page** and **Dailymotion watch page**: not testable headless (Cloudflare challenge; Dailymotion sign-up wall and consent banner), so the owner checks Dailymotion in their own Chrome. The Dailymotion download without a click: **cause found** (the list put the focus on its first choice, so Space or Enter picked "Best available"), fixed with a regression test and checked in real Chrome: `DM-005`. `DM-006` (keyboard-only: the button hides while idle) is open.

**0.6.0 released 2026-12-05 (04:49 UTC)**, tag `v0.6.0` on `d05a0ab` (ks-utility `v0.24.0`, run [47471272181](https://github.com/kslabs-apps/garuda-downloader/actions/runs/47471272181)): Mac, Windows (Beta) and the extension, with a signed `SHA256SUMS.sig`, with the owner's approval. The first in-place Mac update is the release after this one. Open: `DM-004` (Hindi "Appearance" wording, owner's review); the next round adopts ks-utility's speed-up (`prepush.sh`, `tauri-dev-cache`, `ci-workflow`, `paths-ignore`) and measures a warm DEV build.

## 0.6.0 candidate: in-place Mac update and Theme (2026-12-05, full lane)

DEV build of `200c5bd` (Release run [47469225809](https://github.com/kslabs-apps/garuda-downloader/actions/runs/47469225809), CI run [47469229824](https://github.com/kslabs-apps/garuda-downloader/actions/runs/47469229824)) is green; the owner hand-tested the earlier `b2c6858` (theme passed; the language finding is fixed in `de8e3bf`, `DM-003`, and needs a re-check; `DM-004` Hindi wording awaits the owner): Mac and Windows builds and verifies, extension, all automated tests. Built on ks-utility `dev` `35e267f` (untagged, callers at `@dev`; back to the tag and `@main` before release). Artifacts of the run: `dev-release-files` (all DEV files), `mac-arm64`, `windows`, `extension`.

- **In-place Mac updater:** ks-utility's `signed-update` feature on; Rust downloads `SHA256SUMS` and `.sig` from the release tag and calls `app_update::install::install` with `Trust::suite`; `Installing` quits after 1.5 s (via the app's own `quit`), `Refused` stays open with `common.appUpdate.refused`, handed cases and Windows keep `open`. Release caller passes `KS_UPDATE_KEY`. Issue `DM-002`. `KS_UPDATE_KEY` is set in the `production` environment (owner, 2026-12-05), so 0.6.0 can be signed.
- **Theme:** Settings, Appearance, Theme (System default, Light, Dark; applies and saves at once); own palettes under `[data-theme]`; Rust settings and window `set_theme`; extension popup follows the system.
- **Not exercised:** a real in-place update. A DEV build never updates itself, and no released app carries this code yet, so the first real in-place update is the release after 0.6.0. Windows was not run by hand.
- **Not verified by eye here:** the Settings control and palettes were only built and unit-tested, not looked at in a window.

Updated 2026-12-04. Production: **v0.5.1** (all platforms, Windows Beta, `ks-utility` `v0.23.1`, fast lane, tag `v0.5.1`, run `47265015995`). Video button allowlist removed (`DM-001`) so any site with a playing `<video>` (including direct `<video>` streams such as `advtpe.com`) works alongside YouTube and the other listed sites.

## Why the owner saw no YouTube button (2026-11-29)

- The installed app was v0.1.3, not v0.4.1. Its Chrome host manifest was correct.
- Not verified: whether Chrome had the extension loaded and on (macOS refuses reading Chrome's profile). An unpacked build of 23 November was on the Desktop.
- In the old code the button sat at the bottom right of the window, not on the video, was not drawn in full screen, and a tab open while the extension was (re)loaded had no button until reloaded. All three are fixed in 0.5.0.

## Verified (Chrome for Testing, headless, stand-in app host)

YouTube watch page (button 0.3 s after playing, hides when idle, returns on hover, next video without reload), a Short, an embedded player, Vimeo's player, TED, Internet Archive, Twitch address; no button on an unlisted page; popup switch; no measurable idle CPU.

## DEV build 9b440d8 (2026-11-29, run 46295707756)

DEV build and CI passed. Installed on the owner's Mac (app; the DEV extension in `~/Desktop/KS-Extension-DEV` is unchanged since a77ed58). Tested with the installed DEV app and extension in Chrome for Testing: a YouTube watch page, a Short and an embedded player downloaded; on a77ed58, Vimeo (player address) and Dailymotion downloads finished too. Next video without a reload passed with a stand-in app. Full screen is not verified (the test browser cannot enter it).

yt-dlp moved to 2026.11.23 (2026.10.26 cannot read YouTube any more). The update runs only when the user clicks **Update video component**; it was never offered because a crashing challenge solver was reported as a runtime failure (fixed in 9b440d8). Production v0.4.1 and older still carry 2026.10.26.

DEV build time with warm caches: 11 min 17 s (Mac 9 min 15 s, of which ffmpeg 4 min 55 s because the yt-dlp pin had moved; Windows 6 min 15 s). The ffmpeg cache now survives other pins moving (not yet timed).

## Owner's DEV test (2026-11-30)

Asked whether the button works in their own Chrome with the DEV extension, including full screen, the owner answered "Yes, it works" (DEV build 9b440d8, macOS). This accepts the DEV build; it is not yet the approval of a production release (an exact commit and platform).

## DEV build e0b0a64 on ks-utility dev (2026-11-30, run 46297864797)

ks-utility pinned at its `dev` commit `da1b867` (release callers at `@dev`) for the macOS release-check fix. DEV build (10 min 49 s; Mac 8 min 50 s, Windows 5 min 42 s) and CI passed; the macOS check now runs, and the only warnings are the expected DEV identity differences. Installed on the owner's Mac; a YouTube watch page, a Short and an embedded player downloaded through it. The DEV extension is unchanged.

Before a production release: move to the ks-utility tag and the callers back to `@main`.

For the owner's short test: this build with the DEV extension in their own Chrome, one YouTube download, and full screen.

## Quality list and Add dialog (2026-11-30)

Built: Q1 to Q10 of [the plan](plan-video-quality.md). Q6 (orchestrator, 2026-11-30): no setting; the menu starts at Best available.

Sizes: a playlist (HLS) stream states only its peak bitrate, so its size is that of the direct stream with the same height, frame rate and codec, else "size unknown" (YouTube watch page, 480p: 59.0 MB listed, 59.4 MB downloaded). Vimeo and Dailymotion show "size unknown". Vertical videos list their heights (a Short shows 1920p, 1280p …).

Verified with a local DEV build: list on a YouTube video (keys, mouse, Esc, outside click, next video, failed lookup with **Open in app**; stand-in host), then with the app: the window comes to the front with the dialog filled in, a second pick replaces it, Cancel adds nothing, 240p downloaded at 426x240; a height not offered is refused, and one that has gone fails without a lower one (YouTube, Shorts, Dailymotion). A locally bundled Deno needs the JIT entitlement signed on by hand (the release workflow's build has it).

## Quality badge and column (2026-11-30)

Built QB1 to QB9 of [the plan](plan-quality-badge.md). Tests: labels, sorting with no-quality rows last, codec names, the MKV texts, one read per finished video (stand-in ffprobe), `file:` arguments; the real ffprobe read files named `http:…`, `-…` and `concat:…`. The list, sort and details line were checked in a test browser with stand-in data. One addition beyond the plan: the table has a minimum width, because the new column squeezed the names away in windows narrower than about 1180.

## DEV build time (2026-11-30)

DEV builds now compile without link-time optimisation. Warm run 46341841221: Mac job 2 min 14 s (installable 2 min 39 s after start), Windows 5 min 16 s, whole run with checks 7 min 33 s.

## Final DEV build d7854b8 (2026-11-30, run 46342906306)

Release (7 min 1 s; Mac 2 min 48 s, Windows 4 min 52 s) and CI passed. Installed on the owner's Mac (the DEV extension is unchanged since 8788979). In the installed app: the two videos downloaded earlier got their quality after the first start (240p, 4K); a Short picked from the video's list opened the Add dialog and downloaded, showing 1080p (1080 × 1920) as badge, column and details line; the Quality column sorted both ways.

For the owner's final test: typing a new name and choosing another folder in the Add dialog, full screen, and their own Chrome.

## Add dialog closing (2026-11-30)

The orchestrator's test of bfe2025 found the dialog closing after a keystroke in **File name**. Traced in a local build: the test tool's background typing is followed by a synthetic click outside the window (at -1, -33), and any outside click closed the dialog (a real one too). Now outside clicks and focus moves are ignored; Close, Esc and Download close it. A link given to the dialog is looked up without the 400 ms typing pause. New test `npm run test:dialog` (real Chrome, stand-in app; in CI on both systems; fails without the fix). In the fixed local build: typing and a click outside kept the dialog, a typed name and folder were used, Esc closed it.

## Release 0.5.0 (2026-11-30)

The owner approved commit `4ab2d7a` for all platforms, Windows as Beta ("All, Windows Beta"); recorded in pull request 3. `main` fast-forwarded to it, CI passed, tag `v0.5.0` (run 46358158132): every build and the shared Tauri verification passed on its first real release run; the owner approved publishing in the `production` environment. Published 05:34 UTC, marked latest: Apple silicon disk image, Windows Beta installer, Chrome extension, ffmpeg source, `SHA256SUMS` (matching the files' digests).

## Open

- The owner installs 0.5.0 (the production app on their Mac was 0.1.3) and loads the new extension.
- Not verified: the button on vimeo.com and Dailymotion watch pages; full screen on the released commit (confirmed by the owner on an earlier DEV build).
- Windows: the owner's hands-on test on a real Windows machine (Windows stays Beta until then).
- One Dailymotion test download started during testing without a click by the tester; a second request waited in the dialog. Not reproduced.
- Release notes: an empty bullet and the Windows Beta line twice (ks-utility's default and ours).
- DEV file names do not carry ks-utility's `-dev+<commit>` version yet; `release.yml` has no `production-commit` input for a production rehearsal.
