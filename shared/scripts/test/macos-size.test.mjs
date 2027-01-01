// Installer size cuts for macOS (specs/size-audit-090.md): arm64-only yt-dlp files and an
// LZMA (ULMO) disk image.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { isFatMachO, thinMacosUniversal } from "../sidecars.mjs";

const scriptsDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const sidecarsSrc = readFileSync(join(scriptsDir, "sidecars.mjs"), "utf8");
const signScript = join(scriptsDir, "sign-macos.sh");
const dmgScript = join(scriptsDir, "make-dmg.sh");

const header = (...words) => {
  const b = Buffer.alloc(words.length * 4);
  words.forEach((w, i) => b.writeUInt32BE(w, i * 4));
  return b;
};
const FAT = Buffer.concat([header(0xcafebabe, 2), Buffer.from("x86_64 arm64 payload")]);
const FAT64 = Buffer.concat([header(0xcafebabf, 2), Buffer.from("x86_64 arm64 payload")]);
const JAVA_CLASS = header(0xcafebabe, 0x00000041);
const THIN_ARM64 = Buffer.from([0xcf, 0xfa, 0xed, 0xfe, 0x0c, 0x00, 0x00, 0x01]);

// A stand-in for lipo: "-archs" reads the arch list after the 8-byte header; "-thin"
// writes a thin arm64 Mach-O.
function fakeLipo(calls) {
  return (args) => {
    calls.push(args[0]);
    if (args[0] === "-archs") return readFileSync(args[1]).subarray(8).toString().split(" payload")[0] + "\n";
    if (args[0] === "-thin") {
      assert.equal(args[1], "arm64");
      writeFileSync(args[4], THIN_ARM64);
      return "";
    }
    throw new Error(`unexpected lipo ${args.join(" ")}`);
  };
}

