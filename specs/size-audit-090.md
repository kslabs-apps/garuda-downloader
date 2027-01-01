---
type: Reference
title: macOS installer size cuts for v0.9.0
description: Measured before/after of the v0.9.0 macOS size cuts (arm64-only yt-dlp, no Python.framework copy, LZMA disk image), what was changed, what is left, and the QuickJS spike plan.
tags: [size, macos, dmg, yt-dlp, release]
---

# macOS installer size cuts for v0.9.0

Source: private specs 86 (size audit) and 87 (Carbon review, section 2.5, Wave 1 steps 1 and 5). Branch `feat/garuda-size-090`, measured 2027-01-01 on an Apple silicon Mac (macOS 27.3.1).

## What changed

| Option | File | Change |
|---|---|---|
| 1 | `shared/scripts/sidecars.mjs` | New `thinMacosUniversal()` keeps only the `arm64` slice of every universal Mach-O file in the unpacked yt-dlp folder, right after `pruneMacosPythonFramework()` (already on `main`, after v0.8.0). A universal file without `arm64` stops the build. Detection reads the 8-byte fat header (Java class files share `0xCAFEBABE`, told apart by the slice count), so `lipo` runs only on universal files. |
| 1 | `shared/scripts/sign-macos.sh` | Before signing, any Mach-O file in `Contents/Resources/yt-dlp` that is still universal is thinned with `lipo -thin arm64` (covers an older cached `binaries/` folder); no `arm64` slice stops the script. The `Python.framework` removal was already there. |
| 5 | `shared/scripts/make-dmg.sh` | `hdiutil create -format ULMO` (LZMA) instead of `UDZO` (zlib). ULMO opens on macOS 10.15+; the app needs macOS 11 on Apple silicon. |
| — | `Cargo.toml`, `engine/Cargo.toml`, `Cargo.lock`, `package.json`, `package-lock.json` | `ks-utility` `v0.41.2` (`8ae84f6`) → `v0.42.1` (`5b6dc7d`). |

CI: the sidecar cache key hashes `scripts/sidecars.mjs`, so the first CI run after this change unpacks yt-dlp again and thins it; no stale universal cache is restored.

## Measurements

Baseline: the published `ks-download-manager-v0.8.0-macos-arm64.dmg` (SHA-256 `fc5ec8c6…4bedaf`), mounted and copied with `ditto`. It still holds `_internal/Python.framework` (3 copies of `Python`) and 107 universal files in `yt-dlp/`. "After" = that same app run through this branch's `sign-macos.sh` (ad hoc), then this branch's `make-dmg.sh`. The app binary, Deno and ffmpeg/ffprobe are unchanged (already arm64 only).

| What | v0.8.0 | After | Change |
|---|---|---|---|
| `.dmg` (published `UDZO` vs this branch `ULMO`) | **127,213,197 B** | **69,383,660 B** | **−57.8 MB (−45.5%)** |
| `.app` on disk (`du -sk`) | 267,812 KiB | 185,580 KiB | −82,232 KiB (−30.7%) |
| `Contents/Resources/yt-dlp` | 126,676 KiB | 45,284 KiB | −81,392 KiB (−64.3%) |
| Universal Mach-O files in the app | 107 | 0 | thinned 104 after the framework removal |

Each option alone, same inputs:

| Image | Size | `hdiutil create` time |
|---|---|---|
| v0.8.0 app, `UDZO` (published) | 127,213,197 B | — |
| v0.8.0 app, `ULFO` (`hdiutil convert`) | 116,517,232 B | — |
| v0.8.0 app, `ULMO` (`hdiutil convert`) | 91,436,729 B (−28.1%) | — |
| thinned app, `UDZO` | 93,668,918 B (−26.4%) | 8.1 s |
| thinned app, `ULFO` | 87,834,162 B | 7.1 s |
| thinned app, **`ULMO`** | **69,383,660 B** | 31.8 s |

ULMO costs about 25 s more per release build; chosen for the 18–24 MB saving over ULFO/UDZO.

Checks on the thinned app: `yt-dlp_macos --version` prints `2026.11.23`; `-v` loads CPython 3.14.7 arm64 and every optional library (Cryptodome, brotli, certifi, curl_cffi, mutagen, requests, sqlite3, urllib3, websockets, yt_dlp_ejs); `codesign --verify --deep --strict` passes on the app inside the mounted ULMO image, and yt-dlp runs from it.

## Not checked here (first release with the Developer ID)

- Developer ID signing, notarisation and `spctl` of the thinned yt-dlp files (only ad hoc was run). Hand check: `docs/release-plan.md` section 9 (yt-dlp runs after signing).
- A real YouTube download with the thinned app (needs a network download; the Deno/ejs path is unchanged).
- The updater's own yt-dlp component (`src/component.rs`) still lays down the universal upstream zip in the app data folder (framework pruned, not thinned). It does not affect the installer; thinning it would need `lipo` at run time or a Rust fat-header splitter. Left for later.

## Left from the approved plan

- Option 2: replace `ffprobe` (22.4 MB raw) with `ks_utility::media::probe` (this branch moves the pin to `v0.42.1`; whether `media::probe` covers every field `src/media.rs` reads is not checked yet).
- Option 3: mux-only `ffmpeg` build, gated on a real yt-dlp DASH/HLS/WebM→MP4/`--extract-audio` matrix.

## Option 4B spike plan: QuickJS instead of Deno (about 10 minutes, before any owner question)

yt-dlp 2026.11.23's own `--help` lists the supported JS runtimes as `deno, node, quickjs, bun` (only `deno` enabled by default). Deno is 81.5 MB raw / about 37 MiB in the image.

1. Get a pinned QuickJS build for macOS arm64 (upstream `quickjs` or `quickjs-ng` `qjs`, record version, URL and SHA-256; note its size).
2. In a scratch copy of the thinned app: `yt-dlp_macos --no-js-runtimes --js-runtimes quickjs:<path/to/qjs> -F <YouTube URL>` for 5 videos (normal, age-gated-free music, long, Shorts, a live replay); then `-f bv*+ba` download of one, merged by the bundled ffmpeg.
3. Pass = every format list shows the full ladder with no "n challenge" / "signature" warning and the download completes; record wall time per `-F` against Deno (QuickJS is expected to be slower).
4. Check that `yt_dlp_ejs` accepts the QuickJS version (the solver needs modern ES features).
5. If it passes: plan the swap in `sidecars.mjs`, `sidecars.json`, `src/video.rs` (`--js-runtimes quickjs:<path>`), licences, signing (no JIT entitlement needed). Expected image ≈ 69 MB − ~37 MiB ≈ 30–35 MB.
6. If it fails: bring Option 4A (Deno downloaded on first YouTube use) to the owner with the measured numbers.
