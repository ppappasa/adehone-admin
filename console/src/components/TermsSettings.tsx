import { useCallback, useEffect, useState } from "react";
import { ChevronDown, ChevronRight, Trash2, X } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type TermsVersionDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { formatDateTime } from "../lib/datetime";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import {
  isValidTermsText,
  isValidTermsVersion,
  MAX_TERMS_TEXT_CHARS,
  MAX_TERMS_VERSION_CHARS,
  nextVersionName,
} from "../lib/terms";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ActorName } from "./ActorName";
import { BusyButton } from "./BusyButton";

export interface TermsSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

const INPUT =
  "w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-60";
const BUTTON =
  "whitespace-nowrap rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)] disabled:opacity-40";
const PRIMARY =
  "whitespace-nowrap rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-1.5 text-[12px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40";
const QUIET =
  "whitespace-nowrap rounded-[var(--radius-md)] px-3 py-1.5 text-[12.5px] font-medium text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-40";

/** The add or edit dialog's contents. */
interface Draft {
  /** The terms being edited; absent when adding. */
  terms?: TermsVersionDto;
  version: string;
  text: string;
}

type Pending =
  | { type: "publish"; terms: TermsVersionDto }
  | { type: "delete"; terms: TermsVersionDto };

/** The most recently written terms, which the name suggestion follows. */
function latestWritten(items: TermsVersionDto[]): TermsVersionDto | null {
  let latest: TermsVersionDto | null = null;
  for (const item of items) {
    if (!latest || item.createdAt > latest.createdAt) latest = item;
  }
  return latest;
}

