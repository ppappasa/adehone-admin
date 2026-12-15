import { useEffect, useState, type KeyboardEvent } from "react";
import { Eye, EyeOff } from "lucide-react";
import type { AdminApiClient } from "../lib/api-client";
import {
  describeFailure,
  passwordCheckMessage,
  passwordLockSeconds,
  type Failure,
} from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { BusyButton } from "./BusyButton";

export interface PasswordSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** The password checks are locked (ADR-0033): sending is off until the lock ends. */
  locked?: boolean;
  /** A refusal said the checks are locked for this many seconds. */
  onLocked?: (seconds: number) => void;
  onError: (failure: Failure) => void;
  /** The server confirmed the change. The account dialog closes on it. */
  onChanged?: () => void;
  /** Adds a cancel button; the dialog that holds the form closes on it. */
  onCancel?: () => void;
  /** Tells the dialog while the request runs, so it cannot be closed under it. */
  onBusyChange?: (busy: boolean) => void;
}

const FIELD_CLASS =
  "w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-2 pl-3 pr-10 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none";

type FieldName = "current" | "next" | "confirm";

const HIDDEN: Record<FieldName, boolean> = { current: false, next: false, confirm: false };

/**
 * The signed-in account changes its own password, in the dialog opened from 설정 > 계정 (issue #62).
 * Success is not announced (ADR-0010): the fields empty and the dialog closes once the server
 * confirmed the change, which stays in the audit log. The confirmation is
 * compared here and never sent. The current password is always typed by hand: the browser must not
 * fill in the password it saved at sign-in, or anyone at an unattended console could change it. Each field has its own eye button that shows the typed password as plain text
 * until it is pressed again.
 */
export function PasswordSettings({
  api,
  lang = "ko",
  locked = false,
  onLocked,
  onError,
  onChanged,
  onCancel,
  onBusyChange,
}: PasswordSettingsProps) {
  const t = getMessages(lang);
  const s = t.settings;
  const [current, setCurrent] = useState("");
  const [next, setNext] = useState("");
  const [confirm, setConfirm] = useState("");
  const [shown, setShown] = useState(HIDDEN);
  /**
   * The current password field stays read-only until it is focused. Browsers ignore
   * `autocomplete="off"` on password fields but never fill a read-only one when the page opens.
   */
  const [currentArmed, setCurrentArmed] = useState(false);
  const [saving, setSaving] = useState(false);
  /** The refused current password, written under the fields in the dialog itself. */
  const [checkError, setCheckError] = useState<string | null>(null);

  useEffect(() => {
    onBusyChange?.(saving);
  }, [saving, onBusyChange]);

  const mismatch = confirm !== "" && next !== confirm;
  const canSubmit = current !== "" && next !== "" && next === confirm && !saving && !locked;

  async function submit() {
    if (!canSubmit) return;
    setSaving(true);
    setCheckError(null);
    try {
      await api.changePassword(current, next);
      setCurrent("");
      setNext("");
      setConfirm("");
      setShown(HIDDEN);
      setCurrentArmed(false);
      onChanged?.();
    } catch (e) {
      const message = passwordCheckMessage(e, lang);
      if (message !== null) {
        setCheckError(message);
        const seconds = passwordLockSeconds(e);
        if (seconds !== null) onLocked?.(seconds);
      } else {
        onError(describeFailure(e, s.passwordChangeFailed, lang));
      }
    } finally {
      setSaving(false);
    }
  }

  function onEnter(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter" && !isImeComposing(e)) {
      e.preventDefault();
      void submit();
    }
  }

  function field(
    name: FieldName,
    id: string,
    label: string,
    value: string,
    setValue: (value: string) => void,
    extra: {
      autoComplete: string;
      maxLength?: number;
      describedBy?: string;
      invalid?: boolean;
      /** Read-only until focused, and marked so password managers leave it alone. */
      noAutofill?: boolean;
    }
  ) {
    const visible = shown[name];
    const toggleLabel = visible ? s.passwordHide(label) : s.passwordShow(label);
    const Icon = visible ? EyeOff : Eye;
    return (
      <>
        <label htmlFor={id} className="block text-[12px] font-semibold text-[var(--text-primary)]">
          {label}
        </label>
        <div className="relative mt-1.5">
          <input
            id={id}
            type={visible ? "text" : "password"}
            autoComplete={extra.autoComplete}
            readOnly={extra.noAutofill ? !currentArmed : undefined}
            onFocus={extra.noAutofill ? () => setCurrentArmed(true) : undefined}
            data-1p-ignore={extra.noAutofill || undefined}
            data-lpignore={extra.noAutofill ? "true" : undefined}
            data-bwignore={extra.noAutofill || undefined}
            data-form-type={extra.noAutofill ? "other" : undefined}
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            maxLength={extra.maxLength}
            aria-describedby={extra.describedBy}
            aria-invalid={extra.invalid || undefined}
            value={value}
            onChange={(e) => {
              setValue(e.target.value);
              if (name === "current") setCheckError(null);
            }}
            onKeyDown={onEnter}
            className={FIELD_CLASS}
          />
          <button
            type="button"
            onClick={() => setShown((prev) => ({ ...prev, [name]: !prev[name] }))}
            aria-label={toggleLabel}
            aria-pressed={visible}
            aria-controls={id}
            title={toggleLabel}
            className="absolute inset-y-0 right-0 flex w-9 items-center justify-center rounded-r-[var(--radius-md)] text-[var(--text-muted)] hover:text-[var(--text-primary)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
          >
            <Icon className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
          </button>
        </div>
      </>
    );
  }

  return (
    <div>
      <div className="space-y-4 text-[13px]">
        <div>
          {field("current", "password-current", s.passwordCurrentLabel, current, setCurrent, {
            autoComplete: "off",
            noAutofill: true,
          })}
        </div>
        <div>
          {field("next", "password-new", s.passwordNewLabel, next, setNext, {
            autoComplete: "new-password",
            maxLength: 128,
            describedBy: "password-policy",
          })}
          <p id="password-policy" className="mt-1.5 text-[12px] text-[var(--text-muted)]">
            {s.passwordPolicyHelp}
          </p>
        </div>
        <div>
          {field("confirm", "password-confirm", s.passwordConfirmLabel, confirm, setConfirm, {
            autoComplete: "new-password",
            maxLength: 128,
            describedBy: mismatch ? "password-mismatch" : undefined,
            invalid: mismatch,
          })}
          {mismatch && (
            <p id="password-mismatch" className="mt-1.5 text-[12px] text-[var(--status-danger)]">
              {s.passwordMismatch}
            </p>
          )}
        </div>
        {checkError && (
          <p role="alert" className="text-[12px] text-[var(--status-danger)]">
            {checkError}
          </p>
        )}
        <div className="flex justify-end gap-2">
          {onCancel && (
            <button
              type="button"
              onClick={onCancel}
              disabled={saving}
              className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-40"
            >
              {t.common.cancel}
            </button>
          )}
          <BusyButton
            onClick={() => void submit()}
            disabled={!canSubmit}
            busy={saving}
            busyText={t.common.processing}
            className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
          >
            {s.passwordSubmit}
          </BusyButton>
        </div>
      </div>
    </div>
  );
}
