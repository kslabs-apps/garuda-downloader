import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { contentAdd, contentLookup } from "../src/messages.ts";
import { entries, moveTo } from "../src/video-list.ts";
import { IDLE_MS, createIdle } from "../src/video-idle.ts";
import { VIDEO_MATCHES, isListedVideoHost, isUnnamedPlayer, resolvedVideoUrl, unnamedPlayerVideo, videoPageUrl } from "../src/site-rules.ts";
import { corner, mainVideo } from "../src/video-place.ts";

const file = (name: string) => readFileSync(new URL(`../${name}`, import.meta.url), "utf8");

test("each listed site's videos and embedded players give one address to send", () => {
  const yt = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
  const vm = "https://player.vimeo.com/video/76979871";
  const dm = "https://www.dailymotion.com/video/x7tgad0";
  for (const [href, want] of [
    ["https://www.youtube.com/watch?v=jNQXAC9IVRw&list=PL1", yt],
    ["https://www.youtube.com/shorts/jNQXAC9IVRw", yt],
    ["https://www.youtube.com/embed/jNQXAC9IVRw?autoplay=1", yt],
    ["https://www.youtube-nocookie.com/embed/jNQXAC9IVRw", yt],
    ["https://vimeo.com/76979871", vm],
    ["https://vimeo.com/channels/staffpicks/76979871", vm],
    ["https://vimeo.com/groups/x/videos/76979871", vm],
    ["https://player.vimeo.com/video/76979871?autoplay=1", vm],
    ["https://vimeo.com/76979871/0a1b2c3d4e", `${vm}?h=0a1b2c3d4e`],
    ["https://www.dailymotion.com/video/x7tgad0", dm],
    ["https://geo.dailymotion.com/player/abc.html?video=x7tgad0", dm],
    ["https://embed.ted.com/talks/some_talk", "https://www.ted.com/talks/some_talk"],
    ["https://archive.org/embed/BigBuckBunny_124", "https://archive.org/details/BigBuckBunny_124"],
    ["https://www.twitch.tv/videos/6528877", "https://www.twitch.tv/videos/6528877"],
    ["https://player.twitch.tv/?video=v6528877&parent=a.example", "https://www.twitch.tv/videos/6528877"],
    ["https://www.twitch.tv/someone/clip/Nice-Clip_1", "https://clips.twitch.tv/Nice-Clip_1"],
    ["https://clips.twitch.tv/embed?clip=Nice-Clip_1", "https://clips.twitch.tv/Nice-Clip_1"],
  ]) {
    assert.equal(videoPageUrl(href), want, href);
  }
});

test("Dailymotion's unnamed player frame takes the video only from a Dailymotion video page", () => {
  const frame = "https://geo.dailymotion.com/player/xtv3w.html?";
  assert.equal(isUnnamedPlayer(frame), true);
  assert.equal(isUnnamedPlayer("https://geo.dailymotion.com/player.html?video=x7tgad0"), false);
  assert.equal(isUnnamedPlayer("https://example.com/player.html"), false);
  assert.equal(unnamedPlayerVideo("https://www.dailymotion.com/video/x7tgad0"), "https://www.dailymotion.com/video/x7tgad0");
  assert.equal(unnamedPlayerVideo("https://www.youtube.com/watch?v=jNQXAC9IVRw"), null);
  assert.equal(unnamedPlayerVideo("https://news.example/article"), null);
});

// issue: DM-001
test("listed sites' non-video pages and live or list players get no button, while other sites use their playing video link", () => {
  for (const href of [
    "https://www.netflix.com/watch/80100172",
    "https://www.primevideo.com/detail/x",
    "https://example.com/watch?v=jNQXAC9IVRw",
    "https://vimeo.com.evil.example/76979871",
    "http://vimeo.com/76979871",
    "https://www.youtube.com/",
    "https://www.youtube.com/embed/videoseries?list=PL1",
    "https://www.youtube.com/embed/live_stream?channel=x",
    "https://vimeo.com/features",
    "https://www.dailymotion.com/",
    "https://www.ted.com/talks",
    "https://archive.org/search?query=x",
    "https://www.twitch.tv/someone",
    "not a url",
  ]) {
    assert.equal(videoPageUrl(href), null, href);
  }
  for (const href of [
    "https://www.youtube.com/",
    "https://www.youtube.com/embed/videoseries?list=PL1",
    "https://www.youtube.com/embed/live_stream?channel=x",
    "https://vimeo.com/features",
    "https://www.dailymotion.com/",
    "https://www.ted.com/talks",
    "https://archive.org/search?query=x",
    "https://www.twitch.tv/someone",
  ]) {
    assert.equal(isListedVideoHost(href), true, href);
    assert.equal(resolvedVideoUrl(href, "https://cdn.example.com/preview.mp4", true), null, href);
  }
  assert.equal(
    resolvedVideoUrl("https://www.youtube.com/watch?v=jNQXAC9IVRw&list=PL1", "blob:https://www.youtube.com/1", true),
    "https://www.youtube.com/watch?v=jNQXAC9IVRw",
  );
  assert.equal(
    resolvedVideoUrl("https://advtpe.com/v/6WjB730MvVC9DJ3", "https://advtpe.com/get_video?id=123&stream=1", true),
    "https://advtpe.com/get_video?id=123&stream=1",
  );
  assert.equal(
    resolvedVideoUrl("https://example.com/clip", "blob:https://example.com/abc", true),
    "https://example.com/clip",
  );
  assert.equal(resolvedVideoUrl("https://example.com/empty", "", false), null);
});

