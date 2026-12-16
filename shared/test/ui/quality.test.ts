import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { BEST, codecName, distinct, offeredLabel, pictureLines, qualityLabel, startingQuality } from "../../src/features/downloads/quality.ts";
import { compareValues } from "../../src/features/downloads/order.ts";

test("the list and the menu name a quality as the badge does, portrait ones too", () => {
  assert.equal(offeredLabel({ width: 1080, height: 1920 }), "1080p");
  assert.equal(offeredLabel({ width: 3840, height: 2160 }), "4K (2160p)");
  assert.equal(offeredLabel({ width: 3840, height: 1608 }), "4K (2160p)");
  assert.equal(offeredLabel({ height: 720 }), "720p");
  assert.equal(offeredLabel({ width: null, height: 360 }), "360p");
  // A Short's formats: the download still filters on the real height; one entry per name.
  const short = [[1080, 1920], [720, 1280], [608, 1080], [480, 854]].map(([width, height]) => ({ width, height }));
  assert.deepEqual(distinct(short).map((q) => [offeredLabel(q), q.height]), [["1080p", 1920], ["720p", 1280], ["480p", 1080]]);
});

test("the menu starts at the asked height only when the video offers it", () => {
  const offered = [{ height: 1080, size: 9 }, { height: 720, size: null }];
  assert.equal(startingQuality(720, offered), 720);
  assert.equal(startingQuality(null, offered), BEST);
  assert.equal(startingQuality(480, offered), BEST);
});

const size = (width: number, height: number) => ({ width, height, video: "h264" });

test("a picture is named as people expect, portrait and widescreen too", () => {
  for (const [w, h, label] of [
    [7680, 4320, "8K"], [3840, 2160, "4K"], [3840, 1608, "4K"], [2560, 1440, "1440p"], [1920, 1080, "1080p"],
    [1080, 1920, "1080p"], [1280, 720, "720p"], [854, 480, "480p"], [640, 360, "360p"], [426, 240, "240p"],
    [320, 240, "240p"], [256, 144, "144p"], [160, 90, "90p"],
  ] as const) {
    assert.equal(qualityLabel(size(w, h)), label, `${w}x${h}`);
  }
});

test("sorting by quality puts the highest first, then the reverse, with no quality last both times", () => {
  const rows = [null, pictureLines(size(1280, 720)), pictureLines(size(3840, 2160)), null, pictureLines(size(1080, 1920))];
  const sorted = (asc: boolean) => [...rows].sort((a, b) => compareValues(a, b, asc));
  assert.deepEqual(sorted(false), [2160, 1080, 720, null, null]);
  assert.deepEqual(sorted(true), [720, 1080, 2160, null, null]);
});

test("codecs have short names, others keep ffprobe's", () => {
  assert.deepEqual(["h264", "hevc", "vp9", "av1", "aac", "opus", "wmv3"].map(codecName), ["H.264", "H.265/HEVC", "VP9", "AV1", "AAC", "Opus", "wmv3"]);
});

test("the MKV badge is short and its tooltip says where it plays, in both languages", () => {
  for (const lang of ["en", "hi"]) {
    const text = JSON.parse(readFileSync(new URL(`../../src/locales/${lang}.json`, import.meta.url), "utf8"));
    assert.equal(text["list.mkv"], "MKV");
    assert.match(text["list.mkvHint"], /VLC.*IINA/);
    for (const key of ["list.quality", "list.noQuality", "details.quality", "quality.codecs", "quality.videoOnly"]) assert.ok(text[key], `${lang} ${key}`);
  }
});
