import { useCallback, useEffect, useState } from "react";
import { CheckCircle2, Clock, Trash2 } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminMailSettingsDto,
  type AdminMailSettingsUpdateRequest,
} from "../lib/api-client";
import {
  describeFailure,
  errorMessage,
  type Failure,
} from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { FilterMenu } from "./FilterMenu";
import { Timestamp } from "./Timestamp";

export interface IntegrationSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

type Security = "TLS" | "STARTTLS" | "NONE";
const SECURITY_VALUES: readonly Security[] = ["TLS", "STARTTLS", "NONE"];

/** The ports people expect for each way of encrypting; a hint when the choice changes. */
const DEFAULT_PORT: Record<Security, string> = {
  TLS: "465",
  STARTTLS: "587",
  NONE: "25",
};

interface Draft {
  host: string;
  port: string;
  security: Security;
  username: string;
  /** Empty keeps the saved password. */
  password: string;
  fromAddress: string;
  fromName: string;
  caPem: string;
}

type Dialog = "edit" | "test" | "remove";

const INPUT =
  "mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-60";
const LABEL = "block text-[12px] font-semibold text-[var(--text-primary)]";
const BUTTON =
  "btn-outline whitespace-nowrap rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40";

function emptyDraft(): Draft {
  return {
    host: "",
    port: DEFAULT_PORT.STARTTLS,
    security: "STARTTLS",
    username: "",
    password: "",
    fromAddress: "",
    fromName: "",
    caPem: "",
  };
}

function draftOf(saved: AdminMailSettingsDto): Draft {
  if (!saved.configured) return emptyDraft();
  const security =
    SECURITY_VALUES.find((v) => v === saved.security) ?? "STARTTLS";
  return {
    host: saved.host ?? "",
    port: String(saved.port ?? DEFAULT_PORT[security]),
    security,
    username: saved.username ?? "",
    password: "",
    fromAddress: saved.fromAddress ?? "",
    fromName: saved.fromName ?? "",
    caPem: saved.caPem ?? "",
  };
}

/** Whether the draft can be sent: what the server would refuse outright is held back here. */
function draftReady(draft: Draft, hasPassword: boolean): boolean {
  const port = Number(draft.port);
  const account = draft.username.trim() !== "";
  return (
    draft.host.trim() !== "" &&
    Number.isInteger(port) &&
    port >= 1 &&
    port <= 65535 &&
    draft.fromAddress.trim() !== "" &&
    (!account || draft.password !== "" || hasPassword) &&
    !(account && draft.security === "NONE")
  );
}

/**
 * `설정 > 연동`: the mail (SMTP) connection of this installation (issue #93, ADR-0051). Nothing is
 * required to be set up. A save clears the last test result, and only a connection whose test
 * send passed counts as available. The password is typed here but never comes back; the form
 * shows only that one is saved. Changes, tests and deletions each ask for a reason (where one
 * applies) and the password again, and the screen shows what the server confirmed.
 */
