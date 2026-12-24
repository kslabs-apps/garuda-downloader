# Garuda Downloader (`ks-download-manager`)

Free download manager (`com.ks.downloadmanager`, Class C) for macOS and Windows with a Chrome MV3 extension, built in Rust + Tauri 2 + TypeScript/React (Tailwind CSS, shadcn/ui, Lucide).
Read `specs/index.md` first, then open only the spec page you need.

## Where Things Are

- `shared/src-tauri/` — Rust download engine, Tauri shell, `engine/`, `tauri.conf.json` + OS overrides.
- `shared/src/` — React 19 UI, `locales/{en,hi}.json`, `lib/i18n.ts`.
- `shared/extension/` — Chrome Manifest V3 extension (`_locales/`).
- `desktop/mac/` (`ksdm-mac`, `signing/`) & `desktop/windows/` (`ksdm-windows`, `installer/hooks.nsh`) — OS-specific crates reached only via `shared/src-tauri/src/os.rs`.
- `mobile/android/`, `mobile/ios/`, `tv/google-tv/` — `.gitkeep` placeholders.
- `specs/` — OKF v0.2 specs, `progress.md`, `issues.md` (`DM`), `log.md`; `docs/THIRD_PARTY.md`, `docs/benchmarks.md`.

## Commands

Run inside `shared/` (wrap heavy Rust builds with `../../scripts/quiet-build.sh`):

- Install & dev: `npm install` / `npm run tauri dev`
- UI build & type-check: `npm run build`
- Scripts / dialog / browser tests: `node --test scripts/test/` / `npm run test:dialog` / `npm run test:browser`
- Language check / Hindi review: `npm run test:lang` / `npm run hindi-review`
- Rust tests & clippy: `(cd src-tauri && cargo test -q && cargo clippy --all-targets -- -D warnings)`
- Release bundle: `npm run tauri build`
- Self-test (DEV): `npm run selftest -- <program>`

## Rules Broken Most Often

Full constraints live in [`specs/constraints.md`](specs/constraints.md).

1. **Author & zero AI attribution (D60):** Commit with the git name that is already set, with no Co-authored-by or AI attribution lines.
2. **Clean room (`specs/clean-room.md`):** Never read, copy, or adapt source code, binaries, or assets of other download managers. Record every dependency licence in `docs/THIRD_PARTY.md`.
3. **No unmeasured speed claims & no DRM bypass:** Only quote speed-ups measured in `docs/benchmarks.md`; video/playlist downloads use unmodified `yt-dlp` + `ffmpeg` (`specs/video-playlists.md`).
4. **EN/HI parity & message codes:** All UI strings live in `shared/src/locales/{en,hi}.json` or `common.*`; Rust sends `msg!` codes, never English sentences. Extension cookies/UA/referrer are never saved to disk.
5. **Pinned `ks-utility` tag & version placeholder:** Keep the exact same `ks-utility` tag in `shared/package.json`, `shared/src-tauri/Cargo.toml`, and `engine/Cargo.toml`. Keep `version = "0.0.0"` in `Cargo.toml`.
6. **Testing & round limit (D80):** Every bug gets a test that stays, automatic or on a real device, see section 5 of the main KS-Suite `AGENTS.md` (D80). The full suite, both together, ends within 30 minutes; one device round within 20.

Never read generated files: `node_modules/`, `dist/`, `shared/src-tauri/target/`, `shared/src-tauri/gen/`, `package-lock.json`, `Cargo.lock`.
