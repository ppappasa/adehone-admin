import { useCallback, useState } from "react";
import { Trash2 } from "lucide-react";
import {
  type AdminApiClient,
  type AdminSkillDeletionRequestDto,
} from "../lib/api-client";
import {
  errorMessage,
  explainFailure,
  isStaleRequest,
  type Failure,
} from "../lib/admin-errors";
import {
  getMessages,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { DANGER_CHIP } from "./chips";
import { DeletionRequestTable, type DeletionListProps } from "./DeletionRequestTable";
import { InspectorPane } from "./InspectorPane";
import { WIDE_INSPECTOR_SIZE } from "./ResizableSplit";
import { Timestamp } from "./Timestamp";

export interface SkillDeletionListProps extends DeletionListProps<AdminSkillDeletionRequestDto> {
  api: AdminApiClient;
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
      if (isStaleRequest(e))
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
      if (isStaleRequest(e))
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
            <span className={DANGER_CHIP}>{t.reviews.kindDeletion}</span>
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
              className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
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
              className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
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
export function SkillDeletionList({ api, lang = "ko", ...list }: SkillDeletionListProps) {
  const t = getMessages(lang).reviews;
  const fetchRequests = useCallback(
    (query: Parameters<AdminApiClient["listSkillDeletionRequests"]>[0]) =>
      api.listSkillDeletionRequests(query),
    [api],
  );

  return (
    <DeletionRequestTable
      {...list}
      lang={lang}
      fetchRequests={fetchRequests}
      words={{
        loadFailed: t.deletionLoadFailed,
        empty: t.deletionEmpty,
        colSelect: t.colSelect,
        colReason: t.deletionColReason,
        colRequestedAt: t.colRequestedAt,
        selectAria: t.selectAria,
        inspectorResizeLabel: t.inspectorResizeLabel,
      }}
      nameOf={(item) => item.skillName}
      headers={[t.colName, t.deletionColOwner]}
      identityCells={(item, open) => (
        <>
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
                  open();
                }}
                title={item.skillName}
                className="cursor-pointer whitespace-nowrap text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
              >
                {item.skillName}
              </button>
            </div>
          </td>
          <td className="whitespace-nowrap px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
            {item.ownerLoginId}
          </td>
        </>
      )}
      inspector={{ storageKey: "console:skills-inspector-width", ...WIDE_INSPECTOR_SIZE }}
      renderDetail={(item, onClosed) => (
        <SkillDeletionDetail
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
