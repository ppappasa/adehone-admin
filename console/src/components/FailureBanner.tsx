import { OctagonAlert, X } from "lucide-react";
import type { Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export interface FailureBannerProps {
  failure: Failure;
  lang?: ConsoleLanguage;
  onClose: () => void;
}

/** What failed, then why and what to do. It stays until the administrator closes it. */
export function FailureBanner({ failure, lang = "ko", onClose }: FailureBannerProps) {
  return (
    <div
      role="alert"
      className="flex items-start gap-2.5 rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] py-2.5 pl-3.5 pr-2.5"
    >
      <OctagonAlert
        className="mt-0.5 h-4 w-4 shrink-0 text-[var(--status-danger)]"
        strokeWidth={2.1}
        aria-hidden="true"
      />
      <div className="min-w-0 flex-1 break-words">
        <p className="text-[13px] font-semibold text-[var(--status-danger)]">{failure.title}</p>
        {failure.details.map((line, index) => (
          <p key={index} className="mt-0.5 text-[12px] text-[var(--text-secondary)]">
            {line}
          </p>
        ))}
      </div>
      <button
        type="button"
        onClick={onClose}
        aria-label={getMessages(lang).common.dismissNotice}
        className="shrink-0 rounded-[var(--radius-sm)] p-1 text-[var(--status-danger)] hover:bg-[var(--surface-hover)]"
      >
        <X className="h-4 w-4" aria-hidden="true" />
      </button>
    </div>
  );
}
