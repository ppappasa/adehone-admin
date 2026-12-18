import { useCallback, useEffect, useRef, useState } from "react";
import { Package, UserRound, UsersRound } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type ApiApprovalAction,
  type ApiApprovalTargetType,
  type ApprovalHistoryDetailResponse,
  type ApprovalHistoryItemDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { approvalActionLabel, getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { MUTED_CHIP } from "./chips";
import { ActorName } from "./ActorName";
import { DecisionTimeline } from "./DecisionTimeline";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { PeriodFilter } from "./PeriodFilter";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";
import { InspectorPane } from "./InspectorPane";
import { ResizableSplit, WIDE_INSPECTOR_SIZE } from "./ResizableSplit";
import { SignupApplicationFacts } from "./SignupApplicationFacts";
import {
  ApprovalActionInline,
  SkillVersionStatusInline,
  UserStatusInline,
} from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface HistoryPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** Target types the signed-in roles may read. */
  targets: ApiApprovalTargetType[];
  /** Offered only to roles that may manage user accounts. */
  onOpenUser?: (userId: string) => void;
  /** Offered only to roles that may manage skills. */
  onOpenSkill?: (skillId: string) => void;
  /** Offered to open the group screen when inspecting group history. */
  onOpenGroup?: (groupId: string) => void;
  /** Present only for system administrators; the ID of the signed-in administrator. */
  deletableBy?: string;
  onError: (failure: Failure) => void;
}

const DECISIONS: Record<ApiApprovalTargetType, ApiApprovalAction[]> = {
  user: [
    "APPROVED",
    "REJECTED",
    "REVOKED",
    "REINSTATED",
    "DELETED",
    "DELETE_REQUEST_REJECTED",
    "SKILL_ACCESS_REVOKED",
    "SKILL_ACCESS_GRANTED",
    "AUTO_DEACTIVATED",
    "REACTIVATION_REJECTED",
    "DEVICE_RESET_APPROVED",
    "DEVICE_RESET_REJECTED",
    "PASSWORD_RECOVERY_APPROVED",
    "PASSWORD_RECOVERY_REJECTED",
    "LOGIN_ID_RECOVERY_APPROVED",
    "LOGIN_ID_RECOVERY_REJECTED",
  ],
  skill: [
    "APPROVED",
    "REJECTED",
    "BLOCKED",
    "UNBLOCKED",
    "DISABLED",
    "ENABLED",
    "DELETED",
    "DELETE_REQUEST_REJECTED",
  ],
  group: [
    "APPROVED",
    "REJECTED",
    "DISABLED",
    "ENABLED",
    "DELETED",
    "DELETE_REQUEST_REJECTED",
  ],
};
const ALL_DECISIONS: ApiApprovalAction[] = [
  "APPROVED",
  "REJECTED",
  "REVOKED",
  "REINSTATED",
  "BLOCKED",
  "UNBLOCKED",
  "DELETED",
  "DELETE_REQUEST_REJECTED",
  "SKILL_ACCESS_REVOKED",
  "SKILL_ACCESS_GRANTED",
  "AUTO_DEACTIVATED",
  "REACTIVATION_REJECTED",
  "DEVICE_RESET_APPROVED",
  "DEVICE_RESET_REJECTED",
  "PASSWORD_RECOVERY_APPROVED",
  "PASSWORD_RECOVERY_REJECTED",
  "LOGIN_ID_RECOVERY_APPROVED",
  "LOGIN_ID_RECOVERY_REJECTED",
  "DISABLED",
  "ENABLED",
];

/** Steps read from the audit log: shown in a flow, but not part of the decision history. */
const AUDIT_ONLY: ReadonlySet<ApiApprovalAction> = new Set<ApiApprovalAction>([
  "DEVICE_REGISTERED",
  "DEVICE_RELEASED",
  "DEVICE_RESET_DIRECT",
  "DEVICE_RESET_WITHDRAWN",
]);

/** The screen opens on the last 30 days, so a long history does not load all at once. */
const DEFAULT_PERIOD: Period = { kind: "30d" };


