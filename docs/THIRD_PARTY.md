# Third-party components

Add one row per dependency in the commit that introduces it. Direct dependencies only; their own dependencies come with them under their own licences.

## First-party (KS-Suite)

| Component | Pinned version | Licence | Used for |
|---|---|---|---|
| ks-utility | tag `v0.14.0` (commit 83d81ec15648621966aa44e6941f708ca4c23dae, recorded in both lock files) | MIT | Generic utilities shared by the KS-Suite apps; our own code, standard library only, no third-party dependencies. Declared in `package.json` (TypeScript part), `shared/src-tauri/Cargo.toml` and `shared/src-tauri/engine/Cargo.toml` (Rust part). Used for HTTP-date and `Retry-After`, backoff with jitter, `Content-Range`, `Content-Disposition`, byte-range sets, atomic writes, file-name sanitising and free names, size/speed/time formatting, and (from `v0.2.0`) translation look-up, the language rule and language-file check, message codes, token-bucket arithmetic and media-type extensions, (from `v0.3.0`) the app-update rules and SHA-256, and (from `v0.9.0`) more languages and the translation tools (development only), (from `v0.10.0`/`v0.11.0`) platform release tags including `chrome-`, (from `v0.12`) a stricter language-file check, and (from `v0.14.0`) the shared Tauri release workflows (used from GitHub Actions, not built into the app). Adds one entry to each lock file |

## Rust (`shared/src-tauri/Cargo.toml`)

| Component | Version | Licence | Used for |
|---|---|---|---|
| tauri | 2.12.7 | Apache-2.0 OR MIT | Desktop shell and native window |
| tauri-build | 2.7.6 | Apache-2.0 OR MIT | Build step for the Tauri app |
| serde | 1.0.229 | MIT OR Apache-2.0 | Download list records sent to the interface and saved to disk. Feature: derive |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | `downloads.json` (the saved download list) |
| tauri-plugin-notification | 2.8.1 | Apache-2.0 OR MIT | System notifications when a download finishes or fails (approved by the owner, `specs/plan-per-platform.md`, 3.2). It adds 44 packages to `Cargo.lock` (486 → 530): on macOS mac-notification-sys, on Windows tauri-winrt-notification, and its Linux backend (notify-rust, zbus and its async helpers), which is in the lock file but never built for our targets |
| tokio | 1.54.1 | MIT | The 250 ms progress ticker and the wait on quit; since Stage 5 also running yt-dlp and system tools (`xattr`, `pbpaste`, `osascript`) and reading their output, and the Chrome extension's Unix socket; `sync` limits thumbnail fetches at once (Final review). Features: time, process, io-util, macros, rt, net, sync (tests also use fs) |

Stage 5 turned on tokio's `process` feature, which brings two packages into `Cargo.lock` (482 → 484 entries): signal-hook-registry 1.4.8 (MIT OR Apache-2.0) and errno 0.3.15 (MIT OR Apache-2.0).

Stage 4 added these as direct dependencies of the shell; all three were already in `Cargo.lock` through tauri and the engine, so no package was added (481 lockfile entries before and after). The shell also depends on the in-repo `engine` crate.

Update signature (2026-12-04, 0.6.0, owner-approved in ks-utility `specs/dependencies.md`): ks-utility's `signed-update` feature (turned on in `shared/src-tauri/Cargo.toml`) checks the Ed25519 signature on a release's `SHA256SUMS` before a Mac update is installed in place. Verification only. It brings six packages into `Cargo.lock`: ed25519-dalek 2.2.0 (BSD-3-Clause), curve25519-dalek 4.1.3 (BSD-3-Clause), curve25519-dalek-derive 0.1.1 (MIT OR Apache-2.0), ed25519 2.2.3 (Apache-2.0 OR MIT), signature 2.2.0 (Apache-2.0 OR MIT) and fiat-crypto 0.2.9 (MIT OR Apache-2.0 OR BSD-1-Clause). The release is tried first on ks-utility's `dev` (commit in both lock files); it moves to the tag before the release.

