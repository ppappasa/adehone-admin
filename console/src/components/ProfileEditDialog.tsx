import { createPortal } from "react-dom";
import { useCallback, useEffect, useState, type KeyboardEvent } from "react";
import { X } from "lucide-react";
import type {
  AdminAccountResponse,
  AdminAccountUpdateRequest,
  AdminApiClient,
} from "../lib/api-client";
import {
  describeFailure,
  passwordCheckMessage,
  passwordLockSeconds,
  type Failure,
} from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { BusyButton } from "./BusyButton";

export interface ProfileEditDialogProps {
  api: AdminApiClient;
  account: AdminAccountResponse;
  lang?: ConsoleLanguage;
  /** The password checks are locked (ADR-0033): saving is off until the lock ends. */
  locked?: boolean;
  /** A refusal said the checks are locked for this many seconds. */
  onLocked?: (seconds: number) => void;
  onError: (failure: Failure) => void;
  /** The server confirmed the change and answered with the account as it now stands. */
  onSaved: (account: AdminAccountResponse) => void;
  onClose: () => void;
}

const FIELD_CLASS =
  "w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-60";

/**
 * The account holder edits their own name, email, phone number and department in a dialog
 * (issues #62 and #74). The current password is the last field and is typed by hand each time,
 * like the password change: it stays read-only until focused and is marked for password managers
 * to skip, so an unattended console cannot be used to change the details. The dialog closes only
 * once the server confirmed the change; a refusal keeps it open with what was typed. Cancel, the X
 * and Escape close it without sending anything, and none of them works while the request runs.
 */
export function ProfileEditDialog({
  api,
  account,
  lang = "ko",
  locked = false,
  onLocked,
  onError,
  onSaved,
  onClose,
}: ProfileEditDialogProps) {
  const t = getMessages(lang);
  const a = t.account;
  const [name, setName] = useState(account.name);
  const [email, setEmail] = useState(account.email ?? "");
  const [phone, setPhone] = useState(account.phone ?? "");
  const [department, setDepartment] = useState(account.department ?? "");
  const [password, setPassword] = useState("");
  const [passwordArmed, setPasswordArmed] = useState(false);
  const [saving, setSaving] = useState(false);
  /** The refused current password, written under the fields in the dialog itself. */
  const [checkError, setCheckError] = useState<string | null>(null);

  const tryClose = useCallback(() => {
    if (!saving) onClose();
  }, [saving, onClose]);

  useEffect(() => {
    function onKey(e: globalThis.KeyboardEvent) {
      if (e.key === "Escape") tryClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tryClose]);

  const changes: Pick<AdminAccountUpdateRequest, "name" | "email" | "phone" | "department"> = {};
  if (name.trim() !== account.name) changes.name = name.trim();
  if (email.trim() !== (account.email ?? "")) changes.email = email.trim();
  if (phone.trim() !== (account.phone ?? "")) changes.phone = phone.trim();
  // A blank department is sent as a change that clears it; the other three cannot be blank.
  if (department.trim() !== (account.department ?? "")) changes.department = department.trim();
  const blank = name.trim() === "" || email.trim() === "" || phone.trim() === "";
  const canSave =
    !saving && !locked && !blank && password !== "" && Object.keys(changes).length > 0;

  async function save() {
    if (!canSave) return;
    setSaving(true);
    setCheckError(null);
    try {
      const res = await api.updateAccount({ currentPassword: password, ...changes });
      onSaved(res);
    } catch (e) {
      const message = passwordCheckMessage(e, lang);
      if (message !== null) {
        setCheckError(message);
        const seconds = passwordLockSeconds(e);
        if (seconds !== null) onLocked?.(seconds);
      } else {
        onError(describeFailure(e, a.profileSaveFailed, lang));
      }
      setSaving(false);
    }
  }

  function onEnter(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === "Enter" && !isImeComposing(e)) {
      e.preventDefault();
      void save();
    }
  }

  function field(
    id: string,
    label: string,
    value: string,
    setValue: (v: string) => void,
    maxLength: number,
    inputMode?: "email" | "tel"
  ) {
    return (
      <div>
        <label htmlFor={id} className="block text-[12px] font-semibold text-[var(--text-primary)]">
          {label}
        </label>
        <input
          id={id}
          type="text"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={onEnter}
          disabled={saving}
          autoComplete="off"
          inputMode={inputMode}
          maxLength={maxLength}
          spellCheck={false}
          className={`${FIELD_CLASS} mt-1.5`}
        />
      </div>
    );
  }

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="profile-dialog-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div
        data-testid="profile-edit-dialog"
        className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5"
      >
        <div className="mb-4 flex items-start justify-between gap-3">
          <h2
            id="profile-dialog-title"
            className="text-[15px] font-semibold text-[var(--text-primary)]"
          >
            {a.profileEdit}
          </h2>
          <button
            type="button"
            onClick={tryClose}
            disabled={saving}
            aria-label={t.common.close}
            title={t.common.close}
            className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-40"
          >
            <X className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
          </button>
        </div>

        <div className="space-y-4 text-[13px]">
          {field("profile-name", a.nameLabel, name, setName, 100)}
          {field("profile-email", a.emailLabel, email, setEmail, 254, "email")}
          {field("profile-phone", a.phoneLabel, phone, setPhone, 40, "tel")}
          {field("profile-department", a.departmentLabel, department, setDepartment, 100)}
          <div>
            <label
              htmlFor="profile-password"
              className="block text-[12px] font-semibold text-[var(--text-primary)]"
            >
              {t.settings.passwordCurrentLabel}
            </label>
            <input
              id="profile-password"
              type="password"
              value={password}
              onChange={(e) => {
                setPassword(e.target.value);
                setCheckError(null);
              }}
              onKeyDown={onEnter}
              onFocus={() => setPasswordArmed(true)}
              readOnly={!passwordArmed}
              disabled={saving}
              autoComplete="off"
              data-1p-ignore
              data-lpignore="true"
              data-bwignore
              data-form-type="other"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              maxLength={128}
              aria-describedby="profile-password-help"
              className={`${FIELD_CLASS} mt-1.5`}
            />
            <p id="profile-password-help" className="mt-1.5 text-[12px] text-[var(--text-muted)]">
              {a.profileEditPasswordHelp}
            </p>
          </div>
          {checkError && (
            <p role="alert" className="text-[12px] text-[var(--status-danger)]">
              {checkError}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={tryClose}
              disabled={saving}
              className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-40"
            >
              {t.common.cancel}
            </button>
            <BusyButton
              onClick={() => void save()}
              disabled={!canSave}
              busy={saving}
              busyText={t.common.processing}
              className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
            >
              {a.profileSave}
            </BusyButton>
          </div>
        </div>
      </div>
    </div>,
    document.body
  );
}