test("isFatMachO: universal headers yes; Java class, thin Mach-O and short files no", () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-fat-"));
  try {
    const cases = [["fat", FAT, true], ["fat64", FAT64, true], ["java", JAVA_CLASS, false], ["thin", THIN_ARM64, false], ["short", Buffer.from([0xca, 0xfe]), false], ["text", Buffer.from("#!/bin/sh\nexit 0\n"), false]];
    for (const [name, bytes, want] of cases) {
      writeFileSync(join(dir, name), bytes);
      assert.equal(isFatMachO(join(dir, name)), want, name);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("thinMacosUniversal keeps only arm64, keeps modes, skips links and other files, and is idempotent", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-thin-"));
  try {
    const lib = join(dir, "_internal", "curl_cffi");
    mkdirSync(lib, { recursive: true });
    writeFileSync(join(dir, "yt-dlp_macos"), FAT);
    chmodSync(join(dir, "yt-dlp_macos"), 0o755);
    writeFileSync(join(lib, "_wrapper.abi3.so"), FAT64);
    chmodSync(join(lib, "_wrapper.abi3.so"), 0o644);
    writeFileSync(join(dir, "_internal", "base_library.zip"), "PK\x03\x04");
    writeFileSync(join(dir, "_internal", "Thing.class"), JAVA_CLASS);
    symlinkSync("curl_cffi/_wrapper.abi3.so", join(dir, "_internal", "link.so"));

    const calls = [];
    assert.equal(thinMacosUniversal(dir, fakeLipo(calls)), 2);
    assert.deepEqual(readFileSync(join(dir, "yt-dlp_macos")), THIN_ARM64);
    assert.deepEqual(readFileSync(join(lib, "_wrapper.abi3.so")), THIN_ARM64);
    assert.equal(statSync(join(dir, "yt-dlp_macos")).mode & 0o777, 0o755);
    assert.equal(statSync(join(lib, "_wrapper.abi3.so")).mode & 0o777, 0o644);
    assert.equal(readFileSync(join(dir, "_internal", "base_library.zip"), "utf8"), "PK\x03\x04");
    assert.deepEqual(readFileSync(join(dir, "_internal", "Thing.class")), JAVA_CLASS);
    assert.equal(existsSync(join(lib, "_wrapper.abi3.so.arm64-thin")), false);

    const again = [];
    assert.equal(thinMacosUniversal(dir, fakeLipo(again)), 0);
    assert.deepEqual(again, []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("thinMacosUniversal stops on a universal file without an arm64 slice", () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-thin-x86-"));
  try {
    writeFileSync(join(dir, "old.dylib"), Buffer.concat([header(0xcafebabe, 2), Buffer.from("i386 x86_64 payload")]));
    assert.throws(() => thinMacosUniversal(dir, fakeLipo([])), /without an arm64 slice \(i386 x86_64\)/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("sidecars.mjs thins yt-dlp right after pruning Python.framework, macOS only", () => {
  assert.match(sidecarsSrc, /if \(!windows\) \{\s*pruneMacosPythonFramework\(join\(out, "yt-dlp"\)\);\s*console\.log\(`yt-dlp: \$\{thinMacosUniversal\(join\(out, "yt-dlp"\)\)\}/);
});

// sign-macos.sh with stand-ins for codesign, file and lipo on PATH. Files whose content
// starts with "fat:" are universal with the listed archs.
function fakeTools(dir) {
  const bin = join(dir, "bin");
  mkdirSync(bin, { recursive: true });
  const tools = {
    codesign: "#!/bin/sh\nexit 0\n",
    file: '#!/bin/sh\ncase "$(head -c 4 "$2")" in fat:|thn:) echo "Mach-O 64-bit";; *) echo "data";; esac\n',
    lipo:
      '#!/bin/sh\nif [ "$1" = -archs ]; then c=$(cat "$2"); case "$c" in fat:*) echo "${c#fat:}";; thn:*) echo arm64;; *) exit 1;; esac; exit 0; fi\n' +
      'if [ "$1" = -thin ] && [ "$2" = arm64 ] && [ "$4" = -output ]; then printf "thn:arm64" > "$5"; exit 0; fi\nexit 2\n',
  };
  for (const [name, body] of Object.entries(tools)) {
    writeFileSync(join(bin, name), body);
    chmodSync(join(bin, name), 0o755);
  }
  return { ...process.env, PATH: `${bin}:${process.env.PATH}` };
}

function fakeApp(dir, name, ytFiles) {
  const app = join(dir, `${name}.app`);
  const yt = join(app, "Contents", "Resources", "yt-dlp");
  const macos = join(app, "Contents", "MacOS");
  mkdirSync(join(yt, "_internal"), { recursive: true });
  mkdirSync(macos, { recursive: true });
  for (const [rel, body] of Object.entries(ytFiles)) writeFileSync(join(yt, rel), body);
  for (const tool of ["deno", "ffmpeg", "ffprobe"]) writeFileSync(join(macos, tool), "thn:arm64");
  return { app, yt };
}

test("sign-macos.sh thins leftover universal yt-dlp files to arm64 before signing", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-sign-thin-"));
  try {
    const env = fakeTools(dir);
    const { app, yt } = fakeApp(dir, "Garuda", {
      "yt-dlp_macos": "fat:x86_64 arm64",
      "_internal/Python": "fat:x86_64 arm64",
      "_internal/libzstd.1.dylib": "thn:arm64",
      "_internal/base_library.zip": "PK",
    });
    const out = execFileSync("sh", [signScript, app, "-"], { env, encoding: "utf8" });
    assert.match(out, /files that could not be signed: 0/);
    for (const rel of ["yt-dlp_macos", "_internal/Python", "_internal/libzstd.1.dylib"]) assert.equal(readFileSync(join(yt, rel), "utf8"), "thn:arm64", rel);
    assert.equal(readFileSync(join(yt, "_internal/base_library.zip"), "utf8"), "PK");
    assert.equal(existsSync(join(yt, "_internal/Python.arm64-thin")), false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("sign-macos.sh stops on a universal yt-dlp file without arm64", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-sign-x86-"));
  try {
    const env = fakeTools(dir);
    const { app } = fakeApp(dir, "Garuda", { "yt-dlp_macos": "fat:arm64", "_internal/old.so": "fat:i386 x86_64" });
    const r = spawnSync("sh", [signScript, app, "-"], { env, encoding: "utf8" });
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /no arm64 slice: .*old\.so \(i386 x86_64\)/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("make-dmg.sh makes an LZMA (ULMO) image, not zlib (UDZO)", () => {
  const src = readFileSync(dmgScript, "utf8");
  assert.match(src, /hdiutil create [^\n]*-format ULMO /);
  assert.doesNotMatch(src, /-format UDZO/);
});

test("make-dmg.sh output is a verified ULMO image", { skip: process.platform !== "darwin" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "ks-dmg-"));
  try {
    const app = join(dir, "Garuda Downloader.app");
    mkdirSync(join(app, "Contents", "MacOS"), { recursive: true });
    writeFileSync(join(app, "Contents", "MacOS", "hello"), "hello");
    const dmg = join(dir, "out.dmg");
    execFileSync("sh", [dmgScript, app, dmg], { encoding: "utf8" });
    const info = execFileSync("hdiutil", ["imageinfo", dmg], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    assert.match(info, /^Format: ULMO$/m);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
