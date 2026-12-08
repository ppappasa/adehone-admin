import { useCallback, useEffect, useReducer, useRef, useState } from "react";
import type { HTMLAttributes, KeyboardEvent, PointerEvent } from "react";

export interface ResizableWidthOptions {
  storageKey: string;
  defaultWidth: number;
  minWidth: number;
  maxWidth: number;
  /** A tighter upper bound from the current layout, read on every render and window resize. */
  layoutMax?: () => number | undefined;
  /** The side the pane grows toward as the handle moves that way. */
  growsToward: "left" | "right";
  /**
   * Whether a reset stores the default. When false the stored width is cleared, so the pane
   * follows a default that changes with the window (the rail's breakpoint widths).
   */
  persistReset?: boolean;
}

function readStoredWidth(storageKey: string): number | null {
  try {
    const raw = window.localStorage.getItem(storageKey);
    if (!raw) return null;
    const parsed = Number(raw);
    return Number.isFinite(parsed) ? Math.round(parsed) : null;
  } catch {
    return null;
  }
}

function writeStoredWidth(storageKey: string, width: number | null): void {
  try {
    if (width === null) window.localStorage.removeItem(storageKey);
    else window.localStorage.setItem(storageKey, String(width));
  } catch {
    // Ignore storage quota or restricted environment errors.
  }
}

/**
 * Width of a pane resized with a separator: mouse drag, arrow keys (Shift for larger steps),
 * Home or double-click to reset. The width is kept per browser.
 */
export function useResizableWidth({
  storageKey,
  defaultWidth,
  minWidth,
  maxWidth,
  layoutMax,
  growsToward,
  persistReset = true,
}: ResizableWidthOptions) {
  // null follows the default.
  const [custom, setCustom] = useState<number | null>(() => readStoredWidth(storageKey));
  const [isDragging, setIsDragging] = useState(false);
  // Layout bounds come from the DOM and the window, so re-render when they may have changed.
  const [, relayout] = useReducer((n: number) => n + 1, 0);

  useEffect(() => {
    relayout();
    window.addEventListener("resize", relayout);
    return () => window.removeEventListener("resize", relayout);
  }, []);

  const clamp = useCallback(
    (candidate: number): number => {
      const fromLayout = layoutMax?.();
      const upper = Math.max(
        minWidth,
        fromLayout === undefined ? maxWidth : Math.min(maxWidth, Math.floor(fromLayout))
      );
      return Math.min(upper, Math.max(minWidth, Math.round(candidate)));
    },
    [layoutMax, maxWidth, minWidth]
  );

  const width = clamp(custom ?? defaultWidth);

  const commit = (next: number) => {
    const clamped = clamp(next);
    setCustom(clamped);
    writeStoredWidth(storageKey, clamped);
  };

  const reset = () => {
    if (persistReset) {
      commit(defaultWidth);
    } else {
      setCustom(null);
      writeStoredWidth(storageKey, null);
    }
  };

  useEffect(() => {
    if (!isDragging) return;
    const prevUserSelect = document.body.style.userSelect;
    const prevCursor = document.body.style.cursor;
    document.body.style.userSelect = "none";
    document.body.style.cursor = "col-resize";
    return () => {
      document.body.style.userSelect = prevUserSelect;
      document.body.style.cursor = prevCursor;
    };
  }, [isDragging]);

  const drag = useRef<{ startX: number; startWidth: number } | null>(null);
  const sign = growsToward === "left" ? -1 : 1;
  const dragged = (clientX: number) =>
    drag.current ? drag.current.startWidth + sign * (clientX - drag.current.startX) : width;

  const separatorProps: HTMLAttributes<HTMLDivElement> & {
    "aria-valuemin": number;
    "aria-valuemax": number;
    "aria-valuenow": number;
  } = {
    role: "separator",
    "aria-orientation": "vertical",
    "aria-valuemin": minWidth,
    "aria-valuemax": maxWidth,
    "aria-valuenow": width,
    tabIndex: 0,
    onPointerDown: (e: PointerEvent<HTMLDivElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      e.currentTarget.setPointerCapture?.(e.pointerId);
      drag.current = { startX: e.clientX, startWidth: width };
      setIsDragging(true);
    },
    onPointerMove: (e: PointerEvent<HTMLDivElement>) => {
      if (!drag.current) return;
      setCustom(clamp(dragged(e.clientX)));
    },
    onPointerUp: (e: PointerEvent<HTMLDivElement>) => finish(e.clientX),
    onPointerCancel: (e: PointerEvent<HTMLDivElement>) => finish(e.clientX),
    onDoubleClick: () => reset(),
    onKeyDown: (e: KeyboardEvent<HTMLDivElement>) => {
      const step = e.shiftKey ? 32 : 16;
      const grow = growsToward === "left" ? "ArrowLeft" : "ArrowRight";
      const shrink = growsToward === "left" ? "ArrowRight" : "ArrowLeft";
      if (e.key === grow) {
        e.preventDefault();
        commit(width + step);
      } else if (e.key === shrink) {
        e.preventDefault();
        commit(width - step);
      } else if (e.key === "Home") {
        e.preventDefault();
        reset();
      }
    },
  };

  function finish(clientX: number) {
    if (!drag.current) return;
    const next = dragged(clientX);
    drag.current = null;
    setIsDragging(false);
    commit(next);
  }

  return { width, isDragging, separatorProps };
}
