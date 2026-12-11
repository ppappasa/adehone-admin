import { useCallback, useEffect, useRef, useState } from "react";
import { Trash2 } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminSkillDeletionRequestDto,
} from "../lib/api-client";
import {
  describeFailure,
  errorMessage,
  explainFailure,
  type Failure,
} from "../lib/admin-errors";
import {
  getMessages,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { WARN_CHIP } from "./chips";
import { Pager, useCursorPager } from "./Pager";
import { InspectorPane } from "./InspectorPane";
import { ResizableSplit } from "./ResizableSplit";
import { Timestamp } from "./Timestamp";

export interface SkillDeletionListProps {
  api: AdminApiClient;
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
  onLoaded?: (items: AdminSkillDeletionRequestDto[]) => void;
  /** Changed by the screen after a bulk approval, to reload the current page. */
  reloadToken?: number;
}

/** The row on screen is stale: somebody decided, withdrew, or deleted the request. */
function isStale(error: unknown): error is ApiClientError {
  return (
    error instanceof ApiClientError &&
    (error.status === 409 || error.status === 404)
  );
}

export interface SkillDeletionDetailProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  item: AdminSkillDeletionRequestDto;
  /**
   * The request left the queue: decided here, or found already decided (reported through
   * `onError` first). The list closes the detail and reloads.
   */
  onClosed: () => void | Promise<void>;
  onError: (failure: Failure) => void;
}

/**
 * The detail of one deletion request with its approve and reject dialogs. Shared by the
 * deletion list and the skill queue's "all" view (issue #61).
 */
export function SkillDeletionDetail({
  api,
  lang = "ko",
  item,
  onClosed,
  onError,
}: SkillDeletionDetailProps) {
  const [approving, setApproving] =
    useState<AdminSkillDeletionRequestDto | null>(null);
  const [rejecting, setRejecting] =
    useState<AdminSkillDeletionRequestDto | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const t = getMessages(lang);

  async function finish() {
    setApproving(null);
    setRejecting(null);
    await onClosed();
  }

  async function recoverFromStale(title: string) {
    setApproving(null);
    setRejecting(null);
    onError(explainFailure(title, t.reviews.deletionAlreadyDecided));
    await onClosed();
  }

  async function confirmApprove(payload: { reauthPassword: string }) {
    if (!approving) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      await api.approveSkillDeletion(
        approving.skillId,
        approving.id,
        approving.version,
      );
      await finish();
    } catch (e) {
      if (isStale(e))
        await recoverFromStale(
          t.reviews.deletionApproveFailed(approving.skillName),
        );
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
    }
  }

  async function confirmReject(payload: { reason: string }) {
    if (!rejecting) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.rejectSkillDeletion(
        rejecting.skillId,
        rejecting.id,
        rejecting.version,
        payload.reason,
      );
      await finish();
    } catch (e) {
      if (isStale(e))
        await recoverFromStale(
          t.reviews.deletionRejectFailed(rejecting.skillName),
        );
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <InspectorPane
        header={
          <div>
            <span className={WARN_CHIP}>{t.reviews.kindDeletion}</span>
            <h2 className="mt-1.5 break-all font-mono text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {item.skillName}
            </h2>
          </div>
        }
        footer={
          <div className="flex flex-col gap-2">
            <BusyButton
              disabled={busy}
              busy={false}
              busyText={t.common.processing}
              onClick={() => {
                setModalError(null);
                setApproving(item);
              }}
              className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
            >
              {t.reviews.deletionApprove}
            </BusyButton>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setModalError(null);
                setRejecting(item);
              }}
              className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)] disabled:opacity-40"
            >
              {t.reviews.reject}
            </button>
          </div>
        }
      >
        <div className="space-y-4">
          <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 border-b border-[var(--border-default)] pb-3 text-[12px]">
            <dt className="text-[var(--text-muted)]">
              {t.reviews.deletionOwnerLabel}
            </dt>
            <dd className="break-all text-[var(--text-primary)]">
              {item.ownerName || "-"}{" "}
              <span className="font-mono text-[var(--text-muted)]">
                ({item.ownerLoginId})
              </span>
              {item.ownerStatus !== "ACTIVE" && (
                <span className="ml-2 text-[var(--text-muted)]">
                  {userStatusLabel(item.ownerStatus, false, lang)}
                </span>
              )}
            </dd>
            <dt className="text-[var(--text-muted)]">
              {t.reviews.deletionRequesterLabel}
            </dt>
            <dd className="break-all font-mono text-[var(--text-secondary)]">
              {item.requestedByLoginId ?? "-"}
            </dd>
            <dt className="text-[var(--text-muted)]">
              {t.reviews.deletionImpactLabel}
            </dt>
            <dd className="text-[var(--text-secondary)]">
              {t.reviews.deletionImpact(
                item.stats.installerCount,
                item.stats.downloadCount,
              )}
            </dd>
            <dt className="text-[var(--text-muted)]">
              {t.reviews.requestedAtLabel}
            </dt>
            <dd className="tabular-nums text-[var(--text-secondary)]">
              <Timestamp value={item.requestedAt} />
            </dd>
          </dl>

          <div>
            <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
              {t.reviews.deletionReasonLabel}
            </div>
            <p className="mt-1.5 whitespace-pre-wrap break-words rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3 text-[12.5px] text-[var(--text-primary)]">
              {item.reason}
            </p>
          </div>

          {item.hasPendingVersion && (
            <p
              role="note"
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]"
            >
              {t.reviews.deletionPendingVersion}
            </p>
          )}
          <p className="text-[11.5px] text-[var(--text-muted)]">
            {t.reviews.deletionNotice}
          </p>
        </div>
      </InspectorPane>
      {approving && (
        <ActionConfirmModal
          title={t.reviews.deletionApproveTitle}
          description={t.reviews.deletionApproveDesc(approving.skillName)}
          confirmLabel={t.reviews.deletionApproveConfirm}
          destructive
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setApproving(null)}
          onConfirm={confirmApprove}
        />
      )}
      {rejecting && (
        <ActionConfirmModal
          title={t.reviews.deletionRejectTitle}
          description={t.reviews.deletionRejectDesc(rejecting.skillName)}
          confirmLabel={t.reviews.rejectConfirm}
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setRejecting(null)}
          onConfirm={confirmReject}
        />
      )}
    </>
  );
}

