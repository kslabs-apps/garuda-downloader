---
type: Plan
title: Quality badge and Quality column in the download list
description: "Approved by the owner on 2026-11-30: each finished video shows its quality as a badge beside its name and in a sortable Quality column, read once from the file."
tags: [plan, ui, video, quality]
---

# Quality badge and Quality column in the download list

**Status:** approved by the owner, 2026-11-30 ("Approve the design"); ships in 0.5.0 with the video button and the quality list (owner: "In 0.5.0"). It follows the owner's choice on 2026-11-30 in the ks-download-manager session, after mockups: "Both A and B", meaning a badge beside the name and a sortable Quality column. This is a deliberate exception to the owner's earlier "don't change the UI", limited to what is listed here. Made by Claude Opus 5.5 · medium effort in the KS-Suite orchestrator session.

## Decisions

| # | Decision |
|---|---|
| QB1 | **Read once from the finished file.** When a video download finishes, the app runs the bundled `ffprobe` once (fixed arguments, the path passed as `file:<path>` so it can't be read as a protocol or option, 10 s limit). It records the first video stream's width, height and codec, and the first audio stream's codec, in `downloads.json`. If the read fails, the file has no quality, with no retry and no error shown. |
| QB2 | **Videos finished before this version** are read once in the background after start-up, one at a time at low priority, and only if the file still exists. A missing or moved file gets no badge. Nothing is read again later. |
| QB3 | **The label** comes from the frame size, so portrait and widescreen films are named as people expect: `p = max(short side, long side × 9/16)`. The label is the highest step with `p ≥ 0.9 × step`: 4320 → **8K**, 2160 → **4K**, 1440 → **1440p**, 1080 → **1080p**, 720 → **720p**, 480 → **480p**, 360 → **360p**, 240 → **240p**, 144 → **144p**. Below 144, the short side plus "p". Examples: 1080 × 1920 is 1080p, 3840 × 1608 is 4K, 1280 × 720 is 720p. |
| QB4 | **The badge** is a small label after the file name in the list row, styled like the existing MKV badge. Files that aren't videos (audio, images, documents) get no badge. |
| QB5 | **The Quality column** sits where the owner's chosen mockup places it. It shows the same label, or "—" for no quality. Clicking its header sorts by `p`, highest first; a second click sorts lowest first. Rows with no quality are last in both orders. Sorting works like the existing columns' and is remembered the same way. |
| QB6 | **The details panel** gets one line: "4K · 3840 × 2160 · VP9 video, Opus audio". Codec names use a short readable list (H.264, H.265/HEVC, VP9, AV1, AAC, Opus, MP3, FLAC…), with the ffprobe name for anything else. |
| QB7 | **The MKV badge is shortened** from "MKV · plays in VLC or IINA" to **MKV**. The hint moves to its tooltip and the details panel, so the information stays. |
| QB8 | **Languages:** the column header, the details line, the tooltip and "—" in English and Hindi. Labels such as 4K and 1080p stay the same in both. Checked by the language-file test. |
| QB9 | **Unchanged:** everything else in the window (toolbar, sidebar, the other columns, dialogs, Settings). No new setting. No network use. The file is read only with ffprobe and never changed. |

## Acceptance criteria

1. A downloaded 1080p YouTube video shows **1080p** as a badge and in the column. A 4K one shows **4K**, a portrait Short shows its real quality (for example 1080p), and an audio file shows no badge and "—".
2. Existing finished videos get their badge after the first start of the new version, with no noticeable slowdown. A missing file gets none.
3. Sorting by Quality puts 4K, 1080p and 720p in that order, then the reverse on the second click. Rows without a quality stay last both times.
4. The details panel shows the line from QB6 for a finished video.
5. The MKV badge reads **MKV**, and its tooltip says it plays in VLC or IINA.
6. A file name beginning with `http:`, `-` or `concat:` is read safely as a local file (test).
7. Apart from QB4 to QB7, the app looks and behaves as before.

## Version history

- 2026-11-30, Claude Opus 5.5 · medium: first draft, from the owner's choice in the ks-download-manager session.
- 2026-11-30: approved by the owner, for 0.5.0.
