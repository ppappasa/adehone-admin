import { createPortal } from "react-dom";
import { useCallback, useEffect, useState, type KeyboardEvent } from "react";
import { X } from "lucide-react";
import {
  ApiClientError,
  type AccountEmailVerificationDto,
  type AdminAccountResponse,
  type AdminApiClient,
} from "../lib/api-client";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { BusyButton } from "./BusyButton";

export interface EmailVerificationDialogProps {
  api: AdminApiClient;
  /** The account as the page last loaded it: its address and where a code stands. */
  account: AdminAccountResponse;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
  /** The server confirmed the code; the account comes back with the address verified. */
  onVerified: (account: AdminAccountResponse) => void;
  onClose: () => void;
}

const FIELD_CLASS =
  "w-40 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-center font-mono text-[15px] tracking-[0.3em] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-60";

/** How often the account is read again while a code is still being sent, and how many times. */
const POLL_MS = 3000;
const POLL_LIMIT = 20;

/**
 * Proves the account's email address (issue #93, ADR-0054). The page asks the server to mail a
 * six-digit code to the address on file and shows what the server says about it: queued, accepted
 * by the mail server, or failed. Nothing here says "sent" before the server does. The code is
 * typed by hand (digits only) and checked by the server, which counts the wrong tries; the dialog
 * closes only when the server confirmed. The address is shown as plain text.
 */
