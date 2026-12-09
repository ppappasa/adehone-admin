import { useCallback, useEffect, useRef, useState } from "react";
import { Clock, Eye, OctagonAlert, Terminal } from "lucide-react";
import type {
  AdminApiClient,
  AdminSkillDetailResponse,
  AdminSkillFileContentResponse,
  AdminSkillShareDto,
  AdminSkillSummaryDto,
  AdminSkillVersionDto,
  AdminSkillCountsResponse,
} from "../lib/api-client";
import { describeFailure, errorMessage, isConflict, type Failure } from "../lib/admin-errors";
import { formatDateTime } from "../lib/datetime";
import {
  countLabel,
  getMessages,
  userStatusLabel,
  type ConsoleLanguage,
  type ConsoleMessages,
} from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { DANGER_CHIP, MUTED_CHIP, WARN_CHIP } from "./chips";
import { DecisionFlow } from "./DecisionFlow";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";
import { PlaintextViewer } from "./PlaintextViewer";
import { ResizableSplit } from "./ResizableSplit";
import { ShareTable } from "./ShareTable";
import { SkillBundleIcon, SkillVersionStatusInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface SkillsPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** A skill to show on arrival, for links from other screens. */
  initialSkillId?: string;
  onError: (failure: Failure) => void;
}

// Each action keeps the row version the admin was looking at when they chose it.
type SkillAction =
  | { kind: "block" | "unblock"; skill: AdminSkillSummaryDto; target: AdminSkillVersionDto }
  | { kind: "owner"; skill: AdminSkillSummaryDto; ownerLoginId: string }
  | { kind: "delete"; skill: AdminSkillSummaryDto }
  | { kind: "revokeShare"; skill: AdminSkillSummaryDto; share: AdminSkillShareDto };

const OUTLINE_BUTTON =
  "rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-40";
const DANGER_BUTTON =
  "rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1 text-[12px] font-semibold text-[var(--status-danger)] disabled:opacity-40";

function modalCopy(action: SkillAction, t: ConsoleMessages) {
  const name = action.skill.name;
  switch (action.kind) {
    case "block":
      return {
        title: t.skills.modalBlockTitle,
        description: t.skills.modalBlockDesc(name, action.target.id),
        confirmLabel: t.skills.modalBlockConfirm,
      };
    case "unblock":
      return {
        title: t.skills.modalUnblockTitle,
        description: t.skills.modalUnblockDesc(name, action.target.id),
        confirmLabel: t.skills.modalUnblockConfirm,
      };
    case "owner":
      return {
        title: t.skills.modalOwnerTitle,
        description: t.skills.modalOwnerDesc(
          name,
          action.skill.ownerLoginId,
          action.ownerLoginId
        ),
        confirmLabel: t.skills.modalOwnerConfirm,
      };
    case "delete":
      return {
        title: t.skills.modalDeleteTitle,
        description: t.skills.modalDeleteDesc(name),
        confirmLabel: t.skills.modalDeleteConfirm,
      };
    case "revokeShare":
      return {
        title: t.skills.modalRevokeShareTitle,
        description: t.skills.modalRevokeShareDesc(name, action.share.id),
        confirmLabel: t.skills.modalRevokeShareConfirm,
      };
  }
}

function failedTitle(action: SkillAction, t: ConsoleMessages): string {
  const name = action.skill.name;
  switch (action.kind) {
    case "block":
      return t.skills.blockFailed(name, action.target.id);
    case "unblock":
      return t.skills.unblockFailed(name, action.target.id);
    case "owner":
      return t.skills.ownerFailed(name);
    case "delete":
      return t.skills.deleteFailed(name);
    case "revokeShare":
      return t.skills.revokeShareFailed(name);
  }
}

