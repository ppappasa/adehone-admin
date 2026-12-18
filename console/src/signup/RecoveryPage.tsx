import { useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Info } from "lucide-react";
import { BusyButton } from "../components/BusyButton";
import { isImeComposing } from "../lib/ime";
import { readStoredTheme } from "../lib/preferences";
import { PageShell } from "./PageShell";
import { initialLanguage, SIGNUP_LANGUAGE_KEY } from "./SignupPage";
import { SignupApi, SignupApiError, type RecoveryChallenge } from "./api";
import { recoveryMessages, type SignupLanguage } from "./messages";

const INPUT_CLASS =
  "mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none";
/** How often the page asks whether the linked client approved. */
const POLL_MS = 3000;

/** What the page shows: the form, the number to type in the client, the result, or the end. */
type Step =
  | { name: "form" }
  | { name: "waiting"; challenge: RecoveryChallenge }
  | { name: "done"; value: string; expiresAt: string | null }
  | { name: "expired" }
  | { name: "sent" };

export type RecoveryKind = "password" | "loginId";

/** Where each recovery page lives (ADR-0044 decision 1). */
export const RECOVERY_PATHS: Record<string, RecoveryKind> = {
  "/recovery/password": "password",
  "/recovery/login-id": "loginId",
};

/**
 * Help with a forgotten password or login ID. When the server offers the linked client's number
 * match (`recoveryChannels` has `app`, ADR-0049) the page asks for it; the request to an
 * administrator is offered on every installation, beside it (ADR-0044 decision 6, ADR-0053). The
 * page never learns whether an account exists: the number match answers with a number, a wrong
 * one only ever ends as "expired", and the administrator request always reads "received".
 */
