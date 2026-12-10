import { useEffect, useState } from "react";
import type { AdminApiClient, AdminSessionResponse } from "../lib/api-client";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { FilterMenu } from "./FilterMenu";

/** The idle timeouts the server accepts, in minutes. There is no "no limit" (ADR-0023). */
export const SESSION_IDLE_PRESETS = [15, 30, 60, 180, 360] as const;

export interface SessionSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
  /** The session as the server holds it after a change, so the idle sign-out can count anew. */
  onChanged: (session: AdminSessionResponse) => void;
}

/**
 * The signed-in account's own idle timeout. Like the other settings it has no save button: a
 * choice is sent at once, the menu shows what the server confirmed, and only a failure is
 * announced.
 */
export function SessionSettings({ api, lang = "ko", onError, onChanged }: SessionSettingsProps) {
  const t = getMessages(lang).settings;
  const [minutes, setMinutes] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let active = true;
    api.getSession().then(
      (res) => active && setMinutes(res.idleMinutes),
      (e) => active && onError(describeFailure(e, t.sessionLoadFailed, lang))
    );
    return () => {
      active = false;
    };
  }, [api, lang, onError, t.sessionLoadFailed]);

  if (minutes === null) return null;

  async function choose(next: number) {
    if (next === minutes || saving) return;
    setSaving(true);
    try {
      const res = await api.updateIdleTimeout(next);
      setMinutes(res.idleMinutes);
      onChanged(res);
    } catch (e) {
      onError(describeFailure(e, t.sessionIdleFailed, lang));
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
      <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
        <div>
          <p className="font-semibold text-[var(--text-primary)]">{t.sessionIdleLabel}</p>
          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{t.sessionIdleHelp}</p>
        </div>
        <FilterMenu
          menuLabel={t.sessionIdleAria}
          value={String(minutes)}
          options={SESSION_IDLE_PRESETS.map((m) => ({
            value: String(m),
            label: t.durationLabel(m),
          }))}
          onChange={(value) => void choose(Number(value))}
          emphasizeChange={false}
          align="right"
          disabled={saving}
        />
      </div>
    </div>
  );
}
