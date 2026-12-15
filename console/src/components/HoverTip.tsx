import { useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";

export interface HoverTipProps {
  /** Off: the children are drawn as they are and no tip ever shows. */
  active: boolean;
  /** The words, asked for each time the tip opens so a time left is never stale. */
  text: () => string;
  /** The control; give it `aria-describedby` from the argument so a screen reader reads the tip. */
  children: (props: { "aria-describedby"?: string }) => ReactNode;
}

/** Space between the control and the bubble, which holds the tail, and the least distance kept
 * from the window edges. `TAIL` keeps the tail clear of the rounded corners. */
const GAP = 8;
const EDGE = 8;
const TAIL = 14;

/**
 * Explains why a control is switched off. The control stays focusable (the caller marks it
 * `aria-disabled` instead of `disabled`, which browsers do not send pointer events from), and the
 * tip opens above it on hover or keyboard focus and closes on leaving, on blur and on Escape.
 *
 * Drawn on the page's top layer at window coordinates, like `InfoTip`, so a scrolling pane never
 * cuts it; it opens below only when the window has no room above.
 */
export function HoverTip({ active, text, children }: HoverTipProps) {
  const [shown, setShown] = useState<string | null>(null);
  const [place, setPlace] = useState<{
    top: number;
    left: number;
    /** Where the tail sits across the bubble, so it points at the control even when clamped. */
    tail: number;
    below: boolean;
  } | null>(null);
  const anchor = useRef<HTMLSpanElement>(null);
  const tip = useRef<HTMLDivElement>(null);
  const id = useId();

  const open = () => {
    if (active) setShown(text());
  };
  const close = () => {
    setShown(null);
    setPlace(null);
  };

  useLayoutEffect(() => {
    if (shown === null || place || !anchor.current || !tip.current) return;
    const a = anchor.current.getBoundingClientRect();
    const b = tip.current.getBoundingClientRect();
    const above = a.top - GAP - b.height;
    const centered = a.left + a.width / 2 - b.width / 2;
    const left = Math.max(EDGE, Math.min(centered, window.innerWidth - b.width - EDGE));
    setPlace({
      top: above >= EDGE ? above : a.bottom + GAP,
      left,
      tail: Math.max(TAIL, Math.min(a.left + a.width / 2 - left, b.width - TAIL)),
      below: above < EDGE,
    });
  }, [shown, place]);

  // The control stopped being off while the tip was open.
  if (!active && shown !== null) close();

  return (
    <span
      ref={anchor}
      className="inline-flex"
      onMouseEnter={open}
      onMouseLeave={close}
      onFocus={open}
      onBlur={close}
      onKeyDown={(e) => {
        if (e.key === "Escape" && shown !== null) close();
      }}
    >
      {children({ "aria-describedby": shown !== null ? id : undefined })}
      {shown !== null &&
        createPortal(
          <div
            ref={tip}
            id={id}
            role="tooltip"
            style={place ? { top: place.top, left: place.left } : { top: 0, left: 0 }}
            className={`pointer-events-none fixed z-50 w-max max-w-[280px] rounded-[var(--radius-lg)] bg-[var(--tooltip-bg)] px-3.5 py-2.5 text-left text-[12px] leading-relaxed text-[var(--tooltip-fg)] shadow-[var(--shadow-popover)] ${
              place ? "" : "invisible"
            }`}
          >
            {shown}
            {place && (
              // The tail: a square turned 45 degrees, half hidden in the bubble, pointing at the control.
              <span
                data-testid="hover-tip-tail"
                aria-hidden="true"
                style={{ left: place.tail }}
                className={`absolute h-2 w-2 -translate-x-1/2 rotate-45 bg-[var(--tooltip-bg)] ${
                  place.below ? "-top-1" : "-bottom-1"
                }`}
              />
            )}
          </div>,
          document.body
        )}
    </span>
  );
}
