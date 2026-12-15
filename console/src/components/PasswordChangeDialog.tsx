import { createPortal } from "react-dom";
import { useCallback, useEffect, useState } from "react";
import { X } from "lucide-react";
import type { AdminApiClient } from "../lib/api-client";
import type { Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { PasswordSettings } from "./PasswordSettings";

export interface PasswordChangeDialogProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** The password checks are locked (ADR-0033): the form cannot be sent until the lock ends. */
  locked?: boolean;
  /** A refusal said the checks are locked for this many seconds. */
  onLocked?: (seconds: number) => void;
  onError: (failure: Failure) => void;
  /** The server confirmed the change; the dialog closes right after. */
  onChanged?: () => void;
  onClose: () => void;
}

/**
 * The password form in a dialog, opened from 설정 > 계정. It closes when the server confirmed the
 * change, by its cancel button, its X or Escape; none of them works while the request runs.
 */
export function PasswordChangeDialog({
  api,
  lang = "ko",
  locked = false,
  onLocked,
  onError,
  onChanged,
  onClose,
}: PasswordChangeDialogProps) {
  const t = getMessages(lang);
  const [busy, setBusy] = useState(false);
  const tryClose = useCallback(() => {
    if (!busy) onClose();
  }, [busy, onClose]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") tryClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tryClose]);

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="password-dialog-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="mb-4 flex items-start justify-between gap-3">
          <h2
            id="password-dialog-title"
            className="text-[15px] font-semibold text-[var(--text-primary)]"
          >
            {t.account.passwordDialogTitle}
          </h2>
          <button
            type="button"
            onClick={tryClose}
            disabled={busy}
            aria-label={t.common.close}
            title={t.common.close}
            className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-40"
          >
            <X className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
          </button>
        </div>
        <p
          role="note"
          className="mb-4 rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
        >
          {t.account.passwordSessionsEndNote}
        </p>
        <PasswordSettings
          api={api}
          lang={lang}
          locked={locked}
          onLocked={onLocked}
          onError={onError}
          onChanged={() => {
            onChanged?.();
            onClose();
          }}
          onCancel={tryClose}
          onBusyChange={setBusy}
        />
      </div>
    </div>,
    document.body
  );
}