export function SkillsPanel({
  api,
  lang = "ko",
  initialSkillId,
  onError,
}: SkillsPanelProps) {
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState({ q: "", status: "ACTIVE" });
  const [skills, setSkills] = useState<AdminSkillSummaryDto[]>([]);
  const pager = useCursorPager();
  const [counts, setCounts] = useState<AdminSkillCountsResponse | null>(null);
  // The chosen skill opens the detail at once; its content follows when it arrives.
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<AdminSkillDetailResponse | null>(null);
  const [file, setFile] = useState<{ versionId: string; data: AdminSkillFileContentResponse } | null>(
    null
  );
  const [ownerInput, setOwnerInput] = useState("");
  const [action, setAction] = useState<SkillAction | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Late responses for a previous selection must not overwrite the current one.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const fileSeq = useRef(0);
  const t = getMessages(lang);

  /** Loads page `index`; a page emptied by changes steps back to the one before. */
  const loadList = useCallback(
    async function loadPage(index = 0): Promise<void> {
      const seq = ++listSeq.current;
      try {
        // The summary counts every skill, whatever the list's filters and page.
        const fetchPage = (cursor: string | undefined) =>
          api.listSkills({
            q: filters.q || undefined,
            status: filters.status || undefined,
            cursor,
          });
        const cursor = await pager.cursorUpTo(index, fetchPage);
        const [res, summary] = await Promise.all([fetchPage(cursor), api.getSkillSummary()]);
        if (seq !== listSeq.current) return;
        setCounts(summary);
        if (!pager.loaded(index, res)) return loadPage(index - 1);
        setSkills(res.items);
      } catch (e) {
        if (seq === listSeq.current) onError(describeFailure(e, t.skills.listLoadFailed, lang));
      }
    },
    [api, filters, lang, onError, pager.cursorUpTo, pager.loaded, t.skills.listLoadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  useEffect(() => {
    if (initialSkillId) {
      setSelectedId(initialSkillId);
      void loadDetail(initialSkillId);
    }
    // Only the arrival matters; later reloads follow the selection on screen.
  }, [initialSkillId]);

  function closeFile() {
    fileSeq.current += 1;
    setFile(null);
  }

  async function loadDetail(skillId: string) {
    const seq = ++detailSeq.current;
    try {
      const res = await api.getSkillDetail(skillId);
      if (seq === detailSeq.current) setDetail(res);
    } catch (e) {
      if (seq !== detailSeq.current) return;
      // Nothing to show, so the detail closes rather than wait on screen.
      setSelectedId(null);
      setDetail(null);
      onError(describeFailure(e, t.skills.detailLoadFailed, lang));
    }
  }

  function selectSkill(skillId: string) {
    closeFile();
    setSelectedId(skillId);
    setDetail(null);
    setOwnerInput("");
    void loadDetail(skillId);
  }

  async function openFile(versionId: string, skillName: string, path: string) {
    if (!detail) return;
    const seq = ++fileSeq.current;
    setFile(null);
    try {
      const data = await api.viewSkillFile(detail.skill.id, versionId, skillName, path);
      if (seq === fileSeq.current) setFile({ versionId, data });
    } catch (e) {
      if (seq === fileSeq.current) onError(describeFailure(e, t.skills.fileLoadFailed, lang));
    }
  }

  function choose(next: SkillAction) {
    setModalError(null);
    setAction(next);
  }

  function requestOwnerChange() {
    const ownerLoginId = ownerInput.trim();
    if (!detail || !ownerLoginId || busy) return;
    choose({ kind: "owner", skill: detail.skill, ownerLoginId });
  }

  /** Runs the mutation and shows what the server returned. */
  async function perform(current: SkillAction, reason: string, reauthPassword: string) {
    const { id } = current.skill;
    switch (current.kind) {
      case "block":
      case "unblock":
        setDetail(
          await api.setSkillVersionBlocked(
            id,
            current.target.id,
            current.kind === "block",
            current.target.version,
            reason
          )
        );
        return;
      case "owner":
        setDetail(await api.changeSkillOwner(id, current.skill.version, current.ownerLoginId));
        setOwnerInput("");
        return;
      case "delete":
        await api.reauth(reauthPassword);
        await api.deleteSkill(id, current.skill.version, reason);
        closeFile();
        detailSeq.current += 1;
        setSelectedId(null);
        setDetail(null);
        return;
      case "revokeShare":
        await api.revokeSkillShare(current.share.id, current.share.version, reason);
        await loadDetail(id);
        return;
    }
  }

  async function handleConfirm(payload: { reason: string; reauthPassword: string }) {
    if (!action) return;
    setBusy(true);
    setModalError(null);
    try {
      await perform(action, payload.reason, payload.reauthPassword);
      setAction(null);
      await loadList(pager.page);
    } catch (e) {
      if (isConflict(e)) {
        setAction(null);
        onError(describeFailure(e, failedTitle(action, t), lang));
        await Promise.all([loadList(pager.page), loadDetail(action.skill.id)]);
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const live = detail?.skill.status === "ACTIVE";
  const blockedVersionTotal = counts?.blockedVersions ?? 0;
  const counted = (value: number | undefined, unit: string, unitEn: string) =>
    counts && value !== undefined ? countLabel(value, unit, unitEn, lang) : "-";

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.skills.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.skills.subtitle}
          </p>
        </div>
      </div>

      {/* Counts over every skill not deleted, whatever the list below shows. */}
      <div
        data-testid="skill-summary"
        className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]"
      >
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryTotal}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {counted(counts?.total, "개", "skills")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryActive}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-info)]">
            {counted(counts?.approved, "개", "active")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryVersions}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {counted(counts?.versions, "건", "versions")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryBlocked}</div>
          <div
            className={`tabular-nums mt-0.5 text-[15px] font-bold ${
              blockedVersionTotal > 0 ? "text-[var(--status-danger)]" : "text-[var(--text-primary)]"
            }`}
          >
            {counted(counts?.blockedVersions, "건", "blocked")}
          </div>
        </div>
      </div>

      <ListToolbar>
        <FilterMenu
          label={t.skills.statusFilterLabel}
          menuLabel={t.skills.statusFilterAria}
          value={filters.status}
          options={[
            { value: "ACTIVE", label: t.skills.filterActive },
            { value: "DELETED", label: t.skills.filterDeleted },
            { value: "", label: t.skills.filterAll },
          ]}
          onChange={(status) => setFilters((f) => ({ ...f, status }))}
        />
        <ToolbarSearch
          value={search}
          onChange={setSearch}
          onSubmit={(q) => setFilters((f) => ({ ...f, q }))}
          placeholder={t.skills.searchPlaceholder}
          ariaLabel={t.skills.searchAria}
          lang={lang}
        />
      </ListToolbar>

      <ResizableSplit
        open={selectedId !== null}
        onClose={() => {
          detailSeq.current += 1;
          closeFile();
          setSelectedId(null);
          setDetail(null);
          setOwnerInput("");
        }}
        closeLabel={t.common.closeDetail}
        closePlacement="right-[29px] top-[33px]"
        storageKey="console:skills-inspector-width"
        defaultWidth={480}
        minWidth={340}
        maxWidth={780}
        maxRatio={0.62}
        ariaLabel={t.skills.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                  <tr className="h-[38px]">
                    <th className="px-4 py-2">{t.skills.colName}</th>
                    <th className="px-4 py-2">{t.skills.colOwner}</th>
                    <th className="w-[120px] px-4 py-2">{t.skills.colVersion}</th>
                  </tr>
                </thead>
                <tbody>
                  {skills.length === 0 && (
                    <tr>
                      <td
                        colSpan={3}
                        className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                      >
                        {t.skills.empty}
                      </td>
                    </tr>
                  )}
                  {skills.map((s) => {
                    const selected = selectedId === s.id;
                    return (
                      <tr
                        key={s.id}
                        onClick={() => selectSkill(s.id)}
                        className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                          selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                        }`}
                      >
                        <td className="px-4 py-2.5">
                          <div className="flex items-center gap-2">
                            <SkillBundleIcon
                              status={s.status}
                              blockedVersionCount={s.blockedVersionCount}
                            />
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                selectSkill(s.id);
                              }}
                              title={s.name}
                              className="min-w-0 cursor-pointer truncate text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                            >
                              {s.name}
                            </button>
                            {s.status === "DELETED" && (
                              <span className={MUTED_CHIP}>{t.skills.deletedBadge}</span>
                            )}
                            {s.status === "ACTIVE" && s.approvedVersionCount === 0 && (
                              <span className={MUTED_CHIP}>{t.skills.unapprovedChip}</span>
                            )}
                            {s.pendingVersionCount > 0 && (
                              <span className={WARN_CHIP}>
                                <Clock className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                <span>{t.skills.pendingChip}</span>
                              </span>
                            )}
                          </div>
                        </td>
                        <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                          {s.ownerLoginId}
                        </td>
                        <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-primary)]">
                          <span className="inline-flex items-center gap-2">
                            <span>{s.versionCount}</span>
                            {s.blockedVersionCount > 0 && (
                              <span className={DANGER_CHIP}>
                                <OctagonAlert className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                <span>{t.skills.blockedBadge(s.blockedVersionCount)}</span>
                              </span>
                            )}
                          </span>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <Pager
              pager={pager}
              onPage={(index) => void loadList(index)}
              onRefresh={() => {
            void loadList(pager.page);
            if (detail) void loadDetail(detail.skill.id);
          }}
              lang={lang}
            />
          </div>
        }
        right={
          <aside className="min-h-0 min-w-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
            {!detail ? (
              <p className="text-[12.5px] text-[var(--text-muted)]">{t.common.processing}</p>
            ) : (
              <div className="space-y-4">
                <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4">
                  <div className="flex items-center gap-2 pr-8">
                    <SkillBundleIcon
                      status={detail.skill.status}
                      blockedVersionCount={detail.skill.blockedVersionCount}
                    />
                    <h2 className="break-all font-mono text-[15px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                      {detail.skill.name}
                    </h2>
                  </div>

                  <dl className="mt-3 grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
                    <dt className="text-[var(--text-muted)]">{t.skills.packageIdLabel}</dt>
                    <dd className="break-all font-mono text-[var(--text-secondary)]">
                      {detail.skill.id}
                    </dd>
                    <dt className="text-[var(--text-muted)]">{t.skills.ownerLabel}</dt>
                    <dd className="break-all text-[var(--text-primary)]">
                      {detail.skill.ownerName || "-"}{" "}
                      <span className="font-mono text-[var(--text-muted)]">
                        ({detail.skill.ownerLoginId})
                      </span>
                    </dd>
                    <dt className="text-[var(--text-muted)]">{t.skills.policyLabel}</dt>
                    <dd className="text-[var(--text-primary)]">
                      {t.skills.policyValue(detail.skill.contributionPolicy)}
                    </dd>
                    <dt className="text-[var(--text-muted)]">{t.skills.statsLabel}</dt>
                    <dd className="tabular-nums text-[var(--text-primary)]">
                      {t.skills.statsValue(
                        detail.skill.stats.downloadCount,
                        detail.skill.stats.installerCount,
                        detail.skill.stats.recentInstallerCount,
                        detail.skill.stats.popularityRank
                      )}
                    </dd>
                  </dl>

                  {detail.skill.ownerStatus !== "ACTIVE" && (
                    <p className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
                      {t.skills.ownerInactiveWarning(
                        userStatusLabel(detail.skill.ownerStatus, false, lang)
                      )}
                    </p>
                  )}

                  {live && (
                    <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-[var(--border-soft)] pt-3">
                      <input
                        type="text"
                        aria-label={t.skills.newOwnerAria}
                        placeholder={t.skills.newOwnerPlaceholder}
                        value={ownerInput}
                        onChange={(e) => setOwnerInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" && !isImeComposing(e)) requestOwnerChange();
                        }}
                        className="min-w-[140px] flex-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                      />
                      <button
                        type="button"
                        disabled={!ownerInput.trim() || busy}
                        onClick={requestOwnerChange}
                        className={OUTLINE_BUTTON}
                      >
                        {t.skills.changeOwner}
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => choose({ kind: "delete", skill: detail.skill })}
                        className={DANGER_BUTTON}
                      >
                        {t.skills.deleteSkill}
                      </button>
                    </div>
                  )}

                  {!live && (
                    <p className="mt-3 text-[12px] text-[var(--text-muted)]">
                      {t.skills.deletedSkillNotice(formatDateTime(detail.skill.deletedAt, ""))}
                    </p>
                  )}
                </div>

                {detail.versions.map((v) => (
                  <article
                    key={v.id}
                    aria-label={t.skills.versionAria(v.id)}
                    className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="break-all font-mono text-[12.5px] font-semibold text-[var(--text-primary)]">
                            {v.versionNumber ? `${t.skills.versionNumber(v.versionNumber)} · ` : ""}
                            {v.id}
                          </h3>
                          <span className="text-[11.5px]">
                            <SkillVersionStatusInline status={v.status} lang={lang} />
                          </span>
                          {v.isContribution && (
                            <span className={WARN_CHIP}>{t.skills.contributionBadge}</span>
                          )}
                        </div>
                        <p className="tabular-nums mt-0.5 text-[11.5px] text-[var(--text-muted)]">
                          <Timestamp value={v.createdAt} />
                          {v.publishedByLoginId && (
                            <span> · {t.skills.versionPublisher(v.publishedByLoginId)}</span>
                          )}
                        </p>
                      </div>
                      {live && (v.status === "ACTIVE" || v.status === "BLOCKED") && (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() =>
                            choose({
                              kind: v.status === "BLOCKED" ? "unblock" : "block",
                              skill: detail.skill,
                              target: v,
                            })
                          }
                          className={v.status === "BLOCKED" ? OUTLINE_BUTTON : DANGER_BUTTON}
                        >
                          {v.status === "BLOCKED"
                            ? t.skills.unblockVersion
                            : t.skills.blockVersion}
                        </button>
                      )}
                    </div>

                    {live && v.status === "PENDING" && (
                      <p className="mt-2 text-[12px] text-[var(--text-muted)]">
                        {t.skills.pendingNotice}
                      </p>
                    )}

                    {v.autoRejection && (
                      <div className="mt-2.5 rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 text-[12px] text-[var(--status-danger)]">
                        <p>
                          {t.skills.autoRejectionTitle(
                            v.autoRejection.rulesVersion,
                            v.autoRejection.totalFindings
                          )}
                        </p>
                        <ul className="mt-1 space-y-0.5">
                          {v.autoRejection.findings.map((f) => (
                            <li key={`${f.path}:${f.line}:${f.ruleId}`} className="break-all">
                              {f.ruleName} · <span className="font-mono">{f.path}:{f.line}</span>
                            </li>
                          ))}
                        </ul>
                        {v.autoRejection.totalFindings > v.autoRejection.findings.length && (
                          <p className="mt-1">
                            {t.skills.autoRejectionMore(
                              v.autoRejection.totalFindings - v.autoRejection.findings.length
                            )}
                          </p>
                        )}
                      </div>
                    )}

                    {v.rejectionReason && !v.autoRejection && (
                      <p className="mt-2.5 whitespace-pre-wrap break-words rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 text-[12px] text-[var(--status-danger)]">
                        {t.skills.rejectionReasonPrefix(v.rejectionReason)}
                      </p>
                    )}

                    {v.blockReason && (
                      <p className="mt-2.5 rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 whitespace-pre-wrap text-[12px] text-[var(--status-danger)]">
                        {t.skills.blockReasonPrefix(v.blockReason)}
                      </p>
                    )}

                    <p className="mt-2 whitespace-pre-wrap text-[12.5px] text-[var(--text-primary)]">
                      {v.description}
                    </p>
                    {v.releaseNotes && (
                      <p className="mt-1 whitespace-pre-wrap text-[12px] text-[var(--text-secondary)]">
                        {v.releaseNotes}
                      </p>
                    )}

                    {v.skills.map((bundled) => (
                      <div
                        key={bundled.name}
                        className="mt-3 border-t border-[var(--border-soft)] pt-2.5"
                      >
                        <h4 className="font-mono text-[12px] font-semibold text-[var(--text-primary)]">
                          {bundled.name}
                        </h4>
                        <p className="mt-0.5 whitespace-pre-wrap text-[11.5px] text-[var(--text-muted)]">
                          {bundled.description}
                        </p>
                        <ul className="mt-2 divide-y divide-[var(--border-soft)] rounded-[var(--radius-sm)] border border-[var(--border-soft)] bg-[var(--surface-subtle)] px-2.5">
                          {bundled.files.map((f) => (
                            <li key={f.path} className="flex items-center gap-2 py-1.5 text-[12px]">
                              <span className="min-w-0 flex-1 break-all font-mono text-[var(--text-primary)]">
                                {f.path}
                              </span>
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
                              {live && (
                                <button
                                  type="button"
                                  onClick={() => void openFile(v.id, bundled.name, f.path)}
                                  aria-label={t.skills.viewFileAria(bundled.name, f.path)}
                                  className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                                >
                                  <Eye className="h-3 w-3" aria-hidden="true" />
                                  <span>{t.skills.viewFile}</span>
                                </button>
                              )}
                            </li>
                          ))}
                        </ul>
                      </div>
                    ))}

                    {file?.versionId === v.id && (
                      <PlaintextViewer file={file.data} lang={lang} onClose={closeFile} />
                    )}
                  </article>
                ))}

                <div>
                  <h3 className="mb-2 text-[12px] font-semibold text-[var(--text-primary)]">
                    {t.skills.skillSharesHeading}
                  </h3>
                  <ShareTable
                    shares={detail.shares}
                    variant="card"
                    lang={lang}
                    disabled={busy}
                    onRevoke={(share) => choose({ kind: "revokeShare", skill: detail.skill, share })}
                  />
                </div>

                <DecisionFlow
                  api={api}
                  targetType="skill"
                  targetId={detail.skill.id}
                  // A decision changes a version's status or deletes the skill.
                  reloadKey={`${detail.skill.deletedAt ?? ""}|${detail.versions
                    .map((v) => `${v.id}:${v.status}`)
                    .join(",")}`}
                  lang={lang}
                  onError={onError}
                />
              </div>
            )}
          </aside>
        }
      />

      {action && (
        <ActionConfirmModal
          {...modalCopy(action, t)}
          destructive={action.kind !== "unblock" && action.kind !== "owner"}
          requireReason={action.kind !== "unblock" && action.kind !== "owner"}
          requireReauth={action.kind === "delete"}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setAction(null)}
          onConfirm={handleConfirm}
        />
      )}
    </section>
  );
}
