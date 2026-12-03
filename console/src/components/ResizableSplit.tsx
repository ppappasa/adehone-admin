import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

interface ResizableSplitProps {
  left: ReactNode;
  right: ReactNode;
  storageKey: string;
  defaultWidth?: number;
  minWidth?: number;
  maxWidth?: number;
  maxRatio?: number;
  ariaLabel?: string;
  resizeTitle?: string;
}

function readStoredWidth(
  storageKey: string,
  defaultWidth: number,
  minWidth: number,
  maxWidth: number
): number {
  try {
    const raw = window.localStorage.getItem(storageKey);
    if (!raw) return defaultWidth;
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return defaultWidth;
    return Math.min(maxWidth, Math.max(minWidth, Math.round(parsed)));
  } catch {
    return defaultWidth;
  }
}

function writeStoredWidth(storageKey: string, width: number): void {
  try {
    window.localStorage.setItem(storageKey, String(width));
  } catch {
    // Ignore storage quota or restricted environment errors.
  }
}

/**
 * Two-pane horizontal split layout whose right inspector width can be resized
 * via mouse drag, keyboard arrows, or double-click reset.
 */
export function ResizableSplit({
  left,
  right,
  storageKey,
  defaultWidth = 330,
  minWidth = 280,
  maxWidth = 540,
  maxRatio = 0.48,
  ariaLabel = "상세 패널 너비 조절",
  resizeTitle = "드래그하여 너비 조절 (더블클릭 시 기본값 복원)",
}: ResizableSplitProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState<number>(() =>
    readStoredWidth(storageKey, defaultWidth, minWidth, maxWidth)
  );
  const [isDragging, setIsDragging] = useState(false);

  const clampWidth = useCallback(
    (candidate: number): number => {
      const containerWidth = containerRef.current?.getBoundingClientRect().width ?? 0;
      const ratioMax =
        containerWidth > 0 ? Math.floor(containerWidth * maxRatio) : maxWidth;
      const effectiveMax = Math.max(minWidth, Math.min(maxWidth, ratioMax));
      return Math.min(effectiveMax, Math.max(minWidth, Math.round(candidate)));
    },
    [maxRatio, maxWidth, minWidth]
  );

  useEffect(() => {
    const handleResize = () => {
      setWidth((prev) => clampWidth(prev));
    };
    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, [clampWidth]);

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

  const dragStateRef = useRef<{ startX: number; startWidth: number } | null>(null);

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    dragStateRef.current = { startX: e.clientX, startWidth: width };
    setIsDragging(true);
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const state = dragStateRef.current;
    if (!state) return;
    const delta = state.startX - e.clientX;
    const next = clampWidth(state.startWidth + delta);
    setWidth(next);
  };

  const finishDrag = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragStateRef.current) return;
    const delta = dragStateRef.current.startX - e.clientX;
    const finalWidth = clampWidth(dragStateRef.current.startWidth + delta);
    dragStateRef.current = null;
    setIsDragging(false);
    setWidth(finalWidth);
    writeStoredWidth(storageKey, finalWidth);
  };

  const handleDoubleClick = () => {
    const reset = clampWidth(defaultWidth);
    setWidth(reset);
    writeStoredWidth(storageKey, reset);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const step = e.shiftKey ? 32 : 16;
    if (e.key === "ArrowLeft") {
      e.preventDefault();
      const next = clampWidth(width + step);
      setWidth(next);
      writeStoredWidth(storageKey, next);
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      const next = clampWidth(width - step);
      setWidth(next);
      writeStoredWidth(storageKey, next);
    } else if (e.key === "Home") {
      e.preventDefault();
      const reset = clampWidth(defaultWidth);
      setWidth(reset);
      writeStoredWidth(storageKey, reset);
    }
  };

  return (
    <div
      ref={containerRef}
      className="console-split min-h-0 flex-1"
      style={{ gridTemplateColumns: `minmax(0, 1fr) ${width}px` }}
    >
      {left}
      <div className="relative flex min-h-0 min-w-0 flex-col">
        <div
          role="separator"
          aria-orientation="vertical"
          aria-label={ariaLabel}
          aria-valuemin={minWidth}
          aria-valuemax={maxWidth}
          aria-valuenow={width}
          tabIndex={0}
          title={resizeTitle}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={finishDrag}
          onPointerCancel={finishDrag}
          onDoubleClick={handleDoubleClick}
          onKeyDown={handleKeyDown}
          className="group absolute inset-y-0 -left-[3px] z-20 flex w-[6px] cursor-col-resize touch-none items-stretch justify-center focus:outline-none"
        >
          <span
            className={`w-[2px] transition-colors ${
              isDragging
                ? "bg-[var(--border-strong)]"
                : "bg-transparent group-hover:bg-[var(--border-strong)] group-focus-visible:bg-[var(--border-strong)]"
            }`}
          />
        </div>
        {right}
      </div>
    </div>
  );
}
