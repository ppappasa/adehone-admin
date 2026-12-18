import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { CheckCircle2, Eye, EyeOff } from "lucide-react";
import { BusyButton } from "../components/BusyButton";
import { isImeComposing } from "../lib/ime";
import { PageShell } from "./PageShell";
import { readStoredTheme } from "../lib/preferences";
import { SignupApi, SignupApiError, type SignupSettings } from "./api";
import {
  signupMessages,
  type FieldProblem,
  type SignupField,
  type SignupLanguage,
} from "./messages";

/** The page's own language choice; the console's is left alone. */
export const SIGNUP_LANGUAGE_KEY = "signup:language";

const INPUT_CLASS =
  "mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none aria-[invalid=true]:border-[var(--status-danger)]";

type Mode = "new" | "resubmit";

/** Paths of the two forms (ADR-0044 decision 1); the server answers exactly these. */
const NEW_PATH = "/signup";
const RESUBMIT_PATH = "/signup/resubmit";

function modeFromPath(path: string): Mode {
  return path === RESUBMIT_PATH ? "resubmit" : "new";
}

interface Values {
  loginId: string;
  password: string;
  passwordConfirm: string;
  currentPassword: string;
  newPassword: string;
  name: string;
  department: string;
  groupId: string;
  email: string;
  phone: string;
  purpose: string;
}

const EMPTY: Values = {
  loginId: "",
  password: "",
  passwordConfirm: "",
  currentPassword: "",
  newPassword: "",
  name: "",
  department: "",
  groupId: "",
  email: "",
  phone: "",
  purpose: "",
};

type Problems = Partial<Record<SignupField, FieldProblem | { server: string }>>;

export function initialLanguage(): SignupLanguage {
  try {
    const stored = window.localStorage.getItem(SIGNUP_LANGUAGE_KEY);
    if (stored === "ko" || stored === "en") return stored;
  } catch {
    // Storage may be blocked; the browser's language decides.
  }
  return window.navigator.language?.toLowerCase().startsWith("en") ? "en" : "ko";
}

const LOGIN_ID_PATTERN = /^[a-z][a-z0-9._-]{3,31}$/;

/** Checks a typed value the way the server will, so most mistakes are shown before sending. */
export function checkValues(mode: Mode, v: Values): Problems {
  const problems: Problems = {};
  const loginId = v.loginId.trim().toLowerCase();
  const chars = (text: string) => [...text].length;

  if (!loginId) problems.loginId = "required";
  else if (!LOGIN_ID_PATTERN.test(loginId)) problems.loginId = "loginId";

  if (mode === "new") {
    if (!v.password) problems.password = "required";
    else if (chars(v.password) < 10 || chars(v.password) > 128) problems.password = "passwordLength";
    else if (loginId && v.password.toLowerCase().includes(loginId)) {
      problems.password = "passwordHasLoginId";
    }
    if (!problems.password && v.passwordConfirm !== v.password) {
      problems.passwordConfirm = "passwordMismatch";
    }
  } else {
    if (!v.currentPassword) problems.currentPassword = "required";
    if (v.newPassword) {
      if (chars(v.newPassword) < 10 || chars(v.newPassword) > 128) {
        problems.newPassword = "passwordLength";
      } else if (loginId && v.newPassword.toLowerCase().includes(loginId)) {
        problems.newPassword = "passwordHasLoginId";
      }
    }
  }

  const name = v.name.trim();
  if (!name) problems.name = "required";
  else if (chars(name) > 100) problems.name = "tooLong";
  if (chars(v.department.trim()) > 100) problems.department = "tooLong";
  // Email and phone are optional (ADR-0043): checked only when something is written.
  if (v.email.trim() && chars(v.email.trim()) > 254) problems.email = "tooLong";
  if (v.phone.trim() && chars(v.phone.trim()) > 30) problems.phone = "tooLong";
  // The purpose is required: empty is "required", anything else must be 10 to 500 characters.
  const purposeLength = chars(v.purpose.trim());
  if (purposeLength === 0) problems.purpose = "required";
  else if (purposeLength < 10 || purposeLength > 500) problems.purpose = "purposeLength";
  return problems;
}

