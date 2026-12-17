import { useState } from "react";
import {
  ApiClientError,
  type AdminApiClient,
  type GroupCandidateDto,
  type GroupRequestDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { CandidateSearchInput } from "./CandidateSearchInput";
import { DANGER_CHIP, OK_CHIP } from "./chips";
import { InspectorPane } from "./InspectorPane";
import { Timestamp } from "./Timestamp";

export interface GroupRequestDetailProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  item: GroupRequestDto;
  onClosed: () => Promise<void> | void;
  onError: (failure: Failure) => void;
}

function isStale(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

/** Inspector detail for pending `GROUP_CREATE` and `GROUP_DELETE` requests in `계정·그룹 결재`. */
export function GroupRequestDetail({
  api,
  lang = "ko",
  item,
  onClosed,
  onError,
}: GroupRequestDetailProps) {
  const t = getMessages(lang);
  const isDelete = item.kind === "DELETE";
  const requesterActive = item.requesterStatus === "ACTIVE";
  const initialLeader: GroupCandidateDto | null =
    !isDelete && item.requestLeader && requesterActive && item.requesterLoginId
      ? {
          id: item.requesterId,
          loginId: item.requesterLoginId,
          name: item.requesterName ?? item.requesterLoginId,
        }
      : null;

  const [assignedLeader, setAssignedLeader] = useState<GroupCandidateDto | null>(initialLeader);
  const [busy, setBusy] = useState(false);
  const [modal, setModal] = useState<"approve-delete" | "reject" | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);

  async function approveCreate() {
    if (busy) return;
    setBusy(true);
    try {
      await api.approveGroupRequest(item.id, {
        version: item.version,
        leaderUserId: assignedLeader?.id ?? null,
      });
      await onClosed();
    } catch (e) {
      onError(describeFailure(e, t.pending.groupApproveFailed(item.requestedName), lang));
      if (isStale(e)) await onClosed();
    } finally {
      setBusy(false);
    }
  }

  async function confirmModal(payload: { reason: string; reauthPassword: string }) {
    if (!modal || busy) return;
    setBusy(true);
    setModalError(null);
    try {
      if (modal === "approve-delete") {
        await api.reauth(payload.reauthPassword);
        await api.approveGroupRequest(item.id, {
          version: item.version,
        });
      } else {
        await api.rejectGroupRequest(item.id, {
          version: item.version,
          reason: payload.reason,
        });
      }
      setModal(null);
      await onClosed();
    } catch (e) {
      if (isStale(e)) {
        setModal(null);
        onError(
          describeFailure(
            e,
            modal === "approve-delete"
              ? t.pending.groupApproveFailed(item.requestedName)
              : t.pending.groupRejectFailed(item.requestedName),
            lang
          )
        );
        await onClosed();
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <InspectorPane
        header={
          <div>
            <span className={isDelete ? DANGER_CHIP : OK_CHIP}>
              {isDelete ? t.pending.kindGroupDelete : t.pending.kindGroupCreate}
            </span>
            <h2 className="mt-1.5 break-words text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {item.requestedName}
            </h2>
          </div>
        }
        footer={
          <div className="flex flex-col gap-2">
            {isDelete ? (
              <button
                type="button"
                disabled={busy}
                onClick={() => {
                  setModalError(null);
                  setModal("approve-delete");
                }}
                className="btn-danger-solid w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
              >
                {t.pending.groupApproveDelete}
              </button>
            ) : (
              <BusyButton
                disabled={busy}
                busy={busy && modal === null}
                busyText={t.common.processing}
                onClick={() => void approveCreate()}
                className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
              >
                {t.pending.groupApproveCreate}
              </BusyButton>
            )}
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setModalError(null);
                setModal("reject");
              }}
              className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
            >
              {t.pending.rejectReasonBtn}
            </button>
          </div>
        }
      >
        <div className="space-y-4">
          <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-b border-[var(--border-default)] pb-3 text-[12px]">
            <dt className="text-[var(--text-muted)]">{t.pending.requestedAt}</dt>
            <dd className="tabular-nums text-[var(--text-primary)]">
              <Timestamp value={item.createdAt} />
            </dd>
            <dt className="text-[var(--text-muted)]">{t.pending.groupRequesterLabel}</dt>
            <dd className="break-words text-[var(--text-primary)]">
              {item.requesterName || "-"}{" "}
              {item.requesterLoginId && (
                <span className="font-mono text-[var(--text-muted)]">
                  ({item.requesterLoginId})
                </span>
              )}
            </dd>
            {!isDelete && (
              <>
                <dt className="text-[var(--text-muted)]">{t.pending.groupDescriptionLabel}</dt>
                <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
                  {item.requestedDescription || "-"}
                </dd>
                <dt className="text-[var(--text-muted)]">{t.pending.groupLeaderWantedLabel}</dt>
                <dd className="text-[var(--text-primary)]">
                  {item.requestLeader
                    ? t.pending.groupLeaderWantedYes
                    : t.pending.groupLeaderWantedNo}
                </dd>
              </>
            )}
            {isDelete && (
              <>
                <dt className="text-[var(--text-muted)]">{t.pending.groupCurrentLeaderLabel}</dt>
                <dd className="break-words text-[var(--text-primary)]">
                  {item.currentLeader ? (
                    <>
                      {item.currentLeader.name}{" "}
                      <span className="font-mono text-[var(--text-muted)]">
                        ({item.currentLeader.loginId})
                      </span>
                    </>
                  ) : (
                    t.groups.leaderUnassignedText
                  )}
                </dd>
                <dt className="text-[var(--text-muted)]">{t.pending.groupImpactLabel}</dt>
                <dd className="tabular-nums text-[var(--text-primary)]">
                  {t.pending.groupImpactSummary(
                    item.memberCount ?? 0,
                    item.skillCount ?? 0,
                    item.pendingSignupCount ?? 0
                  )}
                </dd>
              </>
            )}
            <dt className="text-[var(--text-muted)]">{t.pending.groupReasonLabel}</dt>
            <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
              {item.reason}
            </dd>
          </dl>

          {!isDelete && (
            <div className="space-y-2">
              <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                {t.pending.groupLeaderAssignLabel}
              </div>
              {item.requestLeader && !requesterActive && (
                <p className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]">
                  {t.pending.groupRequesterInactiveNote}
                </p>
              )}
              <div className="flex items-center gap-2">
                <CandidateSearchInput
                  api={api}
                  lang={lang}
                  label={t.pending.groupLeaderAssignLabel}
                  placeholder={t.pending.groupLeaderUnassigned}
                  selected={assignedLeader}
                  onSelect={setAssignedLeader}
                />
              </div>
              <p className="text-[11.5px] text-[var(--text-muted)]">
                {t.groups.initialLeaderOptionalHint}
              </p>
            </div>
          )}

          {isDelete && (
            <p
              role="note"
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
            >
              {t.pending.groupDeleteWarning}
            </p>
          )}
        </div>
      </InspectorPane>

      {modal && (
        <ActionConfirmModal
          title={
            modal === "approve-delete"
              ? t.pending.groupApproveDeleteTitle
              : t.pending.groupRejectTitle
          }
          description={
            modal === "approve-delete"
              ? t.pending.groupApproveDeleteDesc(item.requestedName)
              : t.pending.groupRejectDesc(item.requestedName)
          }
          confirmLabel={
            modal === "approve-delete"
              ? t.pending.groupApproveDeleteConfirm
              : t.pending.groupRejectConfirm
          }
          destructive
          requireReason={modal === "reject"}
          requireReauth={modal === "approve-delete"}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setModal(null)}
          onConfirm={confirmModal}
        />
      )}
    </>
  );
}
