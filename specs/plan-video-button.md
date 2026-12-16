---
type: Plan
title: Download button on videos from free streaming sites
description: "Approved by the owner on 2026-11-29: a Download button on the playing video on free streaming sites such as YouTube, with the desktop app's interface unchanged."
tags: [plan, extension, video, overlay]
---

# Download button on videos from free streaming sites

**Status:** approved by the owner, 2026-11-29. Their words: "just add a widget on video from free streaming sites like youtube", and "I like the UI, don't change the ks-download-manager UI". Made by Claude Opus 5.5 · medium effort in the KS-Suite orchestrator session. Reference for expected behaviour only (clean-room rule): Internet Download Manager, listed in the private `references.md`.

**V1 and V6 are replaced by [plan-video-quality.md](plan-video-quality.md)** (owner, 2026-11-30).

## Problem

Production v0.4.1 shows one floating **Download** button at the bottom right of YouTube watch pages, not on the video, and the owner sees no button at all. Users expect a small **Download** button on the playing video itself.

## Decisions

| # | Decision |
|---|---|
| V1 | **A button on the video:** a small "Download video" button at the playing video's top-right corner. It appears when the video plays or the pointer is over it, hides after 3 s without movement, and stays available in full screen. One click sends the video to the app, which downloads it the way it does today (the best available quality); there is no quality list, in keeping with the app's existing "no quality picker" rule. |
| V2 | **Free streaming sites only,** where yt-dlp already downloads the page: YouTube (watch pages, Shorts, embedded players), Vimeo, Dailymotion and the other free sites on a fixed list in `site-rules.ts`. The page address goes to the app as `kind: video`, exactly as the YouTube button does today. No other site, no paid or signed-in service, nothing protected by DRM. |
| V3 | **On by default,** with a "Show the video button" switch in the extension's toolbar popup, styled like the popup is now. |
| V4 | **Robust placement:** the button finds the site's `<video>` element through a `MutationObserver` and `play` events, and follows in-page navigation (YouTube's `yt-navigate-finish`), so it survives site redesigns and moving between videos. No polling. |
| V5 | **Security as today:** closed shadow root, trusted clicks only, no messages from web pages, the app checks every link again. No new permission. |
| V6 | **The desktop app's interface doesn't change.** Downloads sent from the button appear in the existing list and dialogs exactly like today's. |
| V7 | **Languages:** every new text in English and Hindi (`_locales`), checked by the language-file test. |

## First: why nothing shows on YouTube

Before the new button, the session finds why the owner sees no button on YouTube in production v0.4.1 (extension not loaded, an old loaded copy, in-page navigation, or full screen) and fixes the cause in the same cycle. The finding goes in `progress.md`.

## Also needed in this cycle (release blockers)

- `dev`'s CI and DEV build pass again (the Windows installer check fails today).
- ks-utility moves from v0.18.4 to the newest tag; a release refuses an older pin.
- macOS is Apple Silicon only: drop the `x86_64-apple-darwin` build and the `macos-x64.dmg`.
- Windows ships as beta (suite rule).
- The DEV build meets the 5-minute target ([fast DEV loop](https://github.com/kumasumit/ks-suite/blob/dev/specs/dev-loop.md)).
- `references.md` added to this repo's `.gitignore`.

## Acceptance criteria

1. On a YouTube watch page, a Short and an embedded YouTube player, the button appears on the video within 1 s of it playing, in normal and full-screen view; one click downloads it at the best available quality.
2. Moving to the next YouTube video without a page reload keeps the button working, for the new video.
3. On Vimeo and Dailymotion, the same button downloads the video.
4. On a site not on the list, no button appears.
5. The popup switch hides the button everywhere after a reload.
6. A web page can't press the button or message the extension (existing tests extended).
7. Idle CPU on a long YouTube session doesn't rise measurably.
8. The desktop app looks and behaves as before.

## Not in scope

Other sites, stream sniffing, paid or DRM-protected services, screen recording, browsers other than Chrome, the Chrome Web Store.

## Version history

- 2026-11-29, Claude Opus 5.5 · medium: first draft (every site, stream detection).
- 2026-11-29, Claude Opus 5.5 · medium: narrowed by the owner to free streaming sites like YouTube; desktop interface unchanged; approved.
- 2026-11-29, Claude Opus 5.5 · medium: no quality list on the button (one click, best available), to keep the app's existing "no quality picker" rule; no new message field.
- 2026-11-30: V1 and V6 replaced by [plan-video-quality.md](plan-video-quality.md), approved by the owner.