/** Whether every required box has something in it, which is what switches the button on. */
export function requiredFilled(mode: Mode, v: Values): boolean {
  const filled = (text: string) => text.trim().length > 0;
  const both = filled(v.loginId) && filled(v.name) && filled(v.purpose);
  return mode === "new"
    ? both && v.password.length > 0 && v.passwordConfirm.length > 0
    : both && v.currentPassword.length > 0;
}

const TOO_LONG: Partial<Record<SignupField, number>> = {
  name: 100,
  department: 100,
  email: 254,
  phone: 30,
};

function PasswordInput(props: {
  id: string;
  value: string;
  onChange: (value: string) => void;
  autoComplete: string;
  invalid: boolean;
  describedBy?: string;
  onBlur: () => void;
  showLabel: string;
  hideLabel: string;
}) {
  const [shown, setShown] = useState(false);
  return (
    <div className="relative">
      <input
        id={props.id}
        type={shown ? "text" : "password"}
        autoComplete={props.autoComplete}
        value={props.value}
        onChange={(e) => props.onChange(e.target.value)}
        onBlur={props.onBlur}
        aria-invalid={props.invalid || undefined}
        aria-describedby={props.describedBy}
        className={`${INPUT_CLASS} pr-10`}
      />
      <button
        type="button"
        onClick={() => setShown((s) => !s)}
        aria-label={shown ? props.hideLabel : props.showLabel}
        aria-pressed={shown}
        className="absolute right-2 top-1/2 mt-[3px] -translate-y-1/2 rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:text-[var(--text-primary)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
      >
        {shown ? (
          <EyeOff className="h-4 w-4" aria-hidden="true" />
        ) : (
          <Eye className="h-4 w-4" aria-hidden="true" />
        )}
      </button>
    </div>
  );
}

