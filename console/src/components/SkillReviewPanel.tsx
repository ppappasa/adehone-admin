import { useCallback, useEffect, useRef, useState } from "react";
import { Eye, Lock, RefreshCw, Search, Terminal } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type AdminSkillDetailResponse,
  type AdminSkillFileContentResponse,
  type AdminSkillReviewItemDto,
  type AdminSkillVersionDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, explainFailure, type Failure } from "../lib/admin-errors";
import {
  getMessages,
  skillRequestKindLabel,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { diffAgainstApproved, type FileChange } from "../lib/skill-diff";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { DANGER_CHIP, MUTED_CHIP, OK_CHIP, WARN_CHIP } from "./chips";
import { PlaintextViewer } from "./PlaintextViewer";
import { ResizableSplit } from "./ResizableSplit";
import { SkillVersionStatusInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface SkillReviewPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** Called after the server confirms a decision, so counts can be refreshed. */
  onDecided?: () => void;
  onError: (failure: Failure) => void;
  /** The polled pending count; when it moves, the queue reloads without announcing anything. */
  pendingCount?: number | null;
}

/** A request and the skill exactly as the administrator saw them when choosing to act. */
interface Review {
  detail: AdminSkillDetailResponse;
  target: AdminSkillVersionDto;
}

/** The row on screen is stale: somebody decided, withdrew, or deleted the request. */
function isStale(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

export function SkillReviewPanel({
  api,
  lang = "ko",
  onDecided,
  onError,
  pendingCount = null,
}: SkillReviewPanelProps) {
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<AdminSkillReviewItemDto[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [selected, setSelected] = useState<AdminSkillReviewItemDto | null>(null);
  const [review, setReview] = useState<Review | null>(null);
  const [file, setFile] = useState<AdminSkillFileContentResponse | null>(null);
  const [rejecting, setRejecting] = useState<Review | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The version being approved, so that another request opened meanwhile shows no circle. */
  const [approving, setApproving] = useState<string | null>(null);
  // Late responses for an earlier search or selection must not overwrite the current one.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const fileSeq = useRef(0);
  const t = getMessages(lang);

  /** A `background` reload follows a polled count change: on failure it keeps the list, silently. */
  const loadList = useCallback(
    async (cursor?: string, background = false) => {
      const seq = ++listSeq.current;
      try {
        const res = await api.listSkillReviews({ q: query || undefined, cursor });
        if (seq !== listSeq.current) return;
        setItems((prev) => (cursor ? [...prev, ...res.items] : res.items));
        setNextCursor(res.nextCursor ?? null);
      } catch (e) {
        if (seq !== listSeq.current || background) return;
        if (!cursor) {
          setItems([]);
          setNextCursor(null);
        }
        onError(describeFailure(e, t.reviews.loadFailed, lang));
      }
    },
    [api, query, lang, onError, t.reviews.loadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  const lastPendingCount = useRef(pendingCount);
  useEffect(() => {
    const previous = lastPendingCount.current;
    lastPendingCount.current = pendingCount;
    if (previous === null || pendingCount === null || previous === pendingCount) return;
    void loadList(undefined, true);
  }, [pendingCount, loadList]);

  function closeFile() {
    fileSeq.current += 1;
    setFile(null);
  }

  function clearSelection() {
    detailSeq.current += 1;
    closeFile();
    setSelected(null);
    setReview(null);
  }

  async function loadReview(item: AdminSkillReviewItemDto) {
    const seq = ++detailSeq.current;
    try {
      const detail = await api.getSkillDetail(item.skillId);
      if (seq !== detailSeq.current) return;
      const target = detail.versions.find((v) => v.id === item.versionId);
      if (!target || target.status !== "PENDING" || detail.skill.status !== "ACTIVE") {
        clearSelection();
        onError(explainFailure(t.reviews.openFailed(detail.skill.name), t.reviews.alreadyDecided));
        onDecided?.();
        await loadList();
        return;
      }
      setReview({ detail, target });
    } catch (e) {
      if (seq !== detailSeq.current) return;
      setReview(null);
      onError(describeFailure(e, t.reviews.detailLoadFailed, lang));
    }
  }

  function select(item: AdminSkillReviewItemDto) {
    closeFile();
    setSelected(item);
    setReview(null);
    void loadReview(item);
  }

  async function openFile(current: Review, skillName: string, path: string) {
    const seq = ++fileSeq.current;
    setFile(null);
    try {
      const data = await api.viewSkillFile(
        current.detail.skill.id,
        current.target.id,
        skillName,
        path
      );
      if (seq === fileSeq.current) setFile(data);
    } catch (e) {
      if (seq === fileSeq.current) onError(describeFailure(e, t.skills.fileLoadFailed, lang));
    }
  }

  async function finish() {
    setRejecting(null);
    clearSelection();
    onDecided?.();
    await loadList();
  }

  async function recoverFromStale(error: ApiClientError, title: string) {
    setRejecting(null);
    clearSelection();
    onError(describeFailure(error, title, lang));
    onDecided?.();
    await loadList();
  }

  async function approve(current: Review) {
    setBusy(true);
    setApproving(current.target.id);
    try {
      await api.approveSkillVersion(
        current.detail.skill.id,
        current.target.id,
        current.target.version
      );
      await finish();
    } catch (e) {
      const title = t.reviews.approveFailed(current.detail.skill.name);
      if (isStale(e)) await recoverFromStale(e, title);
      else onError(describeFailure(e, title, lang));
    } finally {
      setApproving(null);
      setBusy(false);
    }
  }

  async function confirmReject(payload: { reason: string }) {
    if (!rejecting) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.rejectSkillVersion(
        rejecting.detail.skill.id,
        rejecting.target.id,
        rejecting.target.version,
        payload.reason
      );
      await finish();
    } catch (e) {
      if (isStale(e)) await recoverFromStale(e, t.reviews.rejectFailed(rejecting.detail.skill.name));
      else setModalError(errorMessage(e, t.common.requestFailed, lang));
    } finally {
      setBusy(false);
    }
  }

  const changeChip = (change: FileChange) => {
    if (change === "added") return <span className={OK_CHIP}>{t.reviews.added}</span>;
    if (change === "changed") return <span className={WARN_CHIP}>{t.reviews.changed}</span>;
    return null;
  };

  function renderReview(current: Review) {
    const { detail, target } = current;
    const approvingThis = approving === target.id;
    const diff = diffAgainstApproved(detail.versions, target);
    const ownerActive = detail.skill.ownerStatus === "ACTIVE";
    return (
      <div className="space-y-4">
        <div>
          <SkillVersionStatusInline status={target.status} lang={lang} />
          <h2 className="mt-1.5 break-all font-mono text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
            {detail.skill.name}
          </h2>
        </div>

        <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
          <dt className="text-[var(--text-muted)]">{t.reviews.publisherLabel}</dt>
          <dd className="break-all text-[var(--text-primary)]">
            {detail.skill.ownerName || "-"}{" "}
            <span className="font-mono text-[var(--text-muted)]">({detail.skill.ownerLoginId})</span>
          </dd>
          <dt className="text-[var(--text-muted)]">{t.reviews.kindLabel}</dt>
          <dd className="text-[var(--text-secondary)]">
            {skillRequestKindLabel(selected?.requestKind ?? "NEW_SKILL", lang)}
          </dd>
          <dt className="text-[var(--text-muted)]">{t.reviews.versionLabel}</dt>
          <dd className="break-all font-mono text-[var(--text-secondary)]">{target.id}</dd>
          <dt className="text-[var(--text-muted)]">{t.reviews.requestedAtLabel}</dt>
          <dd className="tabular-nums text-[var(--text-secondary)]">
            <Timestamp value={target.createdAt} />
          </dd>
        </dl>

        {[
          { label: t.reviews.descriptionLabel, text: target.description },
          { label: t.reviews.releaseNotesLabel, text: target.releaseNotes },
        ].map(({ label, text }) => (
          <div key={label}>
            <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">{label}</div>
            <p className="mt-1.5 whitespace-pre-wrap break-words rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3 text-[12.5px] text-[var(--text-primary)]">
              {text || "-"}
            </p>
          </div>
        ))}

        <div>
          <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
            {t.reviews.changesLabel}
          </div>
          <p className="mt-1 break-all text-[12px] text-[var(--text-secondary)]">
            {diff.baseline ? t.reviews.comparedWith(diff.baseline.id) : t.reviews.noBaseline}
          </p>
          {diff.baseline && (
            <p className="tabular-nums text-[12px] text-[var(--text-primary)]">
              {t.reviews.changeSummary(diff.counts.added, diff.counts.changed, diff.counts.removed)}
            </p>
          )}

          {target.skills.map((bundled) => (
            <div key={bundled.name} className="mt-2.5">
              <h3 className="font-mono text-[12px] font-semibold text-[var(--text-primary)]">
                {bundled.name}
              </h3>
              <p className="mt-0.5 whitespace-pre-wrap text-[11.5px] text-[var(--text-muted)]">
                {bundled.description}
              </p>
              <ul className="mt-1.5 divide-y divide-[var(--border-soft)] rounded-[var(--radius-sm)] border border-[var(--border-soft)] bg-[var(--surface-sheet)] px-2.5">
                {bundled.files.map((f) => (
                  <li key={f.path} className="flex flex-wrap items-center gap-2 py-1.5 text-[12px]">
                    <span className="min-w-0 flex-1 break-all font-mono text-[var(--text-primary)]">
                      {f.path}
                    </span>
                    {changeChip(diff.changeOf(bundled.name, f.path))}
                    {f.executable && (
                      <span className={WARN_CHIP}>
                        <Terminal className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                        <span>{t.skills.executableBadge}</span>
                      </span>
                    )}
                    {f.classification === "binary" && (
                      <span className={MUTED_CHIP}>{t.skills.binaryBadge}</span>
                    )}
                    <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
                      {f.size} B
                    </span>
                    <button
                      type="button"
                      onClick={() => void openFile(current, bundled.name, f.path)}
                      aria-label={t.skills.viewFileAria(bundled.name, f.path)}
                      className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                    >
                      <Eye className="h-3 w-3" aria-hidden="true" />
                      <span>{t.skills.viewFile}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          ))}

          {diff.removed.length > 0 && (
            <ul className="mt-2.5 divide-y divide-[var(--border-soft)] rounded-[var(--radius-sm)] border border-[var(--border-soft)] bg-[var(--surface-sheet)] px-2.5">
              {diff.removed.map((f) => (
                <li
                  key={`${f.skillName}/${f.path}`}
                  className="flex items-center gap-2 py-1.5 text-[12px]"
                >
                  <span className="min-w-0 flex-1 break-all font-mono text-[var(--text-muted)]">
                    {f.skillName}/{f.path}
                  </span>
                  <span className={DANGER_CHIP}>{t.reviews.removed}</span>
                </li>
              ))}
            </ul>
          )}

          {file && <PlaintextViewer file={file} lang={lang} onClose={closeFile} />}
        </div>

        <fieldset className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3">
          <legend className="px-1 text-[11.5px] font-semibold text-[var(--text-muted)]">
            {t.reviews.scopeLabel}
          </legend>
          <label className="flex items-center gap-2 text-[12.5px] text-[var(--text-primary)]">
            <input
              type="radio"
              name="share-scope"
              value="org"
              checked
              readOnly
              className="accent-[var(--text-primary)]"
            />
            <span>{t.reviews.scopeNone}</span>
          </label>
          <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">{t.reviews.scopeHelp}</p>
        </fieldset>

        <div className="flex flex-col gap-2 border-t border-[var(--border-default)] pt-4">
          {!ownerActive && (
            <p className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
              {t.reviews.ownerInactive(userStatusLabel(detail.skill.ownerStatus, false, lang))}
            </p>
          )}
          <BusyButton
            disabled={busy || !ownerActive}
            busy={approvingThis}
            busyText={t.common.processing}
            onClick={() => void approve(current)}
            className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
          >
            {t.reviews.approve}
          </BusyButton>
          <button
            type="button"
            disabled={busy}
            onClick={() => {
              setModalError(null);
              setRejecting(current);
            }}
            className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
          >
            {t.reviews.reject}
          </button>
        </div>
      </div>
    );
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.reviews.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.reviews.subtitle}
          </p>
        </div>
        <button
          type="button"
          onClick={() => {
            clearSelection();
            onDecided?.();
            void loadList();
          }}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>{t.common.refresh}</span>
        </button>
      </div>

      <div className="flex items-center gap-2 border-b border-[var(--border-default)] px-6 py-3">
        <div className="relative w-full max-w-[340px]">
          <Search
            className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
            aria-hidden="true"
          />
          <input
            type="search"
            aria-label={t.reviews.searchAria}
            placeholder={t.reviews.searchPlaceholder}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !isImeComposing(e)) setQuery(search.trim());
            }}
            className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
          />
        </div>
        <button
          type="button"
          onClick={() => setQuery(search.trim())}
          className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
        >
          {t.common.query}
        </button>
      </div>

      <ResizableSplit
        storageKey="console:skills-inspector-width"
        defaultWidth={480}
        minWidth={340}
        maxWidth={780}
        maxRatio={0.62}
        ariaLabel={t.reviews.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="min-h-0 min-w-0 overflow-auto">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                <tr className="h-[38px]">
                  <th className="px-4 py-2">{t.reviews.colName}</th>
                  <th className="px-4 py-2">{t.reviews.colPublisher}</th>
                  <th className="whitespace-nowrap px-4 py-2">{t.reviews.colKind}</th>
                  <th className="whitespace-nowrap px-4 py-2">{t.reviews.colScripts}</th>
                  <th className="whitespace-nowrap px-4 py-2">{t.reviews.colRequestedAt}</th>
                </tr>
              </thead>
              <tbody>
                {items.length === 0 ? (
                  <tr className="border-b border-[var(--border-soft)]">
                    <td
                      colSpan={5}
                      className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                    >
                      {t.reviews.empty}
                    </td>
                  </tr>
                ) : (
                  items.map((item) => (
                    <tr
                      key={item.versionId}
                      onClick={() => select(item)}
                      aria-selected={selected?.versionId === item.versionId}
                      className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                        selected?.versionId === item.versionId
                          ? "ledger-row-selected"
                          : "hover:bg-[var(--surface-hover)]"
                      }`}
                    >
                      <td className="px-4 py-2.5">
                        <div className="flex items-center gap-2">
                          <Lock
                            className="h-3.5 w-3.5 shrink-0 text-[var(--status-info)]"
                            strokeWidth={2.1}
                            aria-hidden="true"
                          />
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              select(item);
                            }}
                            className="cursor-pointer whitespace-nowrap text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                          >
                            {item.skillName}
                          </button>
                        </div>
                      </td>
                      <td className="whitespace-nowrap px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                        {item.ownerLoginId}
                      </td>
                      <td className="whitespace-nowrap px-4 py-2.5 text-[var(--text-secondary)]">
                        {skillRequestKindLabel(item.requestKind, lang)}
                      </td>
                      <td className="px-4 py-2.5">
                        {item.hasScripts ? (
                          <span className={WARN_CHIP}>
                            <Terminal className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                            <span>{t.reviews.scriptsBadge}</span>
                          </span>
                        ) : (
                          <span className="text-[var(--text-muted)]">-</span>
                        )}
                      </td>
                      <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                        <Timestamp value={item.requestedAt} />
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
            {nextCursor && (
              <div className="flex justify-center py-3">
                <button
                  type="button"
                  onClick={() => void loadList(nextCursor)}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  {t.common.loadMore}
                </button>
              </div>
            )}
          </div>
        }
        right={
          <aside className="min-h-0 min-w-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
            {review ? (
              renderReview(review)
            ) : (
              <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                {selected ? t.common.processing : t.reviews.inspectorEmpty}
              </div>
            )}
          </aside>
        }
      />

      {rejecting && (
        <ActionConfirmModal
          title={t.reviews.rejectTitle}
          description={t.reviews.rejectDesc(rejecting.detail.skill.name)}
          confirmLabel={t.reviews.rejectConfirm}
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setRejecting(null)}
          onConfirm={confirmReject}
        />
      )}
    </section>
  );
}
