# This app's settings for scripts/prepush.sh (the template is ks-utility's scripts/prepush.sh):
# what ci.yml runs, for what a round touches. Commands run from the repository root. The Tauri
# project is in shared/. The first command is the release workflow's ks-suite-check (issue ledger, markers, rules), so a broken specs/issues.md row fails here, not in CI (--rehearsal accepts the @dev workflow calls of a DEV round). test:dialog needs a Chrome (CI runs it), so it is not in the list.
KOTLIN_PATHS='^$'
KOTLIN_CMDS=()
TS_PATHS='^$'
TS_CMDS=()
TAURI_PATHS='^shared/|^\.github/|^specs/|^CHANGELOG\.md$|^selftest-required\.json$'
TAURI_CMDS=(
  "node shared/node_modules/ks-utility/typescript/tools/suite-check.mjs . --rehearsal"
  "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo test --manifest-path shared/src-tauri/Cargo.toml"
  "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo clippy --manifest-path shared/src-tauri/Cargo.toml --all-targets -- -D warnings"
  "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo test --manifest-path shared/src-tauri/Cargo.toml --lib --features dev,ks-selftest"
  "export PATH=\"\$HOME/.cargo/bin:\$PATH\"; cargo clippy --manifest-path shared/src-tauri/Cargo.toml --all-targets --features dev,ks-selftest -- -D warnings"
  "npm --prefix shared run build"
  "npm --prefix shared run test:lang"
  "npm --prefix shared run test:ui"
  "npm --prefix shared run test:extension"
  "node --test shared/scripts/test/"
  "npm --prefix shared run test:browser"
  "npm --prefix shared run build:extension"
)
