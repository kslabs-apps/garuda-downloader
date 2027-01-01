# Changelog

All notable changes to Garuda Downloader (formerly KS Download Manager). The layout follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow [Semantic Versioning](https://semver.org/) and come from git tags.

## [Unreleased]

## [0.10.0] - 2027-01-01

### Changed
- **Dramatically smaller Mac download (`70.7 MB -> 27.7 MB`, `-60.9%` vs v0.9.0, `-78.2%` vs v0.8.0):** macOS ULMO disk image is now 27.7 MB.
- **Replaced Deno with `quickjs-ng v0.19.0`:** JavaScript runtime sidecar shrank from `81.5 MB -> 1.41 MB`.
- **Replaced `ffprobe` with `ks_utility::media::probe_file`:** removed the `22.4 MB` `ffprobe` sidecar (`22.4 MB -> 0 MB`).
- **Mux-only LGPL static `ffmpeg`:** replaced the full `22.6 MB` binary with a lean `7.40 MB` mux-only LGPL static build.
- **Bumped `ks-utility` pin to `v0.43.0`.**

## [0.9.0] - 2027-01-01

### Changed

- **Smaller Mac download:** the macOS disk image is 45.5% smaller (127 MB → about 69 MB in our measurement). The bundled yt-dlp now carries only its Apple silicon code, spare copies of Python are removed during build, signing, and yt-dlp updates, and the disk image uses stronger (LZMA) compression. Nothing changes in how the app works.
- **More reliable updates:** the app updater now uses the shared update engine and downloader, and yt-dlp updates resolve directly by redirect.
- **Less idle work:** the app sleeps its progress timer when nothing is downloading, and release builds use thin LTO for leaner binaries.
- Moved `ks-utility` to `v0.42.1`.

### Fixed

- **Gentler on servers:** download throttling now updates its connection backoff when a request retires, so the app backs off reliably when a server asks it to slow down.
- **Chrome extension version tracking:** reads the latest extension version from a successful `updates.json` response even when the desktop app is already up to date.

## [0.8.0] - 2026-12-20

### Changed

- **Updates you control:** automatic checks are now off until you turn them on in Settings, and run at most once every 3 days. When there is a new version, a window shows what is new and you choose **Install** or **Not now**.
- **Safer updates:** every update must carry the KS Labs signature, on Windows too, before it is downloaded and installed. A Mac update that cannot start is undone, and the previous version comes back.
- An update waits while a download runs that could not be continued afterwards.
- Moved `ks-utility` to `v0.33.1`.

## [0.7.0] - 2026-12-18

### Added

- DEV builds test themselves in their real window (`KS_SELFTEST=1`, [specs/self-test.md](specs/self-test.md)). Production builds hold none of it.

### Changed

- Visible product name updated to **Garuda Downloader** (**Garuda Downloader DEV** for DEV builds); bundle ID (`com.ks.downloadmanager`), data folders, Chrome extension ID, native messaging host, and release file names stay the same.
- Windows: the production installer silently uninstalls a prior per-user **KS Download Manager** install before installing **Garuda Downloader**, keeping your downloads and settings.
- The name stays Latin, **Garuda Downloader**, in the Hindi interface too.
- A release is made only after the DEV build of the same commit has passed its built-in self-test on macOS and Windows, and the production app is proved to hold no self-test.
- Moved `ks-utility` to `v0.32.0`.

### Fixed

- Chrome extension: the **Download video** button stays visible while it has keyboard focus and resets its idle timer on key presses and focus (`DM-006`). Ships with the next extension release.

## [macOS 0.7.0] - 2026-12-14

### Changed

- Settings: every setting with a choice of values is now a drop-down that shows its current value (Language, Theme, Speed limit and the On/Off settings), with the label on the left; mouse and keyboard, English and Hindi (`DM-029`).

## [Windows 0.7.0] - 2026-12-14

### Changed

- Settings: every setting with a choice of values is now a drop-down that shows its current value (Language, Theme, Speed limit and the On/Off settings), with the label on the left; mouse and keyboard, English and Hindi (`DM-029`).

## [macOS 0.6.5] - 2026-12-14

### Fixed

- A download list (or settings file) that starts with a UTF-8 byte-order mark, as Windows tools write when a file is edited or restored, is read normally instead of being set aside as unreadable (`DM-027`).

### Changed

- Moved `ks-utility` to `v0.28.0`.

## [Windows 0.6.5] - 2026-12-14

### Fixed

- A download list (or settings file) that starts with a UTF-8 byte-order mark, as Windows tools write when a file is edited or restored, is read normally instead of being set aside as unreadable (`DM-027`).

### Changed

- Moved `ks-utility` to `v0.28.0`.

## [Windows 0.6.3] - 2026-12-12

### Fixed

- A long file name with no spaces no longer spills out of the Delete dialog; every dialog wraps long words inside its box (DM-025).

## [macOS 0.6.3] - 2026-12-11

### Fixed

- A long file name with no spaces no longer spills out of the Delete dialog; every dialog wraps long words inside its box (DM-025).

## [0.6.2] - 2026-12-06

### Changed

- Windows is no longer a Beta: the release notes, the Windows installer's file name (`…-windows-x64-setup.exe`, without `-beta`) and the landing page say so. Earlier versions still find the new installer when they check for updates.

### Fixed

- Windows: the download details show the folder without the `\\?\` prefix.
- A tiny download shows 100% and Done as soon as its file is written, also when the size was not known.
- The downloaded update installer is removed after an in-place update.
- A small download no longer waits 15 s on some networks: when the first address of a server does not answer, the one that does is used at once.
- DEV builds write a log file (`logs/ksdm.log` in the app data folder) with the timings of each download.
- A finished entry whose file you deleted no longer keeps its name from the next download (DM-016).
- The Add dialog now answers Enter and both buttons when the link is blank or not a web link, when the name or folder is blank (it fills in the link's name and the Downloads folder and says so) and when no playlist item is ticked; it shows one message at a time, keeps a name you typed, announces characters a file name cannot have, fits and scrolls in a small window, and Enter works from a playlist tick box (DM-017, DM-019).
- A link whose server cannot be found, refuses the connection or does not answer gets a plain message in English and Hindi instead of raw error text (DM-019).
- The window cannot be made smaller than 820 x 480, and the list and toolbar need no sideways scroll down to that size: narrow windows drop the Added, Time left and Quality columns (DM-019, DM-020).
- The download list is written atomically, and a list that cannot be read is kept as `downloads.json.bad-<time>`; the last good lists are kept as `downloads.json.bak-<time>` (DM-018).

## [0.6.1] - 2026-12-05

### Fixed

- **Download video** list: a key pressed right after opening it (Space or Enter, to play or pause the video) no longer starts a download. The list opens with nothing selected; the arrow keys move into it.

### Changed

- Release notes no longer show an empty bullet or the Windows Beta line twice.
- DEV builds are quicker to rebuild, and their files are named with the DEV version and commit.
- Moved `ks-utility` to v0.25.0 (theme, in-place update, KU-036, faster DEV builds).

## [0.6.0] - 2026-12-04

### Added

- **Theme** in Settings → Appearance: System default (follows the system, also while the app runs), Light or Dark. It applies at once and is remembered. The window's title bar follows it.
- On a Mac, an update is installed in place: the app checks the release's signature, replaces itself and opens again, with no "cannot verify" prompt. It works from the release after this one, and only for signed releases; otherwise the disk image opens as before.

### Fixed

- Changing the language in Settings and pressing **Save** now redraws the window in the new language at once, not only after a restart.

### Changed

- Moved `ks-utility` to its `dev` build with these two features (back to a tag before release).

## [0.5.1] - 2026-12-04

### Changed

- The **Download video** button now appears on any website with a playing video, not only the six listed streaming sites: YouTube, Vimeo, Dailymotion, TED, Internet Archive and Twitch keep their canonical page rules, while other sites use the playing `<video>` stream (with browser headers when needed) or fall back to the page address.
- Moved `ks-utility` to `v0.23.1`.

## [0.5.0] - 2026-11-30

### Added

- Each finished video shows its quality (4K, 1080p, 720p and so on) as a label beside its name and in a new **Quality** column you can sort by; the details panel adds its resolution and codecs. Videos downloaded before are read once after the update.
- A **Download video** button on the playing video itself, on YouTube (watch pages, Shorts and embedded players), Vimeo, Dailymotion, TED, Internet Archive and Twitch (past broadcasts and clips), also in full screen. A click lists the qualities (best available, 4K, 1080p, 720p and so on) with their estimated sizes and the video's name; picking one opens the app's **Add download** window, where you can change the name, the folder and the quality before **Download**. It replaces the button at the bottom of YouTube pages; a switch in the extension's popup hides it.

### Changed

- The **Add download** window closes only with its close button, **Esc** or **Download**: a click outside no longer closes it and loses what you typed. A link it is opened with is looked up at once.
- The MKV label in the list is now just **MKV**; where it plays is in its tooltip and the details panel. In a narrow window the list scrolls sideways instead of squeezing the names.
- Suggested video file names no longer put "_" where the title has a character file names cannot hold (such as "|" or ":"); a space is used.
- Every video added in the app has the quality menu, and **Download video with KS Download Manager** (right-click) now opens the **Add download** window instead of starting at once.
- Updated the video component (yt-dlp 2026.11.23): YouTube downloads work again after a change on YouTube.
- When a site change breaks the video component, the app and the extension now say it is out of date and offer the update, instead of reporting that its JavaScript runtime did not run.
- The Mac app is for Apple silicon (M1 and later) only; there is no Intel version any more.
- The release notes name the ks-utility version each release is built with.
- Test builds (DEV builds) now install next to the app as "KS Download Manager DEV", with an orange icon, their own data and their own browser extension, and never touch the installed app.

## [0.4.1] - 2026-11-27

v0.4.0 was tagged but never released: its release stopped at the first check, because ks-utility had a newer version. This is the same release on ks-utility v0.18.4.

### Changed

- Installing an update on macOS: once the disk image is open, the app says it now closes and quits after a few seconds, so dragging the new version into Applications replaces it straight away.

## [0.3.0] - 2026-11-27

### Added

- The browser extension now works in Microsoft Edge too: the app registers itself with Edge as well as Chrome (on Windows and macOS).
- On Windows, the taskbar button shows how many downloads are running, turns yellow while the servers of all running downloads have stopped answering, and red when a download fails, until you look at the window.
- On Windows 11, the title bar uses the Mica material.

### Changed

- Windows contrast themes: progress bars, the selected download, keyboard focus and buttons stay visible.

## [0.2.0] - 2026-11-26

### Added

- While downloads run, the computer stays awake (a new switch in Settings, on by default), and the Dock icon or taskbar button shows their progress; on macOS the Dock badge shows how many are running.
- A notification when a download finishes or fails while the window is in the background (a new switch in Settings, on by default).
- Drag a link, or a `.webloc` or `.url` file, onto the window to add it as a download.
- On macOS, a full menu bar (File, Edit, Downloads, View, Window, Help) with the usual shortcuts, such as ⌘N to add a download and ⌘1–⌘7 for the lists.
- On macOS, finished files record the link they came from (Finder's Get Info and Spotlight show it), and files saved in Downloads make the Dock's Downloads stack bounce.

### Changed

- The project moved to the GitHub account `kumasumit` (https://github.com/kslabs-apps/garuda-downloader). Copies installed before this release cannot find it by themselves: download it once from the Releases page; later updates arrive as usual.
- The code is now laid out per platform: the shared Tauri project in `shared/`, each operating system's own code in `desktop/mac` and `desktop/windows`.
- macOS, Windows and the Chrome extension can now be released on their own, each with its own version (tags `mac-v…`, `windows-v…`, `chrome-v…`). The daily update check looks for the newest release for this computer's system, and the extension is told the newest extension version.
- The files are now attested by KS-Suite's shared release workflow: check them with `gh attestation verify <file> -R kslabs-apps/garuda-downloader --signer-workflow kslabs-apps/ks-utility/.github/workflows/tauri-app-release-publish.yml`.

## [0.1.5] - 2026-11-23

The update check now uses the KS-Suite shared update code; nothing to do by hand. 0.1.4 finds this version by itself.

### Changed

- While the app stays open, it asks again every hour whether the daily update check is due, so a copy left running for days still checks once a day.
- The downloaded installer's SHA-256 is computed by the app itself instead of by the system's `shasum` or `certutil`.
- The App updates texts come from the shared KS-Suite catalogue, in English and Hindi.

## [0.1.4] - 2026-11-23

App updates and IDM-style hand-off of Chrome downloads. Earlier copies cannot update themselves: install 0.1.4 by hand once, from the disk image or the Windows installer (still a beta, untested by hand), and load the new extension zip in Chrome (it now asks to read and change data on all websites, so it can send a download's cookies). The 0.1.4 app and extension work only together: an older app refuses downloads from the new extension, which then stay in Chrome.

### Added

- App updates: the app checks GitHub once a day for a newer version (a switch in Settings turns this off) and has a **Check for updates** button. When one is found, it downloads the installer for your system, checks its SHA-256 and opens it: on macOS you drag the new app into Applications, on Windows the installer starts and the app closes.
- The Chrome extension's popup says when a newer version is out, with a link to the release.
- Downloads you start in Chrome go to the app, on by default, like IDM: you track, pause and resume them there. With each one go that site's cookies for the file, the page it came from and Chrome's identification, so downloads that need your sign-in work too; the app uses them only for that download, sends the cookies only to that site and never saves them. The popup shows what happened to the last download.

### Fixed

- Sending browser downloads to the app never worked: the extension waited for a safety rating Chrome rarely gives at that point, and the switch was not saved when Chrome's permission prompt closed the popup.

## [0.1.3] - 2026-11-23

The same app as 0.1.2; this release completes its files.

### Changed

- The release includes the exact ffmpeg source the bundled ffmpeg and ffprobe are built from (`ffmpeg-9.1.tar.xz`, LGPL-2.1-or-later), next to the two macOS disk images, the Windows installer (beta, untested by hand) and the Chrome extension. 0.1.2 was published without it.
- `licenses/ffmpeg-SOURCE.txt` in the app says the source tarball is attached to each release.
- Releases are published by the release workflow directly from the version tag, once every build and check has passed.

## [0.1.2] - 2026-11-22

v0.1.0 and v0.1.1 were tagged but never released; both tags are kept as they are, and this is the same app, released as 0.1.2. v0.1.0 pointed to a commit whose changelog section was not yet dated, so the release workflow stopped before building anything. For v0.1.1 the workflow failed to package the Chrome extension (an environment variable named `ZIP`, which `zip` reads as its own options), so no draft was made.

The first public release: macOS (Apple silicon and Intel) and the Chrome extension, plus a Windows installer as a **beta, untested by hand** (its automated tests pass on Windows Server 2025 in CI; no person has run it on a Windows PC yet).

### Added

- Downloads over many connections at once, with connections splitting the remaining work between them as they finish, per-range retry with backoff, and resume after a pause, a crash or a restart when the server allows it. On a local test server that limits each connection, 20 connections were 19.95× as fast as one; real-world gains are smaller when one connection already fills the line (see `docs/benchmarks.md`).
- One window with a toolbar, categories and queues in the sidebar, and the download list; light and dark themes follow the system.
- Add download dialog with clipboard pre-fill, pause, resume, delete, open the file or its folder, and a view of each connection's progress. Downloads are kept across restarts.
- Single videos from YouTube and other sites supported by yt-dlp, at the best available quality (MP4 when the formats allow, otherwise MKV, never re-encoded), and whole playlists through a picker. Bundled, unmodified yt-dlp, Deno and an LGPL build of ffmpeg; an "Update video component" action. No DRM bypass.
- Chrome extension (loaded unpacked): a Download button on YouTube watch pages and Shorts, a button for the largest version of an image on X and on other sites you enable, and optional hand-off of ordinary browser downloads. It sends links only, never cookies or page content.
- Limits on total connections and active downloads, an optional speed limit, queues, categories with their own save folders, a settings screen and a "prefer MP4" setting.
- English and Hindi throughout the app and the extension; the language follows the system and can be chosen in settings.
- Downloaded files are marked as coming from the internet (the quarantine attribute on macOS, the Mark of the Web on Windows).
- Windows 10 and 11 installer, **beta, untested by hand**: per-user, not code-signed, registers the app with Chrome and removes that registration when uninstalled.
- First-run notice: you are responsible for having the right to download what you request.
