// The video button on free streaming sites (specs/plan-video-button.md): on the playing
// video's top-right corner, also in full screen. A click lists the video's qualities
// (specs/plan-video-quality.md); picking one opens the app's Add dialog filled in. Button
// and list live in a closed shadow root, react only to the user's own clicks and keys, and
// do nothing between events: no polling.

import { formatBytes } from "ks-utility";
import { distinct, offeredLabel } from "../../src/features/downloads/quality";
import { type Reply, replyText } from "./messages";
import { isListedVideoHost, isUnnamedPlayer, resolvedVideoUrl, videoPageUrl } from "./site-rules";
import { type VideoChoices, entries, moveTo } from "./video-list";
import { createIdle } from "./video-idle";
import { corner, mainVideo } from "./video-place";

const TAG = "ks-video-button";

const STYLE = `
  :host { all: initial; position: fixed; z-index: 2147483647; display: flex; flex-direction: column;
    align-items: flex-end; gap: 6px; font: 600 13px/1 system-ui, -apple-system, "Segoe UI", sans-serif; }
  :host(:not(:popover-open)) { display: none; }
  button { font: inherit; color: #fff; border: 0; cursor: pointer; }
  .main { background: #1d4ed8; border-radius: 999px; padding: 8px 14px; box-shadow: 0 2px 8px rgb(0 0 0 / .35);
    display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .main:hover { background: #1e40af; }
  .main[data-state="busy"] { opacity: .8; cursor: progress; }
  .main[data-state="error"] { background: #b91c1c; }
  button:focus-visible { outline: 3px solid #93c5fd; outline-offset: 1px; }
  .list { box-sizing: border-box; width: max-content; min-width: 220px; max-width: 320px; max-height: min(360px, 60vh);
    overflow-y: auto; background: #111827; color: #fff; border: 1px solid #374151; border-radius: 10px; padding: 6px;
    box-shadow: 0 8px 24px rgb(0 0 0 / .45); display: flex; flex-direction: column; line-height: 1.35; }
  .list[hidden] { display: none; }
  .title { padding: 6px 10px 8px; border-bottom: 1px solid #374151; margin-bottom: 4px; overflow: hidden;
    white-space: nowrap; text-overflow: ellipsis; max-width: 298px; }
  .note { padding: 6px 10px; font-weight: 400; }
  .item { background: none; text-align: left; border-radius: 6px; padding: 7px 10px; font-weight: 400; flex: none; }
  .item:hover, .item:focus-visible { background: #1d4ed8; }
  .item:focus-visible { outline-offset: -3px; }
  @media (prefers-reduced-motion: no-preference) { .main { transition: background .12s; } }
`;

/** The download arrow, built element by element: some pages forbid setting markup. */
function arrow(): SVGElement {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  const path = document.createElementNS(ns, "path");
  const attrs = { width: "14", height: "14", viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": "2.5", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" };
  for (const [k, v] of Object.entries(attrs)) svg.setAttribute(k, v);
  path.setAttribute("d", "M12 4v12M6 11l6 6 6-6M5 20h14");
  svg.append(path);
  return svg;
}

