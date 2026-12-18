// What the self-test (mod.rs) reads and presses in the app's own page. Put into the page by the
// DEV build only, with `eval`; every function answers at once, Rust does the waiting.
window.__ksSelftest ??= (() => {
  // Asked too early (Rust asks again), or the test failed before anything was drawn.
  if (!document.body) throw new Error("the page has not loaded yet");
  // The web view stops animations while its window is covered, and a dialog leaves only when its
  // closing animation has ended: without this it would stay for as long as the test is behind.
  const still = document.createElement("style");
  still.textContent = "*, *::before, *::after { animation: none !important; transition: none !important; }";
  document.head.append(still);
  // What the window did, for a drop-down that closed by itself: Radix closes an open Select when
  // the window loses the focus or changes size (DM-031). Read and emptied by `events()`.
  const log = [];
  const note = (what) => log.push(`${Math.round(performance.now())} ms ${what}`);
  for (const type of ["blur", "focus", "resize"]) window.addEventListener(type, () => note(type === "resize" ? `resize ${innerWidth}x${innerHeight}` : type));
  document.addEventListener?.("visibilitychange", () => note(`visibility ${document.visibilityState}`));
  if (typeof MutationObserver === "function") {
    new MutationObserver((changes) => {
      for (const c of changes) if (c.target.getAttribute("role") === "combobox") note(`${c.target.id || "list"} ${c.target.getAttribute("data-state")}`);
    }).observe(document.body, { subtree: true, attributes: true, attributeFilter: ["data-state"] });
  }
  const one = (selector) => {
    const e = document.querySelector(selector);
    if (!e) throw new Error(`nothing on the page matches ${selector}`);
    return e;
  };
  /** Drawn, and not behind an open dialog (Radix hides the rest of the page from screen readers). */
  const shown = (e) => {
    const r = e.getBoundingClientRect();
    return r.width > 1 && r.height > 1 && getComputedStyle(e).visibility === "visible" && !e.closest("[aria-hidden=true]");
  };
  /** Every text on the page with the element that holds it. */
  const textNodes = () => {
    const found = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const text = walker.currentNode.data.trim();
      const parent = walker.currentNode.parentElement;
      if (text && shown(parent)) found.push({ text, parent, node: walker.currentNode });
    }
    return found;
  };
  const rgb = (color) => {
    // Any CSS colour (the palette is in oklch) as numbers, through a canvas pixel.
    const c = Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d");
    c.fillStyle = color;
    c.fillRect(0, 0, 1, 1);
    return [...c.getImageData(0, 0, 1, 1).data];
  };
  const luminance = (color) => {
    const [r, g, b] = rgb(color).map((v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const inWindow = (e) => {
    const r = e.getBoundingClientRect();
    return r.left >= -1 && r.top >= -1 && r.right <= innerWidth + 1 && r.bottom <= innerHeight + 1;
  };

  return {
    has: (selector) => document.querySelector(selector) !== null,
    count: (selector) => document.querySelectorAll(selector).length,
    text: (selector) => one(selector).textContent.trim(),
    value: (selector) => one(selector).value,
    disabled: (selector) => one(selector).disabled,
    click: (selector) => (one(selector).click(), true),
    /** Presses the item of an open list that reads `text`. */
    pick: (text) => {
      const option = [...document.querySelectorAll("[role=option]")].find((o) => o.textContent.trim() === text);
      if (!option) throw new Error(`no choice reads ${text}`);
      option.click();
      return true;
    },
    /** Whether the drop-down `selector` says it is open. */
    expanded: (selector) => one(selector).getAttribute("aria-expanded") === "true",
    /** What the window did since the last call (blur, focus, resize, a drop-down opening or closing). */
    events: () => log.splice(0),
    /** Types into a field the way React notices. */
    type: (selector, value) => {
      const e = one(selector);
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(e, value);
      e.dispatchEvent(new Event("input", { bubbles: true }));
      return true;
    },
    /** A toolbar button by its icon, which is the same in every language. */
    toolbar: (icon) => {
      const button = one(`header[role=toolbar] svg.lucide-${icon}`).closest("button");
      if (button.disabled) return false;
      button.click();
      return true;
    },
    /** A toolbar button can be pressed now. */
    toolbarReady: (icon) => !one(`header[role=toolbar] svg.lucide-${icon}`).closest("button").disabled,
    texts: () => [
      ...textNodes().map((t) => t.text),
      ...[...document.querySelectorAll("[placeholder], [aria-label], [aria-description], [title]")]
        .filter(shown)
        .flatMap((e) => ["placeholder", "aria-label", "aria-description", "title"].map((a) => e.getAttribute(a)))
        .filter(Boolean),
    ],
    /** Texts cut off where no "…" shows it, and button labels that stick out of their button. */
    clipped: () => {
      const bad = [];
      for (const { text, parent, node } of textNodes()) {
        const style = getComputedStyle(parent);
        if (style.overflowX !== "visible" && style.textOverflow !== "ellipsis" && parent.scrollWidth > parent.clientWidth + 1) bad.push(`cut off: ${text}`);
        const button = parent.closest("button");
        if (!button) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        const t = range.getBoundingClientRect();
        const b = button.getBoundingClientRect();
        const ellipsis = style.textOverflow === "ellipsis" || parent.closest("[data-slot=select-value]");
        if (!ellipsis && (t.left < b.left - 1 || t.right > b.right + 1 || t.top < b.top - 1 || t.bottom > b.bottom + 1)) bad.push(`outside its button: ${text}`);
      }
      return bad;
    },
    /** What does not fit the window now: the toolbar, the list, or an open dialog. */
    misfits: () => {
      const bad = [];
      if (document.documentElement.scrollWidth > innerWidth + 1) bad.push(`the page scrolls sideways (${document.documentElement.scrollWidth} in ${innerWidth})`);
      const dialog = document.querySelector("[role=dialog], [role=alertdialog]");
      if (dialog) {
        if (!inWindow(dialog)) bad.push("the dialog leaves the window");
        if (dialog.scrollWidth > dialog.clientWidth + 1) bad.push("the dialog scrolls sideways");
        return bad;
      }
      for (const b of document.querySelectorAll("header[role=toolbar] button")) if (!inWindow(b)) bad.push(`toolbar button outside the window: ${b.textContent.trim()}`);
      const list = one("[role=grid]").parentElement;
      if (list.clientHeight < 100) bad.push(`the list is only ${list.clientHeight} px high`);
      if (list.scrollWidth > list.clientWidth + 1) bad.push("the list scrolls sideways");
      return bad;
    },
    /** The theme as drawn: the page's brightness (0 black, 1 white) and its text's contrast. */
    theme: () => {
      const page = getComputedStyle(one(".bg-background"));
      const [back, text] = [luminance(page.backgroundColor), luminance(page.color)];
      return { name: document.documentElement.getAttribute("data-theme"), brightness: back, contrast: (Math.max(back, text) + 0.05) / (Math.min(back, text) + 0.05) };
    },
    /** How far a running download's row says it is. */
    percent: (id) => Number(/(\d+)%/.exec(one(`#download-row-${id}`).textContent)?.[1] ?? 0),
    /** For a failure report. */
    describe: () => ({ size: [innerWidth, innerHeight], dialog: document.querySelector("[role=dialog], [role=alertdialog]") !== null, texts: textNodes().map((t) => t.text) }),
    html: () => document.documentElement.outerHTML,
  };
})();
