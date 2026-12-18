import { useEffect, useState } from "react";
import { Info } from "lucide-react";
import { readStoredTheme } from "../lib/preferences";
import { PageShell } from "./PageShell";
import { initialLanguage, SIGNUP_LANGUAGE_KEY } from "./SignupPage";
import { recoveryMessages, type SignupLanguage } from "./messages";

export type RecoveryKind = "password" | "loginId";

/** Where each recovery page lives (ADR-0044 decision 1). */
export const RECOVERY_PATHS: Record<string, RecoveryKind> = {
  "/recovery/password": "password",
  "/recovery/login-id": "loginId",
};

/**
 * Help with a forgotten password or login ID. Until the request form exists (ADR-0044 decision 6)
 * it says that an administrator helps. It sends nothing, so it cannot tell anyone whether an
 * account exists.
 */
export function RecoveryPage({ kind, language: initial }: { kind: RecoveryKind; language?: SignupLanguage }) {
  const [language, setLanguage] = useState<SignupLanguage>(initial ?? initialLanguage());
  const t = recoveryMessages(language);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", readStoredTheme() === "dark");
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
    document.title = t.title[kind];
  }, [language, kind, t.title]);

  function chooseLanguage(next: SignupLanguage) {
    setLanguage(next);
    try {
      window.localStorage.setItem(SIGNUP_LANGUAGE_KEY, next);
    } catch {
      // Not remembered; the choice still holds for this visit.
    }
  }

  return (
    <PageShell
      title={t.title[kind]}
      subtitle={t.subtitle}
      language={language}
      languageLabel={t.language}
      onLanguage={chooseLanguage}
    >
      <div role="status" className="flex items-start gap-3">
        <Info className="mt-0.5 h-5 w-5 shrink-0 text-[var(--text-muted)]" aria-hidden="true" />
        <div>
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.heading}</h2>
          <p className="mt-1.5 text-[13px] text-[var(--text-secondary)]">{t.body[kind]}</p>
        </div>
      </div>
      <p className="mt-5 text-center text-[12px]">
        <a
          href="/console/"
          className="font-semibold text-[var(--text-primary)] underline underline-offset-2"
        >
          {t.toLogin}
        </a>
      </p>
    </PageShell>
  );
}