## Rust engine (`shared/src-tauri/engine/Cargo.toml`)

| Component | Version | Licence | Used for |
|---|---|---|---|
| reqwest | 0.13.5 | MIT OR Apache-2.0 | HTTP/1.1 client for probe and range requests. `default-features = false`, only `rustls`: no HTTP/2, no decompression, no system proxy |
| tokio | 1.54.1 | MIT | Async runtime: one task per connection, file writes at offsets, timers. Features: fs, io-util, rt, sync, time, macros (tests and the example also use net and rt-multi-thread) |

Brought in by reqwest's `rustls` feature (not direct dependencies, listed for the TLS audit trail): rustls 0.23.46 (Apache-2.0 OR ISC OR MIT), aws-lc-rs 1.19.0 (ISC AND (Apache-2.0 OR ISC)) with aws-lc-sys 0.47.0 (ISC, Apache-2.0, MIT, BSD-3-Clause and related; see its Cargo.toml), rustls-platform-verifier 0.7.1 (MIT OR Apache-2.0), which checks certificates with the operating system's trust store. No OpenSSL or native-tls.

Stage 2 added 25 third-party crates that are built (plus 11 lockfile entries for optional features that are off, such as HTTP/3).

## Interface, runtime (`package.json` dependencies)

| Component | Version | Licence | Used for |
|---|---|---|---|
| react, react-dom | 19.3.1 | MIT | Interface |
| @tauri-apps/api | 2.12.5 | Apache-2.0 OR MIT | Calling Rust from the interface |
| radix-ui | 1.8.1 | MIT | Accessible primitives under shadcn/ui |
| shadcn/ui components (copied into `shared/src/components/ui/`) | CLI 4.23.0, style radix-nova | MIT | button, progress, separator; Stage 4: dialog, context-menu, tooltip, input, label (generated with the CLI, `button.tsx` kept as it was). `alert-dialog.tsx` is hand-written on radix-ui in the same style, not generated by the shadcn CLI. No new npm packages: all use `radix-ui` and `lucide-react` |
| cn | 0.5.2 | MIT | Class-name merging used by shadcn/ui |
| class-variance-authority | 0.7.1 | Apache-2.0 | Component variants |
| lucide-react | 1.77.0 | ISC | Icons |
| tw-animate-css | 1.4.0 | MIT | Short animation utilities |

## Interface, build only (`package.json` devDependencies)

| Component | Version | Licence | Used for |
|---|---|---|---|
| @tauri-apps/cli | 2.12.6 | Apache-2.0 OR MIT | `tauri dev` / `tauri build` |
| vite | 8.3.8 | MIT | Dev server and bundler |
| @vitejs/plugin-react | 6.3.0 | MIT | React support in Vite |
| typescript | 6.0.3 | Apache-2.0 | Type checking |
| tailwindcss, @tailwindcss/vite | 4.3.5 | MIT | Styling |
| shadcn | 4.23.0 | MIT | CLI that adds shadcn/ui components |
| @types/react, @types/react-dom, @types/node | 19.3.0, 19.3.0, 26.6.6 | MIT | Type definitions |

## Assets
- App icon (`assets/app-icon.svg`, generated sizes in `shared/src-tauri/icons/`): our own design, made for this project.
- DEV icon (`assets/app-icon-dev.svg`, generated sizes in `shared/src-tauri/icons-dev/` and `shared/extension/icons-dev/`): the same design in orange with a striped corner, our own.

## Bundled programs (Stage 5)

