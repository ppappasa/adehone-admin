import { Terminal, X } from "lucide-react";
import type { AdminSkillFileContentResponse } from "../lib/api-client";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export interface PlaintextViewerProps {
  file: AdminSkillFileContentResponse;
  lang?: ConsoleLanguage;
  onClose: () => void;
}

/** One bundled file as plain text. Fetching it was already recorded in the audit log. */
export function PlaintextViewer({ file, lang = "ko", onClose }: PlaintextViewerProps) {
  const t = getMessages(lang);
  return (
    <div className="mt-3 overflow-hidden rounded-[var(--radius-md)] border border-[var(--monolith-border)] bg-[var(--monolith-bg)] text-[var(--monolith-text)]">
      <div className="flex items-start justify-between gap-2 border-b border-[var(--monolith-border)] px-3 py-2">
        <div className="min-w-0">
          <div className="flex items-center gap-1.5 font-mono text-[12px] font-semibold">
            <Terminal
              className="h-3.5 w-3.5 shrink-0 text-[var(--status-warn)]"
              strokeWidth={2.1}
              aria-hidden="true"
            />
            <span className="break-all">
              {file.skillName}/{file.path}
            </span>
          </div>
          <div className="mt-0.5 flex flex-wrap gap-x-3 text-[11px] text-[var(--monolith-muted)]">
            <span className="break-all font-mono">SHA-256 {file.sha256}</span>
            <span>{t.skills.fileViewAuditNotice}</span>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label={t.skills.closeFileAria}
          className="rounded-[var(--radius-sm)] p-1 text-[var(--monolith-muted)] hover:text-[var(--monolith-text)]"
        >
          <X className="h-4 w-4" aria-hidden="true" />
        </button>
      </div>
      {typeof file.content === "string" ? (
        <pre
          data-testid="skill-file-content"
          className="max-h-96 overflow-auto p-3 font-mono text-[12px] leading-relaxed text-[var(--monolith-text)]"
        >
          {file.content}
        </pre>
      ) : (
        <p className="p-3 text-[12px] text-[var(--monolith-muted)]">{t.skills.binaryHidden}</p>
      )}
    </div>
  );
}