export function IntegrationSettings({
  api,
  lang = "ko",
  onError,
}: IntegrationSettingsProps) {
  const t = getMessages(lang);
  const m = t.settings.mail;
  const [saved, setSaved] = useState<AdminMailSettingsDto | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [draft, setDraft] = useState<Draft>(emptyDraft);
  const [testTo, setTestTo] = useState("");
  const [busy, setBusy] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSaved(await api.getMailSettings());
    } catch (e) {
      onError(describeFailure(e, m.loadFailed, lang));
    }
  }, [api, lang, m.loadFailed, onError]);

  useEffect(() => {
    void load();
  }, [load]);

  if (!saved) return null;

  function open(next: Dialog) {
    if (!saved) return;
    setModalError(null);
    if (next === "edit") setDraft(draftOf(saved));
    if (next === "test") setTestTo("");
    setDialog(next);
  }

  /** A stale version or a missing connection closes the dialog and shows what is there now. */
  async function closeStale(e: unknown, title: string) {
    setDialog(null);
    onError(describeFailure(e, title, lang));
    await load();
  }

  async function confirmEdit(payload: {
    reason: string;
    reauthPassword: string;
  }) {
    if (!saved || busy) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      const username = draft.username.trim();
      const body: AdminMailSettingsUpdateRequest = {
        version: saved.version,
        host: draft.host.trim(),
        port: Number(draft.port),
        security: draft.security,
        fromAddress: draft.fromAddress.trim(),
        reason: payload.reason,
        ...(username ? { username } : {}),
        ...(username && draft.password ? { password: draft.password } : {}),
        ...(draft.fromName.trim() ? { fromName: draft.fromName.trim() } : {}),
        ...(draft.caPem.trim() ? { caPem: draft.caPem.trim() } : {}),
      };
      setSaved(await api.saveMailSettings(body));
      setDialog(null);
    } catch (e) {
      if (e instanceof ApiClientError && e.status === 409)
        await closeStale(e, m.saveFailed);
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
      // The typed password does not stay in memory longer than the dialog.
      setDraft((d) => ({ ...d, password: "" }));
    }
  }

  async function confirmTest(payload: { reauthPassword: string }) {
    if (!saved || busy) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      const result = await api.testMailSettings(saved.version, testTo.trim());
      setSaved(result.settings);
      if (result.ok) {
        setDialog(null);
      } else {
        setModalError(
          m.testFailures[result.failure ?? "send_failed"] ?? m.testFailed,
        );
      }
    } catch (e) {
      if (e instanceof ApiClientError && e.status === 409)
        await closeStale(e, m.testFailed);
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
    }
  }

  async function confirmRemove(payload: {
    reason: string;
    reauthPassword: string;
  }) {
    if (!saved || busy) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      setSaved(await api.deleteMailSettings(saved.version, payload.reason));
      setDialog(null);
    } catch (e) {
      if (
        e instanceof ApiClientError &&
        (e.status === 409 || e.status === 404)
      ) {
        await closeStale(e, m.removeFailed);
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const status = !saved.configured
    ? m.statusNone
    : saved.available
      ? m.statusAvailable
      : m.statusUntested;

  return (
    <div data-testid="integration-settings" className="space-y-5">
      <section aria-labelledby="mail-heading" className="space-y-2">
        <h3
          id="mail-heading"
          className="text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {m.heading}
        </h3>
        <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-4 py-3.5 text-[13px]">
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0">
              <p
                data-testid="mail-status"
                className="flex items-center gap-1.5 font-semibold text-[var(--text-primary)]"
              >
                {saved.configured &&
                  (saved.available ? (
                    <CheckCircle2
                      className="h-3.5 w-3.5 shrink-0 text-[var(--status-ok)]"
                      strokeWidth={2.1}
                      aria-hidden="true"
                    />
                  ) : (
                    <Clock
                      className="h-3.5 w-3.5 shrink-0 text-[var(--status-warn)]"
                      strokeWidth={2.1}
                      aria-hidden="true"
                    />
                  ))}
                {status}
              </p>
              <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                {m.help}
              </p>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {saved.configured ? (
                <>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => open("test")}
                    className={BUTTON}
                  >
                    {m.test}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => open("edit")}
                    className={BUTTON}
                  >
                    {m.edit}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => open("remove")}
                    aria-label={m.remove}
                    title={m.remove}
                    className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--status-danger)] disabled:opacity-40"
                  >
                    <Trash2 className="h-4 w-4" aria-hidden="true" />
                  </button>
                </>
              ) : (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => open("edit")}
                  className={BUTTON}
                >
                  {m.register}
                </button>
              )}
            </div>
          </div>

          {saved.configured && (
            <dl
              data-testid="mail-summary"
              className="mt-3 grid grid-cols-[6.5rem_minmax(0,1fr)] gap-x-3 gap-y-1.5 border-t border-[var(--border-soft)] pt-3 text-[12.5px]"
            >
              <dt className="text-[var(--text-muted)]">{m.serverRow}</dt>
              <dd className="break-all text-[var(--text-primary)]">
                {saved.host}:{saved.port}
              </dd>
              <dt className="text-[var(--text-muted)]">{m.securityRow}</dt>
              <dd className="text-[var(--text-primary)]">
                {m.securityNames[(saved.security as Security) ?? "NONE"] ??
                  saved.security}
              </dd>
              <dt className="text-[var(--text-muted)]">{m.accountRow}</dt>
              <dd className="break-all text-[var(--text-primary)]">
                {saved.username
                  ? `${saved.username}${saved.hasPassword ? ` (${m.passwordSaved})` : ""}`
                  : m.noAccount}
              </dd>
              <dt className="text-[var(--text-muted)]">{m.fromRow}</dt>
              <dd className="break-all text-[var(--text-primary)]">
                {saved.fromName
                  ? `${saved.fromName} <${saved.fromAddress}>`
                  : saved.fromAddress}
              </dd>
              {saved.caPem && (
                <>
                  <dt className="text-[var(--text-muted)]">{m.caRow}</dt>
                  <dd className="text-[var(--text-primary)]">{m.caSaved}</dd>
                </>
              )}
              {saved.testedAt && (
                <>
                  <dt className="text-[var(--text-muted)]">{m.testedAt}</dt>
                  <dd className="text-[var(--text-primary)]">
                    <Timestamp value={saved.testedAt} />
                  </dd>
                </>
              )}
              <dt className="text-[var(--text-muted)]">{m.outboxRow}</dt>
              <dd data-testid="mail-outbox" className="text-[var(--text-primary)]">
                {m.outboxText(
                  saved.outbox.queued,
                  saved.outbox.sentLast24Hours,
                  saved.outbox.failedLast24Hours,
                )}
              </dd>
              {saved.outbox.lastFailure && (
                <>
                  <dt className="text-[var(--text-muted)]">{m.outboxLastFailure}</dt>
                  <dd data-testid="mail-outbox-failure" className="text-[var(--text-primary)]">
                    {m.outboxFailures[saved.outbox.lastFailure] ?? saved.outbox.lastFailure}
                  </dd>
                </>
              )}
            </dl>
          )}
        </div>
      </section>

      <section aria-labelledby="sms-heading" className="space-y-2">
        <h3
          id="sms-heading"
          className="text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {m.smsHeading}
        </h3>
        <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-4 py-3.5 text-[12.5px] text-[var(--text-muted)]">
          {m.smsHelp}
        </div>
      </section>

      {dialog === "edit" && (
        <ActionConfirmModal
          title={saved.configured ? m.editTitle : m.registerTitle}
          description={m.editDesc}
          confirmLabel={m.editConfirm}
          requireReason
          requireReauth
          confirmBlocked={!draftReady(draft, saved.hasPassword)}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => {
            setDraft((d) => ({ ...d, password: "" }));
            setDialog(null);
          }}
          onConfirm={confirmEdit}
        >
          <MailForm
            draft={draft}
            hasPassword={saved.hasPassword}
            lang={lang}
            disabled={busy}
            onChange={setDraft}
          />
        </ActionConfirmModal>
      )}

      {dialog === "test" && (
        <ActionConfirmModal
          title={m.testTitle}
          description={m.testDesc}
          confirmLabel={m.testConfirm}
          requireReauth
          confirmBlocked={testTo.trim() === ""}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setDialog(null)}
          onConfirm={confirmTest}
        >
          <div className="mt-4">
            <label htmlFor="mail-test-to" className={LABEL}>
              {m.testToLabel}
            </label>
            <input
              id="mail-test-to"
              type="email"
              autoFocus
              autoComplete="off"
              value={testTo}
              disabled={busy}
              onChange={(e) => setTestTo(e.target.value)}
              className={INPUT}
            />
          </div>
        </ActionConfirmModal>
      )}

      {dialog === "remove" && (
        <ActionConfirmModal
          title={m.removeTitle}
          description={m.removeDesc}
          confirmLabel={m.removeConfirm}
          destructive
          requireReason
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setDialog(null)}
          onConfirm={confirmRemove}
        />
      )}
    </div>
  );
}

