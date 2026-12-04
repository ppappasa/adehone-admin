import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { isValidRetentionDays, MAX_RETENTION_DAYS } from "../lib/retention";
import { ToggleSwitch } from "./ToggleSwitch";

export interface RetentionSettingsProps {
  enabled: boolean;
  /** `NaN` while the field is empty. */
  days: number;
  lang?: ConsoleLanguage;
  onToggle: (enabled: boolean) => void;
  onDaysChange: (days: number) => void;
  /** The administrator finished typing the period. */
  onDaysCommit: () => void;
}

export function RetentionSettings({
  enabled,
  days,
  lang = "ko",
  onToggle,
  onDaysChange,
  onDaysCommit,
}: RetentionSettingsProps) {
  const t = getMessages(lang).retention;
  const invalid = !isValidRetentionDays(days);
  return (
    <div>
      <h2 className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]">{t.sectionTitle}</h2>
      <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
        <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
          <div>
            <p id="settings-auto-delete-label" className="font-semibold text-[var(--text-primary)]">
              {t.autoDeleteLabel}
            </p>
            <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{t.autoDeleteHelp}</p>
          </div>
          <ToggleSwitch
            checked={enabled}
            labelledBy="settings-auto-delete-label"
            onChange={onToggle}
          />
        </div>
        <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
          <div>
            <label htmlFor="settings-retention-days" className="font-semibold text-[var(--text-primary)]">
              {t.daysLabel}
            </label>
            <p
              className={`mt-0.5 text-[12px] ${
                invalid ? "text-[var(--status-danger)]" : "text-[var(--text-muted)]"
              }`}
            >
              {t.daysHelp}
            </p>
          </div>
          <input
            id="settings-retention-days"
            type="number"
            min={1}
            max={MAX_RETENTION_DAYS}
            disabled={!enabled}
            aria-invalid={invalid}
            value={Number.isNaN(days) ? "" : days}
            onChange={(e) =>
              onDaysChange(e.target.value === "" ? Number.NaN : Number(e.target.value))
            }
            onKeyDown={(e) => {
              if (e.key === "Enter" && !isImeComposing(e)) onDaysCommit();
            }}
            onBlur={(e) => {
              // Switching windows keeps the field focused; a half-typed period must wait.
              if (document.activeElement !== e.currentTarget) onDaysCommit();
            }}
            className="tabular-nums w-24 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-right text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-40"
          />
        </div>
      </div>
    </div>
  );
}
