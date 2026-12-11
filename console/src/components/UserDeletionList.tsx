import { useCallback, useEffect, useRef, useState } from "react";
import { UserX } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminUserDeletionRequestDto,
  type AdminUserListItemDto,
} from "../lib/api-client";
import {
  describeFailure,
  errorMessage,
  explainFailure,
  type Failure,
} from "../lib/admin-errors";
import {
  getMessages,
  roleLabel,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { WARN_CHIP } from "./chips";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { InspectorPane } from "./InspectorPane";
import { ResizableSplit } from "./ResizableSplit";
import { Timestamp } from "./Timestamp";
import { UserSearchInput } from "./UserSearchInput";

export interface UserDeletionListProps {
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
  onLoaded?: (items: AdminUserDeletionRequestDto[]) => void;
  /** Changed by the screen after a bulk approval, to reload the current page. */
  reloadToken?: number;
}

type Disposition = "dispose" | "transfer";

/** The row on screen is stale: somebody decided, withdrew, or deleted the account. */
function isStale(error: unknown): error is ApiClientError {
  return (
    error instanceof ApiClientError &&
    (error.status === 404 ||
      (error.status === 409 &&
        (error.body.code === "deletion_request_closed" || error.body.code === "version_conflict")))
  );
}

function ownsContent(item: AdminUserDeletionRequestDto): boolean {
  return item.ownedSkillCount > 0 || item.ownedArtifactCount > 0;
}

export interface UserDeletionDetailProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  item: AdminUserDeletionRequestDto;
  /**
   * The request left the queue: decided here, or found already decided (reported through
   * `onError` first). The list closes the detail and reloads.
   */
  onClosed: () => void | Promise<void>;
  onError: (failure: Failure) => void;
}

/**
 * The detail of one account deletion request with its approve dialog (owned content handled
 * there) and reject dialog. Shared by the deletion list and the user queue's "all" view
 * (issue #61).
 */
