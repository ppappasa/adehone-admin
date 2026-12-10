import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { CircleHelp } from "lucide-react";

export interface InfoTipProps {
  /** Text of the button, after the question mark, for example "필터 동작". */
  label: string;
  /** Heading of the card. Defaults to `label`. */
  title?: string;
  /** Plain text content of the card. */
  children: ReactNode;
  /** Which edge of the card lines up with the button: `end` grows leftwards, `start` rightwards. */
  align?: "start" | "end";
}

/** Gap between the button and the card, and the least distance kept from the window edges. */
const GAP = 6;
const EDGE = 8;

interface Placement {
  top: number;
  left: number;
}

/**
 * A "? label" button that opens an explanation card below itself when pressed, and closes it when
 * pressed again, on Escape, or on a click elsewhere. The console uses it for every explanation of
 * a control, so they all look and behave the same.
 *
 * The card is drawn on the page's top layer at window coordinates, so a scrolling pane never cuts
 * it; it opens above the button only when the window has no room below.
 */
export function InfoTip({ label, title, children, align = "end" }: InfoTipProps) {
  const [open, setOpen] = useState(false);
  const [place, setPlace] = useState<Placement | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const cardId = useId();
  const titleId = useId();

  const close = (refocus = false) => {
    setOpen(false);
    setPlace(null);
    if (refocus) button.current?.focus();
  };

  // Measure the card once it is drawn (still invisible), then place it.
  useLayoutEffect(() => {
    if (!open || place || !button.current || !card.current) return;
    const a = button.current.getBoundingClientRect();
    const b = card.current.getBoundingClientRect();
    const below = a.bottom + GAP;
    const fitsBelow = below + b.height <= window.innerHeight - EDGE;
    const above = a.top - GAP - b.height;
    const wanted = align === "end" ? a.right - b.width : a.left;
    setPlace({
      top: fitsBelow || above < EDGE ? below : above,
      left: Math.max(EDGE, Math.min(wanted, window.innerWidth - b.width - EDGE)),
    });
  }, [open, place, align]);

  // A click elsewhere or Escape closes it; moving the page closes it too, so it never drifts.
  useEffect(() => {
    if (!open) return;
    const onPointer = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!button.current?.contains(target) && !card.current?.contains(target)) close();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") close(true);
    };
    const onMove = () => close();
    document.addEventListener("mousedown", onPointer);
    document.addEventListener("keydown", onKey);
    window.addEventListener("scroll", onMove, true);
    window.addEventListener("resize", onMove);
    return () => {
      document.removeEventListener("mousedown", onPointer);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("scroll", onMove, true);
      window.removeEventListener("resize", onMove);
    };
  }, [open]);

  return (
    <>
      <button
        ref={button}
        type="button"
        aria-expanded={open}
        aria-controls={open ? cardId : undefined}
        onClick={() => (open ? close() : setOpen(true))}
        className={`inline-flex items-center gap-1 rounded-[var(--radius-md)] px-1.5 py-1 text-[12px] font-medium hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] ${
          open
            ? "bg-[var(--surface-hover)] text-[var(--text-primary)]"
            : "text-[var(--text-secondary)]"
        }`}
      >
        <CircleHelp className="h-3.5 w-3.5" strokeWidth={2} aria-hidden="true" />
        {label}
      </button>
      {open &&
        createPortal(
          <div
            ref={card}
            id={cardId}
            role="region"
            aria-labelledby={titleId}
            style={place ? { top: place.top, left: place.left } : { top: 0, left: 0 }}
            className={`fixed z-50 w-max max-w-[360px] rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] shadow-[var(--shadow-popover)] px-4 py-3 text-left text-[12.5px] leading-relaxed text-[var(--text-secondary)] ${
              place ? "" : "invisible"
            }`}
          >
            <div
              id={titleId}
              className="mb-1.5 text-[13px] font-semibold text-[var(--text-primary)]"
            >
              {title ?? label}
            </div>
            {children}
          </div>,
          document.body
        )}
    </>
  );
}
