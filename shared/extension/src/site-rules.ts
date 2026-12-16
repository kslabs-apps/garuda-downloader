// Site rules: everything that depends on how one particular site builds its pages or names
// its files. Sites change, so this is the one file to update when they do. Written from
// observing the sites' own public pages and image addresses (specs/ui.md, clean room),
// never from another extension's code.

// ---- YouTube ---------------------------------------------------------------------------

const VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;

/**
 * The canonical address of a single YouTube video for a watch page, a Shorts page or a
 * youtu.be link; null for anything else. Playlist, time and tracking parameters are
 * dropped, so the app downloads exactly that one video.
 */
export function youtubeVideoUrl(href: string): string | null {
  let u: URL;
  try {
    u = new URL(href);
  } catch {
    return null;
  }
  if (u.protocol !== "https:" && u.protocol !== "http:") return null;
  const host = u.hostname.toLowerCase();
  let id: string | null = null;
  if (host === "youtu.be") {
    id = u.pathname.slice(1).split("/")[0] ?? null;
  } else if (host === "youtube.com" || host === "www.youtube.com" || host === "m.youtube.com") {
    if (u.pathname === "/watch") id = u.searchParams.get("v");
    else if (u.pathname.startsWith("/shorts/")) id = u.pathname.split("/")[2] ?? null;
  }
  return id && VIDEO_ID.test(id) ? `https://www.youtube.com/watch?v=${id}` : null;
}

/** Link patterns for the "download this video" menu on links (Chrome match patterns). */
export const YOUTUBE_LINK_PATTERNS = [
  "https://www.youtube.com/watch*",
  "https://youtube.com/watch*",
  "https://m.youtube.com/watch*",
  "https://www.youtube.com/shorts/*",
  "https://youtu.be/*",
];

// ---- The video button: streaming sites and playing videos -------------------------------

/** The pages the video button runs on (manifest.json lists the same). */
export const VIDEO_MATCHES = ["https://*/*", "http://*/*"];

type PageRule = (u: URL, path: string[]) => string | null;

/** An embed's video ID: eleven characters, but not the two player words of that length. */
const youtubeEmbed: PageRule = (u, p) =>
  p[0] === "embed" && p[1] && VIDEO_ID.test(p[1]) && p[1] !== "videoseries" && p[1] !== "live_stream"
    ? `https://www.youtube.com/watch?v=${p[1]}`
    : youtubeVideoUrl(u.href);

/** Vimeo's own pages ask yt-dlp to sign in; the public player's address does not. */
const vimeo = (id: string | undefined, hash: string | null | undefined) =>
  id && /^\d{5,12}$/.test(id) ? `https://player.vimeo.com/video/${id}${hash && /^[0-9a-f]{6,20}$/.test(hash) ? `?h=${hash}` : ""}` : null;

const dailymotion = (id: string | null | undefined) =>
  id && /^[A-Za-z0-9]{5,20}$/.test(id) ? `https://www.dailymotion.com/video/${id}` : null;

const ted: PageRule = (_, p) => (p[0] === "talks" && p[1] && /^[A-Za-z0-9_]+$/.test(p[1]) ? `https://www.ted.com/talks/${p[1]}` : null);

const twitchVideo = (id: string | null | undefined) => {
  const n = id?.replace(/^v/, "");
  return n && /^\d{5,14}$/.test(n) ? `https://www.twitch.tv/videos/${n}` : null;
};
const twitchClip = (slug: string | null | undefined) =>
  slug && /^[A-Za-z0-9_-]{4,100}$/.test(slug) ? `https://clips.twitch.tv/${slug}` : null;

const PAGES: Record<string, PageRule> = {
  "youtube.com": youtubeEmbed,
  "www.youtube.com": youtubeEmbed,
  "m.youtube.com": youtubeEmbed,
  "www.youtube-nocookie.com": (_, p) => (p[0] === "embed" ? youtubeEmbed(new URL(`https://www.youtube.com/${p.join("/")}`), p) : null),
  "vimeo.com": (_, p) => {
    if (p[0] === "channels") return vimeo(p[2], null);
    if (p[0] === "groups" && p[2] === "videos") return vimeo(p[3], null);
    return p.length <= 2 ? vimeo(p[0], p[1]) : null;
  },
  "player.vimeo.com": (u, p) => (p[0] === "video" ? vimeo(p[1], u.searchParams.get("h")) : null),
  "www.dailymotion.com": (_, p) => (p[0] === "video" ? dailymotion(p[1]) : p[0] === "embed" && p[1] === "video" ? dailymotion(p[2]) : null),
  "geo.dailymotion.com": (u) => dailymotion(u.searchParams.get("video")),
  "www.ted.com": ted,
  "embed.ted.com": ted,
  "archive.org": (_, p) => ((p[0] === "details" || p[0] === "embed") && p[1] ? `https://archive.org/details/${p[1]}` : null),
  "www.twitch.tv": (_, p) => (p[0] === "videos" ? twitchVideo(p[1]) : p[1] === "clip" ? twitchClip(p[2]) : null),
  "clips.twitch.tv": (u, p) => twitchClip(p[0] === "embed" ? u.searchParams.get("clip") : p[0]),
  "player.twitch.tv": (u) => twitchVideo(u.searchParams.get("video")),
};