// issue: DM-001
test("the manifest runs the button on all http(s) pages, in embedded players too, with no new permission", () => {
  const manifest = JSON.parse(file("manifest.json"));
  const entry = manifest.content_scripts.find((c: { js: string[] }) => c.js.includes("video.js"));
  assert.deepEqual(entry.matches, VIDEO_MATCHES);
  assert.deepEqual(VIDEO_MATCHES, ["https://*/*", "http://*/*"]);
  assert.equal(entry.all_frames, true);
  assert.deepEqual(manifest.permissions, ["nativeMessaging", "scripting", "storage", "activeTab", "contextMenus", "downloads", "cookies"]);
  assert.deepEqual(manifest.host_permissions, ["https://*/*", "http://*/*"]);
});

test("a content script can send only a video or an image", () => {
  const url = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
  assert.deepEqual(contentAdd({ kind: "video", url }), { type: "add", v: 1, kind: "video", url });
  assert.equal(contentAdd({ kind: "file", url }), null);
  assert.equal(contentAdd({ kind: "video", url: "file:///etc/passwd" }), null);
});

test("a web page cannot press the button or message the extension", () => {
  assert.equal(JSON.parse(file("manifest.json")).externally_connectable, undefined);
  assert.match(file("src/background.ts"), /sender\.id !== chrome\.runtime\.id\) return/);
  const script = file("src/video.ts");
  assert.match(script, /attachShadow\(\{ mode: "closed" \}\)/);
  assert.equal(script.match(/addEventListener\("click", \(e\) => \{\n\s+if \(!e\.isTrusted/g)?.length, 1, "only the user's own click");
  assert.doesNotMatch(script, /setInterval/, "no polling");
});

test("the button goes on the largest video in view, at its top-right corner", () => {
  const view = { width: 1000, height: 700 };
  const big = { left: 20, top: 60, width: 640, height: 360 };
  const preview = { left: 700, top: 60, width: 168, height: 94 };
  const below = { left: 20, top: 900, width: 900, height: 500 };
  assert.equal(mainVideo([preview, big, below], view), 1);
  assert.equal(mainVideo([preview, below], view), -1);
  const size = { width: 130, height: 31 };
  assert.deepEqual(corner(big, size, view), { left: 518, top: 72 });
  assert.deepEqual(corner({ left: -50, top: -300, width: 1200, height: 800 }, size, view), { left: 870, top: 0 });
});

const words = { best: "Best available", sized: (q: string, s: string) => `${q}, about ${s}`, noSize: (q: string) => `${q}, size unknown` };

test("the list has the best available first, then each height with its size", () => {
  const video = { title: "T", best: 1080, bestSize: 900, qualities: [{ height: 1080, size: 900 }, { height: 720, size: null }] };
  assert.deepEqual(
    entries(video, words, (q) => `${q.height}p`, (n) => `${n} B`),
    [
      { height: 0, text: "Best available · 1080p, about 900 B" },
      { height: 1080, text: "1080p, about 900 B" },
      { height: 720, text: "720p, size unknown" },
    ],
  );
  assert.deepEqual(entries({ title: "T", qualities: [] }, words, String, String), [{ height: 0, text: "Best available, size unknown" }]);
});

test("arrows go round the list, Home and End to its ends", () => {
  assert.equal(moveTo("ArrowDown", 2, 3), 0);
  assert.equal(moveTo("ArrowUp", 0, 3), 2);
  assert.equal(moveTo("Home", 2, 3), 0);
  assert.equal(moveTo("End", 0, 3), 2);
  assert.equal(moveTo("a", 0, 3), null);
  assert.equal(moveTo("ArrowDown", 0, 0), null);
});

test("only a video may carry a height, and only a whole number", () => {
  const url = "https://youtu.be/x";
  assert.deepEqual(contentAdd({ kind: "video", url, height: 720 }), { type: "add", v: 1, kind: "video", url, height: 720 });
  assert.deepEqual(contentAdd({ kind: "video", url, height: 0 }), { type: "add", v: 1, kind: "video", url, height: 0 });
  for (const height of [-1, 1.5, "720", "bv*", null, 100000]) assert.equal(contentAdd({ kind: "video", url, height }), null);
  assert.equal(contentAdd({ kind: "image", url, height: 720 }), null);
  assert.deepEqual(contentLookup({ url }), { type: "video-lookup", v: 1, url });
  assert.equal(contentLookup({ url: "file:///etc/passwd" }), null);
});

test("a web page cannot press the list or ask for a lookup", () => {
  const content = file("src/video.ts");
  assert.match(content, /mode: "closed"/);
  assert.doesNotMatch(content, /addEventListener\("message"|postMessage|innerHTML/);
  // Every handler that acts checks that the user made the event.
  assert.equal(content.match(/!e\.isTrusted|if \(e\.isTrusted\)/g)?.length, 3);
  assert.equal(JSON.parse(file("manifest.json")).externally_connectable, undefined);
});

// issue: DM-005
test("a key pressed right after opening the list picks nothing: only arrows, Home and End move into it", () => {
  // The list opens with no entry focused (at = -1): Space and Enter are not moves, so the browser
  // gives them to the page's video, and no entry fires a click.
  for (const key of [" ", "Space", "Enter", "Tab", "a"]) assert.equal(moveTo(key, -1, 3), null, key);
  assert.equal(moveTo("ArrowDown", -1, 3), 0);
  assert.equal(moveTo("ArrowUp", -1, 3), 2);
  assert.equal(moveTo("Home", -1, 3), 0);
  assert.equal(moveTo("End", -1, 3), 2);
});

// issue: DM-006
test("the button stays visible while keyboard-focused and resets the idle timer on keydown and focusin", () => {
  let now = 0;
  let nextId = 1;
  const scheduled = new Map<number, { at: number; fn: () => void }>();
  const timers = {
    setTimeout(fn: () => void, ms: number) {
      const id = nextId++;
      scheduled.set(id, { at: now + ms, fn });
      return id as unknown as ReturnType<typeof setTimeout>;
    },
    clearTimeout(id: ReturnType<typeof setTimeout>) {
      scheduled.delete(id as unknown as number);
    },
  };
  const advance = (ms: number) => {
    const target = now + ms;
    while (true) {
      const due = [...scheduled.entries()].filter(([, t]) => t.at <= target).sort((a, b) => a[1].at - b[1].at)[0];
      if (!due) break;
      scheduled.delete(due[0]);
      now = due[1].at;
      due[1].fn();
    }
    now = target;
  };

  let hidden = 0;
  let domFocus = false;
  const idle = createIdle({
    timers,
    isBusy: () => false,
    hasFocus: () => domFocus,
    onHide: () => {
      hidden++;
    },
  });

  // Keydown resets the 3 s idle countdown so a keyboard user is not cut off mid-Tab.
  idle.rest();
  advance(IDLE_MS - 500);
  assert.equal(hidden, 0);
  idle.onKeydown();
  advance(IDLE_MS - 500);
  assert.equal(hidden, 0, "keydown extended the idle deadline by a full IDLE_MS");

  // Focusing the button (focusin) resets the timer and keeps it visible indefinitely while focused.
  idle.setFocused(true);
  domFocus = true;
  advance(IDLE_MS * 4);
  assert.equal(hidden, 0, "stays visible across idle ticks while focused");

  // Even if focusin did not fire, DOM focus (:focus / :focus-visible / activeElement) keeps it visible.
  idle.setFocused(false);
  advance(IDLE_MS * 2);
  assert.equal(hidden, 0, "DOM focus guard keeps it visible until focus actually leaves");

  // Once focus leaves (focusout + no DOM focus), it hides after IDLE_MS.
  domFocus = false;
  idle.setFocused(false);
  advance(IDLE_MS - 1);
  assert.equal(hidden, 0);
  advance(1);
  assert.equal(hidden, 1);

  const script = file("src/video.ts");
  assert.match(script, /addEventListener\("focusin"/);
  assert.match(script, /addEventListener\("focusout"/);
  assert.match(script, /addEventListener\(\s*"keydown"/);
  assert.match(script, /:focus-visible/);
});
