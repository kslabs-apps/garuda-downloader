---
type: Policy
title: Constraints
description: Privacy, network, cross-app, clean-room, and benchmark constraints for Garuda Downloader.
tags: [constraints, privacy, policy]
---

# Constraints

Moved verbatim from `CLAUDE.md` (Spec 10 Part A) so zero rules are lost while keeping `AGENTS.md` under 4 KB.

- **Free:** no ads, no analytics, no crash-reporting SDKs.
- **Network access:** used only for the downloads the user starts, and for app updates: when the user presses Check for updates, or at most once every 3 days after they turned the automatic check on (off by default; `specs/ui.md`, "App updates").
- **No links to other KS apps.** If one is added, record the contract in the suite README (Cross-Repository Relationships).
- **Clean room (non-negotiable):** Follow `specs/clean-room.md`. Never read, copy or adapt source code, binaries or assets of other download managers. Implement only from our own specs and public standards. Every dependency is listed with its licence in `docs/THIRD_PARTY.md`.
- **Engine and speed:** Follow `specs/engine.md`. The "up to 20×" claim is only made with measurements recorded in `docs/benchmarks.md`; never state a speed-up that was not measured.
- **Video and playlists:** Follow `specs/video-playlists.md`: site support through yt-dlp as an unmodified sidecar, plus ffmpeg. No DRM bypass.
- **Extension privacy:** For browser downloads, cookies, referring page and user agent are used for that download only and never saved (`specs/extension.md`).
- **UI & Hindi:** Interface text is English and Hindi: every string is a key in `shared/src/locales/{en,hi}.json` or ks-utility's `common.*` catalogue, used with `t()` from `shared/src/lib/i18n.ts`; Rust sends message codes (`msg!`), never sentences.
- **Dependencies:** Keep third-party dependencies to the minimum. Follow `specs/dependencies.md` before adding any crate or package.