export function HistoryPanel({
  api,
  lang = "ko",
  targets,
  onOpenUser,
  onOpenSkill,
  onOpenGroup,
  deletableBy,
  onError,
}: HistoryPanelProps) {
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState<{
    targetType: ApiApprovalTargetType | "";
    action: ApiApprovalAction | "";
    q: string;
    period: Period;
  }>({ targetType: "", action: "", q: "", period: DEFAULT_PERIOD });
  const [items, setItems] = useState<ApprovalHistoryItemDto[]>([]);
  const pager = useCursorPager();
  const [selected, setSelected] = useState<ApprovalHistoryItemDto | null>(null);
  const [detail, setDetail] = useState<ApprovalHistoryDetailResponse | null>(null);
  // The target exactly as the administrator saw it when choosing to delete.
  const [deleting, setDeleting] = useState<ApprovalHistoryDetailResponse | null>(null);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Late responses for earlier filters or selections must not overwrite the current ones.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const t = getMessages(lang);

  /** Loads page `index`; a page emptied by deletion steps back to the one before. */
  const loadList = useCallback(
    async function loadPage(index = 0): Promise<void> {
      const seq = ++listSeq.current;
      // A preset counts from today at each load.
      const { from, to } = periodRange(filters.period);
      try {
        const fetchPage = (cursor: string | undefined) =>
          api.listApprovalHistory({
            targetType: filters.targetType || undefined,
            action: filters.action || undefined,
            q: filters.q || undefined,
            from: localDayBoundary(from, "start"),
            to: localDayBoundary(to, "end"),
            cursor,
          });
        const res = await fetchPage(await pager.cursorUpTo(index, fetchPage));
        if (seq !== listSeq.current) return;
        if (!pager.loaded(index, res)) return loadPage(index - 1);
        setItems(res.items);
      } catch (e) {
        if (seq !== listSeq.current) return;
        // New filters that fail to load must not leave rows that do not match them.
        if (index === 0) {
          setItems([]);
          pager.loaded(0, { items: [], total: 0 });
        }
        onError(describeFailure(e, t.history.loadFailed, lang));
      }
    },
    [api, filters, lang, onError, pager.cursorUpTo, pager.loaded, t.history.loadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  async function loadDetail(item: ApprovalHistoryItemDto) {
    const seq = ++detailSeq.current;
    try {
      const res = await api.getApprovalHistoryDetail(item.targetType, item.targetId);
      if (seq === detailSeq.current) setDetail(res);
    } catch (e) {
      if (seq !== detailSeq.current) return;
      // Nothing to show, so the detail closes rather than wait on screen.
      setSelected(null);
      setDetail(null);
      onError(describeFailure(e, t.history.detailLoadFailed, lang));
    }
  }

  function select(item: ApprovalHistoryItemDto) {
    setSelected(item);
    setDetail(null);
    void loadDetail(item);
  }

  function clearSelection() {
    detailSeq.current += 1;
    setSelected(null);
    setDetail(null);
  }

  const displayName = (target: ApprovalHistoryDetailResponse) =>
    (target.targetType === "user" ? target.user?.loginId : target.name) ??
    t.history.deletedAccount;

  function deleteDescription(target: ApprovalHistoryDetailResponse) {
    // The device steps come from the audit log, which is never deleted, so they are not counted.
    const deletable = target.entries.filter((e) => !AUDIT_ONLY.has(e.action));
    return `${deleteScope(target)} ${t.history.deleteCount(deletable.length)}`;
  }

  function deleteScope(target: ApprovalHistoryDetailResponse) {
    if (target.skill) {
      const approved = target.skill.versions.some(
        (v) => v.status === "ACTIVE" || v.status === "BLOCKED"
      );
      return approved
        ? t.history.deleteSkillHistoryDesc(displayName(target))
        : t.history.deleteSkillDesc(displayName(target));
    }
    if (target.targetDeleted) return t.history.deleteDeletedDesc;
    return target.user?.status === "REJECTED"
      ? t.history.deleteSignupDesc(displayName(target))
      : t.history.deleteHistoryDesc(displayName(target));
  }

  async function confirmDelete(payload: { reason: string; reauthPassword: string }) {
    if (!deleting) return;
    setBusy(true);
    setDeleteError(null);
    try {
      await api.reauth(payload.reauthPassword);
      await api.deleteApprovalHistory(deleting.targetType, deleting.targetId, {
        version: deleting.version,
        reason: payload.reason,
      });
      setDeleting(null);
      clearSelection();
      await loadList(pager.page);
    } catch (e) {
      // A conflict or a missing target means the screen is stale: reload before any retry.
      if (e instanceof ApiClientError && (e.status === 409 || e.status === 404)) {
        setDeleting(null);
        clearSelection();
        onError(describeFailure(e, t.history.deleteFailed(displayName(deleting)), lang));
        await loadList(pager.page);
      } else {
        setDeleteError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  function applyFilters(patch: Partial<typeof filters>) {
    setFilters((prev) => ({ ...prev, ...patch }));
  }

  function deleteBlocker(target: ApprovalHistoryDetailResponse): string | null {
    const pending =
      target.user?.status === "PENDING" ||
      target.skill?.versions.some((v) => v.status === "PENDING");
    if (pending) return t.history.deleteBlockedPending;
    if (target.targetType === "user" && target.targetId === deletableBy) {
      return t.history.deleteBlockedSelf;
    }
    return null;
  }

  const shownTarget = filters.targetType || (targets.length === 1 ? targets[0] : "");
  const actions = shownTarget ? DECISIONS[shownTarget] : ALL_DECISIONS;

  /** Users, skills or groups, with the icons of their menus, so mixed rows tell apart at a glance. */
  function kindCell(item: ApprovalHistoryItemDto) {
    const Icon =
      item.targetType === "skill"
        ? Package
        : item.targetType === "group"
          ? UsersRound
          : UserRound;
    const label =
      item.targetType === "skill"
        ? t.history.targetSkills
        : item.targetType === "group"
          ? t.history.targetGroups
          : t.history.targetUsers;
    return (
      <span className="inline-flex items-center gap-1.5 whitespace-nowrap text-[var(--text-secondary)]">
        <Icon className="h-3.5 w-3.5 shrink-0" strokeWidth={2.1} aria-hidden="true" />
        <span>{label}</span>
      </span>
    );
  }

  /** A user as `name(loginId)`, a skill or group by its name. */
  function targetCell(item: ApprovalHistoryItemDto) {
    if (item.targetType === "skill") {
      return (
        <span className="inline-flex items-center gap-2">
          <span className="font-mono text-[12px] text-[var(--text-primary)]">
            {item.targetName}
          </span>
          {item.groupName && <span className={MUTED_CHIP}>{item.groupName}</span>}
          {item.targetDeleted && <span className={MUTED_CHIP}>{t.skills.deletedBadge}</span>}
        </span>
      );
    }
    if (item.targetType === "group") {
      return (
        <span className="inline-flex items-center gap-2">
          <span className="font-medium text-[var(--text-primary)]">
            {item.targetName ?? item.targetId}
          </span>
          {item.targetDeleted && <span className={MUTED_CHIP}>{t.history.groupDeleted}</span>}
        </span>
      );
    }
    if (item.targetDeleted) {
      return <span className="text-[var(--text-muted)]">{t.history.deletedAccount}</span>;
    }
    // `name(loginId)`, like the actor; the login ID alone when there is no name.
    const loginId = item.targetLoginId ?? item.targetId;
    return (
      <span data-testid="history-target">
        {item.targetName && <span className="text-[var(--text-primary)]">{item.targetName}</span>}
        <span
          className={`font-mono text-[12px] ${
            item.targetName ? "text-[var(--text-secondary)]" : "text-[var(--text-primary)]"
          }`}
        >
          {item.targetName ? `(${loginId})` : loginId}
        </span>
      </span>
    );
  }

  /** The target's status and name, pinned above the scrolling detail. */
  function inspectorTitle(target: ApprovalHistoryDetailResponse, item: ApprovalHistoryItemDto) {
    const title = (text: string | null | undefined) => (
      <h2 className="mt-1.5 break-words text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
        {text}
      </h2>
    );
    if (target.skill) {
      const versionId = item.versionId ?? target.skill.versions[0]?.versionId;
      const version = target.skill.versions.find((v) => v.versionId === versionId);
      return (
        <div>
          {target.targetDeleted ? (
            <span className="font-medium text-[var(--text-muted)]">{t.history.skillDeleted}</span>
          ) : (
            version && <SkillVersionStatusInline status={version.status} lang={lang} />
          )}
          {title(target.name)}
        </div>
      );
    }
    if (target.targetType === "group") {
      return (
        <div>
          {target.targetDeleted && (
            <span className="font-medium text-[var(--text-muted)]">{t.history.groupDeleted}</span>
          )}
          {title(target.name ?? target.targetId)}
        </div>
      );
    }
    return (
      <div>
        {target.user && <UserStatusInline status={target.user.status} lang={lang} />}
        {title(target.targetDeleted ? t.history.deletedAccount : target.name)}
      </div>
    );
  }

  function inspectorFacts(target: ApprovalHistoryDetailResponse, item: ApprovalHistoryItemDto) {
    const facts =
      "grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-b border-[var(--border-default)] pb-3 text-[12px]";
    const label = "text-[var(--text-muted)]";
    const mono = "break-all font-mono text-[var(--text-primary)]";
    if (target.targetType === "group") {
      return (
        <dl className={facts}>
          <dt className={label}>{t.history.leaderLabel}</dt>
          <dd className={mono}>{target.group?.leaderLoginId ?? t.groups.leaderUnassignedText}</dd>
        </dl>
      );
    }
    if (target.skill) {
      const versionId = item.versionId ?? target.skill.versions[0]?.versionId;
      return (
        <dl className={facts}>
          <dt className={label}>{t.history.versionLabel}</dt>
          <dd className={mono}>{versionId ?? "-"}</dd>
          <dt className={label}>{t.history.publisherLabel}</dt>
          <dd className={mono}>{item.publisherLoginId ?? "-"}</dd>
          <dt className={label}>{t.skills.ownerLabel}</dt>
          <dd className={mono}>{target.skill.ownerLoginId ?? t.history.deletedAccount}</dd>
          <dt className={label}>{t.history.departmentLabel}</dt>
          <dd className="text-[var(--text-secondary)]">{target.skill.department ?? "-"}</dd>
        </dl>
      );
    }
    if (target.targetDeleted) return null;
    return (
      <dl className={facts}>
        <dt className={label}>{t.history.loginIdLabel}</dt>
        <dd className={mono}>{target.user?.loginId}</dd>
        <dt className={label}>{t.history.departmentLabel}</dt>
        <dd className="text-[var(--text-secondary)]">{target.user?.department ?? "-"}</dd>
      </dl>
    );
  }

  function openerFor(target: ApprovalHistoryDetailResponse) {
    const open =
      target.targetType === "skill"
        ? onOpenSkill
        : target.targetType === "group"
          ? onOpenGroup
          : onOpenUser;
    return open && !target.targetDeleted ? open : null;
  }

  /**
   * The flow lives in the user and skill detail panels. It stays here for whoever cannot open
   * that panel (auditors, deputies) and for deleted targets, which have no panel any more.
   */
  const flowShownHere = (target: ApprovalHistoryDetailResponse) => openerFor(target) === null;

  function selectedDecision(target: ApprovalHistoryDetailResponse, item: ApprovalHistoryItemDto) {
    const entry = target.entries.find((e) => e.id === item.id);
    const label = "text-[var(--text-muted)]";
    const aboutSignup =
      target.targetType === "user" && (item.action === "APPROVED" || item.action === "REJECTED");
    const application = entry?.application;
    const requestAction = application
      ? target.entries.find((e) => e.id === application.requestId)?.action
      : undefined;
    return (
      <section aria-label={t.history.selectedTitle} className="space-y-3">
        <div>
          <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
            {t.history.selectedTitle}
          </h3>
          <div className="mt-2">
            <ApprovalActionInline action={item.action} targetType={item.targetType} lang={lang} />
          </div>
          <dl className="mt-2 grid grid-cols-[72px_minmax(0,1fr)] gap-x-2 gap-y-1 text-[12px]">
            <dt className={label}>{t.history.timeLabel}</dt>
            <dd className="tabular-nums text-[var(--text-secondary)]">
              <Timestamp value={item.createdAt} />
            </dd>
            <dt className={label}>{t.history.actorLabel}</dt>
            <dd data-testid="history-actor" className="break-all text-[var(--text-primary)]">
              {/* `name(loginId)`, as in the flow. The system rejects on its own, so that step has no actor. */}
              <ActorName
                actorLoginId={item.actorLoginId}
                actorName={item.actorName}
                automatic={item.action === "AUTO_REJECTED"}
                lang={lang}
              />
            </dd>
            {item.versionId && (
              <>
                <dt className={label}>{t.history.versionLabel}</dt>
                <dd className="break-all font-mono text-[var(--text-primary)]">{item.versionId}</dd>
              </>
            )}
            {item.groupName && (
              <>
                <dt className={label}>{t.history.groupLabel}</dt>
                <dd className="break-words text-[var(--text-primary)]">{item.groupName}</dd>
              </>
            )}
            <dt className={label}>{t.history.reasonLabel}</dt>
            <dd className="whitespace-pre-wrap break-words text-[var(--text-primary)]">
              {item.reason ?? "-"}
            </dd>
          </dl>
        </div>
        {aboutSignup && (
          <div className="border-t border-[var(--border-default)] pt-3">
            <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
              {t.history.applicationTitle(
                approvalActionLabel(requestAction ?? "REQUESTED", lang, "user")
              )}
            </h3>
            <div className="mt-2">
              {application ? (
                <SignupApplicationFacts
                  application={application}
                  lang={lang}
                  revealContact={(requestId) =>
                    api.revealApplicationContact(target.targetId, requestId)
                  }
                  onError={onError}
                />
              ) : (
                <p className="text-[12px] text-[var(--text-muted)]">
                  {target.targetDeleted ? t.history.applicationWiped : t.history.applicationMissing}
                </p>
              )}
            </div>
          </div>
        )}
      </section>
    );
  }

  function openTarget(target: ApprovalHistoryDetailResponse) {
    const open = openerFor(target);
    if (!open) return null;
    return (
      <button
        type="button"
        onClick={() => open(target.targetId)}
        className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-medium"
      >
        {target.targetType === "skill"
          ? t.history.openSkill
          : target.targetType === "group"
            ? t.history.openGroup
            : t.history.openUser}
      </button>
    );
  }

  const targetLabel = (target: ApiApprovalTargetType | "") =>
    target === "user"
      ? t.history.targetUsers
      : target === "skill"
        ? t.history.targetSkills
        : target === "group"
          ? t.history.targetGroups
          : t.history.allActions;

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.history.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.history.subtitle}
          </p>
        </div>
      </div>

      <ListToolbar>
          {targets.length > 1 && (
            <FilterMenu
              label={t.history.targetFilterLabel}
              menuLabel={t.history.targetFilterAria}
              value={filters.targetType}
              options={(["", ...targets] as const).map((target) => ({
                value: target,
                label: targetLabel(target),
              }))}
              onChange={(target) => {
                // A decision that the chosen target type never has would empty the list.
                const keep =
                  !target || !filters.action || DECISIONS[target].includes(filters.action);
                applyFilters({ targetType: target, action: keep ? filters.action : "" });
              }}
            />
          )}
          <FilterMenu
            label={t.history.actionFilterLabel}
            menuLabel={t.history.actionFilterAria}
            value={filters.action}
            options={(["", ...actions] as const).map((action) => ({
              value: action,
              // With both targets listed, a deletion request reads as the skill's wording.
              label: action
                ? approvalActionLabel(action, lang, filters.targetType || "skill")
                : t.history.allActions,
              content: action ? (
                <ApprovalActionInline
                  action={action}
                  targetType={filters.targetType || "skill"}
                  lang={lang}
                />
              ) : undefined,
            }))}
            onChange={(action) => applyFilters({ action })}
          />
          <PeriodFilter
            label={t.history.periodFilterLabel}
            menuLabel={t.history.periodFilterAria}
            value={filters.period}
            initial={DEFAULT_PERIOD}
            onChange={(period) => applyFilters({ period })}
            lang={lang}
          />
          <ToolbarSearch
            value={search}
            onChange={setSearch}
            onSubmit={(q) => applyFilters({ q })}
            placeholder={t.history.searchPlaceholder}
            ariaLabel={t.history.searchAria}
            lang={lang}
          />
      </ListToolbar>

      <ResizableSplit
        open={selected !== null}
        onClose={clearSelection}
        closeLabel={t.common.closeDetail}
        storageKey="console:inspector-width"
        {...WIDE_INSPECTOR_SIZE}
        ariaLabel={t.history.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
              <table className="w-full border-collapse text-left text-[12.5px]">
                <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                  <tr className="h-[38px]">
                    <th className="px-4 py-2">{t.history.colKind}</th>
                    <th className="px-4 py-2">{t.history.colAction}</th>
                    <th className="px-4 py-2">{t.history.colTarget}</th>
                    <th className="px-4 py-2">{t.history.colTime}</th>
                  </tr>
                </thead>
                <tbody>
                  {items.length === 0 ? (
                    <tr>
                      <td
                        colSpan={4}
                        className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                      >
                        {t.history.empty}
                      </td>
                    </tr>
                  ) : (
                    items.map((item) => (
                      <tr
                        key={item.id}
                        onClick={() => select(item)}
                        aria-selected={selected?.id === item.id}
                        className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                          selected?.id === item.id
                            ? "ledger-row-selected"
                            : "hover:bg-[var(--surface-hover)]"
                        }`}
                      >
                        <td className="ledger-keep px-4 py-2.5 text-[12px]">{kindCell(item)}</td>
                        <td className="ledger-keep px-4 py-2.5">
                          <ApprovalActionInline
                            action={item.action}
                            targetType={item.targetType}
                            lang={lang}
                          />
                        </td>
                        <td className="whitespace-nowrap px-4 py-2.5">{targetCell(item)}</td>
                        <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                          <Timestamp value={item.createdAt} />
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
            <Pager
              pager={pager}
              onPage={(index) => void loadList(index)}
              onRefresh={() =>
                Promise.all([loadList(pager.page), selected ? loadDetail(selected) : undefined])
              }
              lang={lang}
            />
          </div>
        }
        right={
          !selected || !detail ? (
            <InspectorPane>
              <p className="text-[12.5px] text-[var(--text-muted)]">{t.common.processing}</p>
            </InspectorPane>
          ) : (
            <InspectorPane
              header={inspectorTitle(detail, selected)}
              footer={
                (openerFor(detail) || (deletableBy !== undefined && detail.targetType !== "group")) && (
                  <div className="flex flex-col gap-2">
                    {openTarget(detail)}
                    {deletableBy !== undefined && detail.targetType !== "group" && (
                      <div>
                        <button
                          type="button"
                          disabled={deleteBlocker(detail) !== null}
                          onClick={() => {
                            setDeleteError(null);
                            setDeleting(detail);
                          }}
                          className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
                        >
                          {t.history.deleteButton}
                        </button>
                        {deleteBlocker(detail) && (
                          <p className="mt-1.5 text-[11.5px] text-[var(--text-muted)]">
                            {deleteBlocker(detail)}
                          </p>
                        )}
                      </div>
                    )}
                  </div>
                )
              }
            >
              <div className="space-y-4">
                {inspectorFacts(detail, selected)}

                {selectedDecision(detail, selected)}

                {flowShownHere(detail) && (
                  <div className="border-t border-[var(--border-default)] pt-3">
                    <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                      {t.history.timelineTitle}
                    </div>
                    <div className="mt-2">
                      <DecisionTimeline
                        entries={detail.entries}
                        profileChanges={detail.profileChanges}
                        currentId={selected.id}
                        targetType={detail.targetType}
                        lang={lang}
                        revealContact={
                          detail.targetType === "user"
                            ? (requestId) =>
                                api.revealApplicationContact(detail.targetId, requestId)
                            : undefined
                        }
                        onError={onError}
                      />
                    </div>
                  </div>
                )}
              </div>
            </InspectorPane>
          )
        }
      />

      {deleting && (
        <ActionConfirmModal
          title={t.history.deleteTitle}
          description={deleteDescription(deleting)}
          confirmLabel={t.history.deleteConfirm}
          destructive
          requireReason
          requireReauth
          submitting={busy}
          errorMessage={deleteError}
          lang={lang}
          onCancel={() => setDeleting(null)}
          onConfirm={confirmDelete}
        />
      )}
    </section>
  );
}
