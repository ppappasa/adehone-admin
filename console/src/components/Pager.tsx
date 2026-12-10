import { useCallback, useEffect, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, RefreshCw } from "lucide-react";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

/** Rows per page of every admin list; the server's `PAGE_SIZE`. */
export const PAGE_SIZE = 50;
/** Page numbers shown at once: 1–10, 11–20, and so on. */
const PAGE_BLOCK = 10;

/** What a list endpoint returns about its pages. */
export interface PageResult {
  items: readonly unknown[];
  nextCursor?: string | null;
  total: number;
}

interface PageMark {
  /** Cursor that loads this page; none for the first. */
  cursor: string | undefined;
  /** Rows on the pages before this one. */
  offset: number;
}

/**
 * Numbered paging over a keyset-paginated list. The server only knows the way forward
 * (`nextCursor`), so the cursor of every page reached is kept, and a page not reached yet is
 * found by walking forward from the last one known. No page is fetched by offset.
 */
export function useCursorPager() {
  const marks = useRef<PageMark[]>([{ cursor: undefined, offset: 0 }]);
  const [view, setView] = useState({ page: 0, count: 0, total: 0, hasNext: false });

  /** The cursor for page `index`, as last reached; the first page when unknown. */
  const cursorFor = useCallback(
    (index: number) => marks.current[index]?.cursor,
    []
  );

  /**
   * The cursor for page `index`, walking forward with `fetchPage` from the last page known.
   * Stops early at the end of the list; the caller then gets the last page there is.
   */
  const cursorUpTo = useCallback(
    async (
      index: number,
      fetchPage: (cursor: string | undefined) => Promise<PageResult>
    ): Promise<string | undefined> => {
      while (marks.current.length - 1 < index) {
        const last = marks.current[marks.current.length - 1]!;
        const res = await fetchPage(last.cursor);
        if (!res.nextCursor) break;
        marks.current.push({ cursor: res.nextCursor, offset: last.offset + res.items.length });
      }
      return marks.current[Math.min(index, marks.current.length - 1)]?.cursor;
    },
    []
  );

  /** Records that page `index` was loaded; returns false when it no longer holds any row. */
  const loaded = useCallback((index: number, res: PageResult): boolean => {
    const at = Math.min(index, marks.current.length - 1);
    const mark = marks.current[at]!;
    // Later pages keep their cursors while this page still ends where it did, so going back
    // and forth costs no walking. New filters or changed rows end it elsewhere: start over.
    const next = marks.current[at + 1];
    if (!res.nextCursor || next?.cursor !== res.nextCursor) {
      marks.current = marks.current.slice(0, at + 1);
      if (res.nextCursor) {
        marks.current.push({ cursor: res.nextCursor, offset: mark.offset + res.items.length });
      }
    }
    setView({
      page: at,
      count: res.items.length,
      total: res.total,
      hasNext: Boolean(res.nextCursor),
    });
    return res.items.length > 0 || at === 0;
  }, []);

  const offset = marks.current[view.page]?.offset ?? 0;
  return {
    page: view.page,
    cursorFor,
    cursorUpTo,
    loaded,
    total: view.total,
    pageCount: Math.ceil(view.total / PAGE_SIZE),
    from: view.count ? offset + 1 : 0,
    to: offset + view.count,
    hasPrev: view.page > 0,
    hasNext: view.hasNext,
  };
}

export type CursorPager = ReturnType<typeof useCursorPager>;

interface PagerProps {
  pager: CursorPager;
  /** Loads page `index` (zero-based). */
  onPage: (index: number) => void;
  /** Reloads the page on screen; the icon spins until the returned promise settles. */
  onRefresh: () => void | Promise<unknown>;
  lang?: ConsoleLanguage;
}

/** Least time the refresh icon spins, so a quick reload is still seen. */
export const REFRESH_SPIN_MS = 500;

const ARROW =
  "inline-flex h-6 w-6 items-center justify-center rounded-[var(--radius-sm)] text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]";

/**
 * The list footer, always at the bottom of the visible list: refresh on the left, page numbers
 * on the right. The numbers are hidden while the list is empty.
 */
export function Pager({ pager, onPage, onRefresh, lang = "ko" }: PagerProps) {
  const t = getMessages(lang);
  const [spinning, setSpinning] = useState(false);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  /** Spins until the reload ends, and at least `REFRESH_SPIN_MS`; presses meanwhile are ignored. */
  async function refresh() {
    if (spinning) return;
    setSpinning(true);
    const started = Date.now();
    try {
      await onRefresh();
    } catch {
      // The list announces its own failures; the icon only stops.
    }
    const left = REFRESH_SPIN_MS - (Date.now() - started);
    if (left > 0) await new Promise((resolve) => setTimeout(resolve, left));
    if (mounted.current) setSpinning(false);
  }

  const count = Math.max(pager.pageCount, pager.page + 1);
  const blockStart = Math.floor(pager.page / PAGE_BLOCK) * PAGE_BLOCK;
  const numbers = Array.from(
    { length: Math.min(PAGE_BLOCK, count - blockStart) },
    (_, i) => blockStart + i
  );
  return (
    <nav
      aria-label={t.common.pagerAria}
      className="ledger-pager z-10 flex items-center justify-between gap-3 border-t border-[var(--border-soft)] bg-[var(--surface-sheet)] px-4 py-2 text-[12px] text-[var(--text-muted)]"
    >
      <button
        type="button"
        onClick={() => void refresh()}
        aria-busy={spinning}
        aria-label={t.common.refresh}
        title={t.common.refresh}
        className="inline-flex h-7 w-7 items-center justify-center rounded-[var(--radius-sm)] text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
      >
        <RefreshCw
          className={`h-4 w-4 ${spinning ? "animate-spin motion-reduce:animate-none" : ""}`}
          aria-hidden="true"
        />
      </button>
      {pager.total > 0 && (
        <span className="flex items-center gap-0.5 tabular-nums">
          {pager.hasPrev && (
            <button
              type="button"
              aria-label={t.common.pagerPrev}
              title={t.common.pagerPrev}
              onClick={() => onPage(pager.page - 1)}
              className={ARROW}
            >
              <ChevronLeft className="h-4 w-4" aria-hidden="true" />
            </button>
          )}
          {numbers.map((index) => {
            const current = index === pager.page;
            return (
              <button
                key={index}
                type="button"
                aria-label={t.common.pagerPage(index + 1)}
                aria-current={current ? "page" : undefined}
                disabled={current}
                onClick={() => onPage(index)}
                className={`min-w-6 rounded-[var(--radius-sm)] px-1.5 py-0.5 text-[13px] ${
                  current
                    ? "font-bold text-[var(--text-primary)]"
                    : "font-medium text-[var(--text-link)] hover:bg-[var(--surface-hover)] hover:underline"
                }`}
              >
                {index + 1}
              </button>
            );
          })}
          {pager.hasNext && (
            <button
              type="button"
              aria-label={t.common.pagerNext}
              title={t.common.pagerNext}
              onClick={() => onPage(pager.page + 1)}
              className={ARROW}
            >
              <ChevronRight className="h-4 w-4" aria-hidden="true" />
            </button>
          )}
        </span>
      )}
    </nav>
  );
}