function MailForm({
  draft,
  hasPassword,
  lang,
  disabled,
  onChange,
}: {
  draft: Draft;
  hasPassword: boolean;
  lang: ConsoleLanguage;
  disabled: boolean;
  onChange: (draft: Draft) => void;
}) {
  const m = getMessages(lang).settings.mail;
  const set = (patch: Partial<Draft>) => onChange({ ...draft, ...patch });
  const account = draft.username.trim() !== "";
  return (
    <div data-testid="mail-form" className="mt-4 space-y-3.5">
      <div className="grid grid-cols-[minmax(0,1fr)_6rem] gap-3">
        <div>
          <label htmlFor="mail-host" className={LABEL}>
            {m.hostLabel}
          </label>
          <input
            id="mail-host"
            type="text"
            autoFocus
            autoComplete="off"
            spellCheck={false}
            maxLength={253}
            value={draft.host}
            disabled={disabled}
            onChange={(e) => set({ host: e.target.value })}
            className={INPUT}
          />
        </div>
        <div>
          <label htmlFor="mail-port" className={LABEL}>
            {m.portLabel}
          </label>
          <input
            id="mail-port"
            type="text"
            inputMode="numeric"
            autoComplete="off"
            maxLength={5}
            value={draft.port}
            disabled={disabled}
            onChange={(e) => set({ port: e.target.value.replace(/\D/g, "") })}
            className={INPUT}
          />
        </div>
      </div>

      <div>
        <p className={LABEL}>{m.securityLabel}</p>
        <div className="mt-1.5">
          <FilterMenu
            menuLabel={m.securityLabel}
            value={draft.security}
            options={SECURITY_VALUES.map((v) => ({
              value: v,
              label: m.securityNames[v],
            }))}
            onChange={(next) => {
              // The port follows the choice only while it still holds the previous default.
              const wasDefault = draft.port === DEFAULT_PORT[draft.security];
              set({
                security: next,
                ...(wasDefault ? { port: DEFAULT_PORT[next] } : {}),
                ...(next === "NONE" ? { username: "", password: "" } : {}),
              });
            }}
            emphasizeChange={false}
            disabled={disabled}
          />
        </div>
        {draft.security === "NONE" && (
          <p
            role="note"
            className="mt-2 rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
          >
            {m.securityNoneWarning}
          </p>
        )}
      </div>

      {draft.security !== "NONE" && (
        <div className="grid grid-cols-2 gap-3">
          <div>
            <label htmlFor="mail-username" className={LABEL}>
              {m.usernameLabel}
            </label>
            <input
              id="mail-username"
              type="text"
              autoComplete="off"
              spellCheck={false}
              maxLength={255}
              value={draft.username}
              disabled={disabled}
              onChange={(e) =>
                set({
                  username: e.target.value,
                  ...(e.target.value ? {} : { password: "" }),
                })
              }
              className={INPUT}
            />
            <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">
              {m.usernameHelp}
            </p>
          </div>
          <div>
            <label htmlFor="mail-password" className={LABEL}>
              {m.passwordLabel}
            </label>
            <input
              id="mail-password"
              type="password"
              autoComplete="new-password"
              data-1p-ignore
              data-lpignore="true"
              data-bwignore
              maxLength={512}
              value={draft.password}
              disabled={disabled || !account}
              placeholder={
                hasPassword && account ? m.passwordKeepPlaceholder : undefined
              }
              onChange={(e) => set({ password: e.target.value })}
              className={INPUT}
            />
          </div>
        </div>
      )}

      <div className="grid grid-cols-2 gap-3">
        <div>
          <label htmlFor="mail-from-address" className={LABEL}>
            {m.fromAddressLabel}
          </label>
          <input
            id="mail-from-address"
            type="email"
            autoComplete="off"
            spellCheck={false}
            maxLength={254}
            value={draft.fromAddress}
            disabled={disabled}
            onChange={(e) => set({ fromAddress: e.target.value })}
            className={INPUT}
          />
        </div>
        <div>
          <label htmlFor="mail-from-name" className={LABEL}>
            {m.fromNameLabel}
          </label>
          <input
            id="mail-from-name"
            type="text"
            autoComplete="off"
            maxLength={100}
            value={draft.fromName}
            disabled={disabled}
            onChange={(e) => set({ fromName: e.target.value })}
            className={INPUT}
          />
        </div>
      </div>

      <div>
        <label htmlFor="mail-ca" className={LABEL}>
          {m.caLabel}
        </label>
        <textarea
          id="mail-ca"
          rows={3}
          spellCheck={false}
          maxLength={16384}
          value={draft.caPem}
          disabled={disabled}
          onChange={(e) => set({ caPem: e.target.value })}
          className={`${INPUT} font-mono text-[11.5px]`}
        />
        <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">
          {m.caHelp}
        </p>
      </div>
    </div>
  );
}
