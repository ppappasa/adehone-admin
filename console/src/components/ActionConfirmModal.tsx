import { createPortal } from "react-dom";
import { useState, type ReactNode } from "react";
import { OctagonAlert, X } from "lucide-react";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { BusyButton } from "./BusyButton";

export interface ActionConfirmModalProps {
  title: string;
  description: string;
  /** A consequence to weigh before confirming, shown apart from the description. */
  warning?: string;
  confirmLabel: string;
  destructive?: boolean;
  requireReason?: boolean;
  requireReauth?: boolean;
  /** Further choices the action needs, shown above the reason and password. */
  children?: ReactNode;
  /** Holds the confirm button back until those choices are complete. */
  confirmBlocked?: boolean;
  submitting: boolean;
  errorMessage?: string | null;
  lang?: ConsoleLanguage;
  onCancel: () => void;
  onConfirm: (payload: { reason: string; reauthPassword: string }) => Promise<void> | void;
}

export function ActionConfirmModal({
  title,
  description,
  warning,
  confirmLabel,
  destructive = false,
  requireReason = false,
  requireReauth = false,
  children,
  confirmBlocked = false,
  submitting,
  errorMessage,
  lang = "ko",
  onCancel,
  onConfirm,
}: ActionConfirmModalProps) {
  const [reason, setReason] = useState("");
  const [reauthPassword, setReauthPassword] = useState("");
  /**
   * The password stays read-only until it is focused, so the browser does not fill a saved password
   * before the administrator types it, as on the sign-in screen and 설정 > 비밀번호 변경.
   */
  const [reauthArmed, setReauthArmed] = useState(false);
  const t = getMessages(lang);

  const canSubmit =
    !submitting &&
    !confirmBlocked &&
    (!requireReason || reason.trim().length > 0) &&
    (!requireReauth || reauthPassword.length > 0);

  async function handleSubmit() {
    if (!canSubmit) return;
    await onConfirm({ reason: reason.trim(), reauthPassword });
  }

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="action-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2">
            {destructive && (
              <OctagonAlert
                className="h-4 w-4 shrink-0 text-[var(--status-danger)]"
                strokeWidth={2.1}
                aria-hidden="true"
              />
            )}
            <h2
              id="action-modal-title"
              className="text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]"
            >
              {title}
            </h2>
          </div>
          <button
            type="button"
            onClick={onCancel}
            aria-label={t.common.close}
            className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>

        <p className="mt-2 text-[13px] leading-relaxed text-[var(--text-secondary)]">
          {description}
        </p>

        {warning && (
          <p
            role="note"
            className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
          >
            {warning}
          </p>
        )}

        {children}

        {requireReason && (
          <div className="mt-4">
            <label
              htmlFor="action-reason-input"
              className="block text-[12px] font-semibold text-[var(--text-primary)]"
            >
              {t.modal.reasonLabel}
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
              placeholder={t.modal.reasonPlaceholder}
              className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
            />
          </div>
        )}

        {requireReauth && (
          <div className="mt-4">
            <label
              htmlFor="action-reauth-input"
              className="block text-[12px] font-semibold text-[var(--text-primary)]"
            >
              {t.modal.reauthLabel}
            </label>
            <input
              id="action-reauth-input"
              type="password"
              autoComplete="off"
              readOnly={!reauthArmed}
              onFocus={() => setReauthArmed(true)}
              data-1p-ignore
              data-lpignore="true"
              data-bwignore
              data-form-type="other"
              value={reauthPassword}
              onChange={(e) => setReauthPassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isImeComposing(e)) {
                  void handleSubmit();
                }
              }}
              placeholder={t.modal.reauthPlaceholder}
              className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
            />
          </div>
        )}

        {errorMessage && (
          <p
            role="alert"
            className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
          >
            {errorMessage}
          </p>
        )}

        <div className="mt-5 flex items-center justify-end gap-2 border-t border-[var(--border-soft)] pt-4">
          <button
            type="button"
            onClick={onCancel}
            disabled={submitting}
            className="rounded-[var(--radius-md)] px-3 py-1.5 text-[12.5px] font-medium text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            {t.common.cancel}
          </button>
          <BusyButton
            onClick={() => void handleSubmit()}
            disabled={!canSubmit}
            busy={submitting}
            busyText={t.common.processing}
            className={
              destructive
                ? "rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                : "rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
            }
          >
            {confirmLabel}
          </BusyButton>
        </div>
      </div>
    </div>,
    document.body
  );
}
