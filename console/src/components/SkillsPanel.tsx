import { useCallback, useEffect, useRef, useState } from "react";
import { Clock, Eye, OctagonAlert, Terminal } from "lucide-react";
import type {
  AdminApiClient,
  AdminSkillDetailResponse,
  AdminSkillFileContentResponse,
  AdminSkillSummaryDto,
  AdminSkillVersionDto,
  AdminSkillCountsResponse,
  ApiSkillScope,
  GroupSummaryDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, isConflict, type Failure } from "../lib/admin-errors";
import { formatDateTime } from "../lib/datetime";
import {
  getMessages,
  userStatusLabel,
  type ConsoleLanguage,
  type ConsoleMessages,
} from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { MUTED_CHIP, OK_CHIP, OUTLINE_CHIP, WARN_CHIP } from "./chips";
import { DecisionFlow } from "./DecisionFlow";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";
import { PlaintextViewer } from "./PlaintextViewer";
import { InspectorPane } from "./InspectorPane";
import { ResizableSplit, WIDE_INSPECTOR_SIZE } from "./ResizableSplit";
import { ConditionalStatusBanner, HeaderSummaryPill } from "./SummaryHeaderStrip";
import { SkillBundleIcon, SkillVersionStatusInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface SkillsPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** A skill to show on arrival, for links from other screens. */
  initialSkillId?: string;
  /** True for `SYSTEM_ADMIN` / `SKILL_ADMIN`; false for group leaders (scope-only view). */
  canManageAll?: boolean;
  /** Groups led by the signed-in user, for leader-scoped deployment toggles. */
  leaderGroups?: readonly { id: string; name: string }[];
  onError: (failure: Failure) => void;
}

// Each action keeps the row version the admin was looking at when they chose it.
type SkillAction =
  | { kind: "block" | "unblock"; skill: AdminSkillSummaryDto; target: AdminSkillVersionDto }
  | { kind: "owner"; skill: AdminSkillSummaryDto; ownerLoginId: string }
  | { kind: "delete"; skill: AdminSkillSummaryDto }
  | { kind: "disable" | "enable"; skill: AdminSkillSummaryDto };

const OUTLINE_BUTTON =
  "btn-outline rounded-[var(--radius-sm)] px-2.5 py-1 text-[12px] font-medium disabled:opacity-40";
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
    case "disable":
      return {
        title: t.skills.modalDisableTitle,
        description: t.skills.modalDisableDesc(name),
        confirmLabel: t.skills.modalDisableConfirm,
      };
    case "enable":
      return {
        title: t.skills.modalEnableTitle,
        description: t.skills.modalEnableDesc(name),
        confirmLabel: t.skills.modalEnableConfirm,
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
    case "disable":
      return t.skills.disableFailed(name);
    case "enable":
      return t.skills.enableFailed(name);
  }
}

