import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { InspectorPane } from "./InspectorPane";
import { Pager, useCursorPager } from "./Pager";
import { ResizableSplit } from "./ResizableSplit";
import { Timestamp } from "./Timestamp";

/** What the approval screen hands to either deletion list. */
export interface DeletionListProps<T> {
  lang?: ConsoleLanguage;
  /** The search text and period that the approval screen's toolbar holds. */
  query: string;
  period: Period;
  /** The polled pending count; when it moves, the list reloads without announcing anything. */
  pendingCount?: number | null;
  onDecided?: () => void;
  onError: (failure: Failure) => void;
  /**
   * Bulk approval (ADR-0028): the ticked request IDs, held by the approval screen, which shows
   * the `선택 승인 (N)` button. Without `onCheckedChange` the list has no checkbox column.
   */
  checked?: Set<string>;
  onCheckedChange?: (next: Set<string>) => void;
  /** Each page as loaded, so the screen can approve ticked rows and drop ticks that left. */
  onLoaded?: (items: T[]) => void;
  /** Changed by the screen after a bulk approval, to reload the current page. */
  reloadToken?: number;
}

interface DeletionRequest {
  id: string;
  reason: string;
  requestedAt: string;
}

interface DeletionRequestTableProps<T> extends DeletionListProps<T> {
  /** Must keep its identity between renders: a new one reloads the list. */
  fetchRequests: (query: {
    q?: string;
    from?: string;
    to?: string;
    cursor?: string;
  }) => Promise<{ items: T[]; nextCursor?: string | null; total: number }>;
  words: {
    loadFailed: string;
    empty: string;
    colSelect: string;
    colReason: string;
    colRequestedAt: string;
    selectAria: (name: string) => string;
    inspectorResizeLabel: string;
  };
  /** The name a row's checkbox is announced with. */
  nameOf: (item: T) => string;
  /** The two columns that tell whose or which request a row is. */
  headers: [string, string];
  identityCells: (item: T, open: () => void) => ReactNode;
  inspector: {
    storageKey: string;
    defaultWidth: number;
    minWidth: number;
    maxWidth: number;
    maxRatio: number;
  };
  /** The selected request's detail; `onClosed` runs once the request has left the queue. */
  renderDetail: (item: T, onClosed: () => Promise<void>) => ReactNode;
}

/**
 * The table, pages, ticks and detail pane shared by the skill and the account deletion requests.
 * What a request shows and how it is decided stays with each list.
 */
export function DeletionRequestTable<T extends DeletionRequest>({
  lang = "ko",
  query,
  period,
  pendingCount = null,
  onDecided,
  onError,
  checked,
  onCheckedChange,
  onLoaded,
  reloadToken = 0,
  fetchRequests,
  words,
  nameOf,
  headers,
  identityCells,
  inspector,
  renderDetail,
}: DeletionRequestTableProps<T>) {
  const [items, setItems] = useState<T[]>([]);
  const pager = useCursorPager();
  const [selected, setSelected] = useState<T | null>(null);
  const listSeq = useRef(0);
  const t = getMessages(lang);

  // Read through a ref, so a new callback from the screen does not reload the list.
  const onLoadedRef = useRef(onLoaded);
  onLoadedRef.current = onLoaded;

  const loadList = useCallback(
    async function loadPage(index = 0, background = false): Promise<void> {
      const seq = ++listSeq.current;
      try {
        const { from, to } = periodRange(period);
        const fetchPage = (cursor: string | undefined) =>
          fetchRequests({
            q: query || undefined,
            from: localDayBoundary(from, "start"),
            to: localDayBoundary(to, "end"),
            cursor,
          });
        const res = await fetchPage(await pager.cursorUpTo(index, fetchPage));
        if (seq !== listSeq.current) return;
        // A page emptied by decisions steps back to the one before.
        if (!pager.loaded(index, res)) return loadPage(index - 1, background);
        setItems(res.items);
        onLoadedRef.current?.(res.items);
        // A request approved in bulk while its detail was open leaves with it.
        setSelected((current) =>
          current ? (res.items.find((item) => item.id === current.id) ?? null) : null,
        );
      } catch (e) {
        if (seq !== listSeq.current || background) return;
        onError(describeFailure(e, words.loadFailed, lang));
      }
    },
    [
      fetchRequests,
      query,
      period,
      lang,
      onError,
      pager.cursorUpTo,
      pager.loaded,
      words.loadFailed,
    ],
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  // A bulk approval on the screen changes the token; the current page reloads.
  const lastReloadToken = useRef(reloadToken);
  useEffect(() => {
    if (lastReloadToken.current === reloadToken) return;
    lastReloadToken.current = reloadToken;
    void loadList(pager.page);
  }, [reloadToken, loadList]);

  const lastPendingCount = useRef(pendingCount);
  useEffect(() => {
    const previous = lastPendingCount.current;
    lastPendingCount.current = pendingCount;
    if (previous === null || pendingCount === null || previous === pendingCount) return;
    void loadList(pager.page, true);
  }, [pendingCount, loadList]);

  async function closeDetail() {
    setSelected(null);
    onDecided?.();
    await loadList(pager.page);
  }

  return (
    <ResizableSplit
      open={selected !== null}
      onClose={() => setSelected(null)}
      closeLabel={t.common.closeDetail}
      {...inspector}
      ariaLabel={words.inspectorResizeLabel}
      resizeTitle={t.common.dragToResizeTitle}
      left={
        <div className="ledger-pane min-h-0 min-w-0">
          <div className="ledger-scroll">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                <tr className="h-[38px]">
                  {onCheckedChange && (
                    <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                      {words.colSelect}
                    </th>
                  )}
                  <th className="px-4 py-2">{headers[0]}</th>
                  <th className="px-4 py-2">{headers[1]}</th>
                  <th className="px-4 py-2">{words.colReason}</th>
                  <th className="whitespace-nowrap px-4 py-2">{words.colRequestedAt}</th>
                </tr>
              </thead>
              <tbody>
                {items.length === 0 ? (
                  <tr>
                    <td
                      colSpan={onCheckedChange ? 5 : 4}
                      className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                    >
                      {words.empty}
                    </td>
                  </tr>
                ) : (
                  items.map((item) => (
                    <tr
                      key={item.id}
                      onClick={() => setSelected(item)}
                      aria-selected={selected?.id === item.id}
                      className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                        selected?.id === item.id
                          ? "ledger-row-selected"
                          : "hover:bg-[var(--surface-hover)]"
                      }`}
                    >
                      {onCheckedChange && (
                        <td
                          className="ledger-keep px-4 py-2.5"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <input
                            type="checkbox"
                            aria-label={words.selectAria(nameOf(item))}
                            checked={checked?.has(item.id) ?? false}
                            onChange={(e) => {
                              const next = new Set(checked);
                              if (e.target.checked) next.add(item.id);
                              else next.delete(item.id);
                              onCheckedChange(next);
                            }}
                          />
                        </td>
                      )}
                      {identityCells(item, () => setSelected(item))}
                      <td className="max-w-[260px] truncate px-4 py-2.5 text-[var(--text-secondary)]">
                        {item.reason}
                      </td>
                      <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                        <Timestamp value={item.requestedAt} />
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
          <Pager
            pager={pager}
            onPage={(index) => void loadList(index)}
            onRefresh={() => {
              // Starts over with nothing ticked and no detail open.
              setSelected(null);
              onCheckedChange?.(new Set());
              onDecided?.();
              return loadList(pager.page);
            }}
            lang={lang}
          />
        </div>
      }
      right={selected ? renderDetail(selected, closeDetail) : <InspectorPane />}
    />
  );
}