export function RecoveryPage({
  kind,
  language: initial,
  client,
}: {
  kind: RecoveryKind;
  language?: SignupLanguage;
  client?: SignupApi;
}) {
  const [language, setLanguage] = useState<SignupLanguage>(initial ?? initialLanguage());
  const t = recoveryMessages(language);
  const api = useMemo(() => client ?? new SignupApi(), [client]);
  const [offersApp, setOffersApp] = useState(false);
  const [step, setStep] = useState<Step>({ name: "form" });
  const [loginId, setLoginId] = useState("");
  const [name, setName] = useState("");
  const [department, setDepartment] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const polling = useRef(false);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", readStoredTheme() === "dark");
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
    document.title = t.title[kind];
  }, [language, kind, t.title]);
  useEffect(() => {
    let live = true;
    api
      .getSettings()
      .then((settings) => {
        if (live) setOffersApp((settings.recoveryChannels ?? []).includes("app"));
      })
      .catch(() => {
        // Without the settings the page shows the administrator route only.
      });
    return () => {
      live = false;
    };
  }, [api]);

  // While the number is shown: count down, and ask every few seconds whether it was approved.
  const waitingFor = step.name === "waiting" ? step.challenge : null;
  useEffect(() => {
    if (!waitingFor) return;
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    const poll = window.setInterval(() => {
      if (polling.current) return;
      polling.current = true;
      const ask =
        kind === "password"
          ? api.confirmPasswordRecovery(waitingFor).then((r) => ({
              value: r.temporaryPassword,
              expiresAt: r.expiresAt as string | null,
            }))
          : api.confirmLoginIdRecovery(waitingFor).then((r) => ({
              value: r.loginId,
              expiresAt: null as string | null,
            }));
      ask
        .then((done) => setStep({ name: "done", ...done }))
        .catch((e: unknown) => {
          if (e instanceof SignupApiError && e.code === "two_factor_expired") {
            setStep({ name: "expired" });
          } else if (e instanceof SignupApiError && e.code === "two_factor_disabled") {
            setStep({ name: "form" });
            setOffersApp(false);
          }
          // "Waiting" and network trouble keep asking.
        })
        .finally(() => {
          polling.current = false;
        });
    }, POLL_MS);
    return () => {
      window.clearInterval(tick);
      window.clearInterval(poll);
    };
  }, [waitingFor, api, kind]);

  function chooseLanguage(next: SignupLanguage) {
    setLanguage(next);
    try {
      window.localStorage.setItem(SIGNUP_LANGUAGE_KEY, next);
    } catch {
      // Not remembered; the choice still holds for this visit.
    }
  }

  const filled =
    kind === "password"
      ? loginId.trim() !== "" && name.trim() !== ""
      : name.trim() !== "";

  async function submit(e?: FormEvent) {
    e?.preventDefault();
    if (busy) return;
    if (!filled) {
      setError(t.app.required);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const { challenge } =
        kind === "password"
          ? await api.recoverPassword(loginId, name)
          : await api.recoverLoginId(name, department);
      setNow(Date.now());
      setStep({ name: "waiting", challenge });
    } catch (err) {
      if (err instanceof SignupApiError) {
        const base = t.app.errors[err.code] ?? t.app.fallbackError;
        setError(
          err.status === 429 && err.retryAfterSeconds
            ? `${base} ${t.app.retryAfter(err.retryAfterSeconds)}`
            : base
        );
        if (err.code === "two_factor_disabled") setOffersApp(false);
      } else {
        setError(t.app.fallbackError);
      }
    } finally {
      setBusy(false);
    }
  }

  async function askAdmin() {
    if (busy) return;
    if (!filled) {
      setError(t.app.required);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (kind === "password") await api.requestAdminPassword(loginId, name);
      else await api.requestAdminLoginId(name, department);
      setStep({ name: "sent" });
    } catch (err) {
      if (err instanceof SignupApiError) {
        const base = t.app.errors[err.code] ?? t.app.fallbackError;
        setError(
          err.status === 429 && err.retryAfterSeconds
            ? `${base} ${t.app.retryAfter(err.retryAfterSeconds)}`
            : base
        );
      } else {
        setError(t.app.fallbackError);
      }
    } finally {
      setBusy(false);
    }
  }

  function restart() {
    setStep({ name: "form" });
    setError(null);
  }

  function field(id: string, label: string, value: string, set: (v: string) => void, autoComplete = "off") {
    return (
      <div>
        <label htmlFor={id} className="block text-[12px] font-semibold text-[var(--text-primary)]">
          {label}
        </label>
        <input
          id={id}
          type="text"
          autoComplete={autoComplete}
          value={value}
          onChange={(e) => {
            set(e.target.value);
            setError(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter" && isImeComposing(e)) e.preventDefault();
          }}
          className={INPUT_CLASS}
        />
      </div>
    );
  }

  const secondsLeft =
    step.name === "waiting"
      ? Math.max(0, Math.ceil((Date.parse(step.challenge.expiresAt) - now) / 1000))
      : 0;

  return (
    <PageShell
      title={t.title[kind]}
      subtitle={t.subtitle}
      language={language}
      languageLabel={t.language}
      onLanguage={chooseLanguage}
    >
      {step.name === "form" && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            // Without the linked client's number match, the form's one way on is the administrator.
            void (offersApp ? submit() : askAdmin());
          }}
          className="mb-6 space-y-3"
          noValidate
        >
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">
            {offersApp ? t.app.heading : t.admin.heading}
          </h2>
          <p className="text-[13px] text-[var(--text-secondary)]">
            {offersApp ? t.app.intro[kind] : t.admin.intro[kind]}
          </p>
          {kind === "password" && field("recovery-login-id", t.app.loginId, loginId, setLoginId, "username")}
          {field("recovery-name", t.app.name, name, setName, "name")}
          {kind === "loginId" && field("recovery-department", t.app.department, department, setDepartment)}
          {error && (
            <p
              role="alert"
              className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
            >
              {error}
            </p>
          )}
          {offersApp && (
            <BusyButton
              type="submit"
              busy={busy}
              busyText={t.app.submitting}
              disabled={busy || !filled}
              className="btn-outline w-full rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold disabled:opacity-40"
            >
              {t.app.submit}
            </BusyButton>
          )}
          {offersApp && (
            <p className="pt-1 text-[12px] text-[var(--text-muted)]">{t.admin.intro[kind]}</p>
          )}
          <BusyButton
            type={offersApp ? "button" : "submit"}
            busy={busy}
            busyText={t.admin.submitting}
            disabled={busy || !filled}
            onClick={offersApp ? () => void askAdmin() : undefined}
            className="btn-outline w-full rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold disabled:opacity-40"
          >
            {t.admin.submit}
          </BusyButton>
        </form>
      )}

      {step.name === "sent" && (
        <section className="mb-6 space-y-3" role="status">
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.admin.sentHeading}</h2>
          <p className="text-[13px] text-[var(--text-secondary)]">{t.admin.sentBody[kind]}</p>
          <p className="text-[12px] text-[var(--text-muted)]">{t.admin.sentNote}</p>
        </section>
      )}

      {step.name === "waiting" && (
        <section className="mb-6 space-y-3" aria-live="polite">
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.app.waitingHeading}</h2>
          <p className="text-[13px] text-[var(--text-secondary)]">{t.app.waitingBody}</p>
          <p
            data-testid="recovery-code"
            className="select-all text-center font-mono text-[40px] font-bold tracking-[0.3em] text-[var(--text-primary)]"
          >
            {step.challenge.code}
          </p>
          <p className="text-center text-[12px] text-[var(--text-muted)]">{t.app.remaining(secondsLeft)}</p>
          <p className="text-[12px] text-[var(--text-muted)]">{t.app.refuseNote}</p>
        </section>
      )}

      {step.name === "done" && (
        <section className="mb-6 space-y-3" role="status">
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.app.doneHeading[kind]}</h2>
          <p
            data-testid="recovery-result"
            className="select-all break-all rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-center font-mono text-[16px] font-semibold text-[var(--text-primary)]"
          >
            {step.value}
          </p>
          <p className="text-[13px] text-[var(--text-secondary)]">{t.app.doneBody[kind]}</p>
          <p className="text-[12px] text-[var(--status-danger)]">{t.app.once}</p>
        </section>
      )}

      {step.name === "expired" && (
        <section className="mb-6 space-y-3" role="status">
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.app.expiredHeading}</h2>
          <p className="text-[13px] text-[var(--text-secondary)]">{t.app.expiredBody}</p>
          <button
            type="button"
            onClick={restart}
            className="btn-outline w-full rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold"
          >
            {t.app.again}
          </button>
        </section>
      )}

      {step.name !== "done" && step.name !== "sent" && (
        <div role="status" className="flex items-start gap-3">
          <Info className="mt-0.5 h-5 w-5 shrink-0 text-[var(--text-muted)]" aria-hidden="true" />
          <div>
            <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.heading}</h2>
            {offersApp && <p className="mt-1.5 text-[12px] text-[var(--text-muted)]">{t.app.adminAlso}</p>}
            <p className="mt-1.5 text-[13px] text-[var(--text-secondary)]">{t.body[kind]}</p>
          </div>
        </div>
      )}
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
