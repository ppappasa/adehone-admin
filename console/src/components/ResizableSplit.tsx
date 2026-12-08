import { useCallback, useRef, type ReactNode } from "react";
import { ResizeHandle } from "./ResizeHandle";
import { useResizableWidth } from "./useResizableWidth";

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
      style={{ gridTemplateColumns: `minmax(0, 1fr) ${width}px` }}
    >
      {left}
      <div className="relative flex min-h-0 min-w-0 flex-col">
        <ResizeHandle
          separatorProps={separatorProps}
          isDragging={isDragging}
          ariaLabel={ariaLabel}
          title={resizeTitle}
          placement="-left-[3px]"
        />
        {right}
      </div>
    </div>
  );
}
