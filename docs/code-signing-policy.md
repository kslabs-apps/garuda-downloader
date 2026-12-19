# Code signing policy (draft)

**Status: draft, not in effect.** Windows releases are not code-signed yet. This page is written for an application to [SignPath Foundation](https://signpath.org) (free code signing for open-source projects) and is not linked from the README until signing is set up. The owner decides whether and when to apply (`docs/release-plan.md`, section 3.2).

> Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org). *(Not yet true: this line takes effect only once signing is set up.)*

## What is signed

- Only the Windows installer of Garuda Downloader, built by this repository's GitHub Actions (`.github/workflows/release.yml`) from a `vX.Y.Z` tag on `main`.
- Nothing built on a personal computer is ever signed, and no file from outside this repository's build (for example a third-party program by itself) is signed on its own.
- The installer contains unmodified third-party programs (yt-dlp, Deno) and an LGPL ffmpeg built from pinned source by the same workflow; each is listed with its licence in `docs/THIRD_PARTY.md`.

## Team and roles

| Role | Who |
|---|---|
| Committers (may push to the repository) | Kumar Sumit (owner) |
| Reviewers (review changes before they reach `main`) | Kumar Sumit (owner) |
| Approvers (approve each signing request) | Kumar Sumit (owner) |

Every release is approved by hand for signing after its draft has passed the checks in `docs/release.md`. Multi-factor authentication is required for the GitHub and SignPath accounts of everyone listed.

## Privacy

Garuda Downloader does not collect or send any data about its users. It connects to the network only for the downloads the user starts, to fetch yt-dlp's latest release from GitHub when the user chooses **Update video component**, and to look up the newest version of the app on the KS Labs site when the user presses **Check for updates** (by itself only after the user turns that on in Settings, at most once every 3 days). It has no analytics, crash reporting or ads. The Chrome extension sends links to the desktop app on the same computer; for a download Chrome starts, it also sends that site's cookies for the file, the referring page and Chrome's identification, which the app uses for that download only and never saves. Page content is never sent.

## Reporting a problem

Open an issue in this repository. A signed file found to be malicious or signed by mistake is reported to SignPath, and the release is withdrawn.
