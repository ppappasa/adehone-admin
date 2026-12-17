import { createPortal } from "react-dom";
import { useCallback, useEffect, useRef, useState } from "react";
import { Crown, Plus, Trash2, UserPlus, X } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type GroupCandidateDto,
  type GroupDetailResponse,
  type GroupRequestDto,
  type GroupSummaryCountsResponse,
  type GroupSummaryDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, isConflict, type Failure } from "../lib/admin-errors";
import { countLabel, getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { CandidateSearchInput } from "./CandidateSearchInput";
import { DANGER_CHIP, MUTED_CHIP, OK_CHIP, OUTLINE_CHIP, WARN_CHIP } from "./chips";
import { DecisionFlow } from "./DecisionFlow";
import { FilterMenu } from "./FilterMenu";
import { InspectorPane } from "./InspectorPane";
import { Pager, useCursorPager } from "./Pager";
import { ResizableSplit, WIDE_INSPECTOR_SIZE } from "./ResizableSplit";
import { ConditionalStatusBanner, HeaderSummaryPill } from "./SummaryHeaderStrip";
import { Timestamp } from "./Timestamp";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";

export interface GroupsPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** `SYSTEM_ADMIN` or `USER_ADMIN` can directly create/delete groups and assign initial leaders. */
  isGroupAdmin: boolean;
  /** Whether the signed-in user currently leads at least one group. */
  isGroupLeader: boolean;
  /** True for `SYSTEM_ADMIN` / `USER_ADMIN` / `AUDITOR` (may inspect any group's decision flow). */
  canReadGroupFlow?: boolean;
  /** True for `SYSTEM_ADMIN` / `SKILL_ADMIN` (may open any deployed skill from any group). */
  canManageSkills?: boolean;
  /** Optional group ID to open immediately (e.g. from decision history). */
  initialGroupId?: string;
  /** Navigate to the Users tab with the clicked member opened. */
  onOpenUser?: (userId: string) => void;
  /** Navigate to the Skills tab with the clicked deployed skill opened. */
  onOpenSkill?: (skillId: string) => void;
  /** Called after group/leader/request mutations so sidebar counts & `me.leaderGroups` stay fresh. */
  onChanged?: () => void;
  onError: (failure: Failure) => void;
}

type ViewFilter = "all" | "mine" | "leading" | "requests";
type LeaderFilter = "" | "true" | "false";
type StatusFilter = "" | "active" | "disabled" | "deleted";

type GroupFormModal =
  | { kind: "create" }
  | { kind: "request" }
  | { kind: "edit"; group: GroupSummaryDto };

type ConfirmAction =
  | { kind: "delete"; group: GroupSummaryDto }
  | { kind: "request-delete"; group: GroupSummaryDto }
  | { kind: "disable" | "enable"; group: GroupSummaryDto };

const INPUT_CLASS =
  "mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none";

/**
 * 운영 > 그룹 (Proposal A: standard ledger + inline `InspectorPane`).
 * Visible to every signed-in `ACTIVE` user; available actions follow `isGroupAdmin` and `group.isLeader`.
 */
