import { useCallback, useEffect, useRef, useState } from "react";
import { Eye, Info, ShieldAlert, Terminal } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type ApiSkillRequestKind,
  type AdminSkillDetailResponse,
  type AdminSkillDeletionRequestDto,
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
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { diffAgainstApproved, type FileChange } from "../lib/skill-diff";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { DANGER_CHIP, MUTED_CHIP, OK_CHIP, OUTLINE_CHIP, WARN_CHIP } from "./chips";
import { PlaintextViewer } from "./PlaintextViewer";
import { InspectorPane } from "./InspectorPane";
import { ResizableSplit } from "./ResizableSplit";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { PeriodFilter } from "./PeriodFilter";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";
import { SkillDeletionDetail, SkillDeletionList } from "./SkillDeletionList";
import { SkillVersionStatusInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

/** A person as `이름 (아이디)`; with no name, the login ID alone. */
function PersonLabel({ name, loginId }: { name?: string | null; loginId: string }) {
  if (!name) return <span className="font-mono">{loginId}</span>;
  return (
    <>
      <span className="text-[var(--text-primary)]">{name}</span>{" "}
      <span className="font-mono text-[var(--text-muted)]">({loginId})</span>
    </>
  );
}

/** New skills read as positive; a change to an approved skill needs a look at the comparison. */
const kindChip = (kind: ApiSkillRequestKind) => (kind === "NEW_SKILL" ? OK_CHIP : WARN_CHIP);

export interface SkillReviewPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** Called after the server confirms a decision, so counts can be refreshed. */
  onDecided?: () => void;
  onError: (failure: Failure) => void;
  /** The polled pending count; when it moves, the queue reloads without announcing anything. */
  pendingCount?: number | null;
  /** Deletion requests are listed too. Deputy approvers cannot decide them, so they are off. */
  deletionsEnabled?: boolean;
}

/** A request and the skill exactly as the administrator saw them when choosing to act. */
interface Review {
  detail: AdminSkillDetailResponse;
  target: AdminSkillVersionDto;
  /** Non-null when this review item is for a single group's independent approval. */
  groupId?: string | null;
  groupName?: string | null;
  groupReviewVersion?: number | null;
}

/** Unique key for a review queue row: a version can have separate pending rows per target group. */
function reviewRowKey(item: Pick<AdminSkillReviewItemDto, "versionId" | "groupId">): string {
  return item.groupId ? `${item.versionId}:${item.groupId}` : item.versionId;
}

/**
 * One row of the queue. The "all" view lists deletion requests among share requests, newest
 * first (issue #61); the other kinds list share requests only.
 */
type QueueRow =
  | { kind: "version"; key: string; item: AdminSkillReviewItemDto }
  | { kind: "deletion"; key: string; item: AdminSkillDeletionRequestDto };

