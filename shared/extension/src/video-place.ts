// Where the video button goes: which of the page's videos it belongs to, and its corner.

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** Smaller videos (previews, thumbnails) get no button. */
export const MIN_WIDTH = 200;
export const MIN_HEIGHT = 120;
const GAP = 12;

/** The index of the video showing the largest area inside the window, or -1. */
export function mainVideo(boxes: Box[], view: { width: number; height: number }): number {
  let best = -1;
  let most = 0;
  boxes.forEach((b, i) => {
    if (b.width < MIN_WIDTH || b.height < MIN_HEIGHT) return;
    const w = Math.min(b.left + b.width, view.width) - Math.max(b.left, 0);
    const h = Math.min(b.top + b.height, view.height) - Math.max(b.top, 0);
    if (w > 0 && h > 0 && w * h > most) {
      most = w * h;
      best = i;
    }
  });
  return best;
}

/** The button's top-left corner: at the video's top-right corner, kept inside the window. */
export function corner(video: Box, button: { width: number; height: number }, view: { width: number; height: number }) {
  const within = (n: number, max: number) => Math.round(Math.min(Math.max(n, 0), Math.max(max, 0)));
  return {
    left: within(video.left + video.width - button.width - GAP, view.width - button.width),
    top: within(video.top + GAP, view.height - button.height),
  };
}