export function UserDeletionDetail({
  api,
  lang = "ko",
  item,
  onClosed,
  onError,
}: UserDeletionDetailProps) {
  const [approving, setApproving] = useState<AdminUserDeletionRequestDto | null>(null);
  const [rejecting, setRejecting] = useState<AdminUserDeletionRequestDto | null>(null);
  const [disposition, setDisposition] = useState<Disposition>("dispose");
  const [transferTo, setTransferTo] = useState<AdminUserListItemDto | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const t = getMessages(lang);
  const p = t.pending;

  function openApprove(item: AdminUserDeletionRequestDto) {
    setModalError(null);
    setDisposition("dispose");
    setTransferTo(null);
    setApproving(item);
  }

  async function finish() {
    setApproving(null);
    setRejecting(null);
    await onClosed();
  }

  async function recoverFromStale(title: string) {
    setApproving(null);
    setRejecting(null);
    onError(explainFailure(title, p.deletionAlreadyDecided));
    await onClosed();
  }

  async function confirmApprove(payload: { reauthPassword: string }) {
    if (!approving) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      const transfer = ownsContent(approving) && disposition === "transfer";
      await api.approveUserDeletion(approving.userId, approving.id, {
        version: approving.version,
        assetDisposition: transfer ? "transfer" : "dispose",
        transferToUserId: transfer ? transferTo?.id : undefined,
      });
      await finish();
    } catch (e) {
      if (isStale(e)) await recoverFromStale(p.deletionApproveFailed(approving.loginId));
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
      await api.rejectUserDeletion(rejecting.userId, rejecting.id, rejecting.version, payload.reason);
      await finish();
    } catch (e) {
      if (isStale(e)) await recoverFromStale(p.deletionRejectFailed(rejecting.loginId));
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
    }
  }

  const transferIncomplete =
    approving !== null && ownsContent(approving) && disposition === "transfer" && !transferTo;

  return (
    <>
      <InspectorPane
        header={
          <div>
            <span className={WARN_CHIP}>{p.kindDeletion}</span>
            <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {item.name || item.loginId}
            </h2>
            <p className="font-mono text-[12px] text-[var(--text-muted)]">{item.loginId}</p>
          </div>
        }
        footer={
          <div className="flex flex-col gap-2">
            <BusyButton
              disabled={busy}
              busy={false}
              busyText={t.common.processing}
              onClick={() => openApprove(item)}
              className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
            >
              {p.deletionApprove}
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
              {p.rejectReasonBtn}
            </button>
          </div>
        }
      >
        <div className="space-y-4">
          <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-b border-[var(--border-default)] pb-3 text-[12px]">
            <dt className="text-[var(--text-muted)]">{p.requestedAt}</dt>
            <dd className="tabular-nums text-[var(--text-primary)]">
              <Timestamp value={item.requestedAt} />
            </dd>
            <dt className="text-[var(--text-muted)]">{p.department}</dt>
            <dd className="break-words text-[var(--text-primary)]">{item.department ?? "-"}</dd>
            <dt className="text-[var(--text-muted)]">{p.deletionStatusLabel}</dt>
            <dd className="text-[var(--text-primary)]">
              {userStatusLabel(item.userStatus, false, lang)}
            </dd>
            <dt className="text-[var(--text-muted)]">{p.deletionRolesLabel}</dt>
            <dd className="text-[var(--text-primary)]">
              {item.roles.length > 0
                ? item.roles.map((role) => roleLabel(role, lang)).join(", ")
                : "-"}
            </dd>
            <dt className="text-[var(--text-muted)]">{p.deletionOwnedLabel}</dt>
            <dd data-testid="deletion-owned" className="text-[var(--text-primary)]">
              {p.deletionOwned(item.ownedSkillCount, item.ownedArtifactCount)}
            </dd>
          </dl>

          <div>
            <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
              {p.deletionReasonLabel}
            </div>
            <p
              data-testid="deletion-reason"
              className="mt-1.5 whitespace-pre-wrap break-words rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3 text-[12.5px] text-[var(--text-primary)]"
            >
              {item.reason}
            </p>
          </div>

          {item.roles.length > 0 && (
            <p
              role="note"
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]"
            >
              {p.deletionAdminNote}
            </p>
          )}
          <p className="text-[11.5px] text-[var(--text-muted)]">{p.deletionNotice}</p>
        </div>
      </InspectorPane>
      {approving && (
        <ActionConfirmModal
          title={p.deletionApproveTitle}
          description={p.deletionApproveDesc(approving.loginId)}
          confirmLabel={p.deletionApproveConfirm}
          destructive
          requireReauth
          confirmBlocked={transferIncomplete}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setApproving(null)}
          onConfirm={confirmApprove}
        >
          {ownsContent(approving) && (
            <div className="mt-4 space-y-2">
              <div className="text-[12px] font-semibold text-[var(--text-primary)]">
                {p.dispositionLabel}
              </div>
              <p className="text-[12px] text-[var(--text-secondary)]">
                {p.deletionOwned(approving.ownedSkillCount, approving.ownedArtifactCount)}
              </p>
              <FilterMenu<Disposition>
                menuLabel={p.dispositionLabel}
                value={disposition}
                options={[
                  { value: "dispose", label: p.dispositionDispose },
                  { value: "transfer", label: p.dispositionTransfer },
                ]}
                onChange={(value) => {
                  setDisposition(value);
                  if (value === "dispose") setTransferTo(null);
                }}
              />
              {disposition === "transfer" && (
                <UserSearchInput
                  api={api}
                  lang={lang}
                  label={p.transferTargetLabel}
                  selected={transferTo}
                  unavailable={(user) =>
                    user.id === approving.userId ? p.transferSelf : null
                  }
                  onSelect={setTransferTo}
                />
              )}
            </div>
          )}
        </ActionConfirmModal>
      )}
      {rejecting && (
        <ActionConfirmModal
          title={p.deletionRejectTitle}
          description={p.deletionRejectDesc(rejecting.loginId)}
          confirmLabel={p.rejectModalConfirm}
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

/** Account deletion requests waiting for a system administrator (ADR-0027). */
export function UserDeletionList({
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
}: UserDeletionListProps) {
  const [items, setItems] = useState<AdminUserDeletionRequestDto[]>([]);
  const pager = useCursorPager();
  const [selected, setSelected] = useState<AdminUserDeletionRequestDto | null>(null);
  const listSeq = useRef(0);
  const t = getMessages(lang);
  const p = t.pending;

  // Read through a ref, so a new callback from the screen does not reload the list.
  const onLoadedRef = useRef(onLoaded);
  onLoadedRef.current = onLoaded;

  const loadList = useCallback(
    async function loadPage(index = 0, background = false): Promise<void> {
      const seq = ++listSeq.current;
      try {
        const { from, to } = periodRange(period);
        const fetchPage = (cursor: string | undefined) =>
          api.listUserDeletionRequests({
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
        setSelected((current) =>
          current ? (res.items.find((item) => item.id === current.id) ?? null) : null,
        );
      } catch (e) {
        if (seq !== listSeq.current || background) return;
        onError(describeFailure(e, p.deletionLoadFailed, lang));
      }
    },
    [api, query, period, lang, onError, pager.cursorUpTo, pager.loaded, p.deletionLoadFailed],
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
    <>
      <ResizableSplit
        open={selected !== null}
        onClose={() => setSelected(null)}
        closeLabel={t.common.closeDetail}
        storageKey="console:inspector-width"
        ariaLabel={p.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                  <tr className="h-[38px]">
                    {onCheckedChange && (
                      <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                        {p.colSelect}
                      </th>
                    )}
                    <th className="px-4 py-2">{p.colLoginId}</th>
                    <th className="px-4 py-2">{p.colName}</th>
                    <th className="px-4 py-2">{p.deletionColReason}</th>
                    <th className="whitespace-nowrap px-4 py-2">{p.colRequestedAt}</th>
                  </tr>
                </thead>
                <tbody>
                  {items.length === 0 ? (
                    <tr>
                      <td
                        colSpan={onCheckedChange ? 5 : 4}
                        className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                      >
                        {p.deletionEmpty}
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
                              aria-label={p.selectAria(item.loginId)}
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
                        <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                          <span className="inline-flex items-center gap-1.5">
                            <UserX
                              className="h-3.5 w-3.5 shrink-0 text-[var(--status-danger)]"
                              strokeWidth={2.1}
                              aria-hidden="true"
                            />
                            <span>{item.loginId}</span>
                          </span>
                        </td>
                        <td className="whitespace-nowrap px-4 py-2.5 font-medium text-[var(--text-primary)]">
                          {item.name || "-"}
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
            <UserDeletionDetail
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
