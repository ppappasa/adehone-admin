import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import {
  isValidRetentionDays,
  MAX_RETENTION_DAYS,
  type RetentionDayField,
  type RetentionPolicy,
} from "../lib/retention";
import { ToggleSwitch } from "./ToggleSwitch";

export interface RetentionSettingsProps {
  /** A period is `NaN` while its field is empty. */
  values: RetentionPolicy;
  lang?: ConsoleLanguage;
  onToggle: (enabled: boolean) => void;
  onDaysChange: (field: RetentionDayField, days: number) => void;
  /** The administrator finished typing a period. */
  onDaysCommit: (field: RetentionDayField) => void;
}

const CARD =
  "divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]";
const ROW = "flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]";

interface DaysRowProps {
  field: RetentionDayField;
  label: string;
  help: string;
  suffix: string;
  days: number;
  disabled?: boolean;
  onChange: (days: number) => void;
  onCommit: () => void;
}

function DaysRow({ field, label, help, suffix, days, disabled, onChange, onCommit }: DaysRowProps) {
  const invalid = !isValidRetentionDays(days);
  const id = `settings-${field}`;
  return (
    <div className={ROW}>
      <div>
        <label htmlFor={id} className="font-semibold text-[var(--text-primary)]">
          {label}
        </label>
        <p
          className={`mt-0.5 text-[12px] ${
            invalid ? "text-[var(--status-danger)]" : "text-[var(--text-muted)]"
          }`}
        >
          {help}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <input
          id={id}
          type="number"
          min={1}
          max={MAX_RETENTION_DAYS}
          disabled={disabled}
          aria-invalid={invalid}
          value={Number.isNaN(days) ? "" : days}
          onChange={(e) => onChange(e.target.value === "" ? Number.NaN : Number(e.target.value))}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !isImeComposing(e)) onCommit();
          }}
          onBlur={(e) => {
            // Switching windows keeps the field focused; a half-typed period must wait.
            if (document.activeElement !== e.currentTarget) onCommit();
          }}
          className="tabular-nums w-24 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-right text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-40"
        />
        <span aria-hidden="true" className="text-[12px] text-[var(--text-muted)]">
          {suffix}
        </span>
      </div>
    </div>
  );
}

export function RetentionSettings({
  values,
  lang = "ko",
  onToggle,
  onDaysChange,
  onDaysCommit,
}: RetentionSettingsProps) {
  const t = getMessages(lang).retention;
  const days = (field: RetentionDayField, label: string, help: string, suffix: string, disabled = false) => (
    <DaysRow
      field={field}
      label={label}
      help={help}
      suffix={suffix}
      days={values[field]}
      disabled={disabled}
      onChange={(next) => onDaysChange(field, next)}
      onCommit={() => onDaysCommit(field)}
    />
  );
  return (
    <div className="space-y-6">
      <section aria-labelledby="retention-approvals-heading">
        <h3
          id="retention-approvals-heading"
          className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {t.approvalsTitle}
        </h3>
        <div className={CARD}>
          <div className={ROW}>
            <div>
              <p id="settings-auto-delete-label" className="font-semibold text-[var(--text-primary)]">
                {t.autoDeleteLabel}
              </p>
              <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{t.autoDeleteHelp}</p>
            </div>
            <ToggleSwitch
              checked={values.autoDeleteEnabled}
              labelledBy="settings-auto-delete-label"
              onChange={onToggle}
            />
          </div>
          {days(
            "userApprovalRetentionDays",
            t.userApprovalLabel,
            t.userApprovalHelp,
            t.daysSuffix,
            !values.autoDeleteEnabled
          )}
          {days(
            "skillApprovalRetentionDays",
            t.skillApprovalLabel,
            t.skillApprovalHelp,
            t.daysSuffix,
            !values.autoDeleteEnabled
          )}
        </div>
      </section>
      <section aria-labelledby="retention-notifications-heading">
        <h3
          id="retention-notifications-heading"
          className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {t.notificationsTitle}
        </h3>
        <p className="mb-2 text-[12px] text-[var(--text-muted)]">{t.notificationsHelp}</p>
        <div className={CARD}>
          {days("readNotificationRetentionDays", t.readLabel, t.readHelp, t.afterDaysSuffix)}
          {days("unreadNotificationRetentionDays", t.unreadLabel, t.unreadHelp, t.afterDaysSuffix)}
        </div>
      </section>
    </div>
  );
}
