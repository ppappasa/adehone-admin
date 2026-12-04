import { useCallback, useEffect, useRef, useState } from "react";
import { UserCheck } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminUserListItemDto,
  type ApiApprovalTargetType,
  type DelegateDto,
  type DepartmentDto,
} from "../lib/api-client";
import { errorMessage } from "../lib/admin-errors";
import { localDayBoundary, localToday } from "../lib/datetime";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { Timestamp } from "./Timestamp";
import { UserSearchInput } from "./UserSearchInput";

export interface DelegateSettingsProps {
  api: AdminApiClient;
  /** The signed-in administrator, who cannot appoint themselves. */
  adminId: string;
  lang?: ConsoleLanguage;
  onNotice: (message: string | null) => void;
  onError: (message: string | null) => void;
}

const KINDS: ApiApprovalTargetType[] = ["user", "skill"];

interface Draft {
  user: AdminUserListItemDto | null;
  /** Local calendar day, empty to last until released. */
  until: string;
}

const EMPTY: Draft = { user: null, until: "" };

type Pending =
  | { type: "appoint"; kind: ApiApprovalTargetType; draft: Draft }
  | { type: "release"; delegate: DelegateDto };

const INPUT =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none";
const BUTTON =
  "whitespace-nowrap rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)] disabled:opacity-40";

