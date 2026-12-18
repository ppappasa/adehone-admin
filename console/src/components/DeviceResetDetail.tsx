import { useState } from "react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminDeviceResetRequestDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { WARN_CHIP } from "./chips";
import { InspectorPane } from "./InspectorPane";
import { Timestamp } from "./Timestamp";

export interface DeviceResetDetailProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  item: AdminDeviceResetRequestDto;
  /** The signed-in administrator's account ID: nobody decides their own request. */
  adminId: string;
  /** An administrator account's request is decided by a system administrator only. */
  isSystemAdmin: boolean;
  onClosed: () => Promise<void> | void;
  onError: (failure: Failure) => void;
}

function isStale(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

/**
 * A pending request to remove an account's registered device (ADR-0050 decision 5). Approving
 * needs the decider's password again; the screen tells them to verify the person outside the
 * system first.
 */
export function DeviceResetDetail({
  api,
  lang = "ko",
  item,
  adminId,
  isSystemAdmin,
  onClosed,
  onError,
}: DeviceResetDetailProps) {
  const t = getMessages(lang);
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState<"approve" | "reject" | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  // The server refuses these too; the screen says why before the click.
  const blockedReason =
    item.userId === adminId
      ? t.pending.deviceResetOwnRequest
      : item.requesterIsAdmin && !isSystemAdmin
      ? t.pending.deviceResetNeedsSystemAdmin
      : null;

  async function decide(payload: { reason: string; reauthPassword: string }) {
    if (busy || !asking) return;
    const approving = asking === "approve";
    setBusy(true);
    setModalError(null);
    try {
      if (approving) {
        await api.reauth(payload.reauthPassword);
        await api.approveDeviceReset(item.id, item.version);
      } else {
        await api.rejectDeviceReset(item.id, item.version, payload.reason);
      }
      setAsking(null);
      await onClosed();
    } catch (e) {
      if (isStale(e)) {
        setAsking(null);
        onError(
          describeFailure(
            e,
            approving
              ? t.pending.deviceResetApproveFailed(item.loginId)
              : t.pending.deviceResetRejectFailed(item.loginId),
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

  function open(kind: "approve" | "reject") {
    setModalError(null);
    setAsking(kind);
  }

  return (
    <>
      <InspectorPane
        header={
          <div>
            <span className={WARN_CHIP}>{t.pending.kindDeviceReset}</span>
            <h2 className="mt-1.5 break-words text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {item.name}
            </h2>
            <p className="font-mono text-[12px] text-[var(--text-muted)]">{item.loginId}</p>
          </div>
        }
        footer={
          <div className="flex flex-col gap-2">
            <button
              type="button"
              disabled={busy || blockedReason !== null}
              onClick={() => open("approve")}
              className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
            >
              {t.pending.deviceResetApprove}
            </button>
            <button
              type="button"
              disabled={busy || blockedReason !== null}
              onClick={() => open("reject")}
              className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
            >
              {t.pending.deviceResetReject}
            </button>
          </div>
        }
      >
        <div className="space-y-4">
          <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
            <dt className="text-[var(--text-muted)]">{t.pending.requestedAt}</dt>
            <dd className="tabular-nums text-[var(--text-primary)]">
              <Timestamp value={item.requestedAt} />
            </dd>
            <dt className="text-[var(--text-muted)]">{t.pending.department}</dt>
            <dd className="break-words text-[var(--text-primary)]">{item.department ?? "-"}</dd>
            <dt className="text-[var(--text-muted)]">{t.pending.deviceResetDeviceLabel}</dt>
            <dd className="break-words text-[var(--text-primary)]">
              {item.deviceName}{" "}
              <span className="tabular-nums text-[var(--text-muted)]">
                (<Timestamp value={item.deviceRegisteredAt} />)
              </span>
            </dd>
            <dt className="text-[var(--text-muted)]">{t.pending.deviceResetReasonLabel}</dt>
            <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
              {item.reason}
            </dd>
          </dl>
          {blockedReason && (
            <p
              role="note"
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
            >
              {blockedReason}
            </p>
          )}
          <p
            role="note"
            className="rounded-[var(--radius-sm)] border border-[var(--status-info)] bg-[var(--status-info-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
          >
            {t.pending.deviceResetNotice}
          </p>
        </div>
      </InspectorPane>

      {asking === "approve" && (
        <ActionConfirmModal
          title={t.pending.deviceResetApproveTitle}
          description={t.pending.deviceResetApproveDesc(item.loginId)}
          confirmLabel={t.pending.deviceResetApproveConfirm}
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setAsking(null)}
          onConfirm={decide}
        />
      )}
      {asking === "reject" && (
        <ActionConfirmModal
          title={t.pending.deviceResetRejectTitle}
          description={t.pending.deviceResetRejectDesc(item.loginId)}
          confirmLabel={t.pending.deviceResetRejectConfirm}
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setAsking(null)}
          onConfirm={decide}
        />
      )}
    </>
  );
}
