import { useCallback, useState } from "react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminUserDeletionRequestDto,
  type AdminUserListItemDto,
} from "../lib/api-client";
import {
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
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { DANGER_CHIP } from "./chips";
import { DeletionRequestTable, type DeletionListProps } from "./DeletionRequestTable";
import { FilterMenu } from "./FilterMenu";
import { InspectorPane } from "./InspectorPane";
import { WIDE_INSPECTOR_SIZE } from "./ResizableSplit";
import { Timestamp } from "./Timestamp";
import { UserSearchInput } from "./UserSearchInput";

export interface UserDeletionListProps extends DeletionListProps<AdminUserDeletionRequestDto> {
  api: AdminApiClient;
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
            <span className={DANGER_CHIP}>{p.kindDeletion}</span>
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
              className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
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
              className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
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
export function UserDeletionList({ api, lang = "ko", ...list }: UserDeletionListProps) {
  const p = getMessages(lang).pending;
  const fetchRequests = useCallback(
    (query: Parameters<AdminApiClient["listUserDeletionRequests"]>[0]) =>
      api.listUserDeletionRequests(query),
    [api],
  );

  return (
    <DeletionRequestTable
      {...list}
      lang={lang}
      fetchRequests={fetchRequests}
      words={{
        loadFailed: p.deletionLoadFailed,
        empty: p.deletionEmpty,
        colSelect: p.colSelect,
        colReason: p.deletionColReason,
        colRequestedAt: p.colRequestedAt,
        selectAria: p.selectAria,
        inspectorResizeLabel: p.inspectorResizeLabel,
      }}
      nameOf={(item) => item.loginId}
      headers={[p.colLoginId, p.colName]}
      identityCells={(item) => (
        <>
          <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
            {item.loginId}
          </td>
          <td className="whitespace-nowrap px-4 py-2.5 font-medium text-[var(--text-primary)]">
            {item.name || "-"}
          </td>
        </>
      )}
      inspector={{ storageKey: "console:inspector-width", ...WIDE_INSPECTOR_SIZE }}
      renderDetail={(item, onClosed) => (
        <UserDeletionDetail
          key={item.id}
          api={api}
          lang={lang}
          item={item}
          onClosed={onClosed}
          onError={list.onError}
        />
      )}
    />
  );
}
