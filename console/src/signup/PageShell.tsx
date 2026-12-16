import type { ReactNode } from "react";
import { ShieldCheck } from "lucide-react";
import { LANGUAGE_OPTIONS, LanguageSwitch } from "../components/LanguageSwitch";
import type { SignupLanguage } from "./messages";

/**
 * The frame of every open account page: the title, the language control and one card.
 */
export function PageShell({
  title,
  subtitle,
  language,
  languageLabel,
  onLanguage,
  children,
}: {
  title: string;
  subtitle: string;
  language: SignupLanguage;
  languageLabel: string;
  onLanguage: (next: SignupLanguage) => void;
  children: ReactNode;
}) {
  return (
    <main className="min-h-screen bg-[var(--surface-canvas)] px-6 py-10">
      <div className="mx-auto w-full max-w-xl">
        <div className="mb-4 flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <span className="flex h-8 w-8 items-center justify-center rounded-[var(--radius-md)] bg-[var(--accent-primary)] text-[var(--accent-primary-fg)]">
              <ShieldCheck className="h-4 w-4" strokeWidth={2.2} aria-hidden="true" />
            </span>
            <div>
              <h1 className="text-[16px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
                {title}
              </h1>
              <p className="text-[12px] text-[var(--text-muted)]">{subtitle}</p>
            </div>
          </div>
          <LanguageSwitch
            value={language}
            onChange={onLanguage}
            label={languageLabel}
            options={LANGUAGE_OPTIONS}
          />
        </div>
        <div className="rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-6">
          {children}
        </div>
      </div>
    </main>
  );
}