/** The row on screen is stale: somebody decided, withdrew, or deleted the request. */
function isStale(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

const ALL_TIME: Period = { kind: "all" };

export function SkillReviewPanel({
  api,
  lang = "ko",
  onDecided,
  onError,
  pendingCount = null,
  deletionsEnabled = false,
}: SkillReviewPanelProps) {
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<"" | "new_skill" | "new_version" | "deletion">("");
  // A waiting request must not drop out of the default view, so the queue opens on all time.
  const [period, setPeriod] = useState<Period>(ALL_TIME);
  const [rows, setRows] = useState<QueueRow[]>([]);
  const items = rows.flatMap((row) => (row.kind === "version" ? [row.item] : []));
  const pager = useCursorPager();
  const [selected, setSelected] = useState<AdminSkillReviewItemDto | null>(null);
  const [selectedDeletion, setSelectedDeletion] = useState<AdminSkillDeletionRequestDto | null>(
    null
  );
  const [review, setReview] = useState<Review | null>(null);
  const [file, setFile] = useState<AdminSkillFileContentResponse | null>(null);
  const [rejecting, setRejecting] = useState<Review | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  /** The version being approved, so that another request opened meanwhile shows no circle. */
  const [approving, setApproving] = useState<string | null>(null);
  /** Version IDs ticked for bulk approval; a reload keeps only those still listed. */
  const [checked, setChecked] = useState<Set<string>>(new Set());
  /** Deletion request IDs ticked for bulk approval (ADR-0028). */
  const [checkedDeletions, setCheckedDeletions] = useState<Set<string>>(new Set());
  /** The password dialog a bulk approval with deletion requests opens first. */
  const [bulkConfirm, setBulkConfirm] = useState(false);
  /** The page the `폐기` view's own list loaded, and a token that makes it reload. */
  const [deletionItems, setDeletionItems] = useState<AdminSkillDeletionRequestDto[]>([]);
  const [deletionReload, setDeletionReload] = useState(0);
  const [bulkApproving, setBulkApproving] = useState(false);
  // Late responses for an earlier search or selection must not overwrite the current one.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const fileSeq = useRef(0);
  const t = getMessages(lang);

  /** A `background` reload follows a polled count change: on failure it keeps the list, silently. */
  const loadList = useCallback(
    async function loadPage(index = 0, background = false): Promise<void> {
      const seq = ++listSeq.current;
      // Deletion requests have their own list, which loads itself.
      if (kind === "deletion") return;
      try {
        const { from, to } = periodRange(period);
        const bounds = {
          q: query || undefined,
          from: localDayBoundary(from, "start"),
          to: localDayBoundary(to, "end"),
        };
        // "All" reads the merged queue; the server leaves deletion requests out for deputies.
        const fetchPage = async (cursor: string | undefined) => {
          if (kind === "") {
            const res = await api.listSkillQueue({ ...bounds, cursor });
            const merged = res.items.flatMap((entry): QueueRow[] => {
              if (entry.kind === "DELETION" && entry.deletionRequest)
                return [{ kind: "deletion", key: entry.deletionRequest.id, item: entry.deletionRequest }];
              if (entry.kind === "VERSION" && entry.versionRequest)
                return [{ kind: "version", key: reviewRowKey(entry.versionRequest), item: entry.versionRequest }];
              return [];
            });
            return { ...res, items: merged };
          }
          const res = await api.listSkillReviews({ ...bounds, kind, cursor });
          return {
            ...res,
            items: res.items.map(
              (item): QueueRow => ({ kind: "version", key: reviewRowKey(item), item })
            ),
          };
        };
        const res = await fetchPage(await pager.cursorUpTo(index, fetchPage));
        if (seq !== listSeq.current) return;
        // A page emptied by decisions steps back to the one before.
        if (!pager.loaded(index, res)) return loadPage(index - 1, background);
        setRows(res.items);
        setChecked((prev) => {
          const listed = new Set(
            res.items.flatMap((row) => (row.kind === "version" ? [row.key] : []))
          );
          return new Set([...prev].filter((id) => listed.has(id)));
        });
        setCheckedDeletions((prev) => {
          const listed = new Set(
            res.items.flatMap((row) => (row.kind === "deletion" ? [row.key] : []))
          );
          return new Set([...prev].filter((id) => listed.has(id)));
        });
        setSelectedDeletion((current) =>
          current && res.items.some((row) => row.kind === "deletion" && row.key === current.id)
            ? current
            : null
        );
      } catch (e) {
        if (seq !== listSeq.current || background) return;
        onError(describeFailure(e, t.reviews.loadFailed, lang));
      }
    },
    [api, query, kind, period, lang, onError, pager.cursorUpTo, pager.loaded, t.reviews.loadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  const lastPendingCount = useRef(pendingCount);
  useEffect(() => {
    const previous = lastPendingCount.current;
    lastPendingCount.current = pendingCount;
    if (previous === null || pendingCount === null || previous === pendingCount) return;
    void loadList(pager.page, true);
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
    setSelectedDeletion(null);
  }

  function selectDeletion(item: AdminSkillDeletionRequestDto) {
    clearSelection();
    setSelectedDeletion(item);
  }

  /** The open deletion request was decided, or found already decided. */
  async function closeDeletion() {
    setSelectedDeletion(null);
    onDecided?.();
    await loadList(pager.page);
  }

  async function loadReview(item: AdminSkillReviewItemDto) {
    const seq = ++detailSeq.current;
    try {
      const detail = await api.getSkillDetail(item.skillId);
      if (seq !== detailSeq.current) return;
      const target = detail.versions.find((v) => v.id === item.versionId);
      const groupReview = item.groupId
        ? target?.groupReviews?.find((r) => r.groupId === item.groupId)
        : undefined;
      const stillPending = item.groupId
        ? groupReview?.status === "PENDING"
        : target?.status === "PENDING";
      if (!target || !stillPending || detail.skill.status !== "ACTIVE") {
        clearSelection();
        onError(explainFailure(t.reviews.openFailed(detail.skill.name), t.reviews.alreadyDecided));
        onDecided?.();
        await loadList(pager.page);
        return;
      }
      setReview({
        detail,
        target,
        groupId: item.groupId ?? null,
        groupName: item.groupName ?? groupReview?.groupName ?? null,
        groupReviewVersion: groupReview?.version ?? item.groupReviewVersion ?? null,
      });
    } catch (e) {
      if (seq !== detailSeq.current) return;
      // Nothing to show, so the detail closes rather than wait on screen.
      setSelected(null);
      setReview(null);
      onError(describeFailure(e, t.reviews.detailLoadFailed, lang));
    }
  }

  function select(item: AdminSkillReviewItemDto) {
    closeFile();
    setSelectedDeletion(null);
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
    await loadList(pager.page);
  }

  async function recoverFromStale(error: ApiClientError, title: string) {
    setRejecting(null);
    clearSelection();
    onError(describeFailure(error, title, lang));
    onDecided?.();
    await loadList(pager.page);
  }

  async function approve(current: Review) {
    setBusy(true);
    setApproving(current.groupId ? `${current.target.id}:${current.groupId}` : current.target.id);
    try {
      await api.approveSkillVersion(
        current.detail.skill.id,
        current.target.id,
        current.groupId ? (current.groupReviewVersion ?? current.target.version) : current.target.version,
        current.groupId ? { groupId: current.groupId } : { scope: "org" }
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

  /** One failure notice naming the refused requests and why; nothing when all went through. */
  function refusalNotice(
    refused: { name: string; code: string }[],
    total: number,
    withDeletions: boolean
  ): Failure | null {
    if (refused.length === 0) return null;
    const title = withDeletions
      ? t.reviews.bulkRefusedAny(refused.length, total)
      : t.reviews.bulkRefused(refused.length, total);
    const codes = new Set(refused.map((r) => r.code));
    const [code] = codes;
    const cause =
      codes.size === 1 && code
        ? describeFailure(new ApiClientError(400, { code, message: "" }), title, lang).details
        : [t.reviews.bulkMixedReason, t.reviews.bulkAction];
    return {
      title,
      details: [...cause.slice(0, 2), t.reviews.bulkRefusedList(refused.map((r) => r.name))],
    };
  }

  function chosenRequests() {
    if (kind === "deletion") {
      return {
        versions: [],
        deletions: deletionItems.filter((item) => checkedDeletions.has(item.id)),
      };
    }
    return {
      versions: items.filter((item) => checked.has(reviewRowKey(item))),
      deletions: rows.flatMap((row) =>
        row.kind === "deletion" && checkedDeletions.has(row.key) ? [row.item] : []
      ),
    };
  }

  /** Deletion requests are irreversible, so ticking one asks for the password first. */
  function bulkApprove() {
    const { versions, deletions } = chosenRequests();
    if (deletions.length > 0) {
      setModalError(null);
      setBulkConfirm(true);
    } else if (versions.length > 0) {
      void approveChosen();
    }
  }

  async function confirmBulkWithDeletions(payload: { reauthPassword: string }) {
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
    } catch (e) {
      setModalError(errorMessage(e, t.common.requestFailed, lang));
      setBusy(false);
      return;
    }
    setBulkConfirm(false);
    await approveChosen();
  }

  async function approveChosen() {
    const { versions, deletions } = chosenRequests();
    const total = versions.length + deletions.length;
    if (total === 0) return;
    setBusy(true);
    setBulkApproving(true);
    const refused: { name: string; code: string }[] = [];
    try {
      if (versions.length > 0) {
        const res = await api.bulkApproveSkillVersions({
          items: versions.map((item) => ({
            skillId: item.skillId,
            versionId: item.versionId,
            version: item.groupId ? (item.groupReviewVersion ?? item.version) : item.version,
            ...(item.groupId ? { groupId: item.groupId } : {}),
          })),
        });
        // The open request may have just been approved; its detail would be stale.
        if (
          selected &&
          res.results.some(
            (r) =>
              r.ok &&
              r.versionId === selected.versionId &&
              (selected.groupId == null || !r.groupId || r.groupId === selected.groupId)
          )
        ) {
          clearSelection();
        }
        for (const r of res.results.filter((r) => !r.ok)) {
          const matched = versions.find(
            (item) =>
              item.versionId === r.versionId &&
              (item.groupId ?? null) === (r.groupId ?? null)
          );
          const name = matched
            ? matched.groupName
              ? `${matched.skillName} (${matched.groupName})`
              : matched.skillName
            : r.versionId;
          refused.push({ name, code: r.errorCode ?? "" });
        }
      }
      if (deletions.length > 0) {
        const res = await api.bulkApproveSkillDeletions({
          items: deletions.map((item) => ({
            skillId: item.skillId,
            requestId: item.id,
            version: item.version,
          })),
        });
        if (
          selectedDeletion &&
          res.results.some((r) => r.ok && r.requestId === selectedDeletion.id)
        ) {
          setSelectedDeletion(null);
        }
        for (const r of res.results.filter((r) => !r.ok)) {
          const name = deletions.find((item) => item.id === r.requestId)?.skillName;
          refused.push({ name: name ?? r.requestId, code: r.errorCode ?? "" });
        }
      }
      onDecided?.();
      setDeletionReload((n) => n + 1);
      await loadList(pager.page);
      const refusal = refusalNotice(refused, total, deletions.length > 0);
      if (refusal) onError(refusal);
    } catch (e) {
      onError(describeFailure(e, t.reviews.bulkApproveFailed(total), lang));
      onDecided?.();
      setDeletionReload((n) => n + 1);
      await loadList(pager.page);
    } finally {
      setBulkApproving(false);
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
        rejecting.groupId
          ? (rejecting.groupReviewVersion ?? rejecting.target.version)
          : rejecting.target.version,
        payload.reason,
        rejecting.groupId ?? undefined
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
    const approvingThis =
      approving === (current.groupId ? `${target.id}:${current.groupId}` : target.id);
    const diff = diffAgainstApproved(detail.versions, target);
    // Approval needs an active publisher; without one on record, an active owner.
    const approverStatus = selected?.publisherStatus ?? detail.skill.ownerStatus;
    const ownerActive = approverStatus === "ACTIVE";
    const contribution = selected?.isContribution ?? target.isContribution;
    const publisherName = selected?.publisherName || selected?.publisherLoginId;
    const baseVersionId = selected?.baseVersionId ?? target.baseVersionId;
    return (
      <InspectorPane
        header={
          <div>
            {/* The kind of the request, as in the list; a version no longer waiting also says what became of it. */}
            <span className="inline-flex flex-wrap items-center gap-1.5">
              <span className={kindChip(selected?.requestKind ?? "NEW_SKILL")}>
                {skillRequestKindLabel(selected?.requestKind ?? "NEW_SKILL", lang)}
              </span>
              {contribution && <span className={MUTED_CHIP}>{t.reviews.contributionBadge}</span>}
              {target.status !== "PENDING" && (
                <SkillVersionStatusInline status={target.status} lang={lang} pill />
              )}
            </span>
            <h2 className="mt-1.5 break-all font-mono text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
              {detail.skill.name}
            </h2>
          </div>
        }
        footer={
            <div className="flex flex-col gap-2">
              {!ownerActive && (
                <p className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
                  {t.reviews.ownerInactive(userStatusLabel(approverStatus, false, lang))}
                </p>
              )}
              <BusyButton
                disabled={busy || !ownerActive}
                busy={approvingThis}
                busyText={t.common.processing}
                onClick={() => void approve(current)}
                className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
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
                className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
              >
                {t.reviews.reject}
              </button>
            </div>
        }
      >
        <div className="space-y-4">
          {contribution && (
            <p
              data-testid="contribution-note"
              className="flex items-start gap-2 rounded-[var(--radius-md)] border border-[var(--pill-outline-border)] bg-[var(--surface-subtle)] px-2.5 py-2 text-[12px] text-[var(--text-secondary)]"
            >
              <Info className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" strokeWidth={2.1} aria-hidden="true" />
              <span>{t.reviews.contributionNote(detail.skill.ownerName, detail.skill.ownerLoginId)}</span>
            </p>
          )}
          <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 border-b border-[var(--border-default)] pb-3 text-[12px]">
            <dt className="text-[var(--text-muted)]">{t.reviews.publisherLabel}</dt>
            <dd className="break-all text-[var(--text-primary)]">
              {(publisherName ?? detail.skill.ownerName) || "-"}{" "}
              <span className="font-mono text-[var(--text-muted)]">
                ({selected?.publisherLoginId ?? target.publishedByLoginId ?? detail.skill.ownerLoginId})
              </span>
            </dd>
            {contribution && (
              <>
                <dt className="text-[var(--text-muted)]">{t.reviews.ownerLabel}</dt>
                <dd className="break-all text-[var(--text-primary)]">
                  {detail.skill.ownerName || "-"}{" "}
                  <span className="font-mono text-[var(--text-muted)]">
                    ({detail.skill.ownerLoginId})
                  </span>
                </dd>
              </>
            )}
            {baseVersionId && (
              <>
                <dt className="text-[var(--text-muted)]">{t.reviews.baseLabel}</dt>
                <dd className="break-all font-mono text-[var(--text-secondary)]">
                  {t.reviews.baseValue(selected?.baseVersionNumber, baseVersionId)}
                </dd>
              </>
            )}
            <dt className="text-[var(--text-muted)]">{t.reviews.versionLabel}</dt>
            <dd className="break-all font-mono text-[var(--text-secondary)]">{target.id}</dd>
            <dt className="text-[var(--text-muted)]">{t.reviews.requestedAtLabel}</dt>
            <dd className="tabular-nums text-[var(--text-secondary)]">
              <Timestamp value={target.createdAt} />
            </dd>
          </dl>

          {selected?.baseOutdated && (
            <p
              role="note"
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]"
            >
              {t.reviews.baseOutdatedWarning(
                t.reviews.baseValue(selected.baseVersionNumber, selected.baseVersionId ?? "-"),
                t.reviews.baseValue(selected.latestVersionNumber, selected.latestVersionId ?? "-")
              )}
            </p>
          )}

          {target.scanWarnings && target.scanWarnings.totalFindings > 0 && (
            <section
              role="note"
              aria-label={t.reviews.scanWarningTitle(target.scanWarnings.totalFindings)}
              className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]"
            >
              <div className="flex items-center gap-1.5 font-semibold">
                <ShieldAlert
                  className="h-3.5 w-3.5 shrink-0 text-[var(--status-warn)]"
                  strokeWidth={2.1}
                  aria-hidden="true"
                />
                {t.reviews.scanWarningTitle(target.scanWarnings.totalFindings)}
              </div>
              <p className="mt-1 text-[11.5px] text-[var(--text-secondary)]">
                {t.reviews.scanWarningHelp}
              </p>
              <ul className="mt-1.5 space-y-0.5">
                {target.scanWarnings.findings.map((f, i) => (
                  <li key={i} className="break-all">
                    <span className="font-medium">{f.ruleName}</span>{" "}
                    <span className="font-mono text-[11.5px] text-[var(--text-secondary)]">
                      {f.path}:{f.line}
                    </span>
                  </li>
                ))}
              </ul>
              {target.scanWarnings.totalFindings > target.scanWarnings.findings.length && (
                <p className="mt-1 text-[11.5px] text-[var(--text-muted)]">
                  {t.reviews.scanWarningMore(
                    target.scanWarnings.totalFindings - target.scanWarnings.findings.length
                  )}
                </p>
              )}
            </section>
          )}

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
                        className="btn-outline inline-flex items-center gap-1 rounded-[var(--radius-sm)] px-2 py-0.5 text-[11px] font-medium"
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
            {current.groupId ? (
              <div className="space-y-2 text-[12px]">
                <div className="flex items-center gap-2">
                  <span className="text-[var(--text-muted)]">{t.reviews.scopeTargetGroup}</span>
                  <span className={OUTLINE_CHIP}>{current.groupName ?? current.groupId}</span>
                </div>
                {target.groupReviews && target.groupReviews.length > 0 && (
                  <ul className="space-y-1 border-t border-[var(--border-soft)] pt-2">
                    {target.groupReviews.map((gr) => (
                      <li key={gr.groupId} className="flex items-center justify-between gap-2">
                        <span className="text-[var(--text-primary)]">{gr.groupName}</span>
                        <span
                          className={
                            gr.status === "APPROVED"
                              ? OK_CHIP
                              : gr.status === "REJECTED"
                                ? DANGER_CHIP
                                : gr.status === "PENDING"
                                  ? WARN_CHIP
                                  : MUTED_CHIP
                          }
                        >
                          {gr.status === "APPROVED"
                            ? t.reviews.groupReviewApproved
                            : gr.status === "REJECTED"
                              ? t.reviews.groupReviewRejected
                              : gr.status === "PENDING"
                                ? t.reviews.groupReviewPending
                                : t.reviews.groupReviewWithdrawn}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
                <p className="text-[11.5px] text-[var(--text-muted)]">{t.reviews.scopeHelp}</p>
              </div>
            ) : (
              <>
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
              </>
            )}
          </fieldset>
        </div>
      </InspectorPane>
    );
  }

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.reviews.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.reviews.subtitle}
          </p>
        </div>
          <div className="flex items-center gap-2">
            <BusyButton
              busy={bulkApproving}
              busyText={t.common.processing}
              onClick={bulkApprove}
              className="btn-outline rounded-[var(--radius-md)] px-3.5 py-1.5 text-[12px] font-semibold disabled:opacity-40"
              disabled={checked.size + checkedDeletions.size === 0 || busy}
            >
              {t.reviews.bulkApprove(checked.size + checkedDeletions.size)}
            </BusyButton>
          </div>
      </div>

      <ListToolbar>
        <FilterMenu
          label={t.reviews.kindFilterLabel}
          menuLabel={t.reviews.kindAria}
          value={kind}
          options={(deletionsEnabled
            ? (["", "new_skill", "new_version", "deletion"] as const)
            : (["", "new_skill", "new_version"] as const)
          ).map((value) => {
            const label =
              value === ""
                ? t.reviews.kindAll
                : value === "deletion"
                  ? t.reviews.kindDeletion
                  : skillRequestKindLabel(value === "new_skill" ? "NEW_SKILL" : "NEW_VERSION", lang);
            // The kinds read in the menu as the pills they are in the list; `전체` stays text.
            const chip = value === "" ? null : value === "deletion" ? DANGER_CHIP : value === "new_skill" ? OK_CHIP : WARN_CHIP;
            return { value, label, content: chip ? <span className={chip}>{label}</span> : undefined };
          })}
          onChange={(value) => {
            clearSelection();
            setChecked(new Set());
            setCheckedDeletions(new Set());
            setKind(value);
          }}
        />
        <PeriodFilter
          label={t.reviews.periodLabel}
          menuLabel={t.reviews.periodAria}
          value={period}
          initial={ALL_TIME}
          onChange={setPeriod}
          lang={lang}
        />
        <ToolbarSearch
          value={search}
          onChange={setSearch}
          onSubmit={setQuery}
          placeholder={t.reviews.searchPlaceholder}
          ariaLabel={t.reviews.searchAria}
          lang={lang}
        />
      </ListToolbar>

      {kind === "deletion" ? (
        <SkillDeletionList
          api={api}
          lang={lang}
          query={query}
          period={period}
          pendingCount={pendingCount}
          onDecided={onDecided}
          onError={onError}
          checked={checkedDeletions}
          onCheckedChange={setCheckedDeletions}
          onLoaded={(loaded) => {
            setDeletionItems(loaded);
            setCheckedDeletions(
              (prev) => new Set([...prev].filter((id) => loaded.some((item) => item.id === id)))
            );
          }}
          reloadToken={deletionReload}
        />
      ) : (
        <ResizableSplit
          open={selected !== null || selectedDeletion !== null}
          onClose={clearSelection}
          closeLabel={t.common.closeDetail}
          storageKey="console:skills-inspector-width"
          defaultWidth={480}
          minWidth={340}
          maxWidth={780}
          maxRatio={0.62}
          ariaLabel={t.reviews.inspectorResizeLabel}
          resizeTitle={t.common.dragToResizeTitle}
          left={
            <div className="ledger-pane min-h-0 min-w-0">
              <div className="ledger-scroll">
                <table className="w-full border-collapse text-left text-[12.5px]">
                  <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                    <tr className="h-[38px]">
                      <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                        {t.reviews.colSelect}
                      </th>
                      <th className="w-[30%] px-4 py-2">{t.reviews.colName}</th>
                      <th className="w-[22%] px-4 py-2">{t.reviews.colPublisher}</th>
                      <th className="w-[14%] whitespace-nowrap px-4 py-2">{t.reviews.colKind}</th>
                      <th className="whitespace-nowrap px-4 py-2">{t.reviews.colRequestedAt}</th>
                      <th className="w-[34%] whitespace-nowrap px-4 py-2">{t.reviews.colScripts}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.length === 0 ? (
                      <tr>
                        <td
                          colSpan={6}
                          className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                        >
                          {kind === "" && deletionsEnabled ? t.reviews.emptyAll : t.reviews.empty}
                        </td>
                      </tr>
                    ) : (
                      rows.map((row) => {
                        if (row.kind === "deletion") {
                          const item = row.item;
                          const open = selectedDeletion?.id === item.id;
                          return (
                            <tr
                              key={`deletion:${item.id}`}
                              onClick={() => selectDeletion(item)}
                              aria-selected={open}
                              className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                open ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                              }`}
                            >
                              <td
                                className="ledger-keep px-4 py-2.5"
                                onClick={(e) => e.stopPropagation()}
                              >
                                <input
                                  type="checkbox"
                                  aria-label={t.reviews.selectAria(item.skillName)}
                                  checked={checkedDeletions.has(item.id)}
                                  onChange={(e) => {
                                    const next = new Set(checkedDeletions);
                                    if (e.target.checked) next.add(item.id);
                                    else next.delete(item.id);
                                    setCheckedDeletions(next);
                                  }}
                                />
                              </td>
                              <td className="px-4 py-2.5">
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    selectDeletion(item);
                                  }}
                                  title={item.skillName}
                                  className="block max-w-full cursor-pointer truncate text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                                >
                                  {item.skillName}
                                </button>
                              </td>
                              <td className="whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                                {/* The request names only the requester's login ID; the name is the owner's, so it is shown when they are the same. */}
                                <PersonLabel
                                  name={
                                    !item.requestedByLoginId || item.requestedByLoginId === item.ownerLoginId
                                      ? item.ownerName
                                      : null
                                  }
                                  loginId={item.requestedByLoginId ?? item.ownerLoginId}
                                />
                              </td>
                              <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                <span className={DANGER_CHIP}>{t.reviews.kindDeletion}</span>
                              </td>
                              <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                <Timestamp value={item.requestedAt} />
                              </td>
                              <td className="px-4 py-2.5">
                                <span className="text-[var(--text-muted)]">-</span>
                              </td>
                            </tr>
                          );
                        }
                        const item = row.item;
                        const rowKey = row.key;
                        const isSelected = selected !== null && reviewRowKey(selected) === rowKey;
                        return (
                        <tr
                          key={rowKey}
                          onClick={() => select(item)}
                          aria-selected={isSelected}
                          className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                            isSelected
                              ? "ledger-row-selected"
                              : "hover:bg-[var(--surface-hover)]"
                          }`}
                        >
                          <td
                            className="ledger-keep px-4 py-2.5"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <input
                              type="checkbox"
                              aria-label={t.reviews.selectAria(
                                item.groupName ? `${item.skillName} (${item.groupName})` : item.skillName
                              )}
                              checked={checked.has(rowKey)}
                              onChange={(e) => {
                                const next = new Set(checked);
                                if (e.target.checked) next.add(rowKey);
                                else next.delete(rowKey);
                                setChecked(next);
                              }}
                            />
                          </td>
                          <td className="px-4 py-2.5">
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  select(item);
                                }}
                                title={item.skillName}
                                className="block max-w-full cursor-pointer truncate text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                              >
                                {item.skillName}
                              </button>
                              {item.groupName && (
                                <span className={`${OUTLINE_CHIP} shrink-0`}>{item.groupName}</span>
                              )}
                            </div>
                          </td>
                          <td className="whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                            <PersonLabel
                              name={item.publisherLoginId ? item.publisherName : item.ownerName}
                              loginId={item.publisherLoginId ?? item.ownerLoginId}
                            />
                          </td>
                          <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                            <span className={kindChip(item.requestKind)}>
                              {skillRequestKindLabel(item.requestKind, lang)}
                            </span>
                          </td>
                          <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                            <Timestamp value={item.requestedAt} />
                          </td>
                          <td className="px-4 py-2.5">
                            {item.hasScripts || item.scanWarningCount > 0 ? (
                              <span className="inline-flex gap-1">
                                {item.hasScripts && (
                                  <span className={`${OUTLINE_CHIP} ledger-badge`}>
                                    <Terminal className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                    <span>{t.reviews.scriptsBadge}</span>
                                  </span>
                                )}
                                {item.scanWarningCount > 0 && (
                                  <span className={`${OUTLINE_CHIP} ledger-badge`}>
                                    <ShieldAlert className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                    <span>{t.reviews.scanWarningBadge(item.scanWarningCount)}</span>
                                  </span>
                                )}
                              </span>
                            ) : (
                              <span className="text-[var(--text-muted)]">-</span>
                            )}
                          </td>
                        </tr>
                        );
                      })
                    )}
                  </tbody>
                </table>
              </div>
              <Pager
                pager={pager}
                onPage={(index) => void loadList(index)}
                onRefresh={() => {
                  // Starts over with nothing ticked and no detail open.
                  clearSelection();
                  setChecked(new Set());
                  setCheckedDeletions(new Set());
                  onDecided?.();
                  return loadList(pager.page);
                }}
                lang={lang}
              />
            </div>
          }
          right={
            selectedDeletion ? (
              <SkillDeletionDetail
                key={selectedDeletion.id}
                api={api}
                lang={lang}
                item={selectedDeletion}
                onClosed={closeDeletion}
                onError={onError}
              />
            ) : review ? (
              renderReview(review)
            ) : (
              <InspectorPane>
                <p className="text-[12.5px] text-[var(--text-muted)]">{t.common.processing}</p>
              </InspectorPane>
            )
          }
        />
      )}

      {bulkConfirm && (
        <ActionConfirmModal
          title={t.reviews.bulkDeletionTitle}
          description={t.reviews.bulkDeletionDesc(checkedDeletions.size, checked.size)}
          confirmLabel={t.reviews.bulkDeletionConfirm}
          destructive
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setBulkConfirm(false)}
          onConfirm={confirmBulkWithDeletions}
        />
      )}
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