/** Dailymotion's own pages play the video in a frame whose address does not name it: that
 * frame takes it from the tab's address, and only from a dailymotion.com video page. */
export const isUnnamedPlayer = (href: string) => /^https:\/\/geo\.dailymotion\.com\//.test(href) && videoPageUrl(href) === null;

export const unnamedPlayerVideo = (tabHref: string) => (/^https:\/\/www\.dailymotion\.com\//.test(tabHref) ? videoPageUrl(tabHref) : null);

/** True when `href` is on one of the listed streaming sites with canonical page rules. */
export function isListedVideoHost(href: string): boolean {
  try {
    const u = new URL(href);
    return (u.protocol === "https:" || u.protocol === "http:") && Object.hasOwn(PAGES, u.hostname.toLowerCase());
  } catch {
    return false;
  }
}

function cleanHttpUrl(raw: string | null | undefined): string | null {
  if (!raw || raw.length > 2048) return null;
  try {
    const u = new URL(raw);
    return (u.protocol === "https:" || u.protocol === "http:") && u.username === "" && u.password === "" ? u.href : null;
  } catch {
    return null;
  }
}

/** The address to send for the video on this page (or in this embedded player), or null
 * when the page is not a single video on one of the listed sites. */
export function videoPageUrl(href: string): string | null {
  let u: URL;
  try {
    u = new URL(href);
  } catch {
    return null;
  }
  if (u.protocol !== "https:") return null;
  const host = u.hostname.toLowerCase();
  const rule = Object.hasOwn(PAGES, host) ? PAGES[host] : undefined;
  return rule ? rule(u, u.pathname.split("/").filter(Boolean)) : null;
}

/**
 * The address to send for a visible `<video>` element. Listed sites keep their canonical
 * page rules; any other `http(s)` site uses the video's own `http(s)` media link when it
 * has one, else the page address when the element has an active/non-HTTP source (such as
 * `blob:` from MSE/HLS).
 */
export function resolvedVideoUrl(pageHref: string, mediaSrc?: string | null, active = false): string | null {
  if (isListedVideoHost(pageHref)) return videoPageUrl(pageHref);
  const page = cleanHttpUrl(pageHref);
  if (!page) return null;
  const direct = cleanHttpUrl(mediaSrc);
  if (direct) return direct;
  return active ? page : null;
}

// ---- X (x.com, twitter.com) ------------------------------------------------------------

/** Hosts where the image button is built in (no opt-in needed). */
export const X_HOSTS = ["x.com", "twitter.com"];

/**
 * The largest version of an image on X's image server, from the address the page shows.
 * Observed address forms:
 * - `https://pbs.twimg.com/media/<id>?format=jpg&name=small` (also `medium`, `large`,
 *   `900x900`, `360x360`, …): `name=orig` is the original upload.
 * - Older `https://pbs.twimg.com/media/<id>.jpg` and `…/<id>.jpg:large`: the same original
 *   as `?format=jpg&name=orig`.
 * - Video previews (`ext_tw_video_thumb`, `amplify_video_thumb`, `tweet_video_thumb`) take
 *   the same `name` parameter.
 * - Profile pictures: `…/profile_images/<n>/<file>_normal.jpg` (also `_bigger`, `_mini`,
 *   `_200x200`, `_400x400`); without the suffix it is the uploaded size.
 * Anything else is returned unchanged.
 */
export function xLargestImage(src: string): string {
  let u: URL;
  try {
    u = new URL(src);
  } catch {
    return src;
  }
  if (u.hostname !== "pbs.twimg.com") return src;
  const path = u.pathname;
  if (path.startsWith("/profile_images/")) {
    u.pathname = path.replace(/_(normal|bigger|mini|reasonably_small|\d+x\d+)(\.[A-Za-z0-9]+)$/, "$2");
    return u.toString();
  }
  const media = /^\/(media|ext_tw_video_thumb|amplify_video_thumb|tweet_video_thumb)\//.test(path);
  if (!media) return src;
  // Old form: extension (and maybe ":size") in the path.
  const old = path.match(/^(.*\/[^/.:]+)\.([A-Za-z0-9]+)(?::[a-z0-9]+)?$/);
  if (old) {
    u.pathname = old[1];
    u.search = "";
    u.searchParams.set("format", old[2].toLowerCase());
    u.searchParams.set("name", "orig");
    return u.toString();
  }
  if (u.searchParams.has("format") || u.searchParams.has("name")) {
    u.searchParams.set("name", "orig");
    return u.toString();
  }
  return src;
}
