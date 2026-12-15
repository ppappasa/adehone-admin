import { createPortal } from "react-dom";
import { useEffect, useState } from "react";
import { X } from "lucide-react";
import type { AdminApiClient } from "../lib/api-client";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { AVATAR_IDS, Avatar } from "./Avatar";
import { BusyButton } from "./BusyButton";

export interface AvatarPickerDialogProps {
  api: AdminApiClient;
  loginId: string;
  current: string;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
  /** The server confirmed the new avatar. */
  onSaved: (avatar: string) => void;
  onClose: () => void;
}

/** The first choice is the default (the login ID's first character); the rest are the faces. */
export function AvatarPickerDialog({
  api,
  loginId,
  current,
  lang = "ko",
  onError,
  onSaved,
  onClose,
}: AvatarPickerDialogProps) {
  const t = getMessages(lang);
  const a = t.account;
  const [chosen, setChosen] = useState(AVATAR_IDS.includes(current) ? current : "initial");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !saving) onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [saving, onClose]);

  async function save() {
    if (saving || chosen === current) return;
    setSaving(true);
    try {
      const res = await api.updateAvatar(chosen);
      onSaved(res.avatar);
    } catch (e) {
      onError(describeFailure(e, a.avatarSaveFailed, lang));
      setSaving(false);
    }
  }

  const nameOf = (id: string) =>
    id === "initial" ? a.avatarDefaultName : a.avatarFaceName(Number(id.slice(5)));

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="avatar-dialog-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="flex items-start justify-between gap-3">
          <h2
            id="avatar-dialog-title"
            className="text-[15px] font-semibold text-[var(--text-primary)]"
          >
            {a.avatarDialogTitle}
          </h2>
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            aria-label={t.common.close}
            title={t.common.close}
            className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-40"
          >
            <X className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
          </button>
        </div>
        <p className="mt-1 text-[12px] text-[var(--text-muted)]">{a.avatarHelp}</p>

        <div role="radiogroup" aria-label={a.avatarDialogTitle} className="my-4 grid grid-cols-6 gap-2.5">
          {AVATAR_IDS.map((id) => {
            const selected = id === chosen;
            return (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={selected}
                aria-label={nameOf(id)}
                title={nameOf(id)}
                data-avatar-option={id}
                disabled={saving}
                onClick={() => setChosen(id)}
                className={`flex aspect-square w-full items-center justify-center rounded-full p-0 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent-primary)] ${
                  selected
                    ? "outline outline-2 outline-offset-2 outline-[var(--accent-primary)]"
                    : "hover:opacity-85"
                }`}
              >
                <Avatar avatar={id} loginId={loginId} size={48} className="!h-full !w-full" />
              </button>
            );
          })}
        </div>

        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-40"
          >
            {t.common.cancel}
          </button>
          <BusyButton
            onClick={() => void save()}
            disabled={saving || chosen === current}
            busy={saving}
            busyText={t.common.processing}
            className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
          >
            {a.avatarSave}
          </BusyButton>
        </div>
      </div>
    </div>,
    document.body
  );
}
