// Idle timer for the floating video button: keeps it visible while hovered, keyboard-focused,
// busy, or open-listed, and resets the countdown on pointer, keydown, and focusin events.

/** Without activity the button hides after this long. */
export const IDLE_MS = 3000;

export interface IdleTimers {
  setTimeout: (fn: () => void, ms: number) => ReturnType<typeof setTimeout>;
  clearTimeout: (id: ReturnType<typeof setTimeout>) => void;
}

export interface IdleOptions {
  delayMs?: number;
  timers?: IdleTimers;
  isBusy: () => boolean;
  hasFocus?: () => boolean;
  onHide: () => void;
}

export interface IdleController {
  /** Resets the idle timer; hides once idle unless hovered, focused, busy, or open-listed. */
  rest(): void;
  /** Cancels any pending idle timer. */
  cancel(): void;
  /** Updates pointer hover state. */
  setOver(on: boolean): void;
  /** Updates focus state (`focusin` / `focusout`) and resets the idle timer. */
  setFocused(on: boolean): void;
  /** Resets the idle timer when a key is pressed while the button is open. */
  onKeydown(): void;
}

/** Creates the idle-hide state machine for the floating Download video button. */
export function createIdle(options: IdleOptions): IdleController {
  const delayMs = options.delayMs ?? IDLE_MS;
  const timers: IdleTimers = options.timers ?? {
    setTimeout: (fn, ms) => setTimeout(fn, ms),
    clearTimeout: (id) => clearTimeout(id),
  };
  let over = false;
  let focused = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const stayVisible = () => over || focused || Boolean(options.hasFocus?.()) || options.isBusy();

  function cancel() {
    if (timer !== undefined) {
      timers.clearTimeout(timer);
      timer = undefined;
    }
  }

  function rest() {
    cancel();
    timer = timers.setTimeout(() => {
      timer = undefined;
      if (stayVisible()) rest();
      else options.onHide();
    }, delayMs);
  }

  return {
    rest,
    cancel,
    setOver(on) {
      over = on;
    },
    setFocused(on) {
      focused = on;
      rest();
    },
    onKeydown() {
      rest();
    },
  };
}
