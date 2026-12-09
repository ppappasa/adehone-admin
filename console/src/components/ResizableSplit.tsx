import { useCallback, useRef, type ReactNode } from "react";
import { X } from "lucide-react";
import { ResizeHandle } from "./ResizeHandle";
import { useResizableWidth } from "./useResizableWidth";

interface ResizableSplitProps {
  left: ReactNode;
  right: ReactNode;
  /** Whether a row is chosen. Until one is, the list takes the whole width and no detail shows. */
  open: boolean;
  /** The detail's close button: clears the choice so the list grows back. */
  onClose: () => void;
  /** Accessible name of the close button. */
  closeLabel: string;
  /**
   * Where the close button sits over the detail's top-right corner. The default lines it up
   * with the first line of a detail padded by `p-5`; a detail that opens with a bordered card
   * moves it inside that card.
   */
  closePlacement?: string;
  storageKey: string;
  defaultWidth?: number;
  minWidth?: number;
  maxWidth?: number;
  maxRatio?: number;
  ariaLabel?: string;
  resizeTitle?: string;
}

/**
 * A list with the detail of its chosen row beside it. The detail opens only once a row is
 * chosen, sliding in from the right, and closes from its X button; its width can be resized
 * via mouse drag, keyboard arrows, or double-click reset.
 */
export function ResizableSplit({
  left,
  right,
  open,
  onClose,
  closeLabel,
  closePlacement = "right-3 top-3",
  storageKey,
  defaultWidth = 330,
  minWidth = 280,
  maxWidth = 540,
  maxRatio = 0.48,
  ariaLabel = "상세 패널 너비 조절",
  resizeTitle = "드래그하여 너비 조절 (더블클릭 시 기본값 복원)",
}: ResizableSplitProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const layoutMax = useCallback(() => {
    const containerWidth = containerRef.current?.getBoundingClientRect().width ?? 0;
    return containerWidth > 0 ? containerWidth * maxRatio : undefined;
  }, [maxRatio]);
  const { width, isDragging, separatorProps } = useResizableWidth({
    storageKey,
    defaultWidth,
    minWidth,
    maxWidth,
    layoutMax,
    growsToward: "left",
  });

  return (
    <div
      ref={containerRef}
      className="console-split min-h-0 flex-1"
      style={{ gridTemplateColumns: open ? `minmax(0, 1fr) ${width}px` : "minmax(0, 1fr)" }}
    >
      {left}
      {open && (
        <div data-testid="inspector" className="inspector-enter relative flex min-h-0 min-w-0 flex-col">
          <ResizeHandle
            separatorProps={separatorProps}
            isDragging={isDragging}
            ariaLabel={ariaLabel}
            title={resizeTitle}
            placement="-left-[3px]"
          />
          {right}
          {/* Over the detail's corner rather than in a row of its own, so the detail keeps its layout. */}
          <button
            type="button"
            onClick={onClose}
            aria-label={closeLabel}
            title={closeLabel}
            className={`absolute ${closePlacement} z-10 inline-flex h-7 w-7 items-center justify-center rounded-[var(--radius-sm)] bg-[var(--surface-subtle)] text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]`}
          >
            <X className="h-4 w-4" strokeWidth={2.1} aria-hidden="true" />
          </button>
        </div>
      )}
    </div>
  );
}