/** Settings > Terms: privacy terms by version, written, edited, published and deleted (ADR-0029). */
export function TermsSettings({ api, lang = "ko", onError }: TermsSettingsProps) {
  const [items, setItems] = useState<TermsVersionDto[] | null>(null);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [draft, setDraft] = useState<Draft | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const [busy, setBusy] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);
  const t = getMessages(lang).termsVersions;
  const common = getMessages(lang).common;

  const load = useCallback(async () => {
    try {
      setItems((await api.listTerms()).items);
    } catch (e) {
      onError(describeFailure(e, t.loadFailed, lang));
    }
  }, [api, lang, onError, t.loadFailed]);

  useEffect(() => {
    void load();
  }, [load]);

  function toggle(id: string) {
    setOpen((current) => {
      const next = new Set(current);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function openAdd() {
    const latest = items ? latestWritten(items) : null;
    setModalError(null);
    setDraft({ version: latest ? nextVersionName(latest.version) : "", text: "" });
  }

  function openEdit(terms: TermsVersionDto) {
    setModalError(null);
    setDraft({ terms, version: terms.version, text: terms.text });
  }

  /** The request was refused because the terms changed or went away: show the current list. */
  async function staleAfter(e: unknown, title: string): Promise<boolean> {
    const stale =
      e instanceof ApiClientError &&
      (e.status === 404 ||
        (e.status === 409 &&
          (e.body.code === "terms_changed" ||
            e.body.code === "terms_not_editable" ||
            e.body.code === "terms_not_publishable" ||
            e.body.code === "terms_published")));
    if (!stale) return false;
    setDraft(null);
    setPending(null);
    onError(describeFailure(e, title, lang));
    await load();
    return true;
  }

  async function save(thenPublish: boolean) {
    if (!draft) return;
    setBusy(true);
    setModalError(null);
    try {
      const body = { version: draft.version.trim(), text: draft.text.trim() };
      const saved = draft.terms
        ? await api.updateTerms(draft.terms.id, { ...body, revision: draft.terms.revision })
        : await api.createTerms(body);
      setDraft(null);
      setOpen((current) => new Set(current).add(saved.id));
      await load();
      if (thenPublish) setPending({ type: "publish", terms: saved });
    } catch (e) {
      if (!(await staleAfter(e, t.saveFailed))) {
        setModalError(errorMessage(e, common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  async function confirm(payload: { reason: string }) {
    if (!pending) return;
    setBusy(true);
    setModalError(null);
    try {
      if (pending.type === "publish") {
        await api.publishTerms(pending.terms.id, pending.terms.revision);
      } else {
        await api.deleteTerms(pending.terms.id, pending.terms.revision, payload.reason);
      }
      setPending(null);
      await load();
    } catch (e) {
      const title = pending.type === "publish" ? t.publishFailed : t.deleteFailed;
      if (!(await staleAfter(e, title))) {
        setModalError(errorMessage(e, common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const inForce = items?.find((i) => i.status === "PUBLISHED") ?? null;
  const unpublished = items?.filter((i) => i.status === "UNPUBLISHED") ?? [];
  const retired = items?.filter((i) => i.status === "RETIRED") ?? [];
  const highestSeq = Math.max(0, ...(items ?? []).map((i) => i.seq ?? 0));
  /** `name(loginId)`; terms the server made itself have no author account. */
  const author = (terms: TermsVersionDto) =>
    terms.createdByLoginId ? (
      <ActorName
        actorLoginId={terms.createdByLoginId}
        actorName={terms.createdByName}
        lang={lang}
      />
    ) : (
      t.systemAuthor
    );

  function meta(terms: TermsVersionDto): string {
    const written = formatDateTime(terms.createdAt);
    if (terms.status === "PUBLISHED") {
      return t.metaPublished(written, formatDateTime(terms.publishedAt ?? ""));
    }
    if (terms.status === "RETIRED") {
      return t.metaRetired(
        written,
        formatDateTime(terms.publishedAt ?? ""),
        formatDateTime(terms.retiredAt ?? "")
      );
    }
    return t.metaUnpublished(written);
  }

  function renderRow(terms: TermsVersionDto) {
    const expanded = open.has(terms.id);
    const Chevron = expanded ? ChevronDown : ChevronRight;
    const blocked = terms.status === "PUBLISHED";
    const seq = terms.seq ?? null;
    return (
      <li key={terms.id} data-testid={`terms-${terms.id}`}>
        {/* The whole header opens and closes the row and shares one hover area, the chevron included. */}
        <div
          onClick={() => toggle(terms.id)}
          className="flex cursor-pointer items-center gap-2 px-4 py-2.5 hover:bg-[var(--surface-hover)]"
        >
          <button
            type="button"
            aria-expanded={expanded}
            aria-label={t.toggleAria(terms.version, expanded)}
            className="flex min-w-0 flex-1 items-center text-left"
          >
            <span className="min-w-0 flex-1">
              <span className="flex min-w-0 items-center gap-2">
                <span className="min-w-0 break-all text-[13px] font-bold text-[var(--text-primary)]">
                  {terms.version}
                </span>
                {seq !== null && (
                  <span
                    aria-label={t.seqAria(seq)}
                    data-testid="terms-seq"
                    className={`inline-flex min-w-[30px] shrink-0 items-center justify-center gap-1.5 rounded-full border px-2.5 py-px text-[11.5px] font-semibold tabular-nums ${
                      blocked
                        ? "border-[var(--status-ok)] bg-[var(--status-ok-soft)] text-[var(--status-ok)]"
                        : "border-[var(--border-default)] bg-[var(--surface-rail)] text-[var(--text-secondary)]"
                    }`}
                  >
                    {blocked && (
                      <span
                        aria-hidden="true"
                        className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--status-ok)]"
                      />
                    )}
                    {seq}
                  </span>
                )}
                <span className="min-w-0 truncate text-[12px] text-[var(--text-muted)]">
                  · {author(terms)}
                </span>
              </span>
              <span className="mt-0.5 block truncate text-[12px] text-[var(--text-muted)]">
                {meta(terms)}
              </span>
            </span>
          </button>
          <span title={blocked ? t.deleteBlocked : undefined} className="shrink-0">
            <button
              type="button"
              disabled={blocked || busy}
              aria-label={t.deleteAria(terms.version)}
              onClick={(e) => {
                // Deleting must not also open or close the row.
                e.stopPropagation();
                setModalError(null);
                setPending({ type: "delete", terms });
              }}
              className="inline-flex items-center justify-center rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--status-danger-soft)] hover:text-[var(--status-danger)] disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-[var(--text-muted)]"
            >
              <Trash2 className="h-3.5 w-3.5" strokeWidth={2} aria-hidden="true" />
            </button>
          </span>
          {/* The row tints only on hover; an open row marks its chevron with the active colour. */}
          <span
            data-testid="terms-chevron"
            data-open={expanded}
            className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[var(--radius-sm)] ${
              expanded
                ? "bg-[var(--accent-soft)] text-[var(--accent-primary)]"
                : "text-[var(--text-muted)]"
            }`}
          >
            <Chevron className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
          </span>
        </div>
        {expanded && (
          <div className="px-4 pb-3.5 pt-0.5">
            <h4 className="text-[12px] font-semibold text-[var(--text-primary)]">{t.textLabel}</h4>
            {/* The text is untrusted input: plain text only, line breaks kept. */}
            <div
              role="region"
              aria-label={t.textAria(terms.version)}
              data-testid="terms-text"
              className="mt-1.5 whitespace-pre-wrap break-words border-y border-[var(--border-soft)] py-2.5 text-[12.5px] leading-relaxed text-[var(--text-secondary)]"
            >
              {terms.text}
            </div>
            <div className="mt-3.5 flex items-center justify-between gap-3">
              {terms.status !== "UNPUBLISHED" && (
                <p className="min-w-0 text-[12px] text-[var(--text-muted)]">
                  {terms.status === "PUBLISHED" ? t.inForceNote : t.retiredNote}
                </p>
              )}
              {terms.status === "UNPUBLISHED" && (
                <div className="ml-auto flex shrink-0 gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => openEdit(terms)}
                    className={BUTTON}
                  >
                    {t.edit}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => {
                      setModalError(null);
                      setPending({ type: "publish", terms });
                    }}
                    className={PRIMARY}
                  >
                    {t.publish}
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
      </li>
    );
  }

  function section(
    title: string,
    hint: string | null,
    rows: TermsVersionDto[],
    empty: string | null
  ) {
    return (
      <section className="mt-5 first:mt-0" aria-label={title}>
        <h3 className="mb-1.5 flex items-baseline gap-2 text-[11.5px] font-semibold text-[var(--text-muted)]">
          {title}
          {hint && <span className="font-normal">{hint}</span>}
        </h3>
        {rows.length > 0 ? (
          <ul className="divide-y divide-[var(--border-soft)] overflow-hidden rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
            {rows.map(renderRow)}
          </ul>
        ) : (
          empty && (
            <p className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-4 py-3 text-[12.5px] text-[var(--text-muted)]">
              {empty}
            </p>
          )
        )}
      </section>
    );
  }

  const pendingModal = (() => {
    if (!pending) return null;
    const { terms } = pending;
    if (pending.type === "delete") {
      const seq = terms.seq ?? null;
      return {
        title: t.deleteTitle(terms.version),
        description:
          terms.status === "RETIRED" && seq !== null
            ? t.deleteDescRetired(seq)
            : t.deleteDescUnpublished,
        warning: undefined,
        confirmLabel: t.deleteConfirm,
        destructive: true,
        requireReason: true,
        note: null as string | null,
      };
    }
    const others = unpublished.filter((u) => u.id !== terms.id).map((u) => u.version);
    return {
      title: t.publishTitle(terms.version),
      description: t.publishDesc(terms.version, highestSeq + 1, inForce?.version ?? null),
      warning: t.publishWarning,
      confirmLabel: t.publishConfirm,
      destructive: false,
      requireReason: false,
      note: others.length > 0 ? t.otherUnpublished(others.join(", ")) : null,
    };
  })();

  if (items === null) return null;

  return (
    <div data-testid="terms-settings">
      <div className="mb-4 flex items-center justify-between gap-4">
        <p className="text-[12px] text-[var(--text-muted)]">{t.intro}</p>
        <button type="button" disabled={busy} onClick={openAdd} className={PRIMARY}>
          {t.add}
        </button>
      </div>

      {section(t.sectionPublished, null, inForce ? [inForce] : [], null)}
      {section(t.sectionUnpublished, t.sectionUnpublishedHint, unpublished, t.emptyUnpublished)}
      {section(t.sectionRetired, null, retired, t.emptyRetired)}

      {draft && (
        <TermsEditor
          draft={draft}
          busy={busy}
          error={modalError}
          reference={items && !draft.terms ? latestWritten(items) : null}
          lang={lang}
          onChange={setDraft}
          onCancel={() => setDraft(null)}
          onSave={save}
        />
      )}

      {pending && pendingModal && (
        <ActionConfirmModal
          title={pendingModal.title}
          description={pendingModal.description}
          warning={pendingModal.warning}
          confirmLabel={pendingModal.confirmLabel}
          destructive={pendingModal.destructive}
          requireReason={pendingModal.requireReason}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setPending(null)}
          onConfirm={confirm}
        >
          {pendingModal.note && (
            <p className="mt-3 text-[12px] text-[var(--text-secondary)]">{pendingModal.note}</p>
          )}
        </ActionConfirmModal>
      )}
    </div>
  );
}

function TermsEditor({
  draft,
  busy,
  error,
  reference,
  lang,
  onChange,
  onCancel,
  onSave,
}: {
  draft: Draft;
  busy: boolean;
  error: string | null;
  /** The most recently written terms, named under the version field when adding. */
  reference: TermsVersionDto | null;
  lang: ConsoleLanguage;
  onChange: (draft: Draft) => void;
  onCancel: () => void;
  onSave: (thenPublish: boolean) => Promise<void>;
}) {
  const t = getMessages(lang).termsVersions;
  const common = getMessages(lang).common;
  const editing = draft.terms !== undefined;
  const ready = isValidTermsVersion(draft.version) && isValidTermsText(draft.text);
  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="terms-editor-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
    >
      <div className="w-full max-w-lg rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
        <div className="flex items-start justify-between gap-3">
          <h2
            id="terms-editor-title"
            className="text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]"
          >
            {draft.terms ? t.editTitle(draft.terms.version) : t.addTitle}
          </h2>
          <button
            type="button"
            onClick={onCancel}
            disabled={busy}
            aria-label={common.close}
            className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
        <p className="mt-1.5 text-[12.5px] text-[var(--text-secondary)]">
          {editing ? t.editHelp : t.addHelp}
        </p>

        <div className="mt-4">
          <label
            htmlFor="terms-version-input"
            className="block text-[12px] font-semibold text-[var(--text-primary)]"
          >
            {t.versionLabel}
          </label>
          {reference && (
            <p className="mt-0.5 text-[11.5px] text-[var(--text-muted)]">
              {t.latestWritten(reference.version)}
            </p>
          )}
          <input
            id="terms-version-input"
            type="text"
            autoFocus
            value={draft.version}
            maxLength={MAX_TERMS_VERSION_CHARS}
            disabled={busy}
            onChange={(e) => onChange({ ...draft, version: e.target.value })}
            className={`mt-1.5 ${INPUT}`}
          />
          <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">{t.versionHint}</p>
        </div>

        <div className="mt-3.5">
          <label
            htmlFor="terms-text-input"
            className="block text-[12px] font-semibold text-[var(--text-primary)]"
          >
            {t.textLabel}
          </label>
          <textarea
            id="terms-text-input"
            rows={6}
            value={draft.text}
            maxLength={MAX_TERMS_TEXT_CHARS}
            disabled={busy}
            onChange={(e) => onChange({ ...draft, text: e.target.value })}
            className={`mt-1.5 ${INPUT}`}
          />
          <p className="mt-1 flex justify-between gap-3 text-[11.5px] text-[var(--text-muted)]">
            <span>{t.textHint}</span>
            <span className="tabular-nums">
              {[...draft.text].length.toLocaleString()} / {MAX_TERMS_TEXT_CHARS.toLocaleString()}
            </span>
          </p>
        </div>

        {error && (
          <p
            role="alert"
            className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
          >
            {error}
          </p>
        )}

        <div className="mt-5 flex items-center justify-end gap-2 border-t border-[var(--border-soft)] pt-4">
          <button type="button" onClick={onCancel} disabled={busy} className={QUIET}>
            {common.cancel}
          </button>
          <BusyButton
            busy={busy}
            busyText={common.processing}
            disabled={busy || !ready}
            onClick={() => void onSave(false)}
            className={BUTTON}
          >
            {t.save}
          </BusyButton>
          <button
            type="button"
            disabled={busy || !ready}
            onClick={() => void onSave(true)}
            className={PRIMARY}
          >
            {t.saveAndPublish}
          </button>
        </div>
      </div>
    </div>
  );
}
