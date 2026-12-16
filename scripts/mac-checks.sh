#!/usr/bin/env bash
# Download Manager DEV build checks on the Mac, run as-is (owner rule 2026-12-06: no hand tests). Prints PASS, FAIL or SKIP per check; exits 1 when any failed.
#   scripts/mac-checks.sh <the DEV .dmg>
# Installs the DEV app into ~/Applications/aiDevTest and nowhere else (the guards of ks-streamflix's install-mac-dev.sh: the only removal is the exact app
# folder there; nothing in /Applications). Seeds a 5-item list in the DEV data folder after saving the real downloads.json to ~/aiDevTest/dm-mac-checks, and
# puts it back at the end (also when a check fails). The Add dialog cases (DM-017, 019, 021, 023) and the layout (DM-020, 022) run in real Chrome: npm --prefix shared run test:dialog.
set -euo pipefail
dmg="${1:?usage: mac-checks.sh <dmg>}"
[[ -f "$dmg" ]] || { echo "not a file: $dmg" >&2; exit 1; }
app_name="KS Download Manager DEV.app"; bundle_id="com.ks.downloadmanager.dev"
home="${HOME:?HOME is not set}"
[[ "$home" == /Users/* && "$home" != *".."* ]] || { echo "unexpected HOME: $home" >&2; exit 1; }
dest="$home/Applications/aiDevTest"; target="$dest/$app_name"
work="$home/aiDevTest/dm-mac-checks"
data="$home/Library/Application Support/com.ks.downloadmanager.dev"; list="$data/downloads.json"
[[ "$dest" != "/Applications"* && "$target" == "$dest/$app_name" && "$app_name" == *.app && "$app_name" != */* ]] || { echo "bad destination" >&2; exit 1; }
[[ "$work" == "$home/aiDevTest/dm-mac-checks" && "$data" == "$home/Library/Application Support/com.ks.downloadmanager.dev" ]] || { echo "bad folder" >&2; exit 1; }
mkdir -p -- "$dest" "$work" "$data"
started_marker="$work/.started"; : > "$started_marker"
fails=0
pass() { echo "PASS  $1"; }
fail() { echo "FAIL  $1  ($2)"; fails=$((fails + 1)); }
skip() { echo "SKIP  $1  ($2)"; }
saved=""

stop_app() { pkill -f "$target/Contents/MacOS" 2>/dev/null || true; sleep 1; }
restore() {
    stop_app
    # remove only the copies this run made, then put the real list back
    for f in "$data"/downloads.json.bak-* "$data"/downloads.json.bad-*; do
        [[ -f "$f" && ! -L "$f" && "$(dirname -- "$f")" == "$data" && "$f" -nt "$started_marker" ]] && rm -f -- "${f:?}"
    done
    if [[ -n "$saved" && -f "$saved" ]]; then cp -p -- "$saved" "$list"; else rm -f -- "${list:?}"; fi
}
plist="$(mktemp -t ksmount)"; mount_point=""
cleanup() {
    restore
    if [[ -n "$mount_point" && -d "$mount_point" ]]; then hdiutil detach "$mount_point" -quiet || hdiutil detach -force "$mount_point" -quiet || true; fi
    rm -f -- "${plist:?}"
}
trap cleanup EXIT
stop_app
if [[ -f "$list" ]]; then saved="$work/downloads.json.saved"; cp -p -- "$list" "$saved"; fi

hdiutil attach -plist -nobrowse -readonly -noverify "$dmg" > "$plist"
mount_point="$(python3 -I - "$plist" <<'PY'
import plistlib, sys
with open(sys.argv[1], 'rb') as f:
    points = [e["mount-point"] for e in plistlib.load(f)["system-entities"] if "mount-point" in e]
if len(points) != 1: sys.exit("expected exactly one mount point, got %r" % points)
print(points[0])
PY
)"
[[ -n "$mount_point" && -d "$mount_point" && "$mount_point" == /Volumes/* ]] || { echo "unexpected mount point" >&2; exit 1; }
source_app="$mount_point/$app_name"
[[ -d "$source_app" ]] || { echo "the disk image has no '$app_name'" >&2; exit 1; }
found_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$source_app/Contents/Info.plist")"
[[ "$found_id" == "$bundle_id" ]] || { echo "bundle id is '$found_id', expected '$bundle_id'" >&2; exit 1; }
if [[ -e "$target" || -L "$target" ]]; then
    [[ -d "$target" && ! -L "$target" && "$(dirname -- "$target")" == "$dest" && "$(basename -- "$target")" == "$app_name" ]] || { echo "refusing to remove $target" >&2; exit 1; }
    rm -rf -- "${target:?}"
fi
ditto "$source_app" "$target"
xattr -dr com.apple.quarantine "$target" 2>/dev/null || true
pass "install: $app_name ($bundle_id) in ~/Applications/aiDevTest"

# A list as an earlier build wrote it: 5 finished downloads.
python3 -I - "$list" <<'PY'
import json, sys
rows = [{"id": i, "kind": "file", "url": f"https://example.com/{i}.zip", "name": f"{i}.zip", "path": f"/Users/x/aiDevTest/{i}.zip", "category": "other",
         "status": "finished", "size": 10, "received": 10, "resumable": True, "error": None, "addedAt": 1790000000000} for i in range(1, 6)]
open(sys.argv[1], "w").write(json.dumps({"version": 1, "next_id": 6, "downloads": rows, "queues": []}))
PY
find "$data" -maxdepth 1 -name 'downloads.json.bad*' -type f -newer "$started_marker" -exec rm -f -- {} + 2>/dev/null || true

bin="$target/Contents/MacOS/ks-download-manager"
[[ -x "$bin" ]] || { echo "no binary $bin" >&2; exit 1; }
"$bin" >"$work/app.log" 2>&1 &
disown
sleep 12
if pgrep -f "$bin" >/dev/null; then pass "the app starts and is still running after 12 s"; else fail "the app starts" "the process is gone; see $work/app.log"; fi
stop_app
bad=$(find "$data" -maxdepth 1 -name 'downloads.json.bad*' -type f | wc -l | tr -d ' ')
n=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["downloads"]))' "$list" 2>/dev/null || echo "?")
if [[ "$bad" == 0 && "$n" == 5 ]]; then pass "the first start read all 5 downloads (no list set aside, none lost)"; else fail "list after the first start" "bad files: $bad, downloads: $n"; fi
bak=$(find "$data" -maxdepth 1 -name 'downloads.json.bak-*' -type f -newer "$started_marker" | wc -l | tr -d ' ')
if [[ "$bak" -ge 1 ]]; then pass "a fresh copy of the list was kept (downloads.json.bak-<time>)"; else fail "backup copy" "no .bak file written since this script started"; fi
skip "DM-017, 019, 021, 023 Add dialog cases; DM-020, 022 layout" "real-Chrome tests: npm --prefix shared run test:dialog (run in prepush)"
echo "mac-checks: $fails failed"
exit $((fails > 0 ? 1 : 0))