export function SkillsPanel({
  api,
  lang = "ko",
  initialSkillId,
  canManageAll = true,
  leaderGroups = [],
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
  // Scope editor state (global skill admin or group leader)
  const [editingScope, setEditingScope] = useState(false);
  const [scopeVisibility, setScopeVisibility] = useState<ApiSkillScope>("org");
  const [scopeGroupIds, setScopeGroupIds] = useState<Set<string>>(new Set());
  const [availableGroups, setAvailableGroups] = useState<GroupSummaryDto[]>([]);
  const [scopeBusy, setScopeBusy] = useState(false);
  const [scopeError, setScopeError] = useState<string | null>(null);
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
        // The list and the summary hold skills that have had an approved version (ADR-0039), whatever the filters and page.
        const fetchPage = (cursor: string | undefined) =>
          api.listSkills({
            q: filters.q || undefined,
            status: filters.status || undefined,
            managed: true,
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
    setEditingScope(false);
    setScopeError(null);
    void loadDetail(skillId);
  }

  async function startScopeEdit() {
    if (!detail) return;
    setScopeError(null);
    const vis: ApiSkillScope = detail.skill.visibility === "groups" ? "groups" : "org";
    setScopeVisibility(vis);
    setScopeGroupIds(new Set((detail.skill.allowedGroups ?? []).map((g) => g.id)));
    setEditingScope(true);
    try {
      const res = await api.listGroups({ view: "all" });
      setAvailableGroups(res.items);
    } catch (e) {
      onError(describeFailure(e, t.skills.scopeGroupsLoadFailed, lang));
    }
  }

  async function saveGlobalScope() {
    if (!detail || scopeBusy) return;
    if (scopeVisibility === "groups" && scopeGroupIds.size === 0) {
      setScopeError(t.skills.scopeEmptyGroupsError);
      return;
    }
    setScopeBusy(true);
    setScopeError(null);
    try {
      const updated = await api.updateSkillScope(detail.skill.id, {
        version: detail.skill.version,
        visibility: scopeVisibility,
        ...(scopeVisibility === "groups" ? { groupIds: [...scopeGroupIds] } : {}),
      });
      setDetail(updated);
      setEditingScope(false);
      await loadList(pager.page);
    } catch (e) {
      if (isConflict(e)) {
        setEditingScope(false);
        onError(describeFailure(e, t.skills.scopeUpdateFailed(detail.skill.name), lang));
        await Promise.all([loadList(pager.page), loadDetail(detail.skill.id)]);
      } else {
        setScopeError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setScopeBusy(false);
    }
  }

  async function toggleLeaderGroupScope(groupId: string, include: boolean) {
    if (!detail || scopeBusy) return;
    setScopeBusy(true);
    setScopeError(null);
    try {
      const updated = await api.updateSkillScope(detail.skill.id, {
        version: detail.skill.version,
        ...(include ? { addGroupId: groupId } : { removeGroupId: groupId }),
      });
      setDetail(updated);
      await loadList(pager.page);
    } catch (e) {
      onError(describeFailure(e, t.skills.scopeUpdateFailed(detail.skill.name), lang));
      if (isConflict(e)) {
        await Promise.all([loadList(pager.page), loadDetail(detail.skill.id)]);
      }
    } finally {
      setScopeBusy(false);
    }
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
      case "disable":
      case "enable":
        await api.setSkillDisabled(
          id,
          current.kind === "disable",
          current.skill.version,
          reason
        );
        await loadDetail(id);
        return;
      case "delete":
        await api.reauth(reauthPassword);
        await api.deleteSkill(id, current.skill.version, reason);
        closeFile();
        detailSeq.current += 1;
        setSelectedId(null);
        setDetail(null);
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

  // A skill that was not removed; an inactive one can still be managed, but takes no approvals.
  const live = detail !== null && detail.skill.status !== "DELETED";
  const disabled = detail?.skill.status === "DISABLED";
  const totalSkillCount = counts ? counts.total + (counts.deleted ?? 0) : undefined;
  const activeSkillCount = counts ? Math.max(0, counts.total - (counts.disabled ?? 0)) : undefined;

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.skills.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.skills.subtitle}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2.5">
          <HeaderSummaryPill
            testId="skill-summary"
            items={[
              {
                label: t.skills.summaryTotalLabel,
                value: totalSkillCount !== undefined ? t.skills.summaryTotalCount(totalSkillCount) : "-",
              },
              {
                label: t.skills.summaryActive,
                value: activeSkillCount !== undefined ? activeSkillCount : "-",
                tone: "ok",
              },
              {
                label: t.skills.summaryInactive,
                value: counts ? (counts.disabled ?? 0) : "-",
                tone: "muted",
              },
              {
                label: t.skills.summaryDeleted,
                value: counts ? (counts.deleted ?? 0) : "-",
                tone: counts && (counts.deleted ?? 0) > 0 ? "danger" : "muted",
              },
            ]}
          />
        </div>
      </div>

      {counts && counts.blockedVersions > 0 && (
        <ConditionalStatusBanner
          testId="skill-blocked-banner"
          tone="danger"
          badge={t.skills.blockedBannerBadge(counts.blockedVersions)}
          message={t.skills.blockedBannerHelp}
        />
      )}

      <ListToolbar>
        <FilterMenu
          label={t.skills.statusFilterLabel}
          menuLabel={t.skills.statusFilterAria}
          value={filters.status}
          options={[
            { value: "ACTIVE", label: t.skills.filterActive },
            { value: "DISABLED", label: t.skills.filterDisabled },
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
        storageKey="console:skills-inspector-width"
        {...WIDE_INSPECTOR_SIZE}
        ariaLabel={t.skills.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                  <tr className="h-[38px]">
                    <th className="w-[36%] px-4 py-2">{t.skills.colName}</th>
                    <th className="w-[30%] px-4 py-2">{t.skills.colOwner}</th>
                    <th className="w-[34%] px-4 py-2">{t.skills.colVersion}</th>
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
                            {s.status === "DISABLED" && (
                              <span className={WARN_CHIP}>{t.skills.disabledBadge}</span>
                            )}
                            {s.status === "ACTIVE" && s.approvedVersionCount === 0 && (
                              <span className={MUTED_CHIP}>{t.skills.unapprovedChip}</span>
                            )}
                            {s.visibility === "groups" && (
                              <span className={`${OUTLINE_CHIP} shrink-0`}>
                                {s.allowedGroups && s.allowedGroups.length > 0
                                  ? s.allowedGroups.map((g) => g.name).join(", ")
                                  : t.skills.scopeNoneDeployed}
                              </span>
                            )}
                          </div>
                        </td>
                        <td className="px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                          {/* `이름 (아이디)`; the login ID alone when there is no name. */}
                          {s.ownerName ? (
                            <>
                              <span className="text-[var(--text-primary)]">{s.ownerName}</span>{" "}
                              <span className="font-mono text-[var(--text-muted)]">({s.ownerLoginId})</span>
                            </>
                          ) : (
                            <span className="font-mono">{s.ownerLoginId}</span>
                          )}
                        </td>
                        <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-primary)]">
                          <span className="inline-flex items-center gap-2">
                            <span>{s.versionCount}</span>
                            {s.blockedVersionCount > 0 && (
                              <span className={`${OUTLINE_CHIP} ledger-badge`}>
                                <OctagonAlert className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                <span>{t.skills.blockedBadge(s.blockedVersionCount)}</span>
                              </span>
                            )}
                            {s.pendingVersionCount > 0 && (
                              <span
                                className={`${OUTLINE_CHIP} ledger-badge`}
                                title={t.skills.pendingChipTip(s.pendingVersionCount)}
                              >
                                <Clock className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                <span>{t.skills.pendingChip(s.pendingVersionCount)}</span>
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
              onRefresh={() =>
                Promise.all([loadList(pager.page), detail ? loadDetail(detail.skill.id) : undefined])
              }
              lang={lang}
            />
          </div>
        }
        right={
          !detail ? (
            <InspectorPane>
              <p className="text-[12.5px] text-[var(--text-muted)]">{t.common.processing}</p>
            </InspectorPane>
          ) : (
            <InspectorPane
              header={
                <div className="flex items-center gap-2">
                  <SkillBundleIcon
                    status={detail.skill.status}
                    blockedVersionCount={detail.skill.blockedVersionCount}
                  />
                  <h2 className="break-all font-mono text-[15px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                    {detail.skill.name}
                  </h2>
                </div>
              }
              footer={
                live && canManageAll && (
                  <div className="flex flex-wrap items-center gap-2">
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
                      onClick={() =>
                        choose({ kind: disabled ? "enable" : "disable", skill: detail.skill })
                      }
                      className={disabled ? OUTLINE_BUTTON : DANGER_BUTTON}
                    >
                      {disabled ? t.skills.enableSkill : t.skills.disableSkill}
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
                )
              }
            >
              <div className="space-y-4">
                <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4">
                  <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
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
                    <dt className="text-[var(--text-muted)]">{t.skills.scopeLabel}</dt>
                    <dd className="text-[var(--text-primary)]">
                      {detail.skill.visibility === "groups" ? (
                        detail.skill.allowedGroups && detail.skill.allowedGroups.length > 0 ? (
                          <span className="inline-flex flex-wrap gap-1">
                            {detail.skill.allowedGroups.map((g) => (
                              <span key={g.id} className={OUTLINE_CHIP}>
                                {g.name}
                              </span>
                            ))}
                          </span>
                        ) : (
                          <span className={WARN_CHIP}>{t.skills.scopeNoneDeployed}</span>
                        )
                      ) : (
                        <span className={OK_CHIP}>{t.skills.scopeOrg}</span>
                      )}
                    </dd>
                  </dl>

                  {live && canManageAll && !editingScope && (
                    <div className="mt-3 border-t border-[var(--border-soft)] pt-2.5">
                      <button
                        type="button"
                        disabled={busy || scopeBusy}
                        onClick={() => void startScopeEdit()}
                        className={OUTLINE_BUTTON}
                      >
                        {t.skills.scopeEdit}
                      </button>
                    </div>
                  )}

                  {live && canManageAll && editingScope && (
                    <div className="mt-3 space-y-2.5 border-t border-[var(--border-soft)] pt-3 text-[12px]">
                      <div className="flex items-center gap-4">
                        <label className="flex items-center gap-1.5 text-[var(--text-primary)]">
                          <input
                            type="radio"
                            name="skill-scope-visibility"
                            checked={scopeVisibility === "org"}
                            onChange={() => {
                              setScopeVisibility("org");
                              setScopeError(null);
                            }}
                          />
                          <span>{t.skills.scopeOrg}</span>
                        </label>
                        <label className="flex items-center gap-1.5 text-[var(--text-primary)]">
                          <input
                            type="radio"
                            name="skill-scope-visibility"
                            checked={scopeVisibility === "groups"}
                            onChange={() => {
                              setScopeVisibility("groups");
                              setScopeError(null);
                            }}
                          />
                          <span>{t.skills.scopeGroups}</span>
                        </label>
                      </div>
                      {scopeVisibility === "groups" && (
                        <div className="max-h-40 space-y-1 overflow-y-auto rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-subtle)] p-2">
                          {availableGroups.map((grp) => (
                            <label
                              key={grp.id}
                              className="flex items-center gap-2 text-[12px] text-[var(--text-primary)]"
                            >
                              <input
                                type="checkbox"
                                checked={scopeGroupIds.has(grp.id)}
                                onChange={(e) => {
                                  const next = new Set(scopeGroupIds);
                                  if (e.target.checked) next.add(grp.id);
                                  else next.delete(grp.id);
                                  setScopeGroupIds(next);
                                  setScopeError(null);
                                }}
                              />
                              <span>{grp.name}</span>
                            </label>
                          ))}
                        </div>
                      )}
                      {scopeError && (
                        <p role="alert" className="text-[11.5px] text-[var(--status-danger)]">
                          {scopeError}
                        </p>
                      )}
                      <div className="flex justify-end gap-1.5">
                        <button
                          type="button"
                          disabled={scopeBusy}
                          onClick={() => setEditingScope(false)}
                          className="rounded-[var(--radius-sm)] px-2.5 py-1 text-[11.5px] text-[var(--text-muted)] hover:bg-[var(--surface-hover)]"
                        >
                          {t.skills.scopeCancel}
                        </button>
                        <BusyButton
                          busy={scopeBusy}
                          busyText={t.common.processing}
                          disabled={scopeBusy}
                          onClick={() => void saveGlobalScope()}
                          className="btn-outline rounded-[var(--radius-sm)] px-3 py-1 text-[11.5px] font-semibold disabled:opacity-40"
                        >
                          {t.skills.scopeSave}
                        </BusyButton>
                      </div>
                    </div>
                  )}

                  {live && !canManageAll && detail.skill.visibility === "groups" && leaderGroups.length > 0 && (
                    <div className="mt-3 flex flex-wrap gap-1.5 border-t border-[var(--border-soft)] pt-2.5">
                      {leaderGroups.map((lg) => {
                        const included = (detail.skill.allowedGroups ?? []).some(
                          (ag) => ag.id === lg.id
                        );
                        return (
                          <BusyButton
                            key={lg.id}
                            busy={scopeBusy}
                            busyText={t.common.processing}
                            disabled={scopeBusy}
                            onClick={() => void toggleLeaderGroupScope(lg.id, !included)}
                            className={included ? DANGER_BUTTON : OUTLINE_BUTTON}
                          >
                            {included
                              ? t.skills.scopeLeaderExclude(lg.name)
                              : t.skills.scopeLeaderInclude(lg.name)}
                          </BusyButton>
                        );
                      })}
                    </div>
                  )}

                  {detail.skill.ownerStatus !== "ACTIVE" && (
                    <p className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
                      {t.skills.ownerInactiveWarning(
                        userStatusLabel(detail.skill.ownerStatus, false, lang)
                      )}
                    </p>
                  )}

                  {disabled && (
                    <p
                      role="note"
                      className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-2.5 py-2 text-[12px] text-[var(--text-primary)]"
                    >
                      {t.skills.disabledNotice}
                    </p>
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
                            <span className={MUTED_CHIP}>{t.skills.contributionBadge}</span>
                          )}
                        </div>
                        <p className="tabular-nums mt-0.5 text-[11.5px] text-[var(--text-muted)]">
                          <Timestamp value={v.createdAt} />
                          {v.publishedByLoginId && (
                            <span> · {t.skills.versionPublisher(v.publishedByLoginId)}</span>
                          )}
                        </p>
                      </div>
                      {live && canManageAll && (v.status === "ACTIVE" || v.status === "BLOCKED") && (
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
                                  className="btn-outline inline-flex items-center gap-1 rounded-[var(--radius-sm)] px-2 py-0.5 text-[11px] font-medium"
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
            </InspectorPane>
          )
        }
      />

      {action && (
        <ActionConfirmModal
          {...modalCopy(action, t)}
          destructive={
            action.kind !== "unblock" && action.kind !== "owner" && action.kind !== "enable"
          }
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