/** Deletion requests waiting for a decision (ADR-0018), beside the version requests. */
export function SkillDeletionList({
  api,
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
}: SkillDeletionListProps) {
  const [items, setItems] = useState<AdminSkillDeletionRequestDto[]>([]);
  const pager = useCursorPager();
  const [selected, setSelected] = useState<AdminSkillDeletionRequestDto | null>(
    null,
  );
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
          api.listSkillDeletionRequests({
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
        onError(describeFailure(e, t.reviews.deletionLoadFailed, lang));
      }
    },
    [
      api,
      query,
      period,
      lang,
      onError,
      pager.cursorUpTo,
      pager.loaded,
      t.reviews.deletionLoadFailed,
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
    if (previous === null || pendingCount === null || previous === pendingCount)
      return;
    void loadList(pager.page, true);
  }, [pendingCount, loadList]);

  async function closeDetail() {
    setSelected(null);
    onDecided?.();
    await loadList(pager.page);
  }

  return (
    <>
      <ResizableSplit
        open={selected !== null}
        onClose={() => setSelected(null)}
        closeLabel={t.common.closeDetail}
        storageKey="console:skills-inspector-width"
        defaultWidth={480}
        minWidth={340}
        maxWidth={780}
        maxRatio={0.62}
        ariaLabel={t.reviews.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                  <tr className="h-[38px]">
                    {onCheckedChange && (
                      <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                        {t.reviews.colSelect}
                      </th>
                    )}
                    <th className="px-4 py-2">{t.reviews.colName}</th>
                    <th className="px-4 py-2">{t.reviews.deletionColOwner}</th>
                    <th className="px-4 py-2">{t.reviews.deletionColReason}</th>
                    <th className="whitespace-nowrap px-4 py-2">
                      {t.reviews.colRequestedAt}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {items.length === 0 ? (
                    <tr>
                      <td
                        colSpan={onCheckedChange ? 5 : 4}
                        className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                      >
                        {t.reviews.deletionEmpty}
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
                              aria-label={t.reviews.selectAria(item.skillName)}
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
                        <td className="px-4 py-2.5">
                          <div className="flex items-center gap-2">
                            <Trash2
                              className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                              strokeWidth={2.1}
                              aria-hidden="true"
                            />
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                setSelected(item);
                              }}
                              className="cursor-pointer whitespace-nowrap text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                            >
                              {item.skillName}
                            </button>
                          </div>
                        </td>
                        <td className="whitespace-nowrap px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                          {item.ownerLoginId}
                        </td>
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
        right={
          selected ? (
            <SkillDeletionDetail
              key={selected.id}
              api={api}
              lang={lang}
              item={selected}
              onClosed={closeDetail}
              onError={onError}
            />
          ) : (
            <InspectorPane />
          )
        }
      />

    </>
  );
}
