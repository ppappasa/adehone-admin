import type { ReactNode } from "react";

interface InspectorPaneProps {
  /** Status and name of the chosen row. Stays at the top while the body scrolls. */
  header?: ReactNode;
  /** The decision buttons. Stay at the bottom while the body scrolls. */
  footer?: ReactNode;
  /** Everything else. The only part that scrolls. */
  children?: ReactNode;
}

/**
 * The detail of a chosen row (issue #43). Its heading is pinned to the top and its buttons to
 * the bottom, so only the facts between them scroll and the decision stays in reach however
 * long the detail grows. The heading keeps room on its right for the close button that
 * `ResizableSplit` lays over the corner.
 */
export function InspectorPane({ header, footer, children }: InspectorPaneProps) {
  return (
    <aside className="flex min-h-0 min-w-0 flex-1 flex-col border-l border-[var(--border-default)] bg-[var(--surface-subtle)]">
      {header && (
        <div
          data-testid="inspector-header"
          className="shrink-0 border-b border-[var(--border-default)] py-4 pl-5 pr-12"
        >
          {header}
        </div>
      )}
      <div data-testid="inspector-body" className="min-h-0 flex-1 overflow-auto p-5">
        {children}
      </div>
      {footer && (
        <div
          data-testid="inspector-footer"
          className="shrink-0 border-t border-[var(--border-default)] px-5 py-4"
        >
          {footer}
        </div>
      )}
    </aside>
  );
}