function start() {
  // A copy left by an earlier load of the extension is removed; it notices and stops.
  for (const old of document.querySelectorAll(`${TAG}, ks-download-button`)) old.remove();

  // Read at the start: after the extension is reloaded, this copy can no longer ask.
  const text = (key: string) => chrome.i18n.getMessage(key);
  const label = text("videoDownload");
  const sending = text("sending");
  const reload = text("err_reload");
  const finding = text("videoFinding");
  const opened = text("videoOpened");
  const openApp = text("videoOpenApp");
  const listName = text("videoQualities");
  const bestWord = text("videoBest");
  // The two sentences with places in them, read once with markers to fill in later.
  const sized = chrome.i18n.getMessage("videoSized", ["\u0001", "\u0002"]);
  const noSize = chrome.i18n.getMessage("videoNoSize", ["\u0001"]);
  const words = {
    best: bestWord,
    sized: (quality: string, size: string) => sized.replace("\u0001", () => quality).replace("\u0002", () => size),
    noSize: (quality: string) => noSize.replace("\u0001", () => quality),
  };
  const language = chrome.i18n.getUILanguage();
  const bytes = (n: number) => formatBytes(n, { locale: language.startsWith("hi") ? "hi" : "en", unknown: "" });

  const host = document.createElement(TAG);
  host.setAttribute("popover", "manual"); // the top layer: drawn over a full-screen video too
  const root = host.attachShadow({ mode: "closed" });
  const style = document.createElement("style");
  style.textContent = STYLE;
  const main = document.createElement("button");
  main.type = "button";
  main.className = "main";
  const say = (words: string) => {
    main.replaceChildren(arrow(), document.createTextNode(words));
  };
  say(label);
  main.setAttribute("aria-haspopup", "menu");
  const list = document.createElement("div");
  list.className = "list";
  list.hidden = true;
  root.append(style, main, list);
  document.documentElement.append(host);

  let enabled = false;
  let video: HTMLVideoElement | null = null;
  let again: ReturnType<typeof setTimeout> | undefined;
  /** The address the open list is about; null while it is closed. */
  let listed: string | null = null;
  /** Counts list openings, so a late answer for a closed list is dropped. */
  let asking = 0;

  // A player frame that does not name its video asks which one the tab is showing.
  let tabVideo: string | null = null;
  const mediaSrcOf = (v: HTMLVideoElement) => v.currentSrc || v.src || v.querySelector<HTMLSourceElement>("source[src]")?.src || "";
  const videoUrlFor = (v: HTMLVideoElement | null): string | null => {
    const canonical = videoPageUrl(location.href) ?? tabVideo;
    if (canonical) return canonical;
    if (!v || isListedVideoHost(location.href) || isUnnamedPlayer(location.href)) return null;
    const src = mediaSrcOf(v);
    return resolvedVideoUrl(location.href, src, Boolean(src) || !v.paused || v.readyState > 0);
  };
  function ask() {
    if (!isUnnamedPlayer(location.href)) return;
    chrome.runtime.sendMessage<{ url: string | null }>({ type: "tabVideo" }).then(
      (r) => {
        if (r.url === tabVideo) return;
        tabVideo = r.url;
        show();
      },
      () => {},
    );
  }

  const open = () => host.isConnected && host.matches(":popover-open");

  // Some players keep their video inside a component's shadow tree (the Internet Archive).
  // Such a tree is noticed when the pointer or the user's click passes through it.
  const trees = new Set<ShadowRoot>();
  const playing = (e: Event) => {
    if (!(e.target instanceof HTMLVideoElement)) return;
    ask();
    show();
  };
  function notice(e: Event) {
    for (const node of e.composedPath()) {
      if (!(node instanceof ShadowRoot) || node === root || trees.has(node)) continue;
      trees.add(node);
      node.addEventListener("playing", playing, true);
    }
  }
  const videos = () => [document, ...trees].flatMap((tree) => [...tree.querySelectorAll("video")]);

  function find(): HTMLVideoElement | null {
    const all = videos().filter((v) => v.isConnected && (v.checkVisibility?.({ visibilityProperty: true }) ?? true));
    const i = mainVideo(all.map((v) => v.getBoundingClientRect()), { width: innerWidth, height: innerHeight });
    return all[i] ?? null;
  }

  function place() {
    if (!open() || !video) return;
    const at = corner(video.getBoundingClientRect(), { width: host.offsetWidth, height: host.offsetHeight }, { width: innerWidth, height: innerHeight });
    host.style.left = `${at.left}px`;
    host.style.top = `${at.top}px`;
  }

  function close() {
    asking++;
    listed = null;
    list.hidden = true;
    list.replaceChildren();
    main.setAttribute("aria-expanded", "false");
    place();
  }

  function hide() {
    idle.cancel();
    if (listed !== null) close();
    if (open()) host.hidePopover();
  }

  const hasMatch = (el: Element, selector: string) => {
    try {
      return el.matches(selector);
    } catch {
      return false;
    }
  };
  const idle = createIdle({
    isBusy: () => Boolean(main.dataset.state) || listed !== null,
    hasFocus: () =>
      root.activeElement !== null ||
      hasMatch(host, ":focus") ||
      hasMatch(host, ":focus-within") ||
      hasMatch(main, ":focus") ||
      hasMatch(main, ":focus-visible"),
    onHide: hide,
  });

  /** Shows the button on the page's video, or hides it when there is none to download. */
  function show() {
    if (!host.isConnected) return;
    const found = enabled ? find() : null;
    const url = videoUrlFor(found);
    video = found && url ? found : null;
    if (!video) return hide();
    if (!open()) host.showPopover();
    place();
    idle.rest();
  }

  /** After the page changed: keep the shown button on the right video. */
  function check() {
    if (!open()) return;
    if (!video?.isConnected || video.getBoundingClientRect().width === 0) video = find();
    const url = videoUrlFor(video);
    if (!video || !url) return hide();
    // Another video: the list was about the one before.
    if (listed !== null && url !== listed) close();
    place();
  }

  const row = (kind: "title" | "note", words: string) => {
    const el = document.createElement("div");
    el.className = kind;
    el.textContent = words;
    if (kind === "title") el.title = words;
    return el;
  };

  function item(words: string, pick: () => void) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "item";
    b.setAttribute("role", "menuitem");
    b.textContent = words;
    b.addEventListener("click", (e) => {
      if (e.isTrusted) pick();
    });
    return b;
  }

  /**
   * Puts these in the list. The focus stays on the button, not on a choice: a key pressed after
   * opening the list (Space or Enter, to play or pause the video) would otherwise pick the first
   * choice and start a download nobody clicked (DM-005). An arrow key moves into the list.
   */
  function fill(...rows: HTMLElement[]) {
    const inside = list.contains(root.activeElement);
    list.replaceChildren(...rows);
    list.hidden = false;
    if (inside) main.focus({ preventScroll: true }); // the choice that had the focus is gone
    place();
    idle.rest();
  }

  /** Why there is nothing to pick; the app's own window is still one click away. */
  function sorry(url: string, r: Reply | null) {
    const note = row("note", r ? replyText(r) : reload);
    note.setAttribute("role", "alert");
    if (r) fill(note, item(openApp, () => send(url)));
    else fill(note);
  }

  function request(message: object): Promise<Reply | null> {
    try {
      return chrome.runtime.sendMessage<Reply>(message).then((r) => r, () => null);
    } catch {
      return Promise.resolve(null); // the extension was reloaded: this page has to be reloaded too
    }
  }

  function openList(url: string) {
    listed = url;
    const mine = ++asking;
    main.setAttribute("aria-expanded", "true");
    list.setAttribute("role", "menu");
    list.setAttribute("aria-label", listName);
    fill(row("note", finding));
    void request({ type: "lookup", url }).then((r) => {
      if (mine !== asking) return;
      const video: VideoChoices | undefined = r?.ok ? r.video : undefined;
      // An app too old to answer the question says nothing about a video.
      if (!video) return sorry(url, r?.ok ? { ok: false, code: "bad_request" } : r);
      fill(row("title", video.title), ...entries({ ...video, qualities: distinct(video.qualities) }, words, offeredLabel, bytes).map((q) => item(q.text, () => send(url, q.height))));
    });
  }

  /** Asks the app to open its Add dialog for this video, at the picked quality. */
  function send(url: string, height?: number) {
    close();
    main.dataset.state = "busy";
    say(sending);
    void request({ type: "send", kind: "video", url, ...(height === undefined ? {} : { height }) }).then((r) => {
      if (r?.ok) {
        main.dataset.state = "done";
        say(opened);
        setTimeout(() => {
          delete main.dataset.state;
          say(label);
          place();
        }, 2000);
        place();
        return;
      }
      delete main.dataset.state;
      say(label);
      listed = url;
      main.setAttribute("aria-expanded", "true");
      sorry(url, r);
    });
  }

  main.addEventListener("click", (e) => {
    if (!e.isTrusted || main.dataset.state === "busy") return;
    if (listed !== null) return close();
    const url = videoUrlFor(video ?? find());
    if (url) openList(url);
  });
  host.addEventListener("keydown", (e) => {
    if (!e.isTrusted || listed === null) return;
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      main.focus({ preventScroll: true });
      return;
    }
    const items = [...list.querySelectorAll("button")];
    const at = items.indexOf(root.activeElement as HTMLButtonElement);
    const to = moveTo(e.key, at, items.length);
    if (to === null) return;
    e.preventDefault();
    items[to].focus();
  });
  // A click anywhere else closes the list (also one that goes to another frame).
  document.addEventListener(
    "pointerdown",
    (e) => {
      if (listed !== null && !e.composedPath().includes(host)) close();
    },
    true,
  );
  addEventListener("blur", () => {
    if (listed !== null) close();
  });
  // Nothing done on the button reaches the page (a click or a key must not pause the video).
  for (const ev of ["click", "dblclick", "mousedown", "mouseup", "pointerdown", "pointerup", "keydown", "keyup", "wheel"]) {
    host.addEventListener(ev, (e) => e.stopPropagation());
  }
  host.addEventListener("pointerenter", () => idle.setOver(true));
  host.addEventListener("pointerleave", () => idle.setOver(false));
  host.addEventListener("focusin", () => idle.setFocused(true));
  host.addEventListener("focusout", () => idle.setFocused(false));

  // Media events do not bubble: caught on the way down.
  document.addEventListener("playing", playing, true);
  document.addEventListener("pointerdown", notice, true);
  document.addEventListener(
    "keydown",
    (e) => {
      if (!enabled) return;
      if (open()) {
        idle.onKeydown();
        return;
      }
      if (e.key === "Tab" || videos().some((v) => !v.paused)) show();
    },
    { capture: true, passive: true },
  );
  let moved = 0;
  document.addEventListener(
    "pointermove",
    (e) => {
      if (!enabled || e.timeStamp - moved < 150) return;
      moved = e.timeStamp;
      notice(e);
      if (open()) {
        idle.rest();
        check();
        return;
      }
      ask();
      const v = find();
      const b = v?.getBoundingClientRect();
      if (b && e.clientX >= b.left && e.clientX <= b.right && e.clientY >= b.top && e.clientY <= b.bottom) show();
    },
    { capture: true, passive: true },
  );
  document.addEventListener("scroll", place, { capture: true, passive: true });
  addEventListener("resize", place);
  // Shown again, so that it is above the element that has just gone full screen.
  document.addEventListener("fullscreenchange", () => {
    if (!open()) return;
    host.hidePopover();
    host.showPopover();
    setTimeout(show, 200);
  });
  // Single-page sites change the video without a page load.
  document.addEventListener("yt-navigate-finish", () => {
    hide();
    setTimeout(show, 500);
  });
  addEventListener("popstate", check);
  // At most twice a second, however busy the page is, and nothing while the button is away.
  new MutationObserver(() => {
    if (again !== undefined || !open()) return;
    again = setTimeout(() => {
      again = undefined;
      check();
    }, 500);
  }).observe(document.documentElement, { childList: true, subtree: true });

  /** A video that was already playing when this script arrived. */
  const already = () => videos().some((v) => !v.paused) && show();
  void chrome.storage.local.get("videoButton").then(({ videoButton }) => {
    enabled = videoButton !== false;
    ask();
    already();
  });
  chrome.storage.onChanged.addListener((changes, area) => {
    if (area !== "local" || !changes.videoButton) return;
    enabled = changes.videoButton.newValue !== false;
    if (enabled) already();
    else hide();
  });
}

start();
