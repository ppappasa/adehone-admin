import type { SignupApplicationDto } from "../lib/api-client";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { Timestamp } from "./Timestamp";

interface SignupApplicationFactsProps {
  application: SignupApplicationDto;
  lang?: ConsoleLanguage;
  /**
   * Inside a timeline step, which already shows when it was sent. Outlined on the detail panel's
   * own background.
   */
  compact?: boolean;
}

/** What the applicant sent with one signup or resubmission, rendered as plain text. */
export function SignupApplicationFacts({
  application,
  lang = "ko",
  compact = false,
}: SignupApplicationFactsProps) {
  const t = getMessages(lang);
  const label = "text-[var(--text-muted)]";
  return (
    <dl
      data-testid="signup-application"
      className={`grid grid-cols-[72px_minmax(0,1fr)] gap-x-2 gap-y-1 text-[11.5px] ${
        compact
          ? "mt-1.5 rounded-[var(--radius-sm)] border border-[var(--border-soft)] bg-[var(--surface-subtle)] px-2 py-1.5"
          : ""
      }`}
    >
      {!compact && (
        <>
          <dt className={label}>{t.history.submittedAtLabel}</dt>
          <dd className="tabular-nums text-[var(--text-secondary)]">
            <Timestamp value={application.submittedAt} />
          </dd>
        </>
      )}
      <dt className={label}>{t.history.nameLabel}</dt>
      <dd className="break-words text-[var(--text-primary)]">{application.name}</dd>
      <dt className={label}>{t.history.departmentLabel}</dt>
      <dd className="break-words text-[var(--text-primary)]">{application.department ?? "-"}</dd>
      <dt className={label}>{t.history.purposeLabel}</dt>
      <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
        {application.purpose}
      </dd>
    </dl>
  );
}