export function EmailVerificationDialog({
  api,
  account,
  lang = "ko",
  onError,
  onVerified,
  onClose,
}: EmailVerificationDialogProps) {
  const t = getMessages(lang);
  const v = t.account.emailVerification;
  const [state, setState] = useState<AccountEmailVerificationDto>(account.emailVerification);
  /** When another code may be asked for, on this browser's clock. */
  const [resendAt, setResendAt] = useState<number | null>(
    account.emailVerification.pending
      ? Date.now() + account.emailVerification.pending.resendAfterSeconds * 1000
      : null,
  );
  const [now, setNow] = useState(() => Date.now());
  const [code, setCode] = useState("");
  const [sending, setSending] = useState(false);
  const [checking, setChecking] = useState(false);
  const [codeError, setCodeError] = useState<string | null>(null);
  const busy = sending || checking;
  const pending = state.pending ?? null;
  const delivery = pending?.delivery ?? null;

  const tryClose = useCallback(() => {
    if (!busy) onClose();
  }, [busy, onClose]);

  useEffect(() => {
    function onKey(e: globalThis.KeyboardEvent) {
      if (e.key === "Escape") tryClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tryClose]);

  // A clock for the wait before another code may be asked for.
  useEffect(() => {
    if (resendAt === null || resendAt <= Date.now()) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [resendAt]);

  const reload = useCallback(async () => {
    const fresh = await api.getAccount();
    setState(fresh.emailVerification);
    if (fresh.emailVerification.pending) {
      setResendAt(Date.now() + fresh.emailVerification.pending.resendAfterSeconds * 1000);
      setNow(Date.now());
    } else {
      setResendAt(null);
    }
    return fresh;
  }, [api]);

  // While the code is still being sent, ask the server how it went.
  useEffect(() => {
    if (delivery !== "QUEUED") return;
    let tries = 0;
    let active = true;
    const timer = window.setInterval(() => {
      tries += 1;
      if (tries > POLL_LIMIT) {
        window.clearInterval(timer);
        return;
      }
      reload().catch(() => {
        if (active) window.clearInterval(timer);
      });
    }, POLL_MS);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [delivery, reload]);

  const waitSeconds = resendAt === null ? 0 : Math.max(0, Math.ceil((resendAt - now) / 1000));

  async function send() {
    if (busy || waitSeconds > 0) return;
    setSending(true);
    setCodeError(null);
    try {
      await api.requestEmailVerification();
      setCode("");
      await reload();
    } catch (e) {
      onError(describeFailure(e, v.requestFailed, lang));
      // A refusal may mean the state on screen is stale (already verified, mail gone).
      void reload().catch(() => undefined);
    } finally {
      setSending(false);
    }
  }

  async function confirm() {
    if (busy || !/^\d{6}$/.test(code)) return;
    setChecking(true);
    setCodeError(null);
    try {
      const verified = await api.confirmEmailVerification(code);
      onVerified(verified);
    } catch (e) {
      if (e instanceof ApiClientError && e.body.code === "verification_code_invalid") {
        const left = (e.body.details as { remainingAttempts?: number } | undefined)
          ?.remainingAttempts;
        setCodeError(typeof left === "number" ? v.wrongCode(left) : v.wrongCodeNoneLeft);
        setCode("");
        if (typeof left !== "number") void reload().catch(() => undefined);
      } else {
        onError(describeFailure(e, v.confirmFailed, lang));
      }
    } finally {
      setChecking(false);
    }
  }

  function onEnter(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter" && !isImeComposing(e)) {
      e.preventDefault();
      void confirm();
    }
  }

  const deliveryText =
    delivery === "QUEUED" ? v.queued : delivery === "SENT" ? v.sent : delivery === "FAILED" ? v.failed : null;
  const sendLabel = pending ? v.resendButton : v.sendButton;

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="email-verification-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="mb-3 flex items-start justify-between gap-3">
          <h2
            id="email-verification-title"
            className="text-[15px] font-semibold text-[var(--text-primary)]"
          >
            {v.title}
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
        <p className="mb-4 break-words text-[12.5px] leading-[1.6] text-[var(--text-muted)]">
          {v.desc(account.email ?? "")}
        </p>

        <div className="flex flex-wrap items-center gap-2">
          <BusyButton
            onClick={() => void send()}
            disabled={busy || waitSeconds > 0}
            busy={sending}
            busyText={t.common.processing}
            className="btn-outline rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-60"
          >
            {sendLabel}
          </BusyButton>
          {waitSeconds > 0 && (
            <span data-testid="email-resend-wait" className="text-[12px] text-[var(--text-muted)]">
              {v.resendWait(waitSeconds)}
            </span>
          )}
        </div>

        {deliveryText && (
          <p
            role="status"
            data-testid="email-delivery"
            data-delivery={delivery ?? undefined}
            className={`mt-3 text-[12.5px] leading-[1.6] ${
              delivery === "FAILED" ? "text-[var(--status-danger)]" : "text-[var(--text-soft)]"
            }`}
          >
            {deliveryText}
          </p>
        )}

        {pending && delivery !== "FAILED" && (
          <div className="mt-4">
            <label
              htmlFor="email-code"
              className="block text-[12px] font-semibold text-[var(--text-primary)]"
            >
              {v.codeLabel}
            </label>
            <div className="mt-1.5 flex items-center gap-2">
              <input
                id="email-code"
                inputMode="numeric"
                pattern="[0-9]*"
                autoComplete="one-time-code"
                maxLength={6}
                spellCheck={false}
                value={code}
                onChange={(e) => {
                  setCode(e.target.value.replace(/\D/g, "").slice(0, 6));
                  setCodeError(null);
                }}
                onKeyDown={onEnter}
                aria-invalid={codeError ? true : undefined}
                aria-describedby={codeError ? "email-code-error" : undefined}
                disabled={checking}
                className={FIELD_CLASS}
              />
              <BusyButton
                onClick={() => void confirm()}
                disabled={busy || !/^\d{6}$/.test(code)}
                busy={checking}
                busyText={t.common.processing}
                className="btn-outline rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-60"
              >
                {v.confirmButton}
              </BusyButton>
            </div>
            {codeError && (
              <p
                id="email-code-error"
                role="alert"
                className="mt-1.5 text-[12px] text-[var(--status-danger)]"
              >
                {codeError}
              </p>
            )}
          </div>
        )}

        <div className="mt-5 flex justify-end">
          <button
            type="button"
            onClick={tryClose}
            disabled={busy}
            className="btn-outline rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-60"
          >
            {v.close}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
