import { useCallback, useEffect, useState } from "react";
import type { AdminApiClient, InactivitySettingsDto } from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { FilterMenu } from "./FilterMenu";

/** The inactivity periods the server accepts, in days (ADR-0047). */
export const INACTIVITY_DAY_PRESETS = [15, 30, 60, 90] as const;

export interface InactivitySettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

/**
 * How long an account may go unused before it becomes inactive. A new choice ends other people's
 * access, so it is sent only with a reason and the password; the menu shows what the server holds.
 */
export function InactivitySettings({ api, lang = "ko", onError }: InactivitySettingsProps) {
  const t = getMessages(lang);
  const s = t.settings;
  const [settings, setSettings] = useState<InactivitySettingsDto | null>(null);
  const [choice, setChoice] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSettings(await api.getInactivitySettings());
    } catch (e) {
      onError(describeFailure(e, s.inactivityLoadFailed, lang));
    }
  }, [api, lang, onError, s.inactivityLoadFailed]);

  useEffect(() => {
    void load();
  }, [load]);

  if (!settings) return null;

  async function save(payload: { reason: string; reauthPassword: string }) {
    if (!settings || choice === null || saving) return;
    setSaving(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      setSettings(await api.updateInactivitySettings(settings.version, choice, payload.reason));
      setChoice(null);
    } catch (e) {
      if (e && typeof e === "object" && "status" in e && e.status === 409) {
        setChoice(null);
        onError(describeFailure(e, s.inactivitySaveFailed, lang));
        await load();
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
      <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
        <div>
          <p className="font-semibold text-[var(--text-primary)]">{s.inactivityLabel}</p>
          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{s.inactivityHelp}</p>
        </div>
        <FilterMenu
          menuLabel={s.inactivityAria}
          value={String(settings.days)}
          options={INACTIVITY_DAY_PRESETS.map((days) => ({
            value: String(days),
            label: s.inactivityDays(days),
          }))}
          onChange={(value) => {
            if (Number(value) === settings.days) return;
            setModalError(null);
            setChoice(Number(value));
          }}
          emphasizeChange={false}
          align="right"
          disabled={saving}
        />
      </div>

      {choice !== null && (
        <ActionConfirmModal
          title={s.inactivityModalTitle}
          description={s.inactivityModalDesc(choice)}
          confirmLabel={s.inactivityModalConfirm}
          requireReason
          requireReauth
          submitting={saving}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setChoice(null)}
          onConfirm={save}
        />
      )}
    </div>
  );
}
