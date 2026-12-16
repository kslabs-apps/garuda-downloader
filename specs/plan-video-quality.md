---
type: Plan
title: Quality list and Add dialog for the video button
description: "Approved by the owner on 2026-11-30: the on-video Download button lists the qualities with their sizes and the file name, and the choice opens the app's Add dialog to edit the name and folder."
tags: [plan, extension, video, quality]
---

# Quality list and Add dialog for the video button

**Status:** approved by the owner, 2026-11-30 ("Approve the design"). Release: the one-click button and the list ship together, in 0.5.0 (owner: "Both together"), after ks-utility's next tag. It follows the owner's request of 2026-11-30 in the ks-download-manager session: a quality list (4K, 1080p, 720p and the rest, with the file name, like IDM) on **Download video**, and a window to edit the file name and save folder. The owner chose to put that window **in the app**. Made by Claude Opus 5.5 · medium effort in the KS-Suite orchestrator session. Reference for behaviour only (clean-room rule): Internet Download Manager, listed in the private `references.md`.

**Replaces:** [plan-video-button.md](plan-video-button.md) V1, where one click downloads the best quality and there is no list, and V6, where the app's interface doesn't change. Also replaces the "no quality picker" and "one action" rules for single videos in [video-playlists.md](video-playlists.md) (`docs/decisions-stage5.md`, Part 5). Everything else in the button plan (V2 to V5, V7) stays.

## Decisions

| # | Decision |
|---|---|
| Q1 | **The list on the video:** a click on **Download video** opens a small list under the button, in the same closed shadow root. Its top line is the file name (the video's title). Below it are the qualities, highest first: **Best available** with its height and size, then each height the site offers, labelled `4K (2160p)`, `1440p`, `1080p`, `720p`, `480p`, `360p` and so on, each with its estimated size ("about 1.2 GB"), or "size unknown". Keys: arrows, Enter, Esc. It closes on a click outside it or when the video changes. |
| Q2 | **Finding the qualities:** while the list says "Finding qualities…", the extension sends the page address to the app as a new message, `video-lookup`. The app runs the lookup it already runs for the Add dialog (yt-dlp `-J`, the same safe arguments, 60 s limit) and replies with the title and, for each height, the size of the best video at that height plus the best audio. Results are kept for 30 minutes per address (at most 8), as playlists are, so opening the list again is instant. |
| Q3 | **A choice opens the app:** picking a quality sends `video` with the address and the chosen **height** (a number from that address's lookup, never a format string). The app window comes to the front and opens its existing **Add download** dialog, filled in with the name, the default save folder and the chosen quality. The user can change the name, the folder (with the existing folder picker) and the quality there; **Download** starts it; **Cancel** adds nothing. |
| Q4 | **The Add dialog's one change:** for a single video, the "Best available quality" line becomes a quality menu with the same entries as Q1. The rest of the window (layout, folder field, buttons, list, toolbar) doesn't change. Pasted links and right-click **Download video with KS Download Manager** get the same menu. |
| Q5 | **The format for a chosen height:** `-f "bv*[height<=H]+ba/b[height<=H]" -S res,fps,br`; for Best available, today's `-f "bv*+ba/b"`. Merging, MP4 or MKV, file names and "no quiet fallback" stay as they are. If the chosen height has gone when it runs, the download fails with "This quality is no longer offered", with no lower quality chosen silently. |
| Q6 | **No new setting.** The app has no "Always get the best available quality" switch (it was only in the spec), and none is added, so Settings stays as it is. The Add dialog's menu always starts at Best available, and the playlist picker starts without asking, as today. The video button always shows its list, because the user opened it to choose. |
| Q7 | **Unchanged:** playlists (best available for every entry), image buttons, X images, right-click on links (it now opens the Add dialog with the menu, Q4), browser downloads, the toolbar popup and its switches. |
| Q8 | **When the lookup fails** (sign-in needed, blocked, DRM, not a video), the list shows the same message the Add dialog shows today, with no qualities. **Open in app** still opens the Add dialog with that message. Nothing downloads. |
| Q9 | **Security:** the lookup reply reaches only the closed shadow root; a web page can't read the list, press it, or send `video-lookup` (trusted clicks only, no page messages). The app checks the address again on every message and accepts only a height its own lookup returned for that address. No new extension permission. Only the address goes to the app, as today. |
| Q10 | **Languages:** every new text (list, menu, messages) in English and Hindi (`_locales`, `src/locales`), checked by the language-file test. |

## Acceptance criteria

1. On a YouTube watch page, a Short and an embedded player, clicking **Download video** shows the title and the list of qualities within 5 s of the first lookup and at once the next time, in normal and full-screen view.
2. Each listed size is within 10% of the downloaded file's size when the site gives sizes; "size unknown" otherwise.
3. Picking `720p` brings the app forward with the Add dialog showing the title, the default folder and 720p. A changed name and folder are used, the file is 720p, and **Cancel** adds nothing.
4. Best available downloads the same file as today.
5. A web page can't open the list, read it, or send `video-lookup`; a height the lookup didn't return is refused by the app (tests).
6. Vimeo and Dailymotion work the same way; on a site not on the list, no button appears.
7. Apart from the Add dialog's quality menu, the app looks and behaves as before.

## Version history

- 2026-11-30, Claude Opus 5.5 · medium: first draft, from the owner's request in the ks-download-manager session.
- 2026-11-30: approved by the owner; the button and the list are released together.
- 2026-11-30, Claude Opus 5.5 · medium: Q6, no new setting; the menu always starts at Best available (the switch never existed in the app).
