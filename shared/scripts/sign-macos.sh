#!/bin/sh
# Signs the bundled programs inside a built app with the hardened runtime, then seals
# the app again. Tauri signs `externalBin` programs without entitlements and leaves the
# resources (yt-dlp's folder) as they came, so this runs after `tauri build`.
#
#   scripts/sign-macos.sh "<path>/Garuda Downloader.app" [identity]
#
# identity: "-" (ad-hoc, the default) or a "Developer ID Application: …" certificate
# name from the keychain. With a real identity a secure timestamp is added, which
# notarisation needs.
set -eu
APP=${1:?app bundle}
ID=${2:--}
HERE=$(cd "$(dirname "$0")/.." && pwd)
TS=""
if [ "$ID" != "-" ]; then TS="--timestamp"; fi
sign() { codesign --force --options runtime $TS --sign "$ID" "$@"; }

YT="$APP/Contents/Resources/yt-dlp"
# PyInstaller ships a duplicate Python.framework alongside _internal/Python; it is never
# loaded at run time and is not a well-formed bundle for codesign or notarisation.
rm -rf "$YT/_internal/Python.framework"
# The app is Apple silicon only: keep just the arm64 slice of any universal file that is
# still there (scripts/sidecars.mjs thins them already; this covers an older binaries/
# folder). A universal file without arm64 stops the script.
thin() {
  ARCHS=$(lipo -archs "$1" 2>/dev/null) || return 0
  case " $ARCHS " in
    *" arm64 "*) [ "$ARCHS" = arm64 ] || { lipo -thin arm64 "$1" -output "$1.arm64-thin" && mv -f "$1.arm64-thin" "$1"; } ;;
    *) echo "no arm64 slice: $1 ($ARCHS)" >&2; return 1 ;;
  esac
}
# Every Mach-O file in it (Python, its extension modules and libraries), each as a plain
# file. Then the yt-dlp program itself.
LIST=$(mktemp)
find "$YT" -type f -print > "$LIST"
while IFS= read -r f; do
  if file -b "$f" | grep -q "^Mach-O"; then
    thin "$f" || { rm -f "$LIST"; exit 1; }
  fi
done < "$LIST"
find "$YT" -type f ! -name yt-dlp_macos -print > "$LIST"
UNSIGNED=0
while IFS= read -r f; do
  if file -b "$f" | grep -q "^Mach-O"; then
    if ! sign "$f" 2>/dev/null; then
      echo "could not sign: $f" >&2
      rm -f "$LIST"
      exit 1
    fi
  fi
done < "$LIST"
rm -f "$LIST"
if [ "$ID" = "-" ]; then
  sign --entitlements "$HERE/../desktop/mac/signing/yt-dlp-adhoc.entitlements.plist" "$YT/yt-dlp_macos"
else
  sign "$YT/yt-dlp_macos"
fi

# Deno needs JIT; nothing else does.
sign --entitlements "$HERE/../desktop/mac/signing/deno.entitlements.plist" "$APP/Contents/MacOS/deno"
sign "$APP/Contents/MacOS/ffmpeg" "$APP/Contents/MacOS/ffprobe"

# Seal the app again over the re-signed contents.
sign --entitlements "$HERE/../desktop/mac/signing/entitlements.plist" "$APP"
codesign --verify --deep --strict "$APP"
echo "signed: $APP ($ID); files that could not be signed: $UNSIGNED"
