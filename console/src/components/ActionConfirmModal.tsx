import { useState } from "react";
import { AlertTriangle, X } from "lucide-react";
import { isImeComposing } from "../lib/ime";

export interface ActionConfirmModalProps {
  title: string;
  description: string;
  confirmLabel: string;
  destructive?: boolean;
  requireReason?: boolean;
  requireReauth?: boolean;
  submitting: boolean;
  errorMessage?: string | null;
  onCancel: () => void;
  onConfirm: (payload: { reason: string; reauthPassword: string }) => Promise<void> | void;
}

export function ActionConfirmModal({
  title,
  description,
  confirmLabel,
  destructive = false,
  requireReason = false,
  requireReauth = false,
  submitting,
  errorMessage,
  onCancel,
  onConfirm,
}: ActionConfirmModalProps) {
  const [reason, setReason] = useState("");
  const [reauthPassword, setReauthPassword] = useState("");

  const canSubmit =
    !submitting &&
    (!requireReason || reason.trim().length > 0) &&
    (!requireReauth || reauthPassword.length > 0);

  async function handleSubmit() {
    if (!canSubmit) return;
    await onConfirm({ reason: reason.trim(), reauthPassword });
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="action-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] p-5 shadow-lg">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2">
            {destructive && (
              <AlertTriangle
                className="h-4 w-4 text-[var(--status-destructive)]"
                aria-hidden="true"
              />
            )}
            <h2 id="action-modal-title" className="text-base font-semibold">
              {title}
            </h2>
          </div>
          <button
            type="button"
            onClick={onCancel}
            aria-label="닫기"
            className="rounded p-1 text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <p className="mt-2 text-sm text-[var(--text-muted)]">{description}</p>

        {requireReason && (
          <div className="mt-4">
            <label htmlFor="action-reason-input" className="block text-xs font-medium">
              사유 (필수)
            </label>
            <textarea
              id="action-reason-input"
              rows={3}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !isImeComposing(e)) {
                  void handleSubmit();
                }
              }}
              placeholder="감사 로그에 기록될 사유를 입력하세요"
              className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-2 text-sm"
            />
          </div>
        )}

        {requireReauth && (
          <div className="mt-4">
            <label htmlFor="action-reauth-input" className="block text-xs font-medium">
              관리자 비밀번호 재확인 (필수)
            </label>
            <input
              id="action-reauth-input"
              type="password"
              value={reauthPassword}
              onChange={(e) => setReauthPassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isImeComposing(e)) {
                  void handleSubmit();
                }
              }}
              placeholder="현재 관리자 비밀번호"
              className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-2 text-sm"
            />
          </div>
        )}

        {errorMessage && (
          <p role="alert" className="mt-3 text-xs text-[var(--status-destructive)]">
            {errorMessage}
          </p>
        )}

        <div className="mt-5 flex justify-end gap-2">
          <button
            type="button"
            onClick={onCancel}
            disabled={submitting}
            className="rounded-[var(--radius-md)] px-3 py-1.5 text-sm text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
          >
            취소
          </button>
          <button
            type="button"
            onClick={() => void handleSubmit()}
            disabled={!canSubmit}
            className={
              destructive
                ? "rounded-[var(--radius-md)] bg-[var(--status-destructive)] px-3 py-1.5 text-sm font-medium text-white disabled:opacity-40"
                : "rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-1.5 text-sm font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
            }
          >
            {submitting ? "처리 중..." : confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}
