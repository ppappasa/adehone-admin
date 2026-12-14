import { useCallback, useEffect, useRef, useState } from "react";
import type { FocusEvent, KeyboardEvent } from "react";

export const RAIL_FOLDED_STORAGE_KEY = "console:rail-folded";

/** How long the pointer rests on the strip before the rail floats open, and before it folds back. */
const OPEN_DELAY_MS = 120;
const CLOSE_DELAY_MS = 250;
/** The width transition of a floating rail, the same as the page column's when the rail folds. */
export const RAIL_TRANSITION_MS = 160;

function readFolded(): boolean {
  try {
    return window.localStorage.getItem(RAIL_FOLDED_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

function writeFolded(folded: boolean): void {
  try {
    if (folded) window.localStorage.setItem(RAIL_FOLDED_STORAGE_KEY, "1");
    else window.localStorage.removeItem(RAIL_FOLDED_STORAGE_KEY);
  } catch {
    // Ignore storage quota or restricted environment errors.
  }
}

/**
 * The console rail's fold (issue #63): whether the administrator folded it to a strip, remembered
 * in the browser, and whether the folded rail is floating open over the page right now.
 *
 * The pointer opens the float after a short rest and closes it after a short grace so a stray
 * pass over the strip does not flash it. Keyboard focus inside the rail opens it at once, and
 * leaving it, or Escape, closes it.
 */
export function useRailFold() {
  const [folded, setFoldedState] = useState<boolean>(readFolded);
  /** Whether the folded rail is meant to be open: its width grows or shrinks toward this. */
  const [floating, setFloating] = useState(false);
  /** Whether the full rail is drawn: from the start of opening until the closing has finished. */
  const [shown, setShown] = useState(false);
  const timer = useRef<number | null>(null);
  const hideTimer = useRef<number | null>(null);

  const cancel = useCallback(() => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
  }, []);

  const apply = useCallback((open: boolean) => {
    if (hideTimer.current !== null) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
    setFloating(open);
    if (open) {
      setShown(true);
    } else {
      // The content stays until the width has finished folding back.
      hideTimer.current = window.setTimeout(() => {
        hideTimer.current = null;
        setShown(false);
      }, RAIL_TRANSITION_MS);
    }
  }, []);

  const later = useCallback(
    (open: boolean, delay: number) => {
      cancel();
      timer.current = window.setTimeout(() => {
        timer.current = null;
        apply(open);
      }, delay);
    },
    [cancel, apply]
  );

  useEffect(
    () => () => {
      cancel();
      if (hideTimer.current !== null) window.clearTimeout(hideTimer.current);
    },
    [cancel]
  );

  /** Folds or unfolds the rail for good (until the administrator changes it again). */
  const setFolded = useCallback(
    (next: boolean) => {
      cancel();
      apply(false);
      setShown(false);
      setFoldedState(next);
      writeFolded(next);
    },
    [cancel, apply]
  );

  /** Puts a floating rail away, without changing the remembered fold. */
  const close = useCallback(() => {
    cancel();
    apply(false);
  }, [cancel, apply]);

  const open = useCallback(() => {
    cancel();
    apply(true);
  }, [cancel, apply]);

  const handlers = {
    onMouseEnter: () => later(true, OPEN_DELAY_MS),
    onMouseLeave: () => later(false, CLOSE_DELAY_MS),
    onFocus: () => open(),
    onBlur: (e: FocusEvent<HTMLElement>) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) close();
    },
    onKeyDown: (e: KeyboardEvent<HTMLElement>) => {
      if (e.key === "Escape") close();
    },
  };

  return { folded, floating, shown, setFolded, open, close, handlers };
}
