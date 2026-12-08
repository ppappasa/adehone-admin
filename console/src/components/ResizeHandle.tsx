import type { HTMLAttributes } from "react";

interface ResizeHandleProps {
  separatorProps: HTMLAttributes<HTMLDivElement>;
  isDragging: boolean;
  ariaLabel: string;
  title: string;
  /** Positions the 6px hit area over the pane's edge, e.g. `-left-[3px]` or `right-0`. */
  placement: string;
  /** Where the visible line sits in the hit area; `end` puts it on a clipped pane's own border. */
  lineAt?: "center" | "end";
}

/** The thin vertical line between panes that resizes one of them. */
export function ResizeHandle({
  separatorProps,
  isDragging,
  ariaLabel,
  title,
  placement,
  lineAt = "center",
}: ResizeHandleProps) {
  return (
    <div
      {...separatorProps}
      aria-label={ariaLabel}
      title={title}
      className={`group absolute inset-y-0 ${placement} z-20 flex w-[6px] cursor-col-resize touch-none items-stretch ${
        lineAt === "end" ? "justify-end" : "justify-center"
      } focus:outline-none`}
    >
      <span
        className={`w-[2px] transition-colors ${
          isDragging
            ? "bg-[var(--border-strong)]"
            : "bg-transparent group-hover:bg-[var(--border-strong)] group-focus-visible:bg-[var(--border-strong)]"
        }`}
      />
    </div>
  );
}
