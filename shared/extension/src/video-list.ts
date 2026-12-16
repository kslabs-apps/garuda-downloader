// The qualities list under the video button (specs/plan-video-quality.md, Q1): what is in
// it, apart from the page, so it can be tested.

/** The app's answer to `video-lookup` (src-tauri/src/handoff.rs, `VideoChoices`). */
export interface VideoChoices {
  title: string;
  /** The height "best available" gives, and its estimated size. */
  best?: number | null;
  bestSize?: number | null;
  /** Highest first. */
  qualities: { height: number; width?: number | null; size?: number | null }[];
}

export interface Entry {
  /** 0 is the best available. */
  height: number;
  text: string;
}

export interface Words {
  best: string;
  sized: (quality: string, size: string) => string;
  noSize: (quality: string) => string;
}

/** Best available first, then each height the site offers. */
export function entries(
  v: VideoChoices,
  words: Words,
  label: (q: VideoChoices["qualities"][number]) => string,
  bytes: (n: number) => string,
): Entry[] {
  const line = (name: string, size: number | null | undefined) => (size ? words.sized(name, bytes(size)) : words.noSize(name));
  const top = v.qualities.find((q) => q.height === v.best);
  const best = top ? `${words.best} · ${label(top)}` : words.best;
  return [
    { height: 0, text: line(best, v.bestSize) },
    ...v.qualities.map((q) => ({ height: q.height, text: line(label(q), q.size) })),
  ];
}

/**
 * The entry an arrow, Home or End key moves to; null for any other key (Space and Enter included,
 * so a key meant for the video never picks an entry). `at` is the focused entry, or -1 when the
 * focus is not on an entry: the list opens that way, so a key pressed right after opening it
 * (to play or pause the video, say) starts no download.
 */
export function moveTo(key: string, at: number, count: number): number | null {
  if (count === 0) return null;
  if (key === "ArrowDown") return (at + 1) % count;
  if (key === "ArrowUp") return at < 0 ? count - 1 : (at - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}
