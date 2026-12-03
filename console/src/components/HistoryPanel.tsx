import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw, Search } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type ApiApprovalAction,
  type ApprovalHistoryDetailResponse,
  type ApprovalHistoryItemDto,
} from "../lib/api-client";
import { errorMessage } from "../lib/admin-errors";
import { localDayBoundary } from "../lib/datetime";
import { approvalActionLabel, getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { DecisionTimeline } from "./DecisionTimeline";
import { ResizableSplit } from "./ResizableSplit";
import { ApprovalActionInline, UserStatusInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface HistoryPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** Offered only to roles that may manage user accounts. */
  onOpenUser?: (userId: string) => void;
  /** Present only for system administrators; the ID of the signed-in administrator. */
  deletableBy?: string;
  onNotice: (message: string | null) => void;
  onError: (message: string | null) => void;
}

const DECISIONS: ApiApprovalAction[] = [
  "APPROVED",
  "REJECTED",
  "REVOKED",
  "REINSTATED",
  "DELETED",
];

const INPUT =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none";

export function HistoryPanel({
  api,
  lang = "ko",
  onOpenUser,
  deletableBy,
  onNotice,
  onError,
}: HistoryPanelProps) {
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState<{
    action: ApiApprovalAction | "";
    q: string;
    from: string;
    to: string;
  }>({ action: "", q: "", from: "", to: "" });
  const [items, setItems] = useState<ApprovalHistoryItemDto[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [selected, setSelected] = useState<ApprovalHistoryItemDto | null>(null);
  const [detail, setDetail] = useState<ApprovalHistoryDetailResponse | null>(null);
  // The target exactly as the administrator saw it when choosing to delete.
  const [deleting, setDeleting] = useState<ApprovalHistoryDetailResponse | null>(null);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Late responses for earlier filters or selections must not overwrite the current ones.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const t = getMessages(lang);

  const loadList = useCallback(
    async (cursor?: string) => {
      const seq = ++listSeq.current;
      try {
        const res = await api.listApprovalHistory({
          action: filters.action || undefined,
          q: filters.q || undefined,
          from: localDayBoundary(filters.from, "start"),
          to: localDayBoundary(filters.to, "end"),
          cursor,
        });
        if (seq !== listSeq.current) return;
        setItems((prev) => (cursor ? [...prev, ...res.items] : res.items));
        setNextCursor(res.nextCursor ?? null);
      } catch (e) {
        if (seq !== listSeq.current) return;
        if (!cursor) {
          setItems([]);
          setNextCursor(null);
        }
        onError(errorMessage(e, t.history.loadFailed, lang));
      }
    },
    [api, filters, lang, onError, t.history.loadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  async function loadDetail(item: ApprovalHistoryItemDto) {
    const seq = ++detailSeq.current;
    try {
      const res = await api.getApprovalHistoryDetail(item.targetType, item.targetId);
      if (seq === detailSeq.current) setDetail(res);
    } catch (e) {
      if (seq !== detailSeq.current) return;
      setDetail(null);
      onError(errorMessage(e, t.history.detailLoadFailed, lang));
    }
  }

  function select(item: ApprovalHistoryItemDto) {
    onError(null);
    setSelected(item);
    setDetail(null);
    void loadDetail(item);
  }

  function clearSelection() {
    detailSeq.current += 1;
    setSelected(null);
    setDetail(null);
  }

  const displayName = (target: ApprovalHistoryDetailResponse) =>
    target.loginId ?? t.history.deletedAccount;

  function deleteDescription(target: ApprovalHistoryDetailResponse) {
    if (target.targetDeleted) return t.history.deleteDeletedDesc;
    return target.userStatus === "REJECTED"
      ? t.history.deleteSignupDesc(displayName(target))
      : t.history.deleteHistoryDesc(displayName(target));
  }

  async function confirmDelete(payload: { reason: string; reauthPassword: string }) {
    if (!deleting) return;
    setBusy(true);
    setDeleteError(null);
    onNotice(null);
    onError(null);
    try {
      await api.reauth(payload.reauthPassword);
      await api.deleteApprovalHistory(deleting.targetType, deleting.targetId, {
        version: deleting.version,
        reason: payload.reason,
      });
      setDeleting(null);
      clearSelection();
      onNotice(t.history.deleteSuccess(displayName(deleting)));
      await loadList();
    } catch (e) {
      // A conflict or a missing target means the screen is stale: reload before any retry.
      if (e instanceof ApiClientError && (e.status === 409 || e.status === 404)) {
        setDeleting(null);
        clearSelection();
        onError(errorMessage(e, t.common.requestFailed, lang));
        await loadList();
      } else {
        setDeleteError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  function applyFilters(patch: Partial<typeof filters>) {
    onError(null);
    setFilters((prev) => ({ ...prev, ...patch }));
  }

  const actorName = (actorLoginId: string | undefined | null) =>
    actorLoginId ?? t.history.deletedAccount;
  const targetName = (item: ApprovalHistoryItemDto) =>
    item.targetDeleted ? t.history.deletedAccount : (item.targetLoginId ?? item.targetId);

  function deleteBlocker(target: ApprovalHistoryDetailResponse): string | null {
    if (target.userStatus === "PENDING") return t.history.deleteBlockedPending;
    if (target.targetId === deletableBy) return t.history.deleteBlockedSelf;
    return null;
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.history.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.history.subtitle}
          </p>
        </div>
        <button
          type="button"
          onClick={() => {
            onError(null);
            void loadList();
            if (selected) void loadDetail(selected);
          }}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>{t.common.refresh}</span>
        </button>
      </div>

      <div className="space-y-2 border-b border-[var(--border-default)] px-6 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-full max-w-[340px]">
            <Search
              className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
              aria-hidden="true"
            />
            <input
              type="search"
              aria-label={t.history.searchAria}
              placeholder={t.history.searchPlaceholder}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isImeComposing(e)) applyFilters({ q: search.trim() });
              }}
              className={`${INPUT} w-full pl-8 pr-3`}
            />
          </div>
          <button
            type="button"
            onClick={() => applyFilters({ q: search.trim() })}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
          >
            {t.common.query}
          </button>
          <label className="flex items-center gap-1.5 text-[12px] text-[var(--text-muted)]">
            <span>{t.history.fromLabel}</span>
            <input
              type="date"
              value={filters.from}
              onChange={(e) => applyFilters({ from: e.target.value })}
              className={`${INPUT} px-2`}
            />
          </label>
          <label className="flex items-center gap-1.5 text-[12px] text-[var(--text-muted)]">
            <span>{t.history.toLabel}</span>
            <input
              type="date"
              value={filters.to}
              onChange={(e) => applyFilters({ to: e.target.value })}
              className={`${INPUT} px-2`}
            />
          </label>
        </div>
        <div
          role="group"
          aria-label={t.history.actionFilterAria}
          className="flex flex-wrap items-center gap-1.5"
        >
          {(["", ...DECISIONS] as const).map((action) => {
            const active = filters.action === action;
            return (
              <button
                key={action || "ALL"}
                type="button"
                aria-pressed={active}
                onClick={() => applyFilters({ action })}
                className={`rounded-[var(--radius-sm)] border px-2.5 py-1 text-[12px] ${
                  active
                    ? "border-[var(--border-strong)] bg-[var(--surface-hover)] font-semibold text-[var(--text-primary)]"
                    : "border-[var(--border-default)] bg-[var(--surface-sheet)] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                }`}
              >
                {action ? approvalActionLabel(action, lang) : t.history.allActions}
              </button>
            );
          })}
        </div>
      </div>

      <ResizableSplit
        storageKey="console:inspector-width"
        ariaLabel={t.history.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="min-h-0 min-w-0 overflow-auto">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                <tr className="h-[38px]">
                  <th className="px-4 py-2">{t.history.colTime}</th>
                  <th className="px-4 py-2">{t.history.colAction}</th>
                  <th className="px-4 py-2">{t.history.colTarget}</th>
                  <th className="px-4 py-2">{t.history.colActor}</th>
                  <th className="px-4 py-2">{t.history.colReason}</th>
                </tr>
              </thead>
              <tbody>
                {items.length === 0 ? (
                  <tr className="border-b border-[var(--border-soft)]">
                    <td
                      colSpan={5}
                      className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                    >
                      {t.history.empty}
                    </td>
                  </tr>
                ) : (
                  items.map((item) => (
                    <tr
                      key={item.id}
                      onClick={() => select(item)}
                      aria-selected={selected?.id === item.id}
                      className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                        selected?.id === item.id
                          ? "ledger-row-selected"
                          : "hover:bg-[var(--surface-hover)]"
                      }`}
                    >
                      <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                        <Timestamp value={item.createdAt} />
                      </td>
                      <td className="px-4 py-2.5">
                        <ApprovalActionInline action={item.action} lang={lang} />
                      </td>
                      <td className="whitespace-nowrap px-4 py-2.5">
                        <span
                          className={
                            item.targetDeleted
                              ? "text-[var(--text-muted)]"
                              : "font-mono text-[12px] text-[var(--text-primary)]"
                          }
                        >
                          {targetName(item)}
                        </span>
                        {item.targetName && (
                          <span className="ml-2 text-[var(--text-secondary)]">
                            {item.targetName}
                          </span>
                        )}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                        {actorName(item.actorLoginId)}
                      </td>
                      <td className="max-w-[220px] truncate px-4 py-2.5 text-[var(--text-secondary)]">
                        {item.reason ?? "-"}
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
            {nextCursor && (
              <div className="flex justify-center py-3">
                <button
                  type="button"
                  onClick={() => void loadList(nextCursor)}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  {t.common.loadMore}
                </button>
              </div>
            )}
          </div>
        }
        right={
          <aside className="min-h-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
            {!selected || !detail ? (
              <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                {selected ? t.common.processing : t.history.inspectorEmpty}
              </div>
            ) : (
              <div className="space-y-4">
                <div>
                  <UserStatusInline status={detail.userStatus} lang={lang} />
                  <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                    {detail.targetDeleted ? t.history.deletedAccount : detail.name}
                  </h2>
                </div>

                {!detail.targetDeleted && (
                  <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
                    <dt className="text-[var(--text-muted)]">{t.history.loginIdLabel}</dt>
                    <dd className="break-all font-mono text-[var(--text-primary)]">
                      {detail.loginId}
                    </dd>
                    <dt className="text-[var(--text-muted)]">{t.history.departmentLabel}</dt>
                    <dd className="text-[var(--text-secondary)]">{detail.departmentName ?? "-"}</dd>
                  </dl>
                )}

                <div>
                  <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                    {t.history.timelineTitle}
                  </div>
                  <div className="mt-2">
                    <DecisionTimeline entries={detail.entries} currentId={selected.id} lang={lang} />
                  </div>
                </div>

                {onOpenUser && !detail.targetDeleted && (
                  <button
                    type="button"
                    onClick={() => onOpenUser(detail.targetId)}
                    className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3.5 py-2 text-[12.5px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                  >
                    {t.history.openUser}
                  </button>
                )}

                {deletableBy !== undefined && (
                  <div className="border-t border-[var(--border-default)] pt-4">
                    <button
                      type="button"
                      disabled={deleteBlocker(detail) !== null}
                      onClick={() => {
                        setDeleteError(null);
                        setDeleting(detail);
                      }}
                      className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                    >
                      {t.history.deleteButton}
                    </button>
                    {deleteBlocker(detail) && (
                      <p className="mt-1.5 text-[11.5px] text-[var(--text-muted)]">
                        {deleteBlocker(detail)}
                      </p>
                    )}
                  </div>
                )}
              </div>
            )}
          </aside>
        }
      />

      {deleting && (
        <ActionConfirmModal
          title={t.history.deleteTitle}
          description={deleteDescription(deleting)}
          confirmLabel={t.history.deleteConfirm}
          destructive
          requireReason
          requireReauth
          submitting={busy}
          errorMessage={deleteError}
          lang={lang}
          onCancel={() => setDeleting(null)}
          onConfirm={confirmDelete}
        />
      )}
    </section>
  );
}
