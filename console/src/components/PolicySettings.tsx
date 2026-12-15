import { useCallback, useEffect, useRef, useState } from "react";
import type { AdminApiClient, AdminSettingsDto } from "../lib/api-client";
import { describeFailure, explainFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import {
  isValidRetentionDays,
  RETENTION_DAY_FIELDS,
  wideningOf,
  type RetentionDayField,
} from "../lib/retention";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { RetentionSettings } from "./RetentionSettings";
import { ToggleSwitch } from "./ToggleSwitch";

export interface PolicySettingsProps {
  api: AdminApiClient;
  /**
   * The settings page this is shown on. Both are saved together as one server setting, so they
   * share the loading and saving here.
   */
  section: "policy" | "retention";
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

type Patch = Partial<Omit<AdminSettingsDto, "version">>;

const keysOf = (patch: Patch) => Object.keys(patch) as (keyof Patch)[];

/**
 * Server policy and retention settings. There is no save button: each change is applied once it is
 * finished, the screen shows what the server confirmed, and only failures are announced.
 */
export function PolicySettings({ api, section, lang = "ko", onError }: PolicySettingsProps) {
  const [draft, setDraft] = useState<AdminSettingsDto | null>(null);
  // A change that widens automatic deletion, waiting to be confirmed.
  const [confirming, setConfirming] = useState<Patch | null>(null);
  /** The last values the server confirmed. */
  const saved = useRef<AdminSettingsDto | null>(null);
  /** `saved` with the changes still on their way, which further changes are compared with. */
  const intended = useRef<AdminSettingsDto | null>(null);
  // Changes are sent one at a time, each on the version the previous one returned.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const generation = useRef(0);
  /** Changes queued behind the one being sent. */
  const waiting = useRef(0);
  const t = getMessages(lang);

  function failedTitle(patch: Patch): string {
    if ("signupEnabled" in patch) return t.settings.signupFailed;
    if ("autoDeleteEnabled" in patch) return t.settings.autoDeleteFailed;
    return t.settings.retentionFailed;
  }

  const load = useCallback(async () => {
    const res = await api.getSettings();
    saved.current = res;
    intended.current = res;
    setDraft(res);
  }, [api]);

  useEffect(() => {
    load().catch((e) => onError(describeFailure(e, t.settings.loadFailed, lang)));
  }, [load, lang, onError, t.settings.loadFailed]);

  function revert(patch: Patch) {
    const current = intended.current;
    if (!current) return;
    setDraft((d) => d && { ...d, ...Object.fromEntries(keysOf(patch).map((k) => [k, current[k]])) });
  }

  function problemWith(patch: Patch): string | null {
    const invalid = RETENTION_DAY_FIELDS.some((f) => {
      const days = patch[f];
      return days !== undefined && !isValidRetentionDays(days);
    });
    return invalid ? t.settings.invalidRetention : null;
  }

  /** Applies a finished change, unless it changes nothing, is invalid, or needs confirmation. */
  function commit(patch: Patch) {
    const current = intended.current;
    if (!current || keysOf(patch).every((k) => Object.is(patch[k], current[k]))) return;
    const problem = problemWith(patch);
    if (problem) {
      revert(patch);
      onError(explainFailure(failedTitle(patch), problem));
      return;
    }
    if (wideningOf(current, { ...current, ...patch })) {
      setConfirming(patch);
      return;
    }
    send(patch);
  }

  function send(patch: Patch) {
    if (!intended.current) return;
    intended.current = { ...intended.current, ...patch };
    const mine = generation.current;
    waiting.current += 1;
    queue.current = queue.current.then(async () => {
      waiting.current -= 1;
      try {
        const base = saved.current;
        // An earlier failure reloaded the screen, so later changes no longer apply to it.
        if (!base || mine !== generation.current) return;
        const updated = await api.updateSettings({ ...base, ...patch });
        saved.current = updated;
        // Keep whatever the administrator has typed since and not finished yet.
        setDraft((d) => {
          if (!d) return updated;
          const unfinished = (Object.keys(updated) as (keyof AdminSettingsDto)[]).filter(
            (k) => !Object.is(d[k], base[k]) && !Object.is(d[k], (patch as AdminSettingsDto)[k])
          );
          return { ...updated, ...Object.fromEntries(unfinished.map((k) => [k, d[k]])) };
        });
      } catch (e) {
        generation.current += 1;
        // The changes queued behind this one are dropped, which the failure has to say.
        const unsent = waiting.current;
        const note = unsent > 0 ? t.settings.unsentNote(unsent) : undefined;
        onError(describeFailure(e, failedTitle(patch), lang, note));
        // Show what the server actually holds; fall back to the last confirmed values.
        await load().catch(() => {
          intended.current = saved.current;
          setDraft(saved.current);
        });
      }
    });
  }

  const edit = (patch: Patch) => setDraft((d) => d && { ...d, ...patch });

  if (!draft) return null;

  return (
    <div>
      {section === "policy" && (
      <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
        <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
          <div>
            <p
              id="settings-signup-enabled-label"
              className="font-semibold text-[var(--text-primary)]"
            >
              {t.settings.signupEnabledLabel}
            </p>
            <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
              {t.settings.signupEnabledHelp}
            </p>
          </div>
          <ToggleSwitch
            checked={draft.signupEnabled}
            labelledBy="settings-signup-enabled-label"
            onChange={(next) => {
              edit({ signupEnabled: next });
              commit({ signupEnabled: next });
            }}
          />
        </div>
      </div>
      )}
      {section === "retention" && (
        <RetentionSettings
          values={draft}
          lang={lang}
          onToggle={(next) => {
            edit({ autoDeleteEnabled: next });
            commit({ autoDeleteEnabled: next });
          }}
          onDaysChange={(field: RetentionDayField, days) => edit({ [field]: days })}
          onDaysCommit={(field: RetentionDayField) => commit({ [field]: draft[field] })}
        />
      )}

      {confirming && intended.current && (
        <ActionConfirmModal
          title={t.retention.confirmTitle}
          description={t.retention.confirmDesc(
            wideningOf(intended.current, { ...intended.current, ...confirming }) ?? {}
          )}
          confirmLabel={t.retention.confirmButton}
          destructive
          submitting={false}
          lang={lang}
          onCancel={() => {
            revert(confirming);
            setConfirming(null);
          }}
          onConfirm={() => {
            const patch = confirming;
            setConfirming(null);
            send(patch);
          }}
        />
      )}
    </div>
  );
}
