// Writes the GitHub release notes: this release's section of CHANGELOG.md, then one block
// per platform the release has, matching how its files were actually built and signed.
//
//   node scripts/release-notes.mjs <version> <platform: all|mac|windows|chrome> [artifacts dir] [--dev]
//
// --dev=<X.Y.Z-dev+commit>: the notes of a DEV build (a rehearsal): its files are named
// ks-download-manager-dev-<that version>-… and install next to the production app. A bare --dev
// keeps the older names (ks-download-manager-dev-vX.Y.Z-…).
//
// The macOS signing (developer-id or ad-hoc) is read from the signing-macos-arm64.txt file the
// mac build job leaves in the artifacts. The publish workflow adds the ks-utility version.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = "kslabs-apps/garuda-downloader";
/** The workflow that signs the attestations: ks-utility's shared publish workflow. */
const SIGNER = "kslabs-apps/ks-utility/.github/workflows/tauri-app-release-publish.yml";
const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
/** The pinned ffmpeg source: version, official URL and SHA-256 (src-tauri/sidecars.json). */
export const FFMPEG = JSON.parse(readFileSync(join(ROOT, "src-tauri/sidecars.json"), "utf8")).ffmpeg;

/** The body of "## <version> …" in a Keep a Changelog file, or throws. */
export function changelogSection(text, version) {
  const lines = text.split(/\r?\n/); // a CRLF checkout reads the same
  const start = lines.findIndex((l) => new RegExp(`^## \\[?${version.replace(/\./g, "\\.")}\\]?( |$)`).test(l));
  if (start < 0) throw new Error(`CHANGELOG.md has no section for ${version}`);
  let end = lines.findIndex((l, i) => i > start && /^## /.test(l));
  if (end < 0) end = lines.length;
  return lines.slice(start + 1, end).join("\n").trim();
}

/** The release files' names: `dev` is false, true (older DEV names) or the DEV build's version. */
export function fileNames(version, dev = false) {
  if (typeof dev === "string" && dev) {
    const stem = `ks-download-manager-dev-${dev}`;
    return { dmg: `${stem}-macos-arm64.dmg`, exe: `${stem}-windows-x64-setup.exe`, zip: `${stem}-extension.zip` };
  }
  const name = dev ? "ks-download-manager-dev" : "ks-download-manager";
  return { dmg: `${name}-v${version}-macos-arm64.dmg`, exe: `${name}-v${version}-windows-x64-setup.exe`, zip: `${name}-extension-v${version}.zip` };
}

export const NAMES = { mac: "macOS", windows: "Windows", chrome: "Chrome" };

/** The changelog heading of a release: "0.2.0" for every platform, "macOS 0.2.1" for one. */
export const headingOf = (version, platform) => (platform === "all" ? version : `${NAMES[platform]} ${version}`);

/**
 * The notes for a release of `platform` (all, mac, windows or chrome). `mac` is the macOS
 * signing (developer-id or ad-hoc), needed when the release has macOS files.
 */
export function notes(changelog, version, platform, mac, { dev = false } = {}) {
  if (platform !== "all" && !(platform in NAMES)) throw new Error(`unknown platform "${platform}"`);
  const has = (p) => platform === "all" || platform === p;
  if (has("mac") && !["developer-id", "ad-hoc"].includes(mac)) throw new Error(`unknown macOS signing "${mac}"`);
  const file = fileNames(version, dev);
  let out = dev
    ? `**DEV build ${version}**, for testing by hand: it installs next to the production app (Garuda Downloader DEV, with its own data, browser host and DEV extension) and never replaces it. Not a release.\n\n`
    : "";
  out += `${changelogSection(changelog, headingOf(version, platform))}\n\n## Downloads\n\n`;
  if (has("mac")) {
    out += `### macOS 11 or later\n\n`;
    out += `- Apple silicon (M1 and later; there is no Intel build): \`${file.dmg}\`\n\n`;
    out += `Open the disk image and drag **Garuda Downloader** to **Applications**.\n\n`;
    if (mac === "developer-id") {
      out += `The app is signed with a Developer ID and notarised by Apple.\n\n`;
    } else {
      out += `**This build is not signed with an Apple Developer ID** (it is signed ad hoc). The first time you open it, macOS says it cannot be opened or that it is damaged. To open it:\n\n`;
      out += `1. Try to open the app once, then choose **Done** (or **Cancel**).\n`;
      out += `2. Open **System Settings → Privacy & Security**, scroll down, and choose **Open Anyway** next to the message about Garuda Downloader.\n`;
      out += `3. Confirm with your password.\n\n`;
      out += `Or, in Terminal: \`xattr -dr com.apple.quarantine "/Applications/Garuda Downloader.app"\`\n\n`;
    }
  }
  if (has("windows")) {
    out += `### Windows 10 and 11\n\n`;
    out += `- \`${file.exe}\` (installs for the current user, no administrator rights)\n\n`;
    out += `The installer is not code-signed. Windows SmartScreen shows "Windows protected your PC": choose **More info → Run anyway**.\n\n`;
    if (!dev) {
      out += `If you are upgrading from **KS Download Manager** and both entries remain in **Settings → Apps → Installed apps**, uninstall the older **KS Download Manager** entry (your downloads and settings are kept).\n\n`;
    }
  }
  if (has("chrome")) {
    out += `### Chrome extension\n\n`;
    out += `- \`${file.zip}\`: unzip it to a folder you keep, open \`chrome://extensions\`, turn on **Developer mode**, choose **Load unpacked** and pick that folder. See the README.\n\n`;
  }
  out += `### Checking the files\n\n`;
  out += `Each file has a build-provenance attestation: \`gh attestation verify <file> -R ${REPO} --signer-workflow ${SIGNER}\`.\n\n`;
  if (has("mac") || has("windows")) {
    out += `The bundled ffmpeg and ffprobe are LGPL-2.1-or-later, built from ffmpeg ${FFMPEG.version}. Its exact source is attached as \`${FFMPEG.source.split("/").pop()}\` (from ${FFMPEG.source}, SHA-256 \`${FFMPEG.sha256}\`). The build details are in the app's \`licenses\` folder (\`ffmpeg-SOURCE.txt\`).\n\n`;
  }
  out += `The app looks for a new version once a day (a switch in Settings turns this off). Every version is published at https://github.com/${REPO}/releases.\n`;
  return out;
}

/** The macOS signing recorded by the mac build job (signing-macos-arm64.txt under `dir`). */
export function macSigning(dir) {
  const found = readdirSync(dir, { recursive: true }).map(String).filter((f) => /(^|[\\/])signing-macos-arm64\.txt$/.test(f));
  if (found.length !== 1) throw new Error(`expected one signing-macos-arm64.txt, found: ${found.join(", ") || "none"}`);
  return readFileSync(join(dir, found[0]), "utf8").trim();
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const flag = args.find((a) => a === "--dev" || a.startsWith("--dev="));
  const dev = flag === undefined ? false : flag === "--dev" ? true : flag.slice("--dev=".length);
  const [version, platform, artifacts] = args.filter((a) => a !== flag);
  const mac = platform === "all" || platform === "mac" ? macSigning(artifacts ?? "artifacts") : undefined;
  process.stdout.write(notes(readFileSync(join(ROOT, "..", "CHANGELOG.md"), "utf8"), version, platform, mac, { dev }));
}