export function SignupPage({
  api,
  language: initial,
}: {
  api?: SignupApi;
  language?: SignupLanguage;
}) {
  const client = useMemo(() => api ?? new SignupApi(), [api]);
  const [language, setLanguage] = useState<SignupLanguage>(initial ?? initialLanguage());
  const t = signupMessages(language);

  const [mode, setMode] = useState<Mode>(() => modeFromPath(window.location.pathname));
  const [settings, setSettings] = useState<SignupSettings | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [values, setValues] = useState<Values>(EMPTY);
  const [consent, setConsent] = useState(false);
  const [problems, setProblems] = useState<Problems>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<Mode | null>(null);
  // Set when the server says the login ID cannot be used, to offer resubmission (ADR-0044 decision 3).
  const [idTaken, setIdTaken] = useState(false);
  // One key per distinct submission: kept while the same body is retried, dropped on any edit.
  const keyRef = useRef<string | null>(null);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", readStoredTheme() === "dark");
  }, []);
  useEffect(() => {
    document.documentElement.lang = language;
    document.title = mode === "new" ? t.title : t.titleResubmit;
  }, [language, mode, t.title, t.titleResubmit]);

  async function loadSettings() {
    setLoadFailed(false);
    try {
      setSettings(await client.getSettings());
    } catch {
      setLoadFailed(true);
    }
  }
  useEffect(() => {
    void loadSettings();
    // The settings are read once per visit; `loadSettings` only reads `client`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [client]);

  // The browser's back and forward buttons move between the two forms as well.
  useEffect(() => {
    function onPopState() {
      showMode(modeFromPath(window.location.pathname));
    }
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  });

  function chooseLanguage(next: SignupLanguage) {
    setLanguage(next);
    try {
      window.localStorage.setItem(SIGNUP_LANGUAGE_KEY, next);
    } catch {
      // Not remembered; the choice still holds for this visit.
    }
  }

  function edit(field: keyof Values, value: string) {
    keyRef.current = null;
    if (field === "loginId") setIdTaken(false);
    setValues((v) => ({ ...v, [field]: value }));
    setProblems((p) => {
      if (!p[field]) return p;
      const { [field]: _removed, ...rest } = p;
      return rest;
    });
    setFormError(null);
  }

  /** Leaving an empty required box says so, since the button stays off and cannot be pressed. */
  function blurRequired(name: SignupField) {
    const required: SignupField[] =
      mode === "new"
        ? ["loginId", "password", "passwordConfirm", "name", "purpose"]
        : ["loginId", "currentPassword", "name", "purpose"];
    if (!required.includes(name)) return;
    const value = values[name as keyof Values];
    const empty = name === "password" || name === "passwordConfirm" || name === "currentPassword"
      ? value.length === 0
      : value.trim().length === 0;
    if (empty) setProblems((p) => (p[name] ? p : { ...p, [name]: "required" }));
  }

  /** Shows the other form. The typed login ID and text stay; every typed password is dropped. */
  function showMode(next: Mode) {
    if (next === mode) return;
    keyRef.current = null;
    setMode(next);
    setProblems({});
    setFormError(null);
    setIdTaken(false);
    setValues((v) => ({ ...v, password: "", passwordConfirm: "", currentPassword: "", newPassword: "" }));
  }

  /** A link between the forms: a real link to the other path, switched in place on a plain click. */
  function formLink(next: Mode, label: string) {
    const path = next === "new" ? NEW_PATH : RESUBMIT_PATH;
    return (
      <a
        href={path}
        onClick={(e) => {
          if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) {
            return;
          }
          e.preventDefault();
          if (modeFromPath(window.location.pathname) !== next) {
            window.history.pushState(null, "", path);
          }
          showMode(next);
        }}
        className="font-semibold text-[var(--text-primary)] underline underline-offset-2"
      >
        {label}
      </a>
    );
  }

  function problemText(field: SignupField): string | null {
    const p = problems[field];
    if (!p) return null;
    if (typeof p === "object") return p.server;
    return t.problems[p](TOO_LONG[field]);
  }

  function failureText(e: unknown): string {
    if (e instanceof SignupApiError) {
      const base = t.errors[e.code] ?? t.fallbackError;
      return e.status === 429 && e.retryAfterSeconds
        ? `${base} ${t.retryAfter(e.retryAfterSeconds)}`
        : base;
    }
    return t.fallbackError;
  }

  async function submit() {
    if (busy || !settings) return;
    const found = checkValues(mode, values);
    if (Object.keys(found).length > 0 || !consent) {
      setProblems(found);
      setFormError(null);
      const first = (
        ["loginId", "password", "passwordConfirm", "currentPassword", "newPassword", "name",
          "department", "email", "phone", "purpose"] as SignupField[]
      ).find((f) => found[f]);
      if (first) document.getElementById(`signup-${first}`)?.focus();
      return;
    }
    setBusy(true);
    setFormError(null);
    const common = {
      loginId: values.loginId.trim(),
      name: values.name.trim(),
      department: values.department.trim() || null,
      groupId: values.groupId || undefined,
      email: values.email.trim() || undefined,
      phone: values.phone.trim() || undefined,
      purpose: values.purpose.trim(),
      termsVersion: settings.termsVersion,
    };
    try {
      if (mode === "new") {
        keyRef.current ??= crypto.randomUUID();
        await client.submit({ ...common, password: values.password }, keyRef.current);
      } else {
        await client.resubmit({
          ...common,
          currentPassword: values.currentPassword,
          newPassword: values.newPassword || null,
        });
      }
      // Nothing typed is kept once the server has it.
      setValues(EMPTY);
      keyRef.current = null;
      setDone(mode);
    } catch (e) {
      if (e instanceof SignupApiError) {
        if (e.code === "validation_error" && e.field) {
          // The server names a new password `password` on resubmission as well.
          const named = e.field === "newPassword" ? "password" : e.field;
          const server = t.serverFieldProblem[named];
          const shown: SignupField = mode === "resubmit" && named === "password" ? "newPassword" : (named as SignupField);
          if (server && SIGNUP_FIELDS_SET.has(shown)) {
            setProblems({ [shown]: { server } });
            document.getElementById(`signup-${shown}`)?.focus();
          } else {
            setFormError(t.fallbackError);
          }
        } else if (e.code === "login_id_unavailable") {
          setProblems({ loginId: { server: t.errors.login_id_unavailable } });
          setIdTaken(true);
        } else {
          if (e.code === "terms_version_mismatch") {
            setConsent(false);
            await loadSettings();
          }
          if (e.code === "idempotency_conflict") keyRef.current = null;
          if (e.code === "signup_disabled" || e.code === "invalid_group") {
            setValues((v) => (e.code === "invalid_group" ? { ...v, groupId: "" } : v));
            await loadSettings();
          }
          setFormError(failureText(e));
        }
      } else {
        // The request may or may not have arrived; the same key makes a retry safe.
        setFormError(failureText(e));
      }
    } finally {
      setBusy(false);
    }
  }

  function onFormKeyDown(e: KeyboardEvent<HTMLFormElement>) {
    // Enter that confirms an IME composition must not send the form.
    if (e.key === "Enter" && isImeComposing(e)) e.preventDefault();
  }

  function field(
    name: SignupField,
    label: string,
    children: (props: { id: string; describedBy: string | undefined; invalid: boolean }) => ReactNode,
    hint?: string,
    extra?: ReactNode
  ) {
    const id = `signup-${name}`;
    const problem = problemText(name);
    const hintId = hint ? `${id}-hint` : undefined;
    const errorId = problem ? `${id}-error` : undefined;
    const describedBy = [hintId, errorId].filter(Boolean).join(" ") || undefined;
    return (
      <div>
        <label htmlFor={id} className="block text-[12px] font-semibold text-[var(--text-primary)]">
          {label}
        </label>
        {children({ id, describedBy, invalid: Boolean(problem) })}
        {hint && (
          <p id={hintId} className="mt-1 text-[11px] text-[var(--text-muted)]">
            {hint}
          </p>
        )}
        {problem && (
          <p id={errorId} role="alert" className="mt-1 text-[12px] text-[var(--status-danger)]">
            {problem}
          </p>
        )}
        {extra}
      </div>
    );
  }

  function textField(
    name: Exclude<
      keyof Values,
      "password" | "passwordConfirm" | "currentPassword" | "newPassword" | "purpose" | "groupId"
    >,
    label: string,
    options: { hint?: string; autoComplete?: string; type?: string; extra?: ReactNode } = {}
  ) {
    return field(
      name,
      label,
      ({ id, describedBy, invalid }) => (
        <input
          id={id}
          type={options.type ?? "text"}
          autoComplete={options.autoComplete ?? "off"}
          value={values[name]}
          onChange={(e) => edit(name, e.target.value)}
          onBlur={() => blurRequired(name)}
          aria-invalid={invalid || undefined}
          aria-describedby={describedBy}
          className={INPUT_CLASS}
        />
      ),
      options.hint,
      options.extra
    );
  }

  function passwordField(
    name: "password" | "passwordConfirm" | "currentPassword" | "newPassword",
    label: string,
    autoComplete: string,
    hint?: string
  ) {
    return field(
      name,
      label,
      ({ id, describedBy, invalid }) => (
        <PasswordInput
          id={id}
          value={values[name]}
          onChange={(value) => edit(name, value)}
          onBlur={() => blurRequired(name)}
          autoComplete={autoComplete}
          invalid={invalid}
          describedBy={describedBy}
          showLabel={t.showPassword}
          hideLabel={t.hidePassword}
        />
      ),
      hint
    );
  }

  const shell = (body: ReactNode) => (
    <PageShell
      title={mode === "new" ? t.title : t.titleResubmit}
      subtitle={t.subtitle}
      language={language}
      languageLabel={t.language}
      onLanguage={chooseLanguage}
    >
      {body}
    </PageShell>
  );

  if (done) {
    return shell(
      <div role="status" className="flex items-start gap-3">
        <CheckCircle2 className="mt-0.5 h-5 w-5 shrink-0 text-[var(--status-ok)]" aria-hidden="true" />
        <div>
          <h2 className="text-[14px] font-bold text-[var(--text-primary)]">{t.doneTitle}</h2>
          <p className="mt-1.5 text-[13px] text-[var(--text-secondary)]">
            {done === "new" ? t.doneBody : t.doneResubmitBody}
          </p>
        </div>
      </div>
    );
  }

  if (!settings) {
    return shell(
      loadFailed ? (
        <div role="alert" className="space-y-3">
          <p className="text-[13px] text-[var(--status-danger)]">{t.loadFailed}</p>
          <button
            type="button"
            onClick={() => void loadSettings()}
            className="btn-outline rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold"
          >
            {t.retry}
          </button>
        </div>
      ) : (
        <p className="text-[13px] text-[var(--text-muted)]">{t.loading}</p>
      )
    );
  }

  // Paused signups close the new form; a rejected applicant may still be allowed to resubmit by
  // the server, so only the new form is replaced by the notice.
  const closed = !settings.signupEnabled && mode === "new";

  return shell(
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      onKeyDown={onFormKeyDown}
      className="space-y-4"
    >
      {closed ? (
        <div
          role="status"
          className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2.5"
        >
          <h2 className="text-[13px] font-bold text-[var(--text-primary)]">{t.closedTitle}</h2>
          <p className="mt-1 text-[12px] text-[var(--text-secondary)]">{t.closedBody}</p>
        </div>
      ) : (
        <>
          {mode === "resubmit" && (
            <p className="text-[12px] text-[var(--text-secondary)]">{t.resubmitIntro}</p>
          )}

          {textField("loginId", t.loginId, {
            hint: t.loginIdHint,
            autoComplete: "username",
            extra: idTaken && mode === "new" && (
              <p className="mt-1 text-[12px] text-[var(--text-secondary)]">
                {t.idTakenHint} {formLink("resubmit", t.toResubmit)}
              </p>
            ),
          })}
          {mode === "new" ? (
            <>
              {passwordField("password", t.password, "new-password", t.passwordHint)}
              {passwordField("passwordConfirm", t.passwordConfirm, "new-password")}
            </>
          ) : (
            <>
              {passwordField("currentPassword", t.currentPassword, "current-password")}
              {passwordField("newPassword", t.newPassword, "new-password", t.newPasswordHint)}
            </>
          )}
          {textField("name", t.name, { autoComplete: "name" })}
          {textField("department", t.department, { hint: t.departmentHint })}
          {field(
            "groupId",
            t.group,
            ({ id, describedBy, invalid }) => (
              <select
                id={id}
                value={values.groupId}
                onChange={(e) => edit("groupId", e.target.value)}
                aria-invalid={invalid || undefined}
                aria-describedby={describedBy}
                className={INPUT_CLASS}
              >
                <option value="">{t.groupUnassigned}</option>
                {(settings.groups ?? []).map((g) => (
                  <option key={g.id} value={g.id}>
                    {g.name}
                  </option>
                ))}
              </select>
            ),
            t.groupHint
          )}
          {textField("email", t.email, { autoComplete: "email", type: "email" })}
          {textField("phone", t.phone, { hint: t.phoneHint, autoComplete: "tel", type: "tel" })}
          {field(
            "purpose",
            t.purpose,
            ({ id, describedBy, invalid }) => (
              <textarea
                id={id}
                rows={3}
                value={values.purpose}
                onChange={(e) => edit("purpose", e.target.value)}
                onBlur={() => blurRequired("purpose")}
                aria-invalid={invalid || undefined}
                aria-describedby={describedBy}
                className={INPUT_CLASS}
              />
            ),
            t.purposeHint
          )}

          <section aria-labelledby="signup-terms-heading">
            <h2
              id="signup-terms-heading"
              className="text-[12px] font-semibold text-[var(--text-primary)]"
            >
              {t.termsHeading(settings.termsVersion)}
            </h2>
            {/* Plain text only: the terms are shown as written, never as markup. */}
            <pre
              data-testid="terms-text"
              tabIndex={0}
              className="mt-1.5 max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-2 font-sans text-[12px] text-[var(--text-secondary)]"
            >
              {settings.termsText}
            </pre>
            <label className="mt-2 flex items-center gap-2 text-[13px] text-[var(--text-primary)]">
              <input
                type="checkbox"
                checked={consent}
                onChange={(e) => {
                  setConsent(e.target.checked);
                  setFormError(null);
                }}
                aria-invalid={(!consent && Object.keys(problems).length > 0) || undefined}
              />
              {t.termsAgree}
            </label>
          </section>

          {formError && (
            <p
              role="alert"
              className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
            >
              {formError}
            </p>
          )}

          <BusyButton
            type="submit"
            busy={busy}
            busyText={t.submitting}
            disabled={busy || !consent || !requiredFilled(mode, values)}
            className="btn-outline w-full rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold disabled:opacity-40"
          >
            {mode === "new" ? t.submit : t.resubmit}
          </BusyButton>
        </>
      )}

      <p className="text-center text-[12px] text-[var(--text-muted)]">
        {mode === "new" ? (
          <>
            {t.rejectedBefore} {formLink("resubmit", t.toResubmit)}
          </>
        ) : (
          <>
            {t.newHere} {formLink("new", t.toNew)}
          </>
        )}
      </p>
    </form>
  );
}

const SIGNUP_FIELDS_SET: ReadonlySet<string> = new Set<string>([
  "loginId",
  "password",
  "newPassword",
  "currentPassword",
  "name",
  "department",
  "groupId",
  "email",
  "phone",
  "purpose",
]);
