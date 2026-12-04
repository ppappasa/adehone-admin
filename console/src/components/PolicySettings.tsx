import { useCallback, useEffect, useRef, useState, type FocusEvent } from "react";
import type { AdminApiClient, AdminSettingsDto } from "../lib/api-client";
import { describeFailure, explainFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { isValidRetentionDays, widensDeletion } from "../lib/retention";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { RetentionSettings } from "./RetentionSettings";
import { ToggleSwitch } from "./ToggleSwitch";

export interface PolicySettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

type Patch = Partial<Omit<AdminSettingsDto, "version">>;

const MAX_LEASE_TTL_HOURS = 168;

const INPUT =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none";

/**
 * True when focus really moved on. Switching to another window also blurs the field, but leaves it
 * focused, and a half-typed value must not be applied then.
 */
function hasLeft(e: FocusEvent<HTMLElement>): boolean {
  const inside = (node: Node | null) => node !== null && e.currentTarget.contains(node);
  return !inside(e.relatedTarget as Node | null) && !inside(document.activeElement);
}

const keysOf = (patch: Patch) => Object.keys(patch) as (keyof Patch)[];

/**
 * Server policy and retention settings. There is no save button: each change is applied once it is
 * finished, the screen shows what the server confirmed, and only failures are announced.
 */
export function PolicySettings({ api, lang = "ko", onError }: PolicySettingsProps) {
  const [draft, setDraft] = useState<AdminSettingsDto | null>(null);
  const [saving, setSaving] = useState(0);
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
    if ("leaseTtlHours" in patch) return t.settings.leaseFailed;
    if ("autoDeleteEnabled" in patch) return t.settings.autoDeleteFailed;
    if ("retentionDays" in patch) return t.settings.retentionFailed;
    return t.settings.termsFailed;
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
    const { leaseTtlHours: lease, retentionDays: days, termsVersion, termsText } = patch;
    if (
      lease !== undefined &&
      !(Number.isInteger(lease) && lease >= 0 && lease <= MAX_LEASE_TTL_HOURS)
    ) {
      return t.settings.invalidLease;
    }
    if (days !== undefined && !isValidRetentionDays(days)) return t.settings.invalidRetention;
    if (termsVersion?.trim() === "" || termsText?.trim() === "") return t.settings.invalidTerms;
    return null;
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
    if (widensDeletion(current, { ...current, ...patch })) {
      setConfirming(patch);
      return;
    }
    send(patch);
  }

  function send(patch: Patch) {
    if (!intended.current) return;
    intended.current = { ...intended.current, ...patch };
    const mine = generation.current;
    setSaving((n) => n + 1);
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
      } finally {
        setSaving((n) => n - 1);
      }
    });
  }

  const edit = (patch: Patch) => setDraft((d) => d && { ...d, ...patch });

  if (!draft) return null;

  const terms = () => commit({ termsVersion: draft.termsVersion, termsText: draft.termsText });
  const lease = () => commit({ leaseTtlHours: draft.leaseTtlHours });

  return (
    <div>
      <div className="mb-2 flex items-baseline justify-between gap-3">
        <h2 className="text-[12px] font-semibold text-[var(--text-muted)]">
          {t.settings.policySectionTitle}
        </h2>
        <span aria-live="polite" className="text-[11.5px] text-[var(--text-muted)]">
          {saving > 0 ? t.settings.saving : t.settings.autoApplyHint}
        </span>
      </div>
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
        <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
          <div>
            <label htmlFor="settings-lease-ttl" className="font-semibold text-[var(--text-primary)]">
              {t.settings.leaseTtlLabel}
            </label>
            <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{t.settings.leaseTtlHelp}</p>
          </div>
          <input
            id="settings-lease-ttl"
            type="number"
            min={0}
            max={MAX_LEASE_TTL_HOURS}
            value={Number.isNaN(draft.leaseTtlHours) ? "" : draft.leaseTtlHours}
            onChange={(e) =>
              // An empty field is not zero hours, which would force every client online.
              edit({ leaseTtlHours: e.target.value === "" ? Number.NaN : Number(e.target.value) })
            }
            onKeyDown={(e) => {
              if (e.key === "Enter" && !isImeComposing(e)) lease();
            }}
            onBlur={(e) => {
              if (hasLeft(e)) lease();
            }}
            className={`tabular-nums w-24 px-2.5 text-right ${INPUT}`}
          />
        </div>
        {/* The version and the text it names are applied together, once both are left. */}
        <div
          className="px-4 py-3.5 text-[13px]"
          onBlur={(e) => {
            if (hasLeft(e)) terms();
          }}
        >
          <label
            htmlFor="settings-terms-version"
            className="block font-semibold text-[var(--text-primary)]"
          >
            {t.settings.termsVersionLabel}
          </label>
          <input
            id="settings-terms-version"
            type="text"
            value={draft.termsVersion}
            onChange={(e) => edit({ termsVersion: e.target.value })}
            className={`mt-1.5 w-full px-3 ${INPUT}`}
          />
          <label
            htmlFor="settings-terms-text"
            className="mt-3.5 block font-semibold text-[var(--text-primary)]"
          >
            {t.settings.termsTextLabel}
          </label>
          <textarea
            id="settings-terms-text"
            rows={3}
            value={draft.termsText}
            onChange={(e) => edit({ termsText: e.target.value })}
            className={`mt-1.5 w-full px-3 ${INPUT}`}
          />
          <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">{t.settings.termsApplyHint}</p>
        </div>
      </div>
      <div className="mt-6">
        <RetentionSettings
          enabled={draft.autoDeleteEnabled}
          days={draft.retentionDays}
          lang={lang}
          onToggle={(next) => {
            edit({ autoDeleteEnabled: next });
            commit({ autoDeleteEnabled: next });
          }}
          onDaysChange={(days) => edit({ retentionDays: days })}
          onDaysCommit={() => commit({ retentionDays: draft.retentionDays })}
        />
      </div>

      {confirming && (
        <ActionConfirmModal
          title={t.retention.confirmTitle}
          description={t.retention.confirmDesc(confirming.retentionDays ?? draft.retentionDays)}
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