export function GroupsPanel({
  api,
  lang = "ko",
  isGroupAdmin,
  isGroupLeader,
  canReadGroupFlow,
  canManageSkills = false,
  initialGroupId,
  onOpenUser,
  onOpenSkill,
  onChanged,
  onError,
}: GroupsPanelProps) {
  const t = getMessages(lang);
  const g = t.groups;

  const [view, setView] = useState<ViewFilter>(isGroupAdmin ? "all" : "mine");
  const [leaderFilter, setLeaderFilter] = useState<LeaderFilter>("");
  const [statusFilter, setStatusFilter] = useState<StatusFilter>("");
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");

  const [groups, setGroups] = useState<GroupSummaryDto[]>([]);
  const [requests, setRequests] = useState<GroupRequestDto[]>([]);
  const [summary, setSummary] = useState<GroupSummaryCountsResponse | null>(null);
  const pager = useCursorPager();
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<GroupDetailResponse | null>(null);

  // Inline leader / member editing state inside the inspector
  const [editingLeader, setEditingLeader] = useState(false);
  const [leaderCandidate, setLeaderCandidate] = useState<GroupCandidateDto | null>(null);
  const [memberCandidate, setMemberCandidate] = useState<GroupCandidateDto | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  // Form modal (create / request create / edit)
  const [formModal, setFormModal] = useState<GroupFormModal | null>(null);
  const [formName, setFormName] = useState("");
  const [formDesc, setFormDesc] = useState("");
  const [formReason, setFormReason] = useState("");
  const [formRequestLeader, setFormRequestLeader] = useState(true);
  const [formInitialLeader, setFormInitialLeader] = useState<GroupCandidateDto | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [formBusy, setFormBusy] = useState(false);

  // Destructive confirm modal (delete / request delete)
  const [confirmAction, setConfirmAction] = useState<ConfirmAction | null>(null);
  const [confirmError, setConfirmError] = useState<string | null>(null);
  const [confirmBusy, setConfirmBusy] = useState(false);

  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const summarySeq = useRef(0);

  const loadSummary = useCallback(async () => {
    const seq = ++summarySeq.current;
    try {
      const res = await api.getGroupSummary();
      if (seq === summarySeq.current) {
        setSummary(res);
      }
    } catch (e) {
      if (seq === summarySeq.current) {
        onError(describeFailure(e, g.summaryLoadFailed, lang));
      }
    }
  }, [api, lang, onError, g.summaryLoadFailed]);

  useEffect(() => {
    void loadSummary();
  }, [loadSummary]);

  const loadList = useCallback(
    async function loadPage(index = 0): Promise<void> {
      const seq = ++listSeq.current;
      try {
        if (view === "requests") {
          const fetchPage = (cursor: string | undefined) =>
            api.listGroupRequests({
              mine: true,
              q: query || undefined,
              cursor,
            });
          const res = await fetchPage(await pager.cursorUpTo(index, fetchPage));
          if (seq !== listSeq.current) return;
          if (!pager.loaded(index, res)) return loadPage(index - 1);
          setRequests(res.items);
          return;
        }
        const viewParam: "all" | "led" | "member" =
          view === "leading" ? "led" : view === "mine" ? "member" : "all";
        const leaderParam =
          leaderFilter === "true"
            ? "assigned"
            : leaderFilter === "false"
              ? "unassigned"
              : undefined;
        const fetchPage = (cursor: string | undefined) =>
          api.listGroups({
            q: query || undefined,
            view: viewParam,
            leader: leaderParam,
            status: statusFilter || undefined,
            cursor,
          });
        const res = await fetchPage(await pager.cursorUpTo(index, fetchPage));
        if (seq !== listSeq.current) return;
        if (!pager.loaded(index, res)) return loadPage(index - 1);
        setGroups(res.items);
      } catch (e) {
        if (seq === listSeq.current) {
          onError(
            describeFailure(e, view === "requests" ? g.requestsLoadFailed : g.loadFailed, lang)
          );
        }
      }
    },
    [api, view, leaderFilter, statusFilter, query, lang, onError, pager.cursorUpTo, pager.loaded, g.loadFailed, g.requestsLoadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  const loadDetail = useCallback(
    async (groupId: string, groupName?: string) => {
      const seq = ++detailSeq.current;
      try {
        const res = await api.getGroupDetail(groupId);
        if (seq === detailSeq.current) {
          setDetail(res);
          setEditingLeader(false);
          setLeaderCandidate(null);
          setMemberCandidate(null);
        }
      } catch (e) {
        if (seq !== detailSeq.current) return;
        setSelectedId(null);
        setDetail(null);
        onError(describeFailure(e, g.detailLoadFailed(groupName ?? groupId), lang));
      }
    },
    [api, lang, onError, g.detailLoadFailed]
  );

  useEffect(() => {
    if (initialGroupId) {
      setSelectedId(initialGroupId);
      void loadDetail(initialGroupId);
    }
  }, [initialGroupId, loadDetail]);

  function selectGroup(group: GroupSummaryDto) {
    setSelectedId(group.id);
    setDetail(null);
    setEditingLeader(false);
    setLeaderCandidate(null);
    setMemberCandidate(null);
    void loadDetail(group.id, group.name);
  }

  function closeInspector() {
    detailSeq.current += 1;
    setSelectedId(null);
    setDetail(null);
    setEditingLeader(false);
    setLeaderCandidate(null);
    setMemberCandidate(null);
  }

  function openFormModal(next: GroupFormModal) {
    setFormError(null);
    if (next.kind === "edit") {
      setFormName(next.group.name);
      setFormDesc(next.group.description ?? "");
      setFormReason("");
      setFormInitialLeader(null);
    } else {
      setFormName("");
      setFormDesc("");
      setFormReason("");
      setFormRequestLeader(true);
      setFormInitialLeader(null);
    }
    setFormModal(next);
  }

  async function submitFormModal() {
    if (!formModal || formBusy) return;
    const name = formName.trim();
    const description = formDesc.trim();
    if (!name) return;
    if (formModal.kind === "request" && !formReason.trim()) return;

    setFormBusy(true);
    setFormError(null);
    try {
      if (formModal.kind === "create") {
        const created = await api.createGroup({
          name,
          description: description || undefined,
          leaderUserId: formInitialLeader?.id ?? undefined,
        });
        setFormModal(null);
        setSelectedId(created.group.id);
        setDetail(created);
        onChanged?.();
        await Promise.all([loadList(pager.page), loadSummary()]);
      } else if (formModal.kind === "request") {
        await api.createGroupRequest({
          name,
          description: description || undefined,
          reason: formReason.trim(),
          requestLeader: formRequestLeader,
        });
        setFormModal(null);
        onChanged?.();
        setView("requests");
        await Promise.all([loadList(0), loadSummary()]);
      } else {
        const updated = await api.updateGroup(formModal.group.id, {
          name,
          description,
          version: formModal.group.version,
        });
        setFormModal(null);
        setDetail(updated);
        onChanged?.();
        await Promise.all([loadList(pager.page), loadSummary()]);
      }
    } catch (e) {
      if (formModal.kind === "edit" && isConflict(e)) {
        setFormModal(null);
        onError(describeFailure(e, g.updateFailed(formModal.group.name), lang));
        await Promise.all([
          loadList(pager.page),
          loadDetail(formModal.group.id, formModal.group.name),
          loadSummary(),
        ]);
      } else {
        setFormError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setFormBusy(false);
    }
  }

  async function saveLeader(targetUserId: string) {
    if (!detail || busyKey) return;
    setBusyKey(`leader:${targetUserId}`);
    try {
      const updated = await api.updateGroupLeader(detail.group.id, {
        userId: targetUserId,
        version: detail.group.version,
      });
      setDetail(updated);
      setEditingLeader(false);
      setLeaderCandidate(null);
      onChanged?.();
      await Promise.all([loadList(pager.page), loadSummary()]);
    } catch (e) {
      onError(describeFailure(e, g.leaderUpdateFailed(detail.group.name), lang));
      if (isConflict(e)) {
        await Promise.all([
          loadList(pager.page),
          loadDetail(detail.group.id, detail.group.name),
          loadSummary(),
        ]);
      }
    } finally {
      setBusyKey(null);
    }
  }

  async function addMember() {
    if (!detail || !memberCandidate || busyKey) return;
    setBusyKey("add-member");
    try {
      const updated = await api.addGroupMember(detail.group.id, memberCandidate.id);
      setDetail(updated);
      setMemberCandidate(null);
      onChanged?.();
      await Promise.all([loadList(pager.page), loadSummary()]);
    } catch (e) {
      onError(describeFailure(e, g.memberAddFailed, lang));
    } finally {
      setBusyKey(null);
    }
  }

  async function removeMember(userId: string, loginId: string) {
    if (!detail || busyKey) return;
    setBusyKey(`remove:${userId}`);
    try {
      const updated = await api.removeGroupMember(detail.group.id, userId);
      setDetail(updated);
      onChanged?.();
      await Promise.all([loadList(pager.page), loadSummary()]);
    } catch (e) {
      onError(describeFailure(e, g.memberRemoveFailed(loginId), lang));
    } finally {
      setBusyKey(null);
    }
  }

  async function withdrawRequest(req: GroupRequestDto) {
    if (busyKey) return;
    setBusyKey(`withdraw:${req.id}`);
    try {
      await api.withdrawGroupRequest(req.id);
      onChanged?.();
      await Promise.all([loadList(pager.page), loadSummary()]);
    } catch (e) {
      onError(describeFailure(e, g.requestWithdrawFailed, lang));
      if (e instanceof ApiClientError && (e.status === 409 || e.status === 404)) {
        await Promise.all([loadList(pager.page), loadSummary()]);
      }
    } finally {
      setBusyKey(null);
    }
  }

  async function handleConfirmDestructive(payload: { reason: string; reauthPassword: string }) {
    if (!confirmAction || confirmBusy) return;
    setConfirmBusy(true);
    setConfirmError(null);
    try {
      if (confirmAction.kind === "delete") {
        await api.reauth(payload.reauthPassword);
        await api.deleteGroup(confirmAction.group.id, {
          version: confirmAction.group.version,
          reason: payload.reason,
        });
        setConfirmAction(null);
        closeInspector();
        onChanged?.();
        await Promise.all([loadList(pager.page), loadSummary()]);
      } else if (confirmAction.kind === "disable" || confirmAction.kind === "enable") {
        const updated = await api.setGroupDisabled(
          confirmAction.group.id,
          confirmAction.kind === "disable",
          confirmAction.group.version,
          payload.reason
        );
        setConfirmAction(null);
        setDetail(updated);
        onChanged?.();
        await Promise.all([loadList(pager.page), loadSummary()]);
      } else {
        await api.createGroupDeletionRequest(confirmAction.group.id, {
          reason: payload.reason,
        });
        setConfirmAction(null);
        onChanged?.();
        await Promise.all([
          loadList(pager.page),
          loadDetail(confirmAction.group.id, confirmAction.group.name),
          loadSummary(),
        ]);
      }
    } catch (e) {
      if (isConflict(e)) {
        setConfirmAction(null);
        onError(
          describeFailure(
            e,
            confirmFailedTitle(confirmAction),
            lang
          )
        );
        await Promise.all([
          loadList(pager.page),
          loadDetail(confirmAction.group.id, confirmAction.group.name),
          loadSummary(),
        ]);
      } else {
        setConfirmError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setConfirmBusy(false);
    }
  }

  function confirmFailedTitle(action: ConfirmAction): string {
    switch (action.kind) {
      case "delete":
        return g.deleteFailed(action.group.name);
      case "request-delete":
        return g.requestDeleteFailed(action.group.name);
      case "disable":
        return g.disableFailed(action.group.name);
      case "enable":
        return g.enableFailed(action.group.name);
    }
  }

  function confirmCopy(action: ConfirmAction) {
    const name = action.group.name;
    switch (action.kind) {
      case "delete":
        return {
          title: g.deleteModalTitle,
          description: g.deleteModalDesc(name),
          confirmLabel: g.deleteModalConfirm,
        };
      case "request-delete":
        return {
          title: g.deleteRequestModalTitle,
          description: g.deleteRequestModalDesc(name),
          confirmLabel: g.deleteRequestModalConfirm,
        };
      case "disable":
        return {
          title: g.disableModalTitle,
          description: g.disableModalDesc(name),
          confirmLabel: g.disableModalConfirm,
        };
      case "enable":
        return {
          title: g.enableModalTitle,
          description: g.enableModalDesc(name),
          confirmLabel: g.enableModalConfirm,
        };
    }
  }

  const viewOptions: { value: ViewFilter; label: string }[] = [
    { value: "all", label: g.viewAll },
    { value: "mine", label: g.viewMine },
    ...(isGroupLeader ? [{ value: "leading" as const, label: g.viewLeading }] : []),
    { value: "requests", label: g.viewMyRequests },
  ];

  const reqStatusBadge = (status: GroupRequestDto["status"]) => {
    switch (status) {
      case "PENDING":
        return <span className={WARN_CHIP}>{g.reqStatusPending}</span>;
      case "APPROVED":
        return <span className={OK_CHIP}>{g.reqStatusApproved}</span>;
      case "REJECTED":
        return <span className={DANGER_CHIP}>{g.reqStatusRejected}</span>;
      default:
        return <span className={MUTED_CHIP}>{g.reqStatusWithdrawn}</span>;
    }
  };

  // A removed group is a record only; an inactive one gives its leader no role (ADR-0047).
  const removed = detail?.group.status === "DELETED";
  const actsAsLeader =
    detail !== null && detail.group.isLeader && detail.group.status === "ACTIVE";
  const canManageSelected = detail !== null && !removed && (isGroupAdmin || actsAsLeader);
  const canOpenSkills =
    Boolean(onOpenSkill) && detail !== null && (canManageSkills || actsAsLeader);
  const canReadSelectedFlow =
    detail !== null && ((canReadGroupFlow ?? isGroupAdmin) || actsAsLeader);

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {g.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {g.subtitle}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2.5">
          <HeaderSummaryPill
            testId="group-summary"
            items={[
              {
                label: lang === "ko" ? "총" : "Total",
                value: summary ? g.summaryTotal(summary.total) : "-",
              },
              {
                label: g.summaryActive,
                value: summary ? summary.active : "-",
                tone: "ok",
              },
              {
                label: g.summaryInactive,
                value: summary ? summary.inactive : "-",
                tone: "muted",
              },
              ...(isGroupAdmin
                ? [
                    {
                      label: g.summaryDeleted,
                      value: summary ? (summary.deleted ?? 0) : "-",
                      tone: "muted" as const,
                    },
                  ]
                : []),
            ]}
          />

          <button
            type="button"
            onClick={() => openFormModal({ kind: isGroupAdmin ? "create" : "request" })}
            className="btn-outline inline-flex items-center gap-1.5 rounded-[var(--radius-md)] px-3.5 py-1.5 text-[12px] font-semibold"
          >
            <Plus className="h-3.5 w-3.5" strokeWidth={2.2} aria-hidden="true" />
            <span>{isGroupAdmin ? g.createButton : g.requestCreateButton}</span>
          </button>
        </div>
      </div>

      {isGroupAdmin && summary && summary.leaderUnassigned > 0 && (
        <ConditionalStatusBanner
          testId="group-unassigned-banner"
          tone="warn"
          badge={g.unassignedBannerBadge(summary.leaderUnassigned)}
          message={g.unassignedBannerHelp}
        />
      )}

      <ListToolbar>
        <FilterMenu<ViewFilter>
          label={g.viewFilterLabel}
          menuLabel={g.viewFilterAria}
          value={view}
          options={viewOptions}
          onChange={(next) => {
            if (next === "requests") closeInspector();
            setView(next);
          }}
        />
        {view !== "requests" && isGroupAdmin && (
          <FilterMenu<StatusFilter>
            label={g.statusFilterLabel}
            menuLabel={g.statusFilterAria}
            value={statusFilter}
            options={[
              { value: "", label: g.statusAll },
              { value: "active", label: g.statusActive },
              { value: "disabled", label: g.statusDisabled },
              { value: "deleted", label: g.statusDeleted },
            ]}
            onChange={(next) => {
              closeInspector();
              setStatusFilter(next);
            }}
          />
        )}
        {view !== "requests" && isGroupAdmin && (
          <FilterMenu<LeaderFilter>
            label={g.leaderFilterLabel}
            menuLabel={g.leaderFilterAria}
            value={leaderFilter}
            options={[
              { value: "", label: g.leaderAll },
              { value: "true", label: g.leaderAssigned },
              { value: "false", label: g.leaderUnassigned },
            ]}
            onChange={setLeaderFilter}
          />
        )}
        <ToolbarSearch
          value={search}
          onChange={setSearch}
          onSubmit={setQuery}
          placeholder={g.searchPlaceholder}
          ariaLabel={g.searchAria}
          lang={lang}
        />
      </ListToolbar>

      {view === "requests" ? (
        <div className="ledger-pane min-h-0 flex-1">
          <div className="ledger-scroll">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                <tr className="h-[38px]">
                  <th className="px-4 py-2">{g.colReqKind}</th>
                  <th className="px-4 py-2">{g.colReqTarget}</th>
                  <th className="px-4 py-2">{g.colReqStatus}</th>
                  <th className="px-4 py-2">{g.colReqDate}</th>
                  <th className="px-4 py-2">{g.colReqAction}</th>
                </tr>
              </thead>
              <tbody>
                {requests.length === 0 ? (
                  <tr>
                    <td
                      colSpan={5}
                      className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                    >
                      {g.emptyRequests}
                    </td>
                  </tr>
                ) : (
                  requests.map((req) => (
                    <tr
                      key={req.id}
                      className="h-[44px] border-b border-[var(--border-soft)]"
                    >
                      <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                        <span className={req.kind === "DELETE" ? DANGER_CHIP : OK_CHIP}>
                          {req.kind === "DELETE" ? g.reqKindDelete : g.reqKindCreate}
                        </span>
                      </td>
                      <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                        {req.requestedName}
                      </td>
                      <td className="whitespace-nowrap px-4 py-2.5">
                        {reqStatusBadge(req.status)}
                      </td>
                      <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                        <Timestamp value={req.createdAt} />
                      </td>
                      <td className="whitespace-nowrap px-4 py-2.5">
                        {req.status === "PENDING" ? (
                          <BusyButton
                            busy={busyKey === `withdraw:${req.id}`}
                            busyText={t.common.processing}
                            disabled={busyKey !== null}
                            onClick={() => void withdrawRequest(req)}
                            className="btn-outline rounded-[var(--radius-sm)] px-2.5 py-1 text-[11.5px] font-medium disabled:opacity-40"
                          >
                            {g.withdrawRequest}
                          </BusyButton>
                        ) : (
                          <span className="text-[12px] text-[var(--text-muted)]">
                            {req.decisionReason || "-"}
                          </span>
                        )}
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
            onRefresh={() => loadList(pager.page)}
            lang={lang}
          />
        </div>
      ) : (
        <ResizableSplit
          open={selectedId !== null}
          onClose={closeInspector}
          closeLabel={t.common.closeDetail}
          storageKey="console:inspector-width"
          {...WIDE_INSPECTOR_SIZE}
          ariaLabel={g.inspectorResizeLabel}
          resizeTitle={t.common.dragToResizeTitle}
          left={
            <div className="ledger-pane min-h-0 min-w-0">
              <div className="ledger-scroll">
                <table className="w-full border-collapse text-left text-[12.5px]">
                  <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                    <tr className="h-[38px]">
                      <th className="px-4 py-2">{g.colName}</th>
                      <th className="px-4 py-2">{g.colLeader}</th>
                      <th className="px-4 py-2">{g.colMembers}</th>
                      <th className="px-4 py-2">{g.colSkills}</th>
                      <th className="px-4 py-2">{g.colCreatedAt}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {groups.length === 0 ? (
                      <tr>
                        <td
                          colSpan={5}
                          className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                        >
                          {g.empty}
                        </td>
                      </tr>
                    ) : (
                      groups.map((item) => {
                        const selected = selectedId === item.id;
                        return (
                          <tr
                            key={item.id}
                            onClick={() => selectGroup(item)}
                            aria-selected={selected}
                            className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                              selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                            }`}
                          >
                            <td className="px-4 py-2.5">
                              <span className="inline-flex items-center gap-1.5 font-medium text-[var(--text-primary)]">
                                <span>{item.name}</span>
                                {item.status === "DISABLED" && (
                                  <span className={WARN_CHIP}>{g.statusDisabled}</span>
                                )}
                                {item.status === "DELETED" && (
                                  <span className={MUTED_CHIP}>{g.statusDeleted}</span>
                                )}
                                {item.isLeader && (
                                  <span className={OUTLINE_CHIP}>{g.leaderBadge}</span>
                                )}
                                {item.hasPendingDeletionRequest && (
                                  <span className={DANGER_CHIP}>{g.deletionPendingBadge}</span>
                                )}
                              </span>
                            </td>
                            <td className="px-4 py-2.5 text-[12px]">
                              {item.leader ? (
                                <span className="text-[var(--text-primary)]">
                                  {item.leader.name}{" "}
                                  <span className="font-mono text-[var(--text-muted)]">
                                    ({item.leader.loginId})
                                  </span>
                                </span>
                              ) : (
                                <span className={WARN_CHIP}>{g.leaderUnassignedText}</span>
                              )}
                            </td>
                            <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                              {countLabel(item.memberCount, "명", "members", lang)}
                            </td>
                            <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                              {countLabel(item.skillCount, "개", "skills", lang)}
                            </td>
                            <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                              <Timestamp value={item.createdAt} />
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
                onRefresh={() =>
                  Promise.all([
                    loadList(pager.page),
                    detail ? loadDetail(detail.group.id, detail.group.name) : undefined,
                  ])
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
                  <div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {detail.group.leader ? (
                        <span className={OK_CHIP}>{g.leaderAssignedBadge}</span>
                      ) : (
                        <span className={WARN_CHIP}>{g.leaderUnassignedBadge}</span>
                      )}
                      {detail.group.status === "DISABLED" && (
                        <span className={WARN_CHIP}>{g.statusDisabled}</span>
                      )}
                      {removed && <span className={MUTED_CHIP}>{g.statusDeleted}</span>}
                      {detail.pendingDeletionRequest && (
                        <span className={DANGER_CHIP}>{g.deletionPendingBadge}</span>
                      )}
                    </div>
                    <h2 className="mt-1.5 break-words text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                      {detail.group.name}
                    </h2>
                    <p className="mt-0.5 whitespace-pre-wrap break-words text-[12px] text-[var(--text-secondary)]">
                      {detail.group.description || g.descriptionEmpty}
                    </p>
                  </div>
                }
                footer={
                  canManageSelected ? (
                    <div className="flex gap-2">
                      <button
                        type="button"
                        disabled={busyKey !== null}
                        onClick={() => openFormModal({ kind: "edit", group: detail.group })}
                        className="btn-outline flex-1 rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                      >
                        {g.editGroup}
                      </button>
                      {isGroupAdmin && (
                        <button
                          type="button"
                          disabled={busyKey !== null}
                          onClick={() => {
                            setConfirmError(null);
                            setConfirmAction({
                              kind: detail.group.status === "DISABLED" ? "enable" : "disable",
                              group: detail.group,
                            });
                          }}
                          className="btn-outline flex-1 rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                        >
                          {detail.group.status === "DISABLED" ? g.enableGroup : g.disableGroup}
                        </button>
                      )}
                      {isGroupAdmin ? (
                        <button
                          type="button"
                          disabled={busyKey !== null}
                          onClick={() => {
                            setConfirmError(null);
                            setConfirmAction({ kind: "delete", group: detail.group });
                          }}
                          className="btn-danger flex-1 rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                        >
                          {g.deleteGroup}
                        </button>
                      ) : (
                        <button
                          type="button"
                          disabled={busyKey !== null || Boolean(detail.pendingDeletionRequest)}
                          onClick={() => {
                            setConfirmError(null);
                            setConfirmAction({ kind: "request-delete", group: detail.group });
                          }}
                          className="btn-danger flex-1 rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                        >
                          {g.requestDeleteGroup}
                        </button>
                      )}
                    </div>
                  ) : undefined
                }
              >
                <div className="space-y-4">
                  {detail.group.status !== "ACTIVE" && (
                    <p
                      role="note"
                      className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
                    >
                      {removed ? g.deletedNotice : g.disabledNotice}
                    </p>
                  )}
                  {/* Leader card */}
                  <section className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3.5">
                    <div className="flex items-center justify-between gap-2">
                      <h3 className="flex items-center gap-1.5 text-[11.5px] font-semibold text-[var(--text-muted)]">
                        <Crown className="h-3.5 w-3.5" strokeWidth={2.1} aria-hidden="true" />
                        <span>{g.leaderSectionTitle}</span>
                      </h3>
                      {canManageSelected && !editingLeader && (
                        <button
                          type="button"
                          onClick={() => {
                            setLeaderCandidate(null);
                            setEditingLeader(true);
                          }}
                          className="btn-outline rounded-[var(--radius-sm)] px-2.5 py-1 text-[11.5px] font-medium"
                        >
                          {detail.group.leader ? g.changeLeader : g.assignLeader}
                        </button>
                      )}
                    </div>
                    <div className="mt-2 text-[12.5px] text-[var(--text-primary)]">
                      {detail.group.leader ? (
                        <>
                          <span className="font-semibold">{detail.group.leader.name}</span>{" "}
                          <span className="font-mono text-[var(--text-muted)]">
                            ({detail.group.leader.loginId})
                          </span>
                        </>
                      ) : (
                        <span className="text-[var(--text-muted)]">{g.leaderUnassignedText}</span>
                      )}
                    </div>
                    {!detail.group.leader && !editingLeader && (
                      <p className="mt-1.5 text-[11.5px] text-[var(--text-muted)]">
                        {g.leaderUnassignedHelp}
                      </p>
                    )}
                    {editingLeader && (
                      <div className="mt-2.5 space-y-2 border-t border-[var(--border-soft)] pt-2.5">
                        <CandidateSearchInput
                          api={api}
                          lang={lang}
                          groupId={detail.group.id}
                          label={g.leaderSearchLabel}
                          selected={leaderCandidate}
                          unavailable={(c) =>
                            c.id === detail.group.leader?.id ? g.leaderBadge : null
                          }
                          onSelect={setLeaderCandidate}
                        />
                        <p className="text-[11px] text-[var(--text-muted)]">{g.assignLeaderHelp}</p>
                        <div className="flex justify-end gap-1.5">
                          <button
                            type="button"
                            onClick={() => {
                              setEditingLeader(false);
                              setLeaderCandidate(null);
                            }}
                            className="rounded-[var(--radius-sm)] px-2.5 py-1 text-[11.5px] text-[var(--text-muted)] hover:bg-[var(--surface-hover)]"
                          >
                            {t.common.cancel}
                          </button>
                          <BusyButton
                            disabled={!leaderCandidate || busyKey !== null}
                            busy={busyKey?.startsWith("leader:") ?? false}
                            busyText={t.common.processing}
                            onClick={() => leaderCandidate && void saveLeader(leaderCandidate.id)}
                            className="btn-outline rounded-[var(--radius-sm)] px-3 py-1 text-[11.5px] font-semibold disabled:opacity-40"
                          >
                            {g.save}
                          </BusyButton>
                        </div>
                      </div>
                    )}
                  </section>

                  {/* Members section */}
                  <section className="space-y-2.5">
                    <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                      {g.membersSectionTitle(detail.members.length)}
                    </h3>
                    {canManageSelected && (
                      <div className="flex items-center gap-2">
                        <CandidateSearchInput
                          api={api}
                          lang={lang}
                          groupId={detail.group.id}
                          label={g.addMemberLabel}
                          selected={memberCandidate}
                          unavailable={(c) =>
                            detail.members.some((m) => m.userId === c.id)
                              ? t.delegates.alreadyAppointed
                              : null
                          }
                          onSelect={setMemberCandidate}
                        />
                        <BusyButton
                          disabled={!memberCandidate || busyKey !== null}
                          busy={busyKey === "add-member"}
                          busyText={t.common.processing}
                          onClick={() => void addMember()}
                          className="btn-outline inline-flex shrink-0 items-center gap-1 rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                        >
                          <UserPlus className="h-3.5 w-3.5" strokeWidth={2} aria-hidden="true" />
                          <span>{g.addMemberButton}</span>
                        </BusyButton>
                      </div>
                    )}

                    {detail.members.length === 0 ? (
                      <p className="text-[12px] text-[var(--text-muted)]">{g.emptyMembers}</p>
                    ) : (
                      <ul className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                        {detail.members.map((m) => (
                          <li
                            key={m.userId}
                            className="flex items-center justify-between gap-2 px-3 py-2 text-[12px]"
                          >
                            <div className="min-w-0">
                              {onOpenUser ? (
                                <button
                                  type="button"
                                  onClick={() => onOpenUser(m.userId)}
                                  className="cursor-pointer truncate text-left hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
                                >
                                  <span className="font-medium text-[var(--text-primary)]">
                                    {m.name}
                                  </span>{" "}
                                  <span className="font-mono text-[var(--text-muted)]">
                                    ({m.loginId})
                                  </span>
                                </button>
                              ) : (
                                <>
                                  <span className="font-medium text-[var(--text-primary)]">
                                    {m.name}
                                  </span>{" "}
                                  <span className="font-mono text-[var(--text-muted)]">
                                    ({m.loginId})
                                  </span>
                                </>
                              )}
                            </div>
                            <div className="flex shrink-0 items-center gap-1.5">
                              {m.isLeader ? (
                                <span className={OK_CHIP}>{g.leaderBadge}</span>
                              ) : (
                                canManageSelected && (
                                  <button
                                    type="button"
                                    disabled={busyKey !== null}
                                    aria-label={g.removeMemberAria(m.name, m.loginId)}
                                    title={g.removeMember}
                                    onClick={() => void removeMember(m.userId, m.loginId)}
                                    className="inline-flex items-center justify-center rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--status-danger-soft)] hover:text-[var(--status-danger)] disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-[var(--text-muted)]"
                                  >
                                    <Trash2 className="h-3.5 w-3.5" strokeWidth={2} aria-hidden="true" />
                                  </button>
                                )
                              )}
                            </div>
                          </li>
                        ))}
                      </ul>
                    )}
                  </section>

                  {/* Deployed skills section */}
                  <section className="space-y-2 border-t border-[var(--border-default)] pt-3">
                    <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                      {g.skillsSectionTitle(detail.skills.length)}
                    </h3>
                    {detail.skills.length === 0 ? (
                      <p className="text-[12px] text-[var(--text-muted)]">{g.emptySkills}</p>
                    ) : (
                      <ul className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                        {detail.skills.map((skill) => (
                          <li
                            key={skill.id}
                            className="flex items-center justify-between gap-2 px-3 py-2 text-[12px]"
                          >
                            {canOpenSkills && onOpenSkill ? (
                              <button
                                type="button"
                                onClick={() => onOpenSkill(skill.id)}
                                title={skill.name}
                                className="min-w-0 flex-1 cursor-pointer truncate text-left font-mono text-[var(--text-primary)] hover:underline focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
                              >
                                {skill.name}
                              </button>
                            ) : (
                              <span className="min-w-0 truncate font-mono text-[var(--text-primary)]">
                                {skill.name}
                              </span>
                            )}
                            <span className="shrink-0 font-mono text-[11px] text-[var(--text-muted)]">
                              {skill.latestVersionNumber ? `v${skill.latestVersionNumber}` : "-"}
                            </span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </section>

                  {canReadSelectedFlow && (
                    <DecisionFlow
                      api={api}
                      targetType="group"
                      targetId={detail.group.id}
                      reloadKey={`${detail.group.version}|${detail.group.hasPendingDeletionRequest ? 1 : 0}`}
                      lang={lang}
                      onError={onError}
                    />
                  )}
                </div>
              </InspectorPane>
            )
          }
        />
      )}

      {formModal &&
        createPortal(
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="group-form-title"
            className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--overlay-backdrop)] p-4"
          >
            <div className="w-full max-w-md rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-5">
              <div className="flex items-start justify-between gap-3">
                <h2
                  id="group-form-title"
                  className="text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]"
                >
                  {formModal.kind === "create"
                    ? g.createModalTitle
                    : formModal.kind === "request"
                      ? g.requestModalTitle
                      : g.editModalTitle}
                </h2>
                <button
                  type="button"
                  onClick={() => setFormModal(null)}
                  aria-label={t.common.close}
                  className="rounded-[var(--radius-sm)] p-1 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                >
                  <X className="h-4 w-4" aria-hidden="true" />
                </button>
              </div>

              <div className="mt-4 space-y-3.5">
                <div>
                  <label
                    htmlFor="group-name-input"
                    className="block text-[12px] font-semibold text-[var(--text-primary)]"
                  >
                    {g.nameLabel}
                  </label>
                  <input
                    id="group-name-input"
                    type="text"
                    value={formName}
                    onChange={(e) => setFormName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !isImeComposing(e)) void submitFormModal();
                    }}
                    placeholder={g.namePlaceholder}
                    className={INPUT_CLASS}
                  />
                </div>

                <div>
                  <label
                    htmlFor="group-desc-input"
                    className="block text-[12px] font-semibold text-[var(--text-primary)]"
                  >
                    {g.descriptionLabel}
                  </label>
                  <textarea
                    id="group-desc-input"
                    rows={2}
                    value={formDesc}
                    onChange={(e) => setFormDesc(e.target.value)}
                    placeholder={g.descriptionPlaceholder}
                    className={INPUT_CLASS}
                  />
                </div>

                {formModal.kind === "create" && (
                  <div>
                    <div className="mb-1.5 text-[12px] font-semibold text-[var(--text-primary)]">
                      {g.initialLeaderLabel}
                    </div>
                    <CandidateSearchInput
                      api={api}
                      lang={lang}
                      label={g.initialLeaderLabel}
                      selected={formInitialLeader}
                      onSelect={setFormInitialLeader}
                    />
                    <p className="mt-1 text-[11px] text-[var(--text-muted)]">
                      {g.initialLeaderOptionalHint}
                    </p>
                  </div>
                )}

                {formModal.kind === "request" && (
                  <>
                    <label className="flex items-center gap-2 text-[12.5px] text-[var(--text-primary)]">
                      <input
                        type="checkbox"
                        checked={formRequestLeader}
                        onChange={(e) => setFormRequestLeader(e.target.checked)}
                      />
                      <span>{g.requestLeaderLabel}</span>
                    </label>
                    <div>
                      <label
                        htmlFor="group-reason-input"
                        className="block text-[12px] font-semibold text-[var(--text-primary)]"
                      >
                        {g.reasonLabel}
                      </label>
                      <textarea
                        id="group-reason-input"
                        rows={3}
                        value={formReason}
                        onChange={(e) => setFormReason(e.target.value)}
                        placeholder={g.reasonPlaceholder}
                        className={INPUT_CLASS}
                      />
                    </div>
                  </>
                )}

                {formError && (
                  <p
                    role="alert"
                    className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
                  >
                    {formError}
                  </p>
                )}
              </div>

              <div className="mt-5 flex items-center justify-end gap-2 border-t border-[var(--border-soft)] pt-4">
                <button
                  type="button"
                  disabled={formBusy}
                  onClick={() => setFormModal(null)}
                  className="rounded-[var(--radius-md)] px-3 py-1.5 text-[12.5px] font-medium text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                >
                  {t.common.cancel}
                </button>
                <BusyButton
                  busy={formBusy}
                  busyText={t.common.processing}
                  disabled={
                    formBusy ||
                    !formName.trim() ||
                    (formModal.kind === "request" && !formReason.trim())
                  }
                  onClick={() => void submitFormModal()}
                  className="btn-outline rounded-[var(--radius-md)] px-3.5 py-1.5 text-[12.5px] font-semibold disabled:opacity-40"
                >
                  {formModal.kind === "request" ? g.submitRequest : g.save}
                </BusyButton>
              </div>
            </div>
          </div>,
          document.body
        )}

      {confirmAction && (
        <ActionConfirmModal
          {...confirmCopy(confirmAction)}
          destructive={confirmAction.kind !== "enable"}
          requireReason
          requireReauth={confirmAction.kind === "delete"}
          submitting={confirmBusy}
          errorMessage={confirmError}
          lang={lang}
          onCancel={() => setConfirmAction(null)}
          onConfirm={handleConfirmDestructive}
        />
      )}
    </section>
  );
}
