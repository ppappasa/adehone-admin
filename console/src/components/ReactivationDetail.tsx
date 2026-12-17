import { useState } from "react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminReactivationRequestDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { WARN_CHIP } from "./chips";
import { InspectorPane } from "./InspectorPane";
import { Timestamp } from "./Timestamp";

export interface ReactivationDetailProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  item: AdminReactivationRequestDto;
  onClosed: () => Promise<void> | void;
  onError: (failure: Failure) => void;
}

function isStale(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

/** A pending request to activate an account made inactive from disuse (ADR-0047). */
export function ReactivationDetail({
  api,
  lang = "ko",
  item,
  onClosed,
  onError,
}: ReactivationDetailProps) {
  const t = getMessages(lang);
  const [busy, setBusy] = useState(false);
  const [rejecting, setRejecting] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  async function approve() {
    if (busy) return;
    setBusy(true);
    try {
      await api.approveReactivation(item.id, item.version);
      await onClosed();
    } catch (e) {
      onError(describeFailure(e, t.pending.reactivationApproveFailed(item.loginId), lang));
      if (isStale(e)) await onClosed();
    } finally {
      setBusy(false);
    }
  }

  async function reject(payload: { reason: string }) {
    if (busy) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.rejectReactivation(item.id, item.version, payload.reason);
      setRejecting(false);
      await onClosed();
    } catch (e) {
      if (isStale(e)) {
        setRejecting(false);
        onError(describeFailure(e, t.pending.reactivationRejectFailed(item.loginId), lang));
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
            <span className={WARN_CHIP}>{t.pending.kindReactivation}</span>
            <h2 className="mt-1.5 break-words text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {item.name}
            </h2>
            <p className="font-mono text-[12px] text-[var(--text-muted)]">{item.loginId}</p>
          </div>
        }
        footer={
          <div className="flex flex-col gap-2">
            <BusyButton
              disabled={busy}
              busy={busy && !rejecting}
              busyText={t.common.processing}
              onClick={() => void approve()}
              className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
            >
              {t.pending.reactivationApprove}
            </BusyButton>
            <button
              type="button"
              disabled={busy}
              onClick={() => {
                setModalError(null);
                setRejecting(true);
              }}
              className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
            >
              {t.pending.reactivationReject}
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
            <dt className="text-[var(--text-muted)]">{t.pending.reactivationLastActive}</dt>
            <dd className="tabular-nums text-[var(--text-primary)]">
              <Timestamp value={item.lastActiveAt} />
            </dd>
            <dt className="text-[var(--text-muted)]">{t.pending.reactivationReasonLabel}</dt>
            <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
              {item.reason}
            </dd>
          </dl>
          <p
            role="note"
            className="rounded-[var(--radius-sm)] border border-[var(--status-info)] bg-[var(--status-info-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
          >
            {t.pending.reactivationNotice}
          </p>
        </div>
      </InspectorPane>

      {rejecting && (
        <ActionConfirmModal
          title={t.pending.reactivationRejectTitle}
          description={t.pending.reactivationRejectDesc(item.loginId)}
          confirmLabel={t.pending.reactivationRejectConfirm}
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setRejecting(false)}
          onConfirm={reject}
        />
      )}
    </>
  );
}
