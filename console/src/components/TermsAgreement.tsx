import { useId, useState } from "react";
import { Eye, FileText, X } from "lucide-react";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export interface TermsAgreementProps {
  /** Terms version of the latest agreement; absent for an account that never signed up. */
  version?: string | null;
  /** The text as the user agreed to it; absent when no copy was kept. */
  text?: string | null;
  lang?: ConsoleLanguage;
}

/**
 * The terms agreement row of a user detail list (`<dl>` grid of two columns): the agreed version
 * and a view button that opens the agreed text below the row, on the sheet background. Render it
 * with `key` set to the user's ID so that the text closes when another user is shown.
 */
export function TermsAgreement({ version, text, lang = "ko" }: TermsAgreementProps) {
  const t = getMessages(lang);
  const [open, setOpen] = useState(false);
  const panelId = useId();
  const label = "text-[var(--text-muted)]";

  if (!version) {
    return (
      <>
        <dt className={label}>{t.terms.label}</dt>
        <dd className="text-[var(--text-primary)]">-</dd>
      </>
    );
  }

  return (
    <>
      <dt className={label}>{t.terms.label}</dt>
      <dd className="flex min-w-0 items-center gap-2 text-[var(--text-primary)]">
        <span data-testid="terms-version" className="min-w-0 break-all">
          {version}
        </span>
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          aria-expanded={open}
          aria-controls={panelId}
          aria-label={t.terms.viewAria(version)}
          className="inline-flex shrink-0 items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <Eye className="h-3 w-3" aria-hidden="true" />
          <span>{t.terms.view}</span>
        </button>
      </dd>
      {open && (
        <dd
          id={panelId}
          data-testid="terms-text"
          className="col-span-2 mt-1 overflow-hidden rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]"
        >
          <div className="flex items-center justify-between gap-2 border-b border-[var(--border-soft)] px-3 py-1.5">
            <div className="flex min-w-0 items-center gap-1.5 text-[12px] font-semibold text-[var(--text-primary)]">
              <FileText
                className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                strokeWidth={2.1}
                aria-hidden="true"
              />
              <span className="break-all">{t.terms.heading(version)}</span>
            </div>
            <button
              type="button"
              onClick={() => setOpen(false)}
              aria-label={t.terms.closeAria}
              className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
            >
              <X className="h-3.5 w-3.5" aria-hidden="true" />
            </button>
          </div>
          {text ? (
            <p className="max-h-72 overflow-auto whitespace-pre-wrap break-words p-3 text-[12px] leading-relaxed text-[var(--text-primary)]">
              {text}
            </p>
          ) : (
            <p className="p-3 text-[12px] text-[var(--text-muted)]">{t.terms.notKept}</p>
          )}
        </dd>
      )}
    </>
  );
}