Separate programs shipped inside the app, run as child processes, never linked. Pinned by version and SHA-256 in `shared/src-tauri/sidecars.json`; `npm run sidecars` (`shared/scripts/sidecars.mjs`) fetches them, refuses any file whose hash differs, and builds ffmpeg. Details in [video-playlists](../specs/video-playlists.md#bundled-programs-stage-5).

| Program | Version | Licence | How it is obtained and checked | Used for |
|---|---|---|---|---|
| yt-dlp | 2026.11.23 (`yt-dlp_macos.zip`, unpacked build, universal) | Unlicense; bundled Python 3.14 (PSF-2.0) and libraries listed in its `_internal/THIRD_PARTY_LICENSES.txt` (shipped) | Official GitHub release, SHA-256 `43fc87fc…b63b` from the release's `SHA2-256SUMS`, unmodified | Reading video sites and fetching the streams |
| ffmpeg, ffprobe | 9.1 | LGPL-2.1-or-later (no GPL or non-free parts; zlib and Secure Transport from the system) | Built by `shared/scripts/build-ffmpeg.sh` from the ffmpeg.org tarball, SHA-256 `1a4d394a…2433`; licence texts and source reference in `licenses/` | Joining video and audio, container fixes |
| Deno | 2.9.8 | MIT; V8 (BSD-3-Clause), ICU (Unicode) and 1,048 Rust crates, with their licence texts in `licenses/deno-THIRD-PARTY.txt` (made by `shared/scripts/deno-notices.mjs`). 123 of the crates publish no licence file; for them the file gives the **standard text of each licence they declare** (SPDX license-list-data v3.29.0). Those texts come from the declared licence, not from the crate's own file, and the file says so | Official GitHub release for the target architecture, SHA-256 pinned per architecture | The JavaScript runtime yt-dlp needs for YouTube |

**Windows (beta, phase B of `docs/release-plan.md`).** Same versions and the same rules; only the files differ:

| Program | Windows file | Licence | How it is obtained and checked |
|---|---|---|---|
| yt-dlp | `yt-dlp_win.zip` 2026.11.23 (unpacked build, x64), SHA-256 `82486098…7a5f` | As above; `_internal/THIRD_PARTY_LICENSES.txt` is shipped | Official GitHub release; the hash is listed in the same signed `SHA2-256SUMS` as the macOS file |
| Deno | `deno-x86_64-pc-windows-msvc.zip` 2.9.8, SHA-256 `cba84b26…93bf` | As above | Official GitHub release, hash from its `.sha256sum` |
| ffmpeg, ffprobe | 9.1, the same tarball | LGPL-2.1-or-later; zlib built in (below); Schannel (Windows' own TLS) | Cross-built on `ubuntu-24.04` by `shared/scripts/build-ffmpeg.sh … windows-x86_64` with Ubuntu's `mingw-w64` (the `-win32` compiler: Windows threads, no winpthreads) and `nasm`, statically; the script fails if the programs need any DLL from the toolchain. Toolchain versions are written into `licenses/ffmpeg-SOURCE.txt` |
| zlib | 1.3.2, `zlib-1.3.2.tar.xz` from the GitHub release, SHA-256 `d7a06547…92f3` | Zlib (`licenses/zlib-LICENSE.txt`) | Linked into the Windows ffmpeg/ffprobe only (macOS uses the system copy). 1.3.2 rather than 1.4 (released 2026-11-05, two weeks old) |
| mingw-w64 runtime | Ubuntu 24.04's `mingw-w64-x86-64-dev` | ZPL-2.1, public domain and others, as listed in the package's copyright file (shipped as `licenses/mingw-w64-runtime-COPYING.txt`) | Start-up code and C-runtime glue linked into the Windows ffmpeg/ffprobe by the compiler; libgcc is linked statically under the GCC Runtime Library Exception |

### Publisher signatures (checked 2026-11-21 with GnuPG 2, installed as a development tool)

| What | Signature | Signing key (fingerprint) | Result |
|---|---|---|---|
| yt-dlp 2026.11.23 (checked 2026-11-29) `SHA2-256SUMS` (lists our pinned `yt-dlp_macos.zip` hash `43fc87fc…b63b` and `yt-dlp_win.zip` hash `82486098…7a5f`) | `SHA2-256SUMS.sig` from the release | `AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581`, "yt-dlp signing key", from `public.key` in the yt-dlp repository at that tag | Good signature |
| ffmpeg 9.1 tarball (`1a4d394a…2433`) | `ffmpeg-9.1.tar.xz.asc` from ffmpeg.org | `FCF9 86EA 15E6 E293 A564 4F10 B432 2F04 D676 58D8`, "FFmpeg release signing key", from https://ffmpeg.org/ffmpeg-devel.asc | Good signature |
| zlib 1.3.2 tarball (`d7a06547…92f3`) | `zlib-1.3.2.tar.xz.asc` from the GitHub release | `5ED4 6A67 21D3 6558 7791 E2AA 783F CD8E 58BC AFBA`, "Mark Adler", from keys.openpgp.org | Good signature |
| Deno 2.9.8 | none published (only `.sha256sum` files next to each zip) | — | Hash only; Deno's macOS binary is also signed and notarised by Deno Land (Team ID `2H4KBF436B`) before we re-sign it |

The keys were fetched from the publishers' own sites (trust on first use); GnuPG reports them as "not certified", which only means nobody in our keyring vouches for them. Compare the fingerprints above when repeating the check.

**When a pin moves** (in a scratch folder, with its own keyring: `export GNUPGHOME=$(mktemp -d)`):
1. yt-dlp: download `SHA2-256SUMS` and `SHA2-256SUMS.sig` from the new release and `public.key` from the repository at that tag; `gpg --import public.key`; `gpg --verify SHA2-256SUMS.sig SHA2-256SUMS` must say "Good signature" from the fingerprint above (or a key the yt-dlp maintainers announce); copy the `yt-dlp_macos.zip` line into `shared/src-tauri/sidecars.json`.
2. ffmpeg: download the tarball and its `.asc`, `gpg --import ffmpeg-devel.asc`, `gpg --verify ffmpeg-<v>.tar.xz.asc ffmpeg-<v>.tar.xz`; then put `shasum -a 256` of the tarball in `sidecars.json`.
3. Deno: take the hash from the release's `.sha256sum` files; rerun `shared/scripts/sidecars.mjs` (it regenerates Deno's licence file).
4. Record the new versions, fingerprints and results in this table.

Size: about 252 MB for the arm64 app (yt-dlp folder 120 MB, Deno 80 MB, ffmpeg and ffprobe 45 MB).

## Build and release (GitHub Actions, not shipped)

Used only by `.github/workflows/ci.yml` and `release.yml`; nothing from them is in the app. GitHub's own actions only, each pinned to a full commit SHA. Runner images: `macos-15`, `ubuntu-24.04`, `windows-2025` (`docs/decisions-release.md`). The `ffmpeg-windows` job installs Ubuntu's own `mingw-w64` and `nasm` packages (`apt-get`, from the Ubuntu archive of the runner image) for the Windows cross build.

| Action | Version | Commit | Licence | Used for |
|---|---|---|---|---|
| actions/checkout | v7.0.1 | `3d3c42e5aac5ba805825da76410c181273ba90b1` | MIT | Checking out the repository |
| actions/setup-node | v7.1.0 | `949feb2413d6458794dcd2491c4babbbce0c15c1` | MIT | Node 26 and the npm cache |
| actions/cache | v6.1.0 | `55cc8345863c7cc4c66a329aec7e433d2d1c52a9` | MIT | Rust build and bundled-program caches |
| actions/upload-artifact | v7.0.2 | `cf430e030ddbb5b0abf93d22962f4752f3646cd9` | MIT | Passing built files between jobs |
| actions/download-artifact | v8.0.2 | `9000827ccba6bdab643e8b6fd33ac0654aef8333` | MIT | Same |
| actions/attest-build-provenance | v4.2.2 | `4d101475d8b20a2381f78447822ac1eab6504dd8` | MIT | Build-provenance attestations for every release file |

Other release inputs: SPDX `license-list-data` v3.29.0 (commit `31ba1a50e5397e00a304dbadc76531740e89ee48`; standard licence texts; the repository has no licence file, and SPDX publishes the License List under CC-BY-3.0), used by `shared/scripts/deno-notices.mjs`.