/** Appointing deputy approvers. Each change is applied at once, apart from the policy form. */
export function DelegateSettings({
  api,
  adminId,
  lang = "ko",
  onNotice,
  onError,
}: DelegateSettingsProps) {
  const [items, setItems] = useState<DelegateDto[]>([]);
  const [drafts, setDrafts] = useState<Record<ApiApprovalTargetType, Draft>>({
    user: EMPTY,
    skill: EMPTY,
  });
  const [pending, setPending] = useState<Pending | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [departments, setDepartments] = useState<DepartmentDto[]>([]);
  const appointButtons = useRef<Partial<Record<ApiApprovalTargetType, HTMLButtonElement | null>>>(
    {}
  );
  const t = getMessages(lang);
  const today = localToday();

  const load = useCallback(async () => {
    try {
      setItems((await api.listDelegates()).items);
    } catch (e) {
      onError(errorMessage(e, t.delegates.loadFailed, lang));
    }
  }, [api, lang, onError, t.delegates.loadFailed]);

  useEffect(() => {
    void load();
  }, [load]);

  useEffect(() => {
    // Department names only help tell people apart, so a failure leaves them blank.
    api
      .listDepartments()
      .then((res) => setDepartments(res.items))
      .catch(() => setDepartments([]));
  }, [api]);

  const departmentName = (id: string) => departments.find((d) => d.id === id)?.name ?? "";

  // Moving on to the button lets a keyboard user confirm the person just chosen.
  const [chosen, setChosen] = useState<ApiApprovalTargetType | null>(null);
  useEffect(() => {
    if (!chosen) return;
    appointButtons.current[chosen]?.focus();
    setChosen(null);
  }, [chosen]);

  const setDraft = (kind: ApiApprovalTargetType, patch: Partial<Draft>) =>
    setDrafts((prev) => ({ ...prev, [kind]: { ...prev[kind], ...patch } }));

  const ready = (draft: Draft) =>
    draft.user !== null && (draft.until === "" || draft.until >= today);

  function choose(next: Pending) {
    onNotice(null);
    onError(null);
    setModalError(null);
    setPending(next);
  }

  function requestAppointment(kind: ApiApprovalTargetType) {
    if (ready(drafts[kind])) choose({ type: "appoint", kind, draft: drafts[kind] });
  }

  function unavailable(kind: ApiApprovalTargetType, user: AdminUserListItemDto): string | null {
    if (user.id === adminId) return t.delegates.oneself;
    if (items.some((d) => d.kind === kind && d.userId === user.id)) {
      return t.delegates.alreadyAppointed;
    }
    return null;
  }

  async function confirm(payload: { reauthPassword: string }) {
    if (!pending) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      if (pending.type === "appoint") {
        const loginId = pending.draft.user!.loginId;
        await api.appointDelegate({
          kind: pending.kind,
          loginId,
          expiresAt: localDayBoundary(pending.draft.until, "end"),
        });
        setDraft(pending.kind, EMPTY);
        onNotice(t.delegates.appointSuccess(loginId));
      } else {
        await api.releaseDelegate(pending.delegate.id);
        onNotice(t.delegates.releaseSuccess(pending.delegate.loginId));
      }
      setPending(null);
      await load();
    } catch (e) {
      // The list on screen is stale: somebody else appointed or released first.
      if (e instanceof ApiClientError && (e.status === 409 || e.status === 404)) {
        setPending(null);
        onError(errorMessage(e, t.common.requestFailed, lang));
        await load();
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const kindTitle = (kind: ApiApprovalTargetType) =>
    kind === "user" ? t.delegates.userTitle : t.delegates.skillTitle;

  return (
    <div>
      <h2 className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]">
        {t.delegates.sectionTitle}
      </h2>
      <p className="mb-2 text-[12px] text-[var(--text-muted)]">{t.delegates.help}</p>
      <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
        {KINDS.map((kind) => {
          const appointed = items.filter((d) => d.kind === kind);
          const draft = drafts[kind];
          return (
            <section key={kind} aria-label={kindTitle(kind)} className="px-4 py-3.5">
              <h3 className="text-[13px] font-semibold text-[var(--text-primary)]">
                {kindTitle(kind)}
              </h3>
              {appointed.length === 0 ? (
                <p className="mt-1.5 text-[12px] text-[var(--text-muted)]">{t.delegates.empty}</p>
              ) : (
                <ul className="mt-1.5 divide-y divide-[var(--border-soft)]">
                  {appointed.map((d) => (
                    <li key={d.id} className="flex items-center gap-3 py-2 text-[12.5px]">
                      <UserCheck
                        className="h-3.5 w-3.5 shrink-0 text-[var(--status-ok)]"
                        strokeWidth={2.1}
                        aria-hidden="true"
                      />
                      <span className="min-w-0 flex-1 break-all text-[var(--text-primary)]">
                        {d.name}{" "}
                        <span className="font-mono text-[var(--text-muted)]">({d.loginId})</span>
                      </span>
                      <span className="tabular-nums whitespace-nowrap text-[12px] text-[var(--text-secondary)]">
                        {d.expiresAt ? (
                          <>
                            {t.delegates.untilPrefix}
                            <Timestamp value={d.expiresAt} />
                            {t.delegates.untilSuffix}
                          </>
                        ) : (
                          t.delegates.untilReleased
                        )}
                      </span>
                      <button
                        type="button"
                        disabled={busy}
                        aria-label={t.delegates.releaseAria(d.loginId, kindTitle(kind))}
                        onClick={() => choose({ type: "release", delegate: d })}
                        className={BUTTON}
                      >
                        {t.delegates.release}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <div className="mt-2.5 flex flex-wrap items-center gap-2">
                <UserSearchInput
                  api={api}
                  lang={lang}
                  label={t.delegates.searchAria(kindTitle(kind))}
                  selected={draft.user}
                  departmentName={departmentName}
                  unavailable={(user) => unavailable(kind, user)}
                  onSelect={(user) => {
                    setDraft(kind, { user });
                    if (user) setChosen(kind);
                  }}
                />
                <label className="flex items-center gap-1.5 text-[12px] text-[var(--text-muted)]">
                  <span>{t.delegates.untilLabel}</span>
                  <input
                    type="date"
                    aria-label={t.delegates.untilAria(kindTitle(kind))}
                    min={today}
                    value={draft.until}
                    onChange={(e) => setDraft(kind, { until: e.target.value })}
                    className={INPUT}
                  />
                </label>
                <button
                  ref={(node) => {
                    appointButtons.current[kind] = node;
                  }}
                  type="button"
                  disabled={busy || !ready(draft)}
                  aria-label={t.delegates.appointAria(kindTitle(kind))}
                  onClick={() => requestAppointment(kind)}
                  className={BUTTON}
                >
                  {t.delegates.appoint}
                </button>
              </div>
            </section>
          );
        })}
      </div>

      {pending && (
        <ActionConfirmModal
          title={pending.type === "appoint" ? t.delegates.appoint : t.delegates.releaseTitle}
          description={
            pending.type === "appoint"
              ? t.delegates.appointDesc(
                  `${pending.draft.user!.name}(${pending.draft.user!.loginId})`,
                  kindTitle(pending.kind),
                  pending.draft.until
                )
              : t.delegates.releaseDesc(pending.delegate.loginId, kindTitle(pending.delegate.kind))
          }
          confirmLabel={
            pending.type === "appoint" ? t.delegates.appointConfirm : t.delegates.releaseConfirm
          }
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setPending(null)}
          onConfirm={confirm}
        />
      )}
    </div>
  );
}
