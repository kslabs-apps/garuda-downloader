# Garuda Downloader

[हिंदी में पढ़ें](README.hi.md) · English

> Part of the [KS Labs](https://github.com/kslabs-apps).

## What it does

Garuda Downloader downloads images, audio and video, and is built for speed: it fetches each file over many connections at once. It also downloads single videos and whole playlists from YouTube and other video sites, and a Chrome or Edge extension hands your browser downloads to it. It is free, with no ads and no tracking.

## Platforms

| Platform | Notes |
|---|---|
| Windows 10 and 11 | installer (.exe); no longer a Beta, tested on a real Windows PC |
| macOS 11 or later | Apple silicon (M1 and later); disk image (.dmg) |
| Chrome and Edge | a browser extension, loaded by hand (not on the Chrome Web Store) |

## Download and install

Every version is on the [Releases page](https://github.com/kslabs-apps/garuda-downloader/releases), with a `SHA256SUMS` file. To check a download, compare its checksum with the line for that file: on macOS run `shasum -a 256 <file>`; on Windows run `Get-FileHash -Algorithm SHA256 <file>` in PowerShell. The two must match.

**macOS:** open the `.dmg` and drag **Garuda Downloader** to **Applications**, then open it from Applications (not from the disk image). If macOS says it cannot be opened or is damaged, try once, then open **System Settings → Privacy & Security**, choose **Open Anyway** next to Garuda Downloader and confirm. Or run in Terminal: `xattr -dr com.apple.quarantine "/Applications/Garuda Downloader.app"`.

**Windows:** run `…-windows-x64-setup.exe`. SmartScreen says "Windows protected your PC" because the installer is not code-signed: choose **More info → Run anyway**. It installs for your user only, without administrator rights.

Updates: press **Check for updates** in Settings. The app can also check by itself when you open it, at most once every 3 days; this is off until you turn it on.

## First-time setup: the browser extension

The app works on its own. To send downloads from Chrome or Edge to it, add the extension:

1. Download `ks-download-manager-extension-vX.Y.Z.zip` from the Releases page and unzip it into a folder you will keep (the browser loads it from there).
2. Open the desktop app once, so it registers itself with the browser.
3. In Chrome open `chrome://extensions` (in Edge, `edge://extensions`), turn on **Developer mode**, choose **Load unpacked** and pick that folder.

The browser may warn about developer-mode extensions; that is expected. Once it is on, a **Download video** button appears on videos on supported sites, and downloads you start in the browser are taken over by the app.

## Using it

- **Add a download:** choose **Add URL**, paste a link, check the name, folder and quality, then **Download now** (or **Download later**). A link copied earlier can fill itself in.
- **Pause, resume, delete:** use the toolbar; the list shows size, speed and time left. Finished files are under **Finished**; categories (video, audio, images, other) and queues are on the left.
- **Video and playlists:** paste a video page link; the app lists the qualities and downloads the one you choose.
- **Queues:** the main queue runs a few downloads at a time and starts the rest as they finish.
- **Search** the list from the box at the top right.

## Settings

Open **Settings**. Every setting with a choice is a drop-down that shows its current value: click it, or press Enter or Space, move with the arrow keys, press Enter to pick and Esc to close it without a change. The theme applies at once; the other changes apply when you save.

- **Language:** same as the system, English or Hindi (हिंदी).
- **Appearance → Theme:** system default, Light or Dark.
- **Limits:** downloads at once, connections in total, connections per download, and an optional speed limit.
- **Save folders** for video, audio, images and other files.
- **Add download:** fill in a link from the clipboard.
- **This computer:** keep the computer awake while downloading; notify when a download finishes or fails.
- **Video:** prefer MP4, and update the video component.
- **Updates:** press **Check for updates**, or let the app check by itself (off at first). You see what is new and choose **Install** or **Not now**.
- **Leftover download files:** lists unfinished files the app made that are no longer in the list, and removes them only when you ask.

## Privacy

No ads, no analytics, no crash reporting. The app uses the network only for the downloads you start and the once-a-day check for a new version. The browser extension sends only the link of what you download, plus, for that one download, the site's cookies, the page it came from and the browser's identification, so files that need your sign-in work. These are used for that download only and never saved. Your download list and settings stay on your computer.

You are responsible for having the right to download what you request. The app does not bypass DRM or other copy protection.

## Troubleshooting

- **A download stays at 0%:** check that the link opens in your browser; use **Pause** then **Resume**. Links that need a sign-in work best through the extension.
- **The extension says the app is not installed:** open the desktop app once and reload the extension.
- **macOS will not open the app, or Windows blocks the installer:** see the steps under Download and install.
- **A file went to the wrong folder:** the folder is shown in the download's details; change the default under Settings → Save folders.
- **Leftover half-downloaded files:** Settings → Leftover download files → **Look again**, then **Remove**.
- **Still stuck:** open an issue in the [repository](https://github.com/kslabs-apps/garuda-downloader/issues).

## Uninstall and where your data lives

- **Windows:** **Settings → Apps → Installed apps → Garuda Downloader → Uninstall.** This also removes the app's Chrome and Edge registrations. Settings and the list are in `%APPDATA%\com.ks.downloadmanager`.
- **macOS:** drag the app to the Bin. Settings and the list are in `~/Library/Application Support/com.ks.downloadmanager`. Chrome's and Edge's small registration files stay behind and do nothing without the app; you can delete `com.ks.downloadmanager.json` from the `NativeMessagingHosts` folders of Chrome and Edge.
- **The extension:** remove it from `chrome://extensions`.
- Downloaded files stay where you saved them; uninstalling never deletes them.

---

# For developers

A free download manager for images, audio and video, built for speed: each file is fetched over many connections at once. No ads and no tracking.

| | |
|---|---|
| **Platform** | Windows · macOS (desktop) |
| **Tech stack** | Rust (download engine) · Tauri (desktop shell) · TypeScript + React with shadcn/ui and Lucide icons (interface) |
| **Chrome extension** | TypeScript, Manifest V3, in `shared/extension/` (loaded unpacked, not on the Chrome Web Store) |
| **Status** | See the [changelog](CHANGELOG.md) and [stages](specs/stages.md) |

## Features

- Download images, audio and video
- Download single videos and whole playlists from YouTube and other video sites ([spec](specs/video-playlists.md))
- Faster downloads by fetching each file over many connections at once. On a local test server that limits each connection, 20 connections were 19.95× as fast as one. That shows how the engine scales, not real-world speed: when one connection already fills your line, more connections add little (1.06× in our one real-world test). Numbers and conditions: [docs/benchmarks.md](docs/benchmarks.md) ([how](specs/engine.md))
- Free, with no ads, analytics or tracking

## Interface

A clean, classic single-window layout: toolbar on top, categories and queues on the left, the download list in the middle, in light and dark themes. See [specs/ui.md](specs/ui.md).

## Building

```bash
cd shared
npm install
npm run sidecars        # fetch yt-dlp and Deno, build ffmpeg (checked against pinned SHA-256)
npm run tauri dev       # run with hot reload
npm run bundle:mac      # release .app, then sign the bundled programs (ad-hoc unless an identity is given)
```

## Chrome extension

It works in Chrome and in Microsoft Edge (load it unpacked in `edge://extensions` the same way).

The extension adds a **Download video** button on the playing video on free streaming sites (YouTube, also Shorts and embedded players, Vimeo, Dailymotion, TED, Internet Archive and Twitch past broadcasts and clips) that lists the video's qualities and opens the app to confirm the name, folder and quality, and a Download button on images on X (and on other sites you enable one by one). Downloads you start in Chrome go to the app too (on by default, like IDM), where you can pause, resume and track them. With such a download go that site's cookies for the file, the page it came from and Chrome's identification, so files that need your sign-in work; the app uses them only for that download and never saves them. The buttons send only the link, and page content is never sent. Details: [specs/extension.md](specs/extension.md).

It is not published on the Chrome Web Store. To install it:

1. Download `ks-download-manager-extension-vX.Y.Z.zip` from the [Releases page](https://github.com/kslabs-apps/garuda-downloader/releases) and unzip it to a folder you keep (Chrome loads it from there, so do not delete or move that folder). Or build it yourself: in `shared/`, `npm install`, then `npm run build:extension`, and use `shared/extension/dist`.
2. Open the desktop app once (from Applications on macOS), so it registers itself with Chrome.
3. In Chrome, open `chrome://extensions`, turn on **Developer mode** (top right), click **Load unpacked** and choose that folder.
4. The extension's ID must be `ikplfdbdfikcokpegkapjdedlgifmkbe`; the app accepts no other.

If the app is removed, the extension says the app is not installed; remove the extension from `chrome://extensions`.

Chrome may show a notice about extensions in developer mode; that is expected for an unpacked extension.

Testing builds on macOS, Windows (CI) and in Chrome: [docs/testing.md](docs/testing.md).

## Clean-room implementation

This is an independent implementation: no code or assets from other download managers. See [specs/clean-room.md](specs/clean-room.md).

You are responsible for having the right to download what you request. The app does not bypass DRM or other copy protection.

## Why this stack

- **Fast:** the download engine is native Rust. Ordinary downloads never start another runtime.
- **Video sites:** video links go through bundled, unmodified copies of [yt-dlp](https://github.com/yt-dlp/yt-dlp) (which carries its own Python runtime), [Deno](https://deno.com) (a JavaScript runtime yt-dlp needs for YouTube) and an LGPL build of [ffmpeg](https://ffmpeg.org). They make the app much larger: about 250 MB per architecture instead of a few MB. Licences: [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
- **Modern:** the interface is built with web technology inside a native window.
- **One codebase** for Windows and macOS, and the Chrome extension can share interface code with the app.

## Roadmap

- **Now:** desktop app for Windows and macOS
- **Later:** Android is not planned for now and may be revisited in the future

## Release

A release is built by GitHub Actions from a `vX.Y.Z` tag on `main`, as a draft that is published only after hand checks on its files. Steps for the maintainer: [docs/release.md](docs/release.md). Changes: [CHANGELOG.md](CHANGELOG.md).

## License

MIT. See [LICENSE](LICENSE).
