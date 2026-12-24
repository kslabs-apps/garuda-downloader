---
type: Log
title: Log
description: Dated log of changes to Garuda Downloader specifications.
tags: [log, changelog]
---

# 2026-12-19

* **Update**: [UI](ui.md), App updates: the suite's shared updater (D67, ks-utility `v0.33.0`) replaces the app's own. Automatic checks are off until switched on, the update list on the KS Labs site is asked instead of GitHub, a pop-up shows what is new, and a Mac update that does not start is rolled back.

# 2026-12-18

* **Update**: [Issues](issues.md) DM-031 and [Built-in self-test](self-test.md): a drop-down that closes by itself after the test's click is clicked again, and the test notes what the window did; the cause on Windows is the menu bar being replaced when the language changes.

# 2026-12-17

* **Update**: [Issues](issues.md) DM-030 and [Built-in self-test](self-test.md): on Windows the self-test's window is created visible so that it is never activated, and the system is asked which app is in front; the window size and save folder checks work with a larger Windows text size and `\\?\` paths.

# 2026-12-16

* **Update**: ks-utility pinned to `v0.32.0`; `release.yml` builds the DEV app of the same commit and gates the release on its self-test (`self-test-*`, `require-self-test`), proves the production app holds none (`scripts/check-no-selftest.mjs`) and passes `renamed-from: "KS Download Manager"` to `verify-installer` and `publish`; the Windows CI clippy covers the whole workspace with and without `ks-selftest`. The product name stays Latin in Hindi ([hindi-review](../docs/hindi-review.md)).
* **Creation**: [Built-in self-test](self-test.md): the DEV build tests itself in its real window; `selftest-required.json` lists the steps.
* **Update**: CI starts no macOS job on a push or pull request, and the release verifies each installer in the job that built it ([testing](../docs/testing.md), [release](../docs/release.md)).
* **Update**: visible product renamed to Garuda Downloader (Garuda Downloader DEV), keeping `com.ks.downloadmanager`, data folders, extension ID, native messaging host, and release file names unchanged; Windows production NSIS installer adds `NSIS_HOOK_PREINSTALL` to uninstall the legacy `KS Download Manager` install first ([progress](progress.md)).
* **Update**: `ci.yml` triggers moved to `main` and pull requests (no `dev`, no Mac CI on push/PR); `release.yml` and `ks-utility-bump.yml` call `@release` with `approve`, `environment: production`, `secrets: inherit`, `verify-installer`, `verified`, and `ci-passed-mac`.

# 2026-12-14
- Settings choices (owner, 2026-12-14): every Settings setting with a choice of values is a drop-down showing its current value (Language, Theme, Speed limit and the five On/Off settings); [UI](ui.md), [Issues](issues.md) DM-029.
- Release: the `mac-v0.6.4` and `windows-v0.6.4` runs stopped at the changelog check (a platform tag needs a `## [macOS 0.6.4]`/`## [Windows 0.6.4]` heading; the DEV rehearsal with `platform=all` accepted `## [0.6.4]`). Nothing was published; the same tested code (`b32da42`) is released as macOS and Windows 0.6.5 with the owner's approval.

* **Update**: [Issues](issues.md): DM-027 (a downloads list or settings file that starts with a UTF-8 byte-order mark is read, not set aside); the Windows check seeds its list with a BOM and stops only the exact DEV exe.
* **Update**: [Issues](issues.md) and [Progress](progress.md): DM-024 (deterministic per-connection snapshot wait in `engine/tests/engine.rs`), DM-006 (Chrome extension video button stays visible while keyboard-focused and resets idle timer on `keydown` and `focusin`), and `ks-utility` pin moved from `v0.26.0` to `v0.28.0`.

# 2026-12-12

* **Update**: [Issues](issues.md) and [Progress](progress.md): DM-025 fixed in macOS 0.6.3 and tested on the real Windows laptop for Windows 0.6.3.

# 2026-12-11

* **Update**: [Issues](issues.md): DM-025 (a long file name with no spaces no longer overflows the Delete dialog; every dialog column can shrink and wraps long words).

# 2026-12-06

