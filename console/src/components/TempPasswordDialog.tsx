import { createPortal } from "react-dom";
import { useState } from "react";
import { ClipboardCopy, KeyRound } from "lucide-react";
import type { AdminPasswordResetResponse } from "../lib/api-client";
import { formatDateTime } from "../lib/datetime";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export interface TempPasswordDialogProps {
  loginId: string;
  issued: AdminPasswordResetResponse;
  lang?: ConsoleLanguage;
  onClose: () => void;
}

/** The one-time reveal of a temporary password. It is held in memory only and closed by hand. */
export function TempPasswordDialog({
  loginId,
  issued,
  lang = "ko",
  onClose,
}: TempPasswordDialogProps) {
  const [copied, setCopied] = useState<boolean | null>(null);
  const t = getMessages(lang);

  async function copy() {
    try {
      // `clipboard` is missing outside a secure context, such as plain HTTP on an intranet.
      if (!navigator.clipboard) throw new Error("clipboard unavailable");
      await navigator.clipboard.writeText(issued.temporaryPassword);
      setCopied(true);
    } catch {
      setCopied(false);
    }
  }

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="temp-password-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="flex items-center gap-2">
          <KeyRound
            className="h-4 w-4 shrink-0 text-[var(--status-info)]"
            strokeWidth={2.1}
            aria-hidden="true"
          />
          <h2
            id="temp-password-title"
            className="text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]"
          >
            {t.tempPassword.title}
          </h2>
        </div>

        <p className="mt-2 text-[13px] leading-relaxed text-[var(--text-secondary)]">
          {t.tempPassword.description(loginId)}
        </p>

        <code className="mt-3 block select-all break-all rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-2 font-mono text-[13px] text-[var(--text-primary)]">
          {issued.temporaryPassword}
        </code>
        <p className="mt-2 text-[12px] text-[var(--text-muted)]">
          {t.tempPassword.onceOnly(formatDateTime(issued.expiresAt))}
        </p>
        <p aria-live="polite" className="mt-1 min-h-[1.5em] text-[12px] text-[var(--text-secondary)]">
          {copied === null ? "" : copied ? t.tempPassword.copied : t.tempPassword.copyFailed}
        </p>

        <div className="mt-3 flex items-center justify-end gap-2 border-t border-[var(--border-soft)] pt-4">
          <button
            type="button"
            onClick={onClose}
            className="rounded-[var(--radius-md)] px-3 py-1.5 text-[12.5px] font-medium text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            {t.common.close}
          </button>
          <button
            type="button"
            autoFocus
            onClick={() => void copy()}
            className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)]"
          >
            <ClipboardCopy className="h-3.5 w-3.5" aria-hidden="true" />
            <span>{t.common.copy}</span>
          </button>
        </div>
      </div>
    </div>,
    document.body
  );
}
