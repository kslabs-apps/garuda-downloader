# ks-download-manager (Garuda Downloader)

Free download manager (images, audio, video) for macOS/Windows + Chrome MV3 extension. Bundle ID: `com.ks.downloadmanager`.

## Stack & Layout
- **Rust + Tauri 2 + TypeScript/React** (Tailwind 4, shadcn/ui `radix-nova`, Lucide). Toolchain pinned: Rust 1.100 (`rust-toolchain.toml`), Node >= 26 / npm >= 11 (`engines`).
- Tauri app in `shared/` (`shared/src/` UI, `shared/src-tauri/` Rust engine, `shared/extension/` MV3 extension, `scripts/`, `test/`).
- **5 platform folders** (never rename/merge/remove): `desktop/mac` (`ksdm-mac` crate + `signing/`), `desktop/windows` (`ksdm-windows` crate + `installer/hooks.nsh`), `mobile/android`, `mobile/ios`, `tv/google-tv` (last three `.gitkeep` only). OS code called only via `shared/src-tauri/src/os.rs`; per-OS config in `shared/src-tauri/tauri.{macos,windows}.conf.json`.
- Version placeholder: `0.0.0` in `shared/src-tauri/Cargo.toml` (none in `tauri.conf.json`/`package.json`); release passes tag version.
- Theme: `prefers-color-scheme` in `shared/src/index.css` (no JS); window starts hidden until Rust sets background. CSP keeps `dangerousDisableAssetCspModification: ["style-src"]` for Radix `<style>`.

## Invariants (do not break)
- **Clean room (non-negotiable):** never read, copy, or adapt source/binaries/assets of other download managers (`specs/clean-room.md`, covers `ks-utility` too). Every dep + licence in `docs/THIRD_PARTY.md` (`specs/dependencies.md`).
- **Privacy/network:** no ads, analytics, or crash SDKs. Network only for user downloads and app updates (manual or opt-in every 3 days, off by default). Browser cookies/referrer/UA used for that download only, never saved (`specs/extension.md`). No links to other KS apps.
- **Video/playlists:** `yt-dlp` unmodified sidecar (`arm64`-thin on macOS, spare Python removed in build/sign/update) + `ffmpeg`; no DRM bypass (`specs/video-playlists.md`). macOS DMG uses LZMA (`ULMO`).
- **Speed claims:** "up to 20×" only with measurements in `docs/benchmarks.md`.
- **UI & i18n:** EN/HI in `shared/src/locales/{en,hi}.json` or `ks-utility` `common.*` via `t()` (`shared/src/lib/i18n.ts`); Rust sends `msg!` codes, never sentences. Follow `specs/ui.md`; own design only.
- **`ks-core` (`ks-utility`):** pinned to matching version tag (`v0.42.1` in `v0.9.0`, features `signed-update`, `curl-transport`, DEV-only `ks-selftest`) in `shared/package.json`, `shared/src-tauri/Cargo.toml`, and `shared/src-tauri/engine/Cargo.toml`.
- **Specs:** OKF v0.2 in `specs/` only (`specs/index.md`, `specs/log.md` `# YYYY-MM-DD`).

## Commands (run in `shared/`, wrap cargo with `../scripts/quiet-build.sh`)
```bash
npm install && npm run tauri dev
npm run build && node --test scripts/test/ && npm run test:lang
npm run test:dialog && npm run test:browser && npm run hindi-review
cd src-tauri && cargo test -q && cargo clippy --all-targets -- -D warnings
npm run tauri build && npm run selftest -- <program>
```
Use `graphify query` when `graphify-out/graph.json` exists; never read `node_modules/`, `dist/`, `target/`, `gen/`, `package-lock.json`, `Cargo.lock`, `graphify-out/graph.json`.