* **Update**: [Issues](issues.md): DM-024 (a flaky engine progress test on the Windows runner; to be made deterministic next round).
* **Update**: [Issues](issues.md): DM-021 (the Download button after a failed look-up looks again), DM-022 (Name keeps 30% of the list; columns drop by list width) and DM-023 (a note goes when its field is edited).
* **Update**: [Issues](issues.md): DM-018 closed as not a fault (the owner pressed Clear all; the list safeguards stay) and DM-020 (the toolbar and list need no sideways scroll down to the minimum window).
* **Update**: [Issues](issues.md): DM-018 (history lost after an update: backups and kept copies of the list, removals logged) and DM-019 (plain network errors, Enter in the playlist list, enforced minimum window size).
* **Update**: [Issues](issues.md): DM-017 round 2 (laptop): the Add dialog's buttons answer a blank name or folder like Enter, one message at a time, the dialog scrolls inside the window, the replaced-characters note is clearer, a hand-typed name survives a link change.
* **Update**: [Issues](issues.md): DM-017: the Add dialog answers Enter on a blank or invalid link, a blank file name or folder, and announces replaced characters, in English and Hindi; the old link's name no longer stays.
* **Update**: [Issues](issues.md): DM-016: a finished entry whose file was deleted no longer keeps its name from the next download.
* **Update**: [Issues](issues.md): DM-012 to DM-015 from the Windows laptop's round (menu scrolls to App updates, visible DEV answer, full DEV version, label check); DM-010 closed (the finishing step takes 13–17 ms).
* **Update**: [Issues](issues.md): DM-011: Windows gets a Help menu with Settings, Check for updates and Help (macOS had its menu already); every desktop platform now has the update check in Settings and the app menu.
* **Update**: `README.md` (English) and `README.hi.md` (Hindi) are now user guides with the nine sections of the suite's `specs/user-docs.md`; the developer part is below the guide. [Release](../docs/release.md) has the step "update README.md and README.hi.md".
* **Update**: [Issues](issues.md): DM-008 and DM-009 verified on the Windows laptop (round 4, 2026-12-06); DM-010 (about 1 s between the end of the transfer and the rename) logged, open.
* **Update**: [Progress](progress.md): Windows is no longer a Beta from 0.6.2 (the installer is `…-setup.exe`, `beta-platforms` is empty, `ks-suite.json` drops the status).
* **Update**: [Issues](issues.md): DM-009: the 15 s was two 7.5 s waits for an unreachable address (hyper-util splits the connect timeout across a name'"'"'s addresses); the engine now tries the addresses in parallel; the DEV build writes a log file.

# 2026-12-05

* **Update**: [Issues](issues.md): DM-008 (extended-length path prefix shown) and DM-009 (tiny download held at 0%), fixed on dev.
* **Update**: [Issues](issues.md) `DM-007` (the downloaded update stayed after an in-place install, fixed on dev), [progress](progress.md).
* **Update**: [progress](progress.md): version 0.6.1 released (`v0.6.1`, ks-utility `v0.25.0`).
* **Update**: [Issues](issues.md) `DM-005` (the quality list no longer takes the keyboard focus, so Space or Enter started a download), [extension](extension.md), [progress](progress.md): 0.6.1 DEV build, shared Tauri DEV cache, `prepush.sh`, `production-commit` input, DEV file names with the DEV version.
* **Update**: [progress](progress.md): version 0.6.0 released (`v0.6.0`).
* **Update**: [Issues](issues.md): `DM-003` (language did not change on Save until a restart, fixed) and `DM-004` (Hindi "Appearance" wording, awaiting the owner).

# 2026-12-04

* **Update**: [UI direction](ui.md) ("App updates", "Look and feel"): the in-place Mac install through ks-utility's signed update and the Theme choice (Settings, Appearance, Theme) for 0.6.0; [Issues](issues.md) `DM-002`; `ks-utility` pinned at its `dev` commit `f4c6ed7`.
* **Update**: [progress](progress.md) and [Issues](issues.md): version 0.5.1 released (`v0.5.1`, `DM-001`).
* **Creation**: [Issues](issues.md) ledger added with `DM-001` and regression-test markers.
* **Update**: `ks-utility` pin moved to `v0.23.1`; [extension](extension.md): removed the video button domain allowlist so any site with a playing `<video>` gets the button while keeping canonical page rules for listed sites, and added direct stream lookup + browser header forwarding for unlisted video streams (for `0.5.1`).

# 2026-11-30

* **Update**: [progress](progress.md): version 0.5.0 released.
* **Update**: [progress](progress.md): the Add dialog no longer closes on an outside click.
* **Update**: `ks-utility` pin moved to `v0.21.0`, release callers back at `@main`; [progress](progress.md).
* **Update**: [progress](progress.md): DEV candidate 7050be8 installed; the release waits for a ks-utility tag.
* **Update**: [progress](progress.md): quality names in the list and menu follow the badge's rule.
* **Update**: [progress](progress.md): the final DEV build d7854b8 is installed and checked.
* **Update**: [progress](progress.md): quality badge and column built; DEV build times with the faster compile setting.
* **Creation**: [Quality badge and column](plan-quality-badge.md), approved by the owner for 0.5.0; pointers in [UI direction](ui.md) and [video downloads](video-playlists.md).
* **Update**: [video downloads](video-playlists.md): a suggested video name uses a space, not "_", for characters a file name cannot hold (owner's request).
* **Update**: [quality list plan](plan-video-quality.md) Q6 and criteria, and [video downloads](video-playlists.md), "Best available quality": no setting.
* **Update**: [progress](progress.md): the quality list is built; how sizes are estimated, what is verified and Q6 open.
* **Creation**: [Quality list and Add dialog for the video button](plan-video-quality.md), approved by the owner on 2026-11-30; pointers in [video button plan](plan-video-button.md), [video downloads](video-playlists.md), [extension](extension.md) and `docs/decisions-stage5.md`.

# 2026-11-29

* **Update**: [video downloads](video-playlists.md): a crashing challenge solver is reported as an out-of-date component, so the update is offered.
* **Update**: the yt-dlp pin moved to 2026.11.23 (signature checked), because 2026.10.26 cannot read YouTube any more ([progress](progress.md)).
* **Update**: the video button: [extension](extension.md) (sites, placement; one click, best available, no quality list: [plan](plan-video-button.md) updated); [progress](progress.md) added.
* **Update**: macOS is Apple silicon only (suite rule): [video downloads](video-playlists.md) and [UI direction](ui.md), `docs/release.md`; `ks-utility` pin moved to `v0.20.0`.
* **Creation**: [Download button on videos from free streaming sites](plan-video-button.md), approved by the owner on 2026-11-29.

# 2026-11-27

* **Update**: a DEV variant that installs next to production (suite rule "DEV and PROD side by side", KS-Suite 482b64c): `tauri.dev.conf.json` (identifier `com.ks.downloadmanager.dev`, "KS Download Manager DEV", DEV icon, own WiX upgrade code, Cargo feature `dev`), its own data folder, socket or pipe, native messaging host and download markers, no update checks; a DEV extension with its own ID (`extension/dev.json`). The release workflow's rehearsal builds the DEV variant, with files named `ks-download-manager-dev-…`. `docs/release.md` section 4.
* **Update**: [per-platform plan](plan-per-platform.md) and `docs/release.md`: "DEV, test, approval, production" (suite rule, KS-Suite 6170b83) replaces "build, test, release, no waiting": a production tag needs the owner's approval for that platform; DEV builds are rehearsals on `dev`. The release notes name the ks-utility version.
* **Update**: `ks-utility` pin moved to `v0.18.4`. The v0.4.0 tag stopped at ks-suite-check (ks-utility v0.18.3 had come out after the pin), so nothing was published; the release is v0.4.1.
* **Update**: `ks-utility` pin moved to `v0.18.0` (`56dc09a`), then `v0.18.1` (`2a8a7c2`), and every call to ks-utility's shared workflows (release check and publish, bump) is at `@main`, which always equals the newest release (owner's decision, KS-Suite aa0ea92); only the code pin moves with each tag.
* **Update**: `ks-utility-bump.yml` no longer passes `KS_WORKFLOWS_TOKEN` (owner's decision, KS-Suite aa0ea92): the shared workflows will be called at `@main`, so only the code pin moves.
* **Update**: `ks-utility` pin and the shared-workflow refs moved to `v0.17.0` (`2579255`): its update store knows `"macos-closes"`.
* **Update**: `ks-utility` pin and the shared-workflow refs moved to `v0.16.0` (`efe76f9`): its ks-suite-check also requires the workflow refs to be the newest tag. `ks-utility-bump.yml` passes the owner's `KS_WORKFLOWS_TOKEN`, so automatic moves rewrite those refs too.
* **Update**: `ks-utility` pin moved from `v0.14.0` (`83d81ec`) to `v0.15.0` (`c1a5eb7`); ks-suite-check passes. [UI direction](ui.md), "App updates": the installer is opened by ks-utility's `app_update::install::open`, and on macOS the app now closes 6 seconds after opening the disk image so Finder can replace it; the check reads the release list. The release workflow calls ks-utility's shared workflows at `v0.15.0` (which run ks-suite-check), and `ks-utility-bump.yml` moves the pin to each new ks-utility tag by itself.
* **Update**: [per-platform plan](plan-per-platform.md), step 3 (first part) and [UI direction](ui.md): Windows taskbar overlay with the number running, yellow while every download retries and red after a failure until the window is looked at; the native host is registered with Microsoft Edge too (Windows registry and macOS); Mica title bar on Windows 11; Windows contrast themes. The jump list waits (COM).

# 2026-11-26

* **Update**: [per-platform plan](plan-per-platform.md): step 5 done; v0.2.0, the plain bridge release, is published (five files, attested by ks-utility's publish workflow).
* **Update**: links to the suite repository and landing page now use its new lower-case name, `kumasumit/ks-suite` and https://kumasumit.github.io/ks-suite/ (README, docs, [per-platform plan](plan-per-platform.md)).
* **Update**: [per-platform plan](plan-per-platform.md), step 5: the release moves to ks-utility v0.14.0's shared Tauri release workflows with platform tags (`mac-v`, `windows-v`, `chrome-v`; plain `v` releases all), and the updater reads the release list for this computer's platform and the extension's newest version. `docs/release.md` updated.
* **Update**: `ks-utility` pin moved from `v0.13.2` (`1713f01`) to `v0.14.0` (`83d81ec`): the shared Tauri release workflows; every check passes unchanged.
* **Update**: `ks-utility` pin moved from `v0.9.0` (`9ce7296`) to `v0.13.2` (`1713f01`), the newest tag, as the suite rule now asks before each release (KS-Suite c274bee): platform release helpers (incl. `chrome-`) and the stricter language-file check, which passes unchanged.
* **Update**: [per-platform plan](plan-per-platform.md) and `docs/release.md`: "Build, test, release, no waiting" (suite rule, KS-Suite ff464ae): tested work is pushed and released with the next tag without asking first; hand checks follow and never block a release.
* **Update**: [per-platform plan](plan-per-platform.md): the Chrome extension gets its own `chrome-vX.Y.Z` tags, and step 5 moves to ks-utility v0.11.0 (adds `Platform::Chrome`).
* **Update**: the repository moved from the GitHub account `kumarsumit17` to `kumasumit` (owner confirmed; KS-Suite `dev` 05b83d7): the updater's repo, the ks-utility git dependencies and both lock files (same commit, `9ce7296`), the Help and extension links, the release notes and the docs. Copies installed before the move must fetch their next release once by hand. History records keep their old links, which GitHub redirects.
* **Update**: [UI direction](ui.md): notifications when a download finishes or fails (new setting, `tauri-plugin-notification`) and drag and drop of links and `.webloc`/`.url` files ([per-platform plan](plan-per-platform.md), step 2 done).

# 2026-11-25

* **Update**: [per-platform plan](plan-per-platform.md): versioning per platform is back (suite rule, KS-Suite `dev` d373527): `mac-v`/`windows-v` tags, the updater on ks-utility v0.10.0 reading the release list, and a plain bridge release v0.2.0 first (step 5).
* **Update**: [UI direction](ui.md): the macOS menu bar ([per-platform plan](plan-per-platform.md), step 2, part 2).
* **Update**: [UI direction](ui.md), "The system's own touches": keep the computer awake while downloading (new setting), Dock and taskbar progress with the Dock badge, Where from on finished files and the Downloads stack bounce on macOS ([per-platform plan](plan-per-platform.md), step 2, part 1).
* **Update**: [per-platform plan](plan-per-platform.md) step 1 done: OS code in the crates `desktop/mac` and `desktop/windows` (same functions, chosen at build time in `os.rs`), per-OS Tauri config files, signing entitlements and installer hooks in the platform folders.
* **Update**: layout, [per-platform plan](plan-per-platform.md) step 1: the Tauri project moved into `shared/` (`src/`, `src-tauri/`, `extension/`, `scripts/`, `test/`, npm and TypeScript config); CI and release workflows run from `shared/`; paths in CLAUDE.md, the README, [UI direction](ui.md), [Download engine](engine.md), [Chrome extension](extension.md), [Video and playlists](video-playlists.md), [Build stages](stages.md) and the current docs updated (the Stage 5 records and decision logs keep their paths as written).
* **Creation**: [Per-platform optimization plan](plan-per-platform.md): audit of the macOS and Windows builds, the plan per platform (layout, menus, Dock and taskbar progress, keep awake, notifications, signing, size, accessibility), and the owner's decisions; versions stay one plain tag for both apps and the extension (suite rule). Approved by the owner with the recommended answers.
* **Update**: `ks-utility` moved from `v0.3.0` to `v0.9.0` (more languages, the translation tools; [ks-utility translation tools](https://github.com/kslabs-apps/ks-utility/blob/main/specs/translating.md)).

# 2026-11-23

* **Update**: [UI direction](ui.md), App updates: uses ks-utility `v0.3.0` (shared version, schedule, file and checksum rules, `createUpdateStore`, `common.appUpdate.*` texts); the automatic check also asks hourly while the app runs; SHA-256 is computed in-process instead of with `shasum`/`certutil`.
* **Update**: [Chrome extension and hand-off](extension.md), Browser downloads: on by default (like IDM) with the `downloads`, `cookies` and all-sites permissions; the site's cookies for the file, the referring page and Chrome's identification go with the link, used by the app for that download only, sent only to the link's host, never saved; a download is handed over unless Chrome flags it; the popup shows the last outcome. Fixes: the old rule waited for a `safe` rating Chrome rarely gives at creation, and the switch was never saved. [Download engine](engine.md): optional request headers for such downloads.
* **Update**: [UI direction](ui.md), App updates: a daily update check (on by default, can be turned off) and a Check for updates button; the app downloads the new installer, checks its SHA-256 and opens it; the first-run notice names the check. [Chrome extension and hand-off](extension.md): the ping reply carries the newer version, and the popup links to the release.

# 2026-11-22

* **Update**: [Video and playlists](video-playlists.md), LGPL obligations: releases attach only the four install files; the notes name the ffmpeg source by its official URL and pinned SHA-256 instead of attaching the tarball.

# 2026-11-21

* **Update**: [Build stages](stages.md), Release: phase B (Windows beta) built and green on `windows-2025`; the release workflow now builds the Windows installer.
* **Update**: [Build stages](stages.md), Release: phase A built (tag versions, CI on macOS, tag-driven draft release for macOS and the extension with provenance; owner's steps in `docs/release.md`); phase B (Windows beta) next.
* **Update**: `ks-utility` pin moved from `v0.2.3` (`4dbf50d`) to `v0.2.4` (`d671427`): the owner's final Hindi review (all terms approved; Yes is हाँ).
* **Update**: final review of Stage 5. [Download engine](engine.md): a server that stops answering (25 s read timeout, "not answering" after 15 s, fails after 2 minutes keeping the partial file). [UI direction](ui.md): thumbnails never follow redirects, 15 s, 4 at once; windowed playlist picker; the list re-sorts only when its order can change and scrolls only on a new selection; clipboard pre-fill switch; restore failure still opens the list.
* **Update**: [UI direction](ui.md), Part 7: first-run notice, clipboard pre-fill through Rust, the windowed list (10,000 rows), start-up restore after the window opens, Shift+F10 for the row menu, contrast checked (AA in both themes), reduced motion; window material not done. [Video and playlist downloads](video-playlists.md): downloaded files are marked as coming from the internet (quarantine; Windows Mark of the Web untested), the yt-dlp update still not.
* **Update**: [Download engine](engine.md), Part 6: the repeatable benchmark (64 MiB at 1 MiB/s per connection, adaptive off, `npm run bench`), its 10 % regression check against a committed baseline, and the real-world test; results in `docs/benchmarks.md`. README: the speed claim states the local result with its condition and the real-world result.
* **Update**: `ks-utility` pin moved from `v0.2.2` (`8a6f96b`) to `v0.2.3` (`4dbf50d`): Hindi terms for playlists (Playlist, Thumbnail, Select all, Hide, Show).
* **Update**: [Video and playlist downloads](video-playlists.md), Part 5: how a playlist runs (flat lookups, unavailable and nested entries, best quality for all with no quality picker, the playlist folder and numbered names, one row per entry grouped by playlist, the extension refuses playlists). [UI direction](ui.md): the playlist picker, thumbnails through Rust, grouped rows with Resume playlist and Pause playlist. [Chrome extension and hand-off](extension.md): a playlist link is refused with `playlist`.
* **Update**: `ks-utility` pin moved from `v0.2.1` (`56dc4dc`) to `v0.2.2` (`8a6f96b`): the owner's Hindi wording for Status (स्टेटस), the temp folder (टेंप फ़ोल्डर) and the system language (सिस्टम की भाषा).
* **Update**: `ks-utility` pin moved from `v0.2.0` (`58ccb47`) to `v0.2.1` (`56dc4dc`): the language-file command runs from `node_modules`; Hindi terms from this app added to the style guide.
* **Update**: [UI direction](ui.md), Part 4: Languages section (English and Hindi through ks-utility, keys in `src/locales`, Settings → Language, Rust message codes, Intl formatting, the language-file check, `docs/hindi-review.md`). [Chrome extension and hand-off](extension.md): replies carry only a code; Hindi labels.
* **Update**: `ks-utility` pin moved from `v0.1.0` (`4118c1e`) to `v0.2.0` (`58ccb47`): language support (format, shared English and Hindi catalogue, translator, language rule, check), message codes, token bucket, media-type extensions, locale-aware formatting.
* **Update**: [UI direction](ui.md), Part 3 review: empty reservation files carry an ownership marker and orphaned ones are listed as leftovers; leftover items are ticked one by one and Remove removes only the ticked ones; Settings says beside the speed limit that videos pace themselves.
* **Update**: [UI direction](ui.md), Part 3: Waiting status and the active-download limit, queues, category save folders, folder picker, Settings, leftover download files; Zustand not added.
* **Update**: [Video and playlist downloads](video-playlists.md), Part 3: videos count toward the active limit, `--limit-rate` as an approximate speed limit, Prefer MP4 in Settings, leftover temp folders.
* **Update**: [Download engine](engine.md), Part 3: adaptive connections (cap by size, start small, add while speed rises, back off, remember per host), shared connection budget and speed limit.
* **Update**: [Chrome extension and hand-off](extension.md), Part 2 review: dangerous or still-scanned browser downloads are never taken over, and the option's text says what the hand-off gives up; the `/tmp` socket folder must be a private folder of ours; silent connections are closed after 5 s; the image look-up runs once per frame.
* **Update**: [Download engine](engine.md), Part 2 review: once `If-Range` is dropped, every 206 must carry our validator.
* **Update**: [Video and playlist downloads](video-playlists.md), Part 1 review: temp folders carry an ownership marker and are continued in only when it names the download; IDs are never reused; new failure messages for a temporary block and HTTP 403; typed names keep their dots; the update is explicitly exempt from quarantine marking, with its trade-off.
* **Creation**: [Chrome extension and hand-off](extension.md) added (Stage 5, Part 2): YouTube button, X and opt-in image button, optional browser-downloads hand-off, permissions, native messaging restricted to our extension ID, socket as single-instance lock. [Download engine](engine.md): a server that ignores `If-Range` with its ETag (answers 200 with the same validator) no longer fails the download; If-Range is dropped and every 206 reply's validator is checked instead.
* **Update**: [Video and playlist downloads](video-playlists.md), Stage 5 Part 1: bundled programs (yt-dlp unpacked build, LGPL ffmpeg built by us, Deno), how a video download runs (recognising links, arguments, format, hidden temp folder beside the destination, final name reserved after yt-dlp exits, pause by process group, failures), updating yt-dlp and what its hash proves; open points on best-size images and the Web Store settled.
* **Update**: [Build stages](stages.md): the open Stages 5–10 and the Chrome extension merged by the owner into **Stage 5 — Final** (Parts 1–7: single videos, Chrome extension, scheduler and settings, Hindi, playlists, benchmarks, polish), built in one go with a local commit per part; Release stays a later stage. [UI direction](ui.md): Free Download Manager is the reference for feature scope and overall feel; extension site rules come from observing pages, never another extension's code; deferred items point to Stage 5 parts.
* **Update**: `ks-utility` pin moved from `24bd2ba` to `4118c1e` (HTTP dates bounded to years 1970–9999, `reserve_free_name` accepts only a single file name, `gaps` clipped to the size). A download's new destination now takes its name from the saved path instead of the saved name, so a damaged downloads list cannot make reserving it fail.
* **Update**: [Download engine](engine.md): the range map is written with `write_atomic` from ks-utility (now also syncing the folder), and all map writes and removals are serialised. Generic helpers moved to ks-utility (commit `24bd2ba`).
* **Update**: `ks-utility` (first-party KS-Suite utilities) added as a dependency pinned to commit `543eee8ed3ff9f9db6ed6e46060893dcd46ca93f`, in `package.json` and `src-tauri/Cargo.toml`; listed in `docs/THIRD_PARTY.md`. Rules in `CLAUDE.md` (Shared code).
* **Update**: Stage 4 review. [Download engine](engine.md) and [UI direction](ui.md): downloads are written to `<final name>.ksdownload` and renamed on success; leftover `.ksdownload` files without a matching map are deleted at start-up. [UI direction](ui.md): start-up restore off the critical path deferred to Stage 8. [Build stages](stages.md): marking downloaded files as coming from the internet (macOS quarantine, Windows Mark of the Web) in Stage 8 or 9.
* **Update**: [UI direction](ui.md) gained "Stage 4 behaviour" (where the download list is saved, restore after restart, downloads that cannot be resumed, never overwriting, paths kept in Rust, per-connection bars) and "Deferred from Stage 4": clipboard pre-fill → Stage 8, folder picker → Stage 5, Zustand → Stage 5, TanStack Table/Virtual → Stage 8.
* **Update**: [Download engine](engine.md): progress snapshots report each connection's current range; `ProbeInfo::resumable()` (Stage 4).
* **Update**: [Download engine](engine.md), Stage 3 review: a connection out of retries retires and hands its range to the others (only the last one fails the download); the range map is written only with a strong validator and removed before a fresh start; the partial file is kept on internal errors.
* **Update**: [Download engine](engine.md) gained "Splitting, retry and resume in detail" (Stage 3): victim choice, retry policy and `Retry-After`, the `.ksdm` range map, pause and resume rules.
* **Update**: Specs moved from `docs/spec/` to `specs/` in the repository root and converted to an Open Knowledge Format (OKF) v0.2 bundle: frontmatter on every file, plus this log and `index.md`.
* **Creation**: [Dependencies](dependencies.md) added: third-party dependencies are kept to the minimum.
* **Update**: [Video and playlist downloads](video-playlists.md) and [UI direction](ui.md) gained the "Always get the best available quality" option.
* **Update**: [Build stages](stages.md) and [UI direction](ui.md) gained the Clear all toolbar action (Stage 1).
* **Creation**: [Build stages](stages.md) added with Stage 1.
* **Creation**: [Download engine](engine.md), [UI direction](ui.md), [Video and playlist downloads](video-playlists.md) and [Clean-room rule](clean-room.md) written.
