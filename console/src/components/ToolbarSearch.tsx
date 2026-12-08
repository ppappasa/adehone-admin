import type { ReactNode } from "react";
import { Search } from "lucide-react";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";

interface ToolbarSearchProps {
  value: string;
  onChange: (value: string) => void;
  /** Runs the search with the trimmed text, on Enter (never mid-composition) or `조회`. */
  onSubmit: (query: string) => void;
  placeholder: string;
  ariaLabel: string;
  lang?: ConsoleLanguage;
}

/** The search box and `조회` button every list toolbar ends with. */
export function ToolbarSearch({
  value,
  onChange,
  onSubmit,
  placeholder,
  ariaLabel,
  lang = "ko",
}: ToolbarSearchProps) {
  const t = getMessages(lang);
  return (
    <>
      <div className="relative w-full max-w-[340px]">
        <Search
          className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
          aria-hidden="true"
        />
        <input
          type="search"
          aria-label={ariaLabel}
          placeholder={placeholder}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !isImeComposing(e)) onSubmit(value.trim());
          }}
          className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
        />
      </div>
      <button
        type="button"
        onClick={() => onSubmit(value.trim())}
        className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
      >
        {t.common.query}
      </button>
    </>
  );
}

/** The bar under a page's header: filter buttons first, then the search. */
export function ListToolbar({ children }: { children: ReactNode }) {
  return (
    <div className="border-b border-[var(--border-default)] px-6 py-3">
      <div className="flex flex-wrap items-center gap-2">{children}</div>
    </div>
  );
}
