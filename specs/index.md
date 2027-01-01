---
okf_version: "0.2"
---

# Plan

* [Build stages](stages.md) - The nine build stages, what each delivers, and the checks that must pass before a stage is committed.
* [Progress](progress.md) - The app's checkpoint: the current cycle, what was found, what is verified and what is open.
* [Issues](issues.md) - The ledger of Garuda Downloader's issues, each with its ID, when it was found, its fix and the regression test that keeps it fixed.
* [Per-platform optimization plan](plan-per-platform.md) - Approved plan for making the macOS and Windows builds each the best on its OS, released together under one version.
* [Download button on videos from free streaming sites](plan-video-button.md) - Approved by the owner on 2026-11-29: a Download button on the playing video on free streaming sites such as YouTube, with the desktop app's interface unchanged.
* [Quality list and Add dialog for the video button](plan-video-quality.md) - Approved by the owner on 2026-11-30: the on-video Download button lists the qualities with their sizes and the file name, and the choice opens the app's Add dialog to edit the name and folder.
* [Quality badge and Quality column in the download list](plan-quality-badge.md) - Approved by the owner on 2026-11-30: each finished video shows its quality as a badge beside its name and in a sortable Quality column, read once from the file.
* [macOS installer size cuts for v0.9.0](size-audit-090.md) - Measured before/after of the v0.9.0 macOS size cuts (arm64-only yt-dlp, no Python.framework copy, LZMA disk image), what is left, and the QuickJS spike plan.

# Product specifications

* [UI direction](ui.md) - The main window, dialogs, look and feel, UI stack and quality bar for the desktop interface.
* [Download engine](engine.md) - How the Rust engine downloads a file over many connections, resumes safely, and how the speed claim is proven.
* [Video and playlist downloads](video-playlists.md) - Single-video and playlist downloads through yt-dlp and ffmpeg, the best-available-quality option, and their limits.
* [Chrome extension and hand-off](extension.md) - What the Chrome extension does, its permissions, and how it hands URLs to the desktop app over native messaging restricted to our extension ID.
* [Built-in self-test](self-test.md) - What the DEV build tests by itself in its real window (KS_SELFTEST=1), how it is kept out of production and away from the user's files, and how to run it.

# Policies

* [Dependencies](dependencies.md) - Third-party dependencies are kept to the minimum; the order of preference and what must be reported for each new one.
* [Clean-room rule](clean-room.md) - What may and may not be used from other download managers, and the working practice that keeps the implementation independent.
