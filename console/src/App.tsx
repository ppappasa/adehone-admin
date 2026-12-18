import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronsLeft,
  ChevronsRight,
  CircleHelp,
  FileClock,
  History,
  LogOut,
  OctagonAlert,
  Package,
  PackageCheck,
  Settings,
  ShieldCheck,
  UserCheck,
  Users,
  UsersRound,
  X,
} from "lucide-react";
import {
  AdminApiClient,
  ApiClientError,
  type AdminMeResponse,
  type AdminPasswordResetResponse,
  type AdminReactivationRequestDto,
  type AdminDeviceResetRequestDto,
  type AdminRecoveryRequestDto,
  type AdminUserDeletionRequestDto,
  type AdminUserDetailResponse,
  type AdminUserListItemDto,
  type AdminUserSummaryResponse,
  type ApiAdminRole,
  type ApiApprovalTargetType,
  type AuditLogListResponse,
  type GroupRequestDto,
} from "./lib/api-client";
import { describeFailure, errorMessage, type Failure } from "./lib/admin-errors";
import {
  auditResultLabel,
  countLabel,
  permissionLabels,
  getMessages,
  roleLabel,
  userStatusLabel,
  type ConsoleLanguage,
} from "./lib/i18n";
import {
  readStoredLanguage,
  readStoredTheme,
  writeStoredLanguage,
  writeStoredTheme,
  type ConsoleTheme,
} from "./lib/preferences";
import { localDayBoundary, periodRange, type Period } from "./lib/datetime";
import { useIdleSignOut } from "./lib/idle-sign-out";
import { isImeComposing } from "./lib/ime";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { BusyButton } from "./components/BusyButton";
import { DANGER_CHIP, OK_CHIP, OUTLINE_CHIP, WARN_CHIP } from "./components/chips";
import { LANGUAGE_OPTIONS, LanguageSwitch } from "./components/LanguageSwitch";
import { readRememberedLoginId, writeRememberedLoginId } from "./lib/remembered-login";
import {
  DormantNoticeCard,
  LoginLinks,
  LoginNoticeCard,
  loginNoticeOf,
  type LoginNotice,
} from "./components/LoginAccountParts";
import { ContactRows } from "./components/ContactRows";
import { DecisionFlow } from "./components/DecisionFlow";
import { FilterMenu } from "./components/FilterMenu";
import { Pager, useCursorPager } from "./components/Pager";
import { TermsAgreement } from "./components/TermsAgreement";
import { FilterRuleSettings } from "./components/FilterRuleSettings";
import { TermsSettings } from "./components/TermsSettings";
import { ServerInfoSettings } from "./components/ServerInfoSettings";
import { SettingsNav, type SettingsSection } from "./components/SettingsNav";
import { PeriodFilter } from "./components/PeriodFilter";
import { ListToolbar, ToolbarSearch } from "./components/ToolbarSearch";
import { DelegateSettings } from "./components/DelegateSettings";
import { FailureBanner } from "./components/FailureBanner";
import { GroupRequestDetail } from "./components/GroupRequestDetail";
import { GroupsPanel } from "./components/GroupsPanel";
import { HistoryPanel } from "./components/HistoryPanel";
import { ResizableSplit, WIDE_INSPECTOR_SIZE } from "./components/ResizableSplit";
import { ConditionalStatusBanner, HeaderSummaryPill } from "./components/SummaryHeaderStrip";
import { ResizeHandle } from "./components/ResizeHandle";
import { useResizableWidth } from "./components/useResizableWidth";
import { useRailFold } from "./components/useRailFold";
import { PolicySettings } from "./components/PolicySettings";
import { InactivitySettings } from "./components/InactivitySettings";
import { IntegrationSettings } from "./components/IntegrationSettings";
import { TwoFactorSettings } from "./components/TwoFactorSettings";
import { ReactivationDetail } from "./components/ReactivationDetail";
import { DeviceResetDetail } from "./components/DeviceResetDetail";
import { RecoveryRequestDetail } from "./components/RecoveryRequestDetail";
import { SessionSettings } from "./components/SessionSettings";
import { AccountSettings } from "./components/AccountSettings";
import { Avatar } from "./components/Avatar";
import { InspectorPane } from "./components/InspectorPane";
import { SkillReviewPanel } from "./components/SkillReviewPanel";
import { SkillsPanel } from "./components/SkillsPanel";
import { TempPasswordDialog } from "./components/TempPasswordDialog";
import { UserDeletionDetail, UserDeletionList } from "./components/UserDeletionList";
import { Timestamp } from "./components/Timestamp";
import {
  AuditActionIcon,
  UserStatusInline,
} from "./components/StatusIndicator";

type NavTab =
  | "pending"
  | "reviews"
  | "history"
  | "users"
  | "groups"
  | "skills"
  | "settings"
  | "audit";
type NavGroupKey = "inbox" | "content" | "operations";

const ALL_TIME: Period = { kind: "all" };
/** Audit logs pile up, so the screen opens on the last 30 days, like the decision history. */
const AUDIT_DEFAULT_PERIOD: Period = { kind: "30d" };

/** The user list's status filter, `""` for every status. */
// The user list holds accounts that were approved at least once (ADR-0039): pending and rejected
// signups are decided on the approval screen and read in the history.
const USER_STATUS_FILTERS = ["", "ACTIVE", "REVOKED", "DELETED"] as const;

const RAIL_MIN_WIDTH = 200;
const RAIL_MAX_WIDTH = 360;
const railLayoutMax = () =>
  typeof window === "undefined" ? undefined : window.innerWidth * 0.25;

const USER_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN"];
const SKILL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN"];
const AUDIT_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "AUDITOR"];
const USER_HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "AUDITOR"];
const SKILL_HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN", "AUDITOR"];
const HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "SKILL_ADMIN", "AUDITOR"];
const SUMMARY_POLL_MS = 60_000;

/** The account & group approval queue's request kinds; `""` lists every permitted kind together. */
type PendingKind =
  | ""
  | "signup"
  | "resubmit"
  | "reactivation"
  | "device_reset"
  | "recovery"
  | "deletion"
  | "group_create"
  | "group_delete";

/** The pill of each request kind. */
const PENDING_KIND_CHIP: Record<Exclude<PendingKind, "">, string> = {
  signup: OK_CHIP,
  resubmit: WARN_CHIP,
  reactivation: WARN_CHIP,
  device_reset: WARN_CHIP,
  recovery: WARN_CHIP,
  deletion: DANGER_CHIP,
  group_create: OK_CHIP,
  group_delete: DANGER_CHIP,
};

/**
 * One row of the account & group queue. The "all" view lists sign-ups, account deletion requests,
 * and group creation/deletion requests together, newest first.
 */
type PendingRow =
  | { kind: "signup"; key: string; user: AdminUserListItemDto }
  | { kind: "deletion"; key: string; request: AdminUserDeletionRequestDto }
  | { kind: "group"; key: string; request: GroupRequestDto }
  | { kind: "reactivation"; key: string; request: AdminReactivationRequestDto }
  | { kind: "device_reset"; key: string; request: AdminDeviceResetRequestDto }
  | { kind: "recovery"; key: string; request: AdminRecoveryRequestDto };

// Menu visibility only (docs/group-management-design.md §2, §6); the server enforces every permission.
const NAV_ITEMS = [
  { id: "pending", group: "inbox", Icon: UserCheck, roles: USER_ROLES, deputies: ["user"], allowLeader: true },
  { id: "reviews", group: "inbox", Icon: PackageCheck, roles: SKILL_ROLES, deputies: ["skill"], allowLeader: true },
  { id: "skills", group: "content", Icon: Package, roles: SKILL_ROLES, allowLeader: true },
  { id: "audit", group: "content", Icon: FileClock, roles: AUDIT_ROLES },
  { id: "users", group: "operations", Icon: Users, roles: USER_ROLES },
  { id: "groups", group: "operations", Icon: UsersRound, roles: [], allowAll: true },
  { id: "history", group: "operations", Icon: History, roles: HISTORY_ROLES, deputies: ["user", "skill"], allowLeader: true },
] as const satisfies readonly {
  id: NavTab;
  group: NavGroupKey;
  roles: readonly ApiAdminRole[];
  /** Deputy appointments that also open the screen. */
  deputies?: readonly ApiApprovalTargetType[];
  /** Group leaders also open the screen (scoped to their led groups). */
  allowLeader?: boolean;
  /** Every signed-in active user sees the screen. */
  allowAll?: boolean;
  [key: string]: unknown;
}[];

const NAV_GROUPS: readonly NavGroupKey[] = ["inbox", "content", "operations"];

export interface AppProps {
  client?: AdminApiClient;
  initialAdmin?: AdminMeResponse | null;
  untrustedPreviewText?: string;
}

const ALL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "SKILL_ADMIN", "AUDITOR"];

type AuditItem = AuditLogListResponse["items"][number];

function isDetailLocked(detail: AdminUserDetailResponse): boolean {
  if (!detail.lockedUntil) return false;
  const until = Date.parse(detail.lockedUntil);
  return Number.isNaN(until) ? true : until > Date.now();
}

/** Why the last sign-in ended, when the login screen has to say so. */
interface SessionEnd {
  /** The session went unused for the account's idle timeout. */
  idle: true;
}

/** Everything on screen belongs to one sign-in, so ending it starts the console afresh. */
export function App(props: AppProps) {
  const [ended, setEnded] = useState(0);
  const [lastEnd, setLastEnd] = useState<SessionEnd | null>(null);
  return (
    <Console
      key={ended}
      {...props}
      initialAdmin={ended === 0 ? props.initialAdmin : null}
      idleSignOut={lastEnd}
      // A late answer for a sign-in that already ended must not restart the next one.
      onSessionEnd={(end) => {
        setEnded((n) => (n === ended ? n + 1 : n));
        setLastEnd(end ?? null);
      }}
    />
  );
}

function Console({
  client: providedClient,
  initialAdmin,
  untrustedPreviewText,
  idleSignOut,
  onSessionEnd,
}: AppProps & {
  idleSignOut: SessionEnd | null;
  onSessionEnd: (end?: SessionEnd) => void;
}) {
  const api = useMemo(() => providedClient ?? new AdminApiClient(), [providedClient]);

  const [language, setLanguage] = useState<ConsoleLanguage>(() => readStoredLanguage());
  const t = useMemo(() => getMessages(language), [language]);
  const pendingKindLabel = (kind: PendingKind): string =>
    kind === "signup"
      ? t.pending.kindSignup
      : kind === "resubmit"
        ? t.pending.kindResubmit
        : kind === "reactivation"
        ? t.pending.kindReactivation
        : kind === "device_reset"
        ? t.pending.kindDeviceReset
        : kind === "recovery"
        ? t.pending.kindRecovery
        : kind === "deletion"
          ? t.pending.kindDeletion
          : kind === "group_create"
            ? t.pending.kindGroupCreate
            : kind === "group_delete"
              ? t.pending.kindGroupDelete
              : t.pending.kindAll;

  const [theme, setTheme] = useState<ConsoleTheme>(() => readStoredTheme());
  const [isNarrowDesktop, setIsNarrowDesktop] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
    return window.matchMedia("(max-width: 1199px)").matches;
  });
  // The console rail folds to a strip, by hand or on a narrow window, and floats open on hover.
  const railFold = useRailFold();
  const rail = useResizableWidth({
    storageKey: "console:rail-width",
    // `--rail-width`, until the administrator picks one.
    // One width for both: the product name in the brand row needs it.
    defaultWidth: 240,
    minWidth: RAIL_MIN_WIDTH,
    maxWidth: RAIL_MAX_WIDTH,
    // Leaves the ledger and its inspector room on narrower desktops.
    layoutMax: railLayoutMax,
    growsToward: "right",
    persistReset: false,
  });

  const [admin, setAdmin] = useState<AdminMeResponse | null>(initialAdmin ?? null);
  const [checkingSession, setCheckingSession] = useState(initialAdmin === undefined);
  // A remembered login ID (never a password) fills the box and ticks "remember ID".
  const [rememberedId] = useState(readRememberedLoginId);
  const [loginId, setLoginId] = useState(rememberedId ?? "");
  const [rememberId, setRememberId] = useState(rememberedId !== null);
  const [loginPassword, setLoginPassword] = useState("");
  /**
   * The sign-in password stays read-only until it is focused, so the browser does not fill a saved
   * password before the administrator types (browsers ignore `autocomplete="off"` on password
   * fields but never fill a read-only one when the page opens), as on 설정 > 비밀번호 변경.
   */
  const [loginPasswordArmed, setLoginPasswordArmed] = useState(false);
  const [loginError, setLoginError] = useState<string | null>(null);
  const [loginNotice, setLoginNotice] = useState<LoginNotice | null>(null);
  const [loggingIn, setLoggingIn] = useState(false);
  // The credentials a dormant notice was given for, kept only while the notice is on screen so
  // that the activation request can prove whose account it is.
  const dormantCredentials = useRef<{ loginId: string; password: string } | null>(null);
  const [requestingActivation, setRequestingActivation] = useState(false);
  const [activationError, setActivationError] = useState<string | null>(null);

  const [selectedTab, setTab] = useState<NavTab>("pending");
  // The settings replace the rail's menu; the way back returns to the screen they were opened from.
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("display");
  const [returnTab, setReturnTab] = useState<NavTab>("pending");
  // Only failures are announced; the newest one replaces the last and stays until closed.
  const [failure, setFailure] = useState<Failure | null>(null);

  // Data state
  const [pendingRows, setPendingRows] = useState<PendingRow[]>([]);
  const pendingUsers = useMemo(
    () => pendingRows.flatMap((row) => (row.kind === "signup" ? [row.user] : [])),
    [pendingRows]
  );
  const [selectedPendingDeletion, setSelectedPendingDeletion] =
    useState<AdminUserDeletionRequestDto | null>(null);
  const [selectedPendingGroupRequest, setSelectedPendingGroupRequest] =
    useState<GroupRequestDto | null>(null);
  /** Account deletion request IDs ticked for bulk approval (ADR-0028). */
  const [checkedPendingDeletions, setCheckedPendingDeletions] = useState<Set<string>>(new Set());
  /** The password dialog a bulk approval with deletion requests opens first. */
  const [bulkDeletionConfirm, setBulkDeletionConfirm] = useState(false);
  /** The page the `폐기` view's own list loaded, and a token that makes it reload. */
  const [pendingDeletionItems, setPendingDeletionItems] = useState<AdminUserDeletionRequestDto[]>([]);
  const [pendingDeletionReload, setPendingDeletionReload] = useState(0);
  const pendingPager = useCursorPager();
  // Exact server count; the pending list itself is paginated.
  const [pendingCount, setPendingCount] = useState<number | null>(null);
  const [pendingSkillCount, setPendingSkillCount] = useState<number | null>(null);
  // Whether the caller may decide deletion requests (deputies and leaders may not).
  const [deletionsEnabled, setDeletionsEnabled] = useState(false);
  // Account deletion requests; counted only for system administrators, who decide them.
  const [pendingUserDeletionCount, setPendingUserDeletionCount] = useState<number | null>(null);
  // Group creation/deletion requests; counted for SYSTEM_ADMIN and USER_ADMIN.
  const [pendingGroupCount, setPendingGroupCount] = useState<number | null>(null);
  const [pendingReactivationCount, setPendingReactivationCount] = useState<number | null>(null);
  const [selectedReactivation, setSelectedReactivation] =
    useState<AdminReactivationRequestDto | null>(null);
  const [pendingDeviceResetCount, setPendingDeviceResetCount] = useState<number | null>(null);
  const [selectedDeviceReset, setSelectedDeviceReset] =
    useState<AdminDeviceResetRequestDto | null>(null);
  const [pendingRecoveryCount, setPendingRecoveryCount] = useState<number | null>(null);
  const [selectedRecovery, setSelectedRecovery] = useState<AdminRecoveryRequestDto | null>(null);
  const [pendingKind, setPendingKind] = useState<PendingKind>("");
  // The skill or group to show when another screen links to its list.
  const [linkedSkillId, setLinkedSkillId] = useState<string | undefined>(undefined);
  const [linkedGroupId, setLinkedGroupId] = useState<string | undefined>(undefined);
  const summarySeq = useRef(0);
  const [selectedPendingIds, setSelectedPendingIds] = useState<Set<string>>(new Set());
  const [selectedPendingDetail, setSelectedPendingDetail] =
    useState<AdminUserDetailResponse | null>(null);
  // Whether the chosen request is a resubmission; the detail itself does not say, the list row does.
  const [selectedPendingResubmitted, setSelectedPendingResubmitted] = useState(false);
  const [users, setUsers] = useState<AdminUserListItemDto[]>([]);
  const [userSearch, setUserSearch] = useState("");
  // The search runs on Enter or `조회`; typing alone does not reload the list.
  const [userQuery, setUserQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<string>("");
  const [skillAccessFilter, setSkillAccessFilter] = useState<"" | "allowed" | "blocked">("");
  const [pendingSearch, setPendingSearch] = useState("");
  // Waiting requests must not drop out of the default view, so the queue opens on all time.
  const [pendingFilters, setPendingFilters] = useState<{ q: string; period: Period }>({
    q: "",
    period: ALL_TIME,
  });
  const [auditSearch, setAuditSearch] = useState("");
  const [auditFilters, setAuditFilters] = useState<{
    outcome: "" | "success" | "other";
    q: string;
    period: Period;
  }>({ outcome: "", q: "", period: AUDIT_DEFAULT_PERIOD });
  const [selectedUser, setSelectedUser] = useState<AdminUserDetailResponse | null>(null);
  const [auditLogs, setAuditLogs] = useState<AuditItem[]>([]);
  const usersPager = useCursorPager();
  const auditPager = useCursorPager();
  const [userSummary, setUserSummary] = useState<AdminUserSummaryResponse | null>(null);
  const [selectedAudit, setSelectedAudit] = useState<AuditItem | null>(null);
  const [tempPassword, setTempPassword] = useState<{
    loginId: string;
    issued: AdminPasswordResetResponse;
  } | null>(null);
  /** The one-click change on its way, if any. The other one-click buttons wait for it. */
  const [running, setRunning] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const isSystemAdmin = admin?.roles.includes("SYSTEM_ADMIN") ?? false;
  // Display and the account's own sign-in session are everyone's; the server settings and deputies
  // are the system administrator's. Filter rules are changed by the system administrator and read
  // by the skill administrator. Server information is read by the system administrator and the
  // auditor, the roles the server lets read it.
  const settingsSections: readonly SettingsSection[] = [
    "account",
    "display",
    "session",
    ...(isSystemAdmin
      ? (["policy", "twoFactor", "integrations", "inactivity", "terms", "retention", "delegates"] as const)
      : []),
    ...(isSystemAdmin || admin?.roles.includes("SKILL_ADMIN") ? (["filterRules"] as const) : []),
    ...(isSystemAdmin || admin?.roles.includes("AUDITOR") ? (["server"] as const) : []),
  ];
  const activeSettings = settingsSections.includes(settingsSection) ? settingsSection : "display";
  // The settings page whose body is scrolled down, if any. Another page, or the same page opened
  // again, starts at the top with no line under the heading.
  const [scrolledSettings, setScrolledSettings] = useState<SettingsSection | null>(null);
  const settingsScrolled = scrolledSettings === activeSettings;
  const holds = (roles: readonly ApiAdminRole[]) =>
    admin?.roles.some((r) => roles.includes(r)) ?? false;
  const delegations = admin?.delegations ?? [];
  const leaderGroups = admin?.leaderGroups ?? [];
  const isGroupLeader = leaderGroups.length > 0;
  // Managing goes with a role; deciding pending requests may also come from a deputy appointment or group leadership.
  const canManageUsers = holds(USER_ROLES);
  const canManageSkills = holds(SKILL_ROLES);
  const canDecideUsers = canManageUsers || delegations.includes("user") || isGroupLeader;
  const canDecideSkills = canManageSkills || delegations.includes("skill") || isGroupLeader;
  const canDecide = canDecideUsers || canDecideSkills;
  const isDeputy = delegations.length > 0;
  const historyTargets: ApiApprovalTargetType[] = [
    ...(holds(USER_HISTORY_ROLES) || delegations.includes("user") || isGroupLeader
      ? (["user"] as const)
      : []),
    ...(holds(SKILL_HISTORY_ROLES) || delegations.includes("skill") || isGroupLeader
      ? (["skill"] as const)
      : []),
    ...(holds(USER_HISTORY_ROLES) || isGroupLeader ? (["group"] as const) : []),
  ];
  const navItems = NAV_ITEMS.filter(
    (item) =>
      ("allowAll" in item && item.allowAll) ||
      holds(item.roles) ||
      ("deputies" in item && item.deputies.some((kind) => delegations.includes(kind))) ||
      ("allowLeader" in item && item.allowLeader && isGroupLeader)
  );
  const tab: NavTab =
    selectedTab === "settings" || navItems.some((item) => item.id === selectedTab)
      ? selectedTab
      : (navItems[0]?.id ?? selectedTab);

  // The rail's shapes (issue #63). The console rail is a full menu, or a strip that floats the
  // full menu open while the pointer or focus is on it; the strip is the administrator's choice
  // or what a narrow window gets. The settings keep their own rail, which a narrow window folds
  // to icons as before.
  const inSettings = tab === "settings";
  const railStrip = !inSettings && (isNarrowDesktop || railFold.folded);
  const railOpen = !railStrip || railFold.shown;
  const railIcons = inSettings && isNarrowDesktop;
  const closeRailFloat = railFold.close;
  useEffect(() => {
    // Entering the settings puts a floating rail away, so it is not open when the console returns.
    if (inSettings) closeRailFloat();
  }, [inSettings, closeRailFloat]);

  // Modal state
  const [modalAction, setModalAction] = useState<
    | { kind: "reject"; user: AdminUserListItemDto }
    | { kind: "revoke"; user: AdminUserDetailResponse }
    | { kind: "skillAccess"; user: AdminUserDetailResponse; allowed: boolean }
    | { kind: "delete"; user: AdminUserDetailResponse }
    | { kind: "twoFactorReset"; user: AdminUserDetailResponse }
    | { kind: "roles"; user: AdminUserDetailResponse; nextRoles: ApiAdminRole[] }
    | null
  >(null);
  const [modalError, setModalError] = useState<string | null>(null);

  useEffect(() => {
    document.documentElement.classList.toggle("dark", theme === "dark");
    writeStoredTheme(theme);
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = language;
    document.title = language === "en" ? "Synapse Lab Console" : "Synapse Lab Console";
    writeStoredLanguage(language);
  }, [language]);

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia("(max-width: 1199px)");
    const onChange = (e: MediaQueryListEvent) => setIsNarrowDesktop(e.matches);
    setIsNarrowDesktop(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    if (initialAdmin !== undefined) return;
    let active = true;
    api
      .getMe()
      .then((me) => {
        if (active) setAdmin(me);
      })
      .catch(() => {
        if (active) setAdmin(null);
      })
      .finally(() => {
        if (active) setCheckingSession(false);
      });
    return () => {
      active = false;
    };
  }, [api, initialAdmin]);

  const fail = useCallback(
    (e: unknown, title: string) => setFailure(describeFailure(e, title, language)),
    [language]
  );

  const refreshSummary = useCallback(async () => {
    const seq = ++summarySeq.current;
    if (!canDecide) {
      setPendingCount(null);
      setPendingSkillCount(null);
      setDeletionsEnabled(false);
      setPendingUserDeletionCount(null);
      setPendingGroupCount(null);
      setPendingReactivationCount(null);
      setPendingDeviceResetCount(null);
      setPendingRecoveryCount(null);
      return;
    }
    try {
      const res = await api.getApprovalSummary();
      if (seq === summarySeq.current) {
        setPendingCount(res.pendingUsers ?? null);
        // The badge counts versions and deletion requests together.
        setPendingSkillCount(
          res.pendingSkills == null && res.pendingSkillDeletions == null
            ? null
            : (res.pendingSkills ?? 0) + (res.pendingSkillDeletions ?? 0)
        );
        setDeletionsEnabled(res.pendingSkillDeletions != null);
        setPendingUserDeletionCount(res.pendingUserDeletions ?? null);
        setPendingGroupCount(res.pendingGroupRequests ?? null);
        setPendingReactivationCount(res.pendingUserReactivations ?? null);
        setPendingDeviceResetCount(res.pendingDeviceResets ?? null);
        setPendingRecoveryCount(res.pendingRecoveryRequests ?? null);
        // An appointment can lapse or be added while the console is open; the counts show it.
        if (
          isDeputy &&
          ((res.pendingUsers != null) !== canDecideUsers ||
            (res.pendingSkills != null) !== canDecideSkills)
        ) {
          setAdmin(await api.getMe());
        }
      }
    } catch (e) {
      // Polling does not keep the session alive, so a session ended by an administrator or by
      // the idle timeout shows up here too; the idle sign-out usually notices first.
      // The count needs no particular role, so `403` means no permission is left at all.
      if (
        seq === summarySeq.current &&
        e instanceof ApiClientError &&
        (e.status === 401 || e.status === 403)
      ) {
        onSessionEnd();
      }
      // Other failures leave the last confirmed count; the active screen reports its own errors.
    }
  }, [api, canDecide, canDecideUsers, canDecideSkills, isDeputy, onSessionEnd]);

  useEffect(() => {
    void refreshSummary();
  }, [refreshSummary, selectedTab]);

  useEffect(() => {
    if (!canDecide) return;
    const refresh = () => void refreshSummary();
    const timer = window.setInterval(refresh, SUMMARY_POLL_MS);
    window.addEventListener("focus", refresh);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", refresh);
    };
  }, [canDecide, refreshSummary]);

  // Signs out once the console has gone unused for the account's idle timeout.
  const sessionChanged = useIdleSignOut(api, admin !== null, () => onSessionEnd({ idle: true }));

  /** Bumped by every first-page load, so a late page from an older list is dropped. */
  const pendingSeq = useRef(0);

  /**
   * Loads the first page of pending requests. A `background` reload follows a count change
   * seen by polling: it keeps the checked rows that are still pending, and reports nothing.
   */
  const loadPending = useCallback(
    async function loadPendingPage(background = false, index = 0): Promise<void> {
      if (!background) void refreshSummary();
      // Deletion requests have their own list, which loads itself.
      if (pendingKind === "deletion") return;
      const seq = ++pendingSeq.current;
      const { from, to } = periodRange(pendingFilters.period);
      const bounds = {
        q: pendingFilters.q || undefined,
        from: localDayBoundary(from, "start"),
        to: localDayBoundary(to, "end"),
      };
      // "All" reads the merged queue; the server leaves deletion requests out for anyone but a
      // system administrator.
      const fetchPage = async (cursor: string | undefined) => {
        if (pendingKind === "") {
          const res = await api.listUserQueue({ ...bounds, cursor });
          const rows = res.items.flatMap((entry): PendingRow[] => {
            if (entry.kind === "DELETION" && entry.deletionRequest)
              return [{ kind: "deletion", key: entry.deletionRequest.id, request: entry.deletionRequest }];
            if (entry.kind === "SIGNUP" && entry.user)
              return [{ kind: "signup", key: entry.user.id, user: entry.user }];
            if (
              (entry.kind === "GROUP_CREATE" || entry.kind === "GROUP_DELETE") &&
              entry.groupRequest
            )
              return [{ kind: "group", key: entry.groupRequest.id, request: entry.groupRequest }];
            if (entry.kind === "REACTIVATION" && entry.reactivationRequest)
              return [
                {
                  kind: "reactivation",
                  key: entry.reactivationRequest.id,
                  request: entry.reactivationRequest,
                },
              ];
            if (entry.kind === "DEVICE_RESET" && entry.deviceResetRequest)
              return [
                {
                  kind: "device_reset",
                  key: entry.deviceResetRequest.id,
                  request: entry.deviceResetRequest,
                },
              ];
            if (entry.kind === "RECOVERY" && entry.recoveryRequest)
              return [
                {
                  kind: "recovery",
                  key: entry.recoveryRequest.id,
                  request: entry.recoveryRequest,
                },
              ];
            return [];
          });
          return { ...res, items: rows };
        }
        if (pendingKind === "reactivation") {
          const res = await api.listReactivationRequests({ ...bounds, cursor });
          return {
            ...res,
            items: res.items.map(
              (request): PendingRow => ({ kind: "reactivation", key: request.id, request })
            ),
          };
        }
        if (pendingKind === "device_reset") {
          const res = await api.listDeviceResetRequests({ ...bounds, cursor });
          return {
            ...res,
            items: res.items.map(
              (request): PendingRow => ({ kind: "device_reset", key: request.id, request })
            ),
          };
        }
        if (pendingKind === "recovery") {
          const res = await api.listRecoveryRequests({ ...bounds, cursor });
          return {
            ...res,
            items: res.items.map(
              (request): PendingRow => ({ kind: "recovery", key: request.id, request })
            ),
          };
        }
        if (pendingKind === "group_create" || pendingKind === "group_delete") {
          const res = await api.listGroupRequests({
            ...bounds,
            kind: pendingKind === "group_create" ? "CREATE" : "DELETE",
            status: "PENDING",
            cursor,
          });
          return {
            ...res,
            items: res.items.map(
              (request): PendingRow => ({ kind: "group", key: request.id, request })
            ),
          };
        }
        const res = await api.listUsers({ ...bounds, status: "PENDING", kind: pendingKind, cursor });
        return {
          ...res,
          items: res.items.map((user): PendingRow => ({ kind: "signup", key: user.id, user })),
        };
      };
      const res = await fetchPage(await pendingPager.cursorUpTo(index, fetchPage));
      if (seq !== pendingSeq.current) return;
      // A page emptied by decisions steps back to the one before.
      if (!pendingPager.loaded(index, res)) return loadPendingPage(background, index - 1);
      const stillPending = (id: string) =>
        res.items.some((row) => row.kind === "signup" && row.key === id);
      setPendingRows(res.items);
      setSelectedPendingIds((prev) =>
        background ? new Set([...prev].filter(stillPending)) : new Set()
      );
      setSelectedPendingDetail((prev) => (prev && stillPending(prev.id) ? prev : null));
      setCheckedPendingDeletions((prev) => {
        const listed = new Set(
          res.items.flatMap((row) => (row.kind === "deletion" ? [row.key] : []))
        );
        return background ? new Set([...prev].filter((id) => listed.has(id))) : new Set();
      });
      setSelectedPendingDeletion((prev) =>
        prev && res.items.some((row) => row.kind === "deletion" && row.key === prev.id)
          ? prev
          : null
      );
      setSelectedPendingGroupRequest((prev) =>
        prev && res.items.some((row) => row.kind === "group" && row.key === prev.id)
          ? prev
          : null
      );
      setSelectedReactivation((prev) =>
        prev && res.items.some((row) => row.kind === "reactivation" && row.key === prev.id)
          ? prev
          : null
      );
      setSelectedDeviceReset((prev) =>
        prev && res.items.some((row) => row.kind === "device_reset" && row.key === prev.id)
          ? prev
          : null
      );
      setSelectedRecovery((prev) =>
        prev && res.items.some((row) => row.kind === "recovery" && row.key === prev.id)
          ? prev
          : null
      );
    },
    [api, refreshSummary, pendingFilters, pendingKind, pendingPager.cursorUpTo, pendingPager.loaded]
  );

  // The rail count is polled; when it moves while the queue is open, the list follows it.
  const pendingQueueCount =
    pendingCount === null &&
    pendingUserDeletionCount === null &&
    pendingGroupCount === null &&
    pendingReactivationCount === null &&
    pendingDeviceResetCount === null &&
    pendingRecoveryCount === null
      ? null
      : (pendingCount ?? 0) +
        (pendingUserDeletionCount ?? 0) +
        (pendingGroupCount ?? 0) +
        (pendingReactivationCount ?? 0) +
        (pendingDeviceResetCount ?? 0) +
        (pendingRecoveryCount ?? 0);
  const lastPendingCount = useRef<number | null>(null);
  useEffect(() => {
    const previous = lastPendingCount.current;
    lastPendingCount.current = pendingQueueCount;
    if (tab !== "pending" || previous === null || pendingQueueCount === null) return;
    if (previous === pendingQueueCount) return;
    // A failed background reload leaves the list as it was, unannounced: the refresh button or
    // the next count change loads it again, and an ended session shows up through the poll.
    loadPending(true, pendingPager.page).catch(() => undefined);
  }, [pendingQueueCount, tab, loadPending]);

  /** Loads page `index` of the user list, and the summary, which ignores the list's filters. */
  const loadUsers = useCallback(
    async function loadUsersPage(index = 0): Promise<void> {
      const fetchPage = (cursor: string | undefined) =>
        api.listUsers({
          status: statusFilter || undefined,
          q: userQuery || undefined,
          skillAccess: skillAccessFilter || undefined,
          managed: true,
          cursor,
        });
      const cursor = await usersPager.cursorUpTo(index, fetchPage);
      const [res, summary] = await Promise.all([fetchPage(cursor), api.getUserSummary()]);
      setUserSummary(summary);
      if (!usersPager.loaded(index, res)) return loadUsersPage(index - 1);
      setUsers(res.items);
    },
    [api, statusFilter, userQuery, skillAccessFilter, usersPager.cursorUpTo, usersPager.loaded]
  );

  const loadAudits = useCallback(
    async function loadAuditsPage(index = 0): Promise<void> {
      const { from, to } = periodRange(auditFilters.period);
      const fetchPage = (cursor: string | undefined) =>
        api.listAuditLogs({
          outcome: auditFilters.outcome || undefined,
          q: auditFilters.q || undefined,
          from: localDayBoundary(from, "start"),
          to: localDayBoundary(to, "end"),
          cursor,
        });
      const res = await fetchPage(await auditPager.cursorUpTo(index, fetchPage));
      if (!auditPager.loaded(index, res)) return loadAuditsPage(index - 1);
      setAuditLogs(res.items);
    },
    [api, auditFilters, auditPager.cursorUpTo, auditPager.loaded]
  );

  const refreshActiveTab = useCallback(async () => {
    if (!admin) return;
    try {
      if (tab === "pending") await loadPending();
      if (tab === "users") await loadUsers();
      if (tab === "audit") await loadAudits();
    } catch (e) {
      fail(e, t.common.screenLoadFailed(t.rail.tabs[tab]));
    }
  }, [admin, tab, loadPending, loadUsers, loadAudits, t, fail]);

  useEffect(() => {
    if (admin) {
      void refreshActiveTab();
    }
  }, [admin, refreshActiveTab]);

  /** The refresh button: reloads the page on screen rather than going back to the first. */
  async function refreshCurrentPage() {
    try {
      if (tab === "pending") await loadPending(false, pendingPager.page);
      if (tab === "users") await loadUsers(usersPager.page);
      if (tab === "audit") await loadAudits(auditPager.page);
    } catch (e) {
      fail(e, t.common.screenLoadFailed(t.rail.tabs[tab]));
    }
  }

  /** The queue's refresh button: starts over with nothing ticked and no detail open. */
  async function refreshPendingQueue() {
    setSelectedPendingIds(new Set());
    setCheckedPendingDeletions(new Set());
    setSelectedPendingDetail(null);
    setSelectedPendingDeletion(null);
    setSelectedPendingGroupRequest(null);
    setSelectedReactivation(null);
    setSelectedDeviceReset(null);
    setSelectedRecovery(null);
    await refreshCurrentPage();
  }

  const reloadPendingPage = () => loadPending(false, pendingPager.page);

  /** Moves between pages; a failure is announced like any screen load. */
  async function pagePending(index: number) {
    try {
      await loadPending(false, index);
    } catch (e) {
      fail(e, t.common.screenLoadFailed(t.rail.tabs.pending));
    }
  }

  async function pageUsers(index: number) {
    try {
      await loadUsers(index);
    } catch (e) {
      fail(e, t.common.screenLoadFailed(t.rail.tabs.users));
    }
  }

  async function pageAudits(index: number) {
    try {
      await loadAudits(index);
    } catch (e) {
      fail(e, t.common.screenLoadFailed(t.rail.tabs.audit));
    }
  }
  const reloadUsersPage = () => loadUsers(usersPager.page);

  async function handleLoginSubmit() {
    if (!loginId.trim() || !loginPassword || loggingIn) return;
    setLoggingIn(true);
    setLoginError(null);
    setLoginNotice(null);
    setActivationError(null);
    dormantCredentials.current = null;
    try {
      const me = await api.login(loginId.trim(), loginPassword);
      writeRememberedLoginId(rememberId ? loginId.trim() : null);
      setLoginPassword("");
      setAdmin(me);
    } catch (e) {
      // An account that is not approved is told so in words, not as a failure (ADR-0044).
      const notice = e instanceof ApiClientError ? loginNoticeOf(e.body.code, e.body.details) : null;
      if (notice) {
        // The password matched, so the ID is a real one and may be kept as well.
        writeRememberedLoginId(rememberId ? loginId.trim() : null);
        if (notice.kind === "dormant") {
          dormantCredentials.current = { loginId: loginId.trim(), password: loginPassword };
        }
        setLoginPassword("");
        setLoginNotice(notice);
      } else {
        setLoginError(errorMessage(e, t.login.fallbackError, language));
      }
    } finally {
      setLoggingIn(false);
    }
  }

  async function handleActivationRequest(reason: string) {
    const credentials = dormantCredentials.current;
    if (!credentials || requestingActivation) return;
    setRequestingActivation(true);
    setActivationError(null);
    try {
      await api.requestReactivation(credentials.loginId, credentials.password, reason);
      dormantCredentials.current = null;
      setLoginNotice({ kind: "dormant", requestPending: true, rejectionReason: "" });
    } catch (e) {
      if (e instanceof ApiClientError && e.body.code === "reactivation_request_pending") {
        dormantCredentials.current = null;
        setLoginNotice({ kind: "dormant", requestPending: true, rejectionReason: "" });
      } else {
        setActivationError(errorMessage(e, t.login.notice.dormantFailed, language));
      }
    } finally {
      setRequestingActivation(false);
    }
  }

  /** Reloads after a confirmed change. A failure here must not read as the change failing. */
  async function reload(work: () => Promise<unknown>) {
    try {
      await work();
    } catch (e) {
      const { title, details } = describeFailure(e, t.common.reloadFailed, language);
      setFailure({ title, details: [t.common.changeApplied, ...details].slice(0, 3) });
    }
  }

  /** Runs a change made with one click; only its failure is announced. */
  async function applyChange(
    change: () => Promise<unknown>,
    failed: string,
    refresh?: () => Promise<unknown>
  ) {
    try {
      await change();
    } catch (e) {
      fail(e, failed);
      return;
    }
    if (refresh) await reload(refresh);
  }

  async function refreshUser(userId: string) {
    const detail = await api.getUserDetail(userId);
    // The administrator may have chosen somebody else while this was on its way.
    setSelectedUser((prev) => (prev && prev.id !== userId ? prev : detail));
    await reloadUsersPage();
  }

  async function run(key: string, work: () => Promise<unknown>) {
    setRunning(key);
    try {
      await work();
    } finally {
      setRunning(null);
    }
  }

  /** How a one-click button looks and locks while the change named `key`, or another, runs. */
  const whileRunning = (key: string) => ({
    busy: running === key,
    busyText: t.common.processing,
    disabled: running !== null,
  });

  async function resetPassword(userId: string, loginId: string) {
    try {
      setTempPassword({ loginId, issued: await api.resetPassword(userId) });
    } catch (e) {
      fail(e, t.users.resetPasswordFailed(loginId));
      return;
    }
    // The reset ended the sessions and moved the row version on.
    await reload(() => refreshUser(userId));
  }

  function openUserDetail(
    userId: string,
    failed: string,
    show: (detail: AdminUserDetailResponse) => void
  ) {
    void api
      .getUserDetail(userId)
      .then(show)
      .catch((e) => fail(e, failed));
  }

  async function handleApprove(user: Pick<AdminUserListItemDto, "id" | "loginId" | "version">) {
    await run(`approve:${user.id}`, () =>
      applyChange(
        () => api.approveUser(user.id, user.version),
        t.pending.approveFailed(user.loginId),
        reloadPendingPage
      )
    );
  }

  /** One failure notice naming the refused requests and why; nothing when all went through. */
  function refusalNotice(
    refused: { loginId: string; code: string }[],
    total: number,
    withDeletions: boolean
  ): Failure | null {
    if (refused.length === 0) return null;
    const title = withDeletions
      ? t.pending.bulkRefusedAny(refused.length, total)
      : t.pending.bulkRefused(refused.length, total);
    const codes = new Set(refused.map((r) => r.code));
    const [code] = codes;
    const cause =
      codes.size === 1 && code
        ? describeFailure(new ApiClientError(400, { code, message: "" }), title, language).details
        : [t.pending.bulkMixedReason, t.pending.bulkAction];
    return {
      title,
      details: [...cause.slice(0, 2), t.pending.bulkRefusedList(refused.map((r) => r.loginId))],
    };
  }

  function chosenPending() {
    if (pendingKind === "deletion") {
      return {
        signups: [],
        deletions: pendingDeletionItems.filter((d) => checkedPendingDeletions.has(d.id)),
      };
    }
    return {
      signups: pendingUsers.filter((u) => selectedPendingIds.has(u.id)),
      deletions: pendingRows.flatMap((row) =>
        row.kind === "deletion" && checkedPendingDeletions.has(row.key) ? [row.request] : []
      ),
    };
  }

  /** Account deletions are irreversible, so ticking one asks for the password first. */
  function handleBulkApprove() {
    const { signups, deletions } = chosenPending();
    if (deletions.length > 0) {
      setModalError(null);
      setBulkDeletionConfirm(true);
    } else if (signups.length > 0) {
      void approveChosenPending();
    }
  }

  async function confirmBulkWithDeletions(payload: { reauthPassword: string }) {
    setSubmitting(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
    } catch (e) {
      setModalError(errorMessage(e, t.common.requestFailed, language));
      return;
    } finally {
      setSubmitting(false);
    }
    setBulkDeletionConfirm(false);
    await approveChosenPending();
  }

  async function approveChosenPending() {
    const { signups, deletions } = chosenPending();
    const total = signups.length + deletions.length;
    if (total === 0) return;
    await run("bulk-approve", async () => {
      const refused: { loginId: string; code: string }[] = [];
      try {
        if (signups.length > 0) {
          const res = await api.bulkApprove({
            items: signups.map((u) => ({ userId: u.id, version: u.version })),
          });
          for (const r of res.results.filter((r) => !r.ok)) {
            const loginId = signups.find((u) => u.id === r.userId)?.loginId ?? r.userId;
            refused.push({ loginId, code: r.errorCode ?? "" });
          }
        }
        if (deletions.length > 0) {
          const res = await api.bulkApproveUserDeletions({
            items: deletions.map((d) => ({ userId: d.userId, requestId: d.id, version: d.version })),
          });
          for (const r of res.results.filter((r) => !r.ok)) {
            const loginId = deletions.find((d) => d.id === r.requestId)?.loginId ?? r.userId;
            refused.push({ loginId, code: r.errorCode ?? "" });
          }
        }
      } catch (e) {
        fail(e, t.pending.bulkApproveFailed(total));
        setPendingDeletionReload((n) => n + 1);
        await reload(reloadPendingPage);
        return;
      }
      setPendingDeletionReload((n) => n + 1);
      await reload(reloadPendingPage);
      const refusal = refusalNotice(refused, total, deletions.length > 0);
      if (refusal) setFailure(refusal);
    });
  }

  async function handleModalConfirm(payload: { reason: string; reauthPassword: string }) {
    if (!modalAction) return;
    setSubmitting(true);
    setModalError(null);
    try {
      if (modalAction.kind === "reject") {
        await api.rejectUser(modalAction.user.id, modalAction.user.version, payload.reason);
        setModalAction(null);
        await reload(reloadPendingPage);
      } else if (modalAction.kind === "revoke") {
        await api.revokeUser(modalAction.user.id, modalAction.user.version, payload.reason);
        setModalAction(null);
        await reload(() => refreshUser(modalAction.user.id));
      } else if (modalAction.kind === "skillAccess") {
        await api.setSkillAccess(
          modalAction.user.id,
          modalAction.user.version,
          modalAction.allowed,
          payload.reason
        );
        setModalAction(null);
        await reload(() => refreshUser(modalAction.user.id));
      } else if (modalAction.kind === "delete") {
        await api.reauth(payload.reauthPassword);
        await api.deleteUser(modalAction.user.id, {
          version: modalAction.user.version,
          reason: payload.reason,
          assetDisposition: "dispose",
        });
        setModalAction(null);
        setSelectedUser(null);
        await reload(reloadUsersPage);
        void refreshSummary();
      } else if (modalAction.kind === "twoFactorReset") {
        await api.reauth(payload.reauthPassword);
        await api.resetTwoFactorDevice(modalAction.user.id, payload.reason);
        setModalAction(null);
        await reload(() => refreshUser(modalAction.user.id));
      } else if (modalAction.kind === "roles") {
        await api.reauth(payload.reauthPassword);
        await api.updateRoles(modalAction.user.id, modalAction.user.version, modalAction.nextRoles);
        setModalAction(null);
        await reload(() => refreshUser(modalAction.user.id));
      }
    } catch (e) {
      setModalError(errorMessage(e, t.common.requestFailed, language));
    } finally {
      setSubmitting(false);
    }
  }

  if (untrustedPreviewText !== undefined && !admin) {
    return (
      <main className="mx-auto max-w-[720px] px-6 py-10">
        <pre data-testid="plain-text-preview" className="font-mono text-xs">
          {untrustedPreviewText}
        </pre>
      </main>
    );
  }

  if (checkingSession) {
    return (
      <main className="flex min-h-screen items-center justify-center bg-[var(--surface-canvas)] text-[13px] text-[var(--text-muted)]">
        {t.common.checkingSession}
      </main>
    );
  }

  if (!admin) {
    return (
      <main className="flex min-h-screen items-center justify-center bg-[var(--surface-canvas)] px-6">
        <div className="w-full max-w-sm">
          <div className="mb-3 flex justify-end">
            <LanguageSwitch
              value={language}
              onChange={setLanguage}
              label={t.settings.languageAria}
              options={LANGUAGE_OPTIONS}
            />
          </div>
          <div className="w-full rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-6">
            <div className="flex items-center gap-2.5">
              <span className="flex h-8 w-8 items-center justify-center rounded-[var(--radius-md)] bg-[var(--accent-primary)] text-[var(--accent-primary-fg)]">
                <ShieldCheck className="h-4 w-4" strokeWidth={2.2} aria-hidden="true" />
              </span>
              <div>
                <h1 className="text-[16px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
                  {t.login.title}
                </h1>
                <p className="text-[12px] text-[var(--text-muted)]">{t.login.subtitle}</p>
              </div>
            </div>

            <div className="mt-5 space-y-3.5">
              {idleSignOut && (
                <p
                  role="status"
                  className="rounded-[var(--radius-sm)] border border-[var(--status-info)] bg-[var(--status-info-soft)] px-3 py-2 text-[12px] text-[var(--text-primary)]"
                >
                  {t.login.idleSignedOut}
                </p>
              )}
              <div>
                <label
                  htmlFor="admin-login-id"
                  className="block text-[12px] font-semibold text-[var(--text-primary)]"
                >
                  {t.login.loginId}
                </label>
                <input
                  id="admin-login-id"
                  type="text"
                  autoComplete="username"
                  value={loginId}
                  onChange={(e) => setLoginId(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !isImeComposing(e)) void handleLoginSubmit();
                  }}
                  className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                />
              </div>
              <div>
                <label
                  htmlFor="admin-login-password"
                  className="block text-[12px] font-semibold text-[var(--text-primary)]"
                >
                  {t.login.password}
                </label>
                <input
                  id="admin-login-password"
                  type="password"
                  autoComplete="off"
                  readOnly={!loginPasswordArmed}
                  onFocus={() => setLoginPasswordArmed(true)}
                  data-1p-ignore
                  data-lpignore="true"
                  data-bwignore
                  data-form-type="other"
                  value={loginPassword}
                  onChange={(e) => setLoginPassword(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !isImeComposing(e)) void handleLoginSubmit();
                  }}
                  className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                />
              </div>
              <label className="flex items-center gap-2 text-[13px] text-[var(--text-primary)]">
                <input
                  type="checkbox"
                  checked={rememberId}
                  onChange={(e) => {
                    setRememberId(e.target.checked);
                    // Clearing the box forgets the ID at once, even if nobody signs in.
                    if (!e.target.checked) writeRememberedLoginId(null);
                  }}
                />
                {t.login.rememberId}
              </label>

              {loginNotice?.kind === "dormant" ? (
                <DormantNoticeCard
                  notice={loginNotice}
                  t={t.login}
                  submitting={requestingActivation}
                  error={activationError}
                  onRequest={(reason) => void handleActivationRequest(reason)}
                />
              ) : (
                loginNotice && <LoginNoticeCard notice={loginNotice} t={t.login} />
              )}
              {loginError && (
                <p
                  role="alert"
                  className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
                >
                  {loginError}
                </p>
              )}

              <BusyButton
                onClick={() => void handleLoginSubmit()}
                disabled={loggingIn || !loginId.trim() || !loginPassword}
                busy={loggingIn}
                busyText={t.login.submitting}
                className="btn-primary w-full rounded-[var(--radius-md)] px-4 py-2 text-[13px] font-semibold disabled:opacity-40"
              >
                {t.login.submit}
              </BusyButton>
            </div>
            <LoginLinks t={t.login} />
          </div>
        </div>
      </main>
    );
  }


  function openSettings(section?: SettingsSection) {
    if (section) setSettingsSection(section);
    if (tab !== "settings") setReturnTab(tab);
    setScrolledSettings(null);
    setTab("settings");
  }

  async function signOut() {
    try {
      await api.logout();
      onSessionEnd();
    } catch (e) {
      // The session is still there: say so instead of leaving the button looking dead.
      setFailure(describeFailure(e, t.account.logoutFailed, language));
    }
  }

  // The rail's way back and the sheet's X both return to the screen the settings were opened from.
  function closeSettings() {
    setTab(returnTab);
  }

  const shellStyle = {
    "--active-rail-width": railStrip
      ? "var(--rail-strip-width)"
      : railIcons
        ? "var(--rail-collapsed-width)"
        : `${rail.width}px`,
  } as CSSProperties;

  return (
    <div
      className={`console-shell ${rail.isDragging ? "console-shell-resizing" : ""}`}
      style={shellStyle}
    >
      {/* A folded rail floats over the page from here, so the page never moves when it opens. */}
      <div className="relative h-full min-h-0 min-w-0">
      <aside
        data-testid="rail"
        data-rail={railStrip ? (railFold.floating ? "floating" : "strip") : "full"}
        {...(railStrip ? railFold.handlers : {})}
        style={
          railStrip
            ? { width: railFold.floating ? `${rail.width}px` : "var(--rail-strip-width)" }
            : undefined
        }
        className={`flex h-full min-h-0 flex-col overflow-hidden border-r border-[var(--border-default)] bg-[var(--surface-rail)] ${
          railStrip
            ? `rail-float absolute inset-y-0 left-0 z-30 ${
                railFold.floating ? "shadow-[var(--shadow-popover)]" : ""
              }`
            : "relative"
        }`}
      >
        {!railStrip && !railIcons && (
          <ResizeHandle
            separatorProps={rail.separatorProps}
            isDragging={rail.isDragging}
            ariaLabel={t.common.sidebarResize}
            title={t.common.dragToResizeTitle}
            placement="right-0"
            lineAt="end"
          />
        )}
        {/* The floating rail keeps its full width while the aside grows or shrinks around it, so
            nothing reflows during the transition. */}
        <div
          data-testid="rail-content"
          className="flex min-h-0 flex-1 flex-col"
          style={railStrip && railOpen ? { width: `${rail.width}px` } : undefined}
        >
        {tab === "settings" ? (
          <SettingsNav
            sections={settingsSections}
            active={activeSettings}
            collapsed={railIcons}
            lang={language}
            onSelect={setSettingsSection}
            onBack={closeSettings}
          />
        ) : !railOpen ? (
          // The folded strip: nothing but the way to open the rail. On a narrow window opening it
          // for good would crowd the ledger, so there it only floats the rail open.
          <div className="flex shrink-0 justify-center py-3">
            <button
              type="button"
              data-testid="rail-open"
              onClick={() => (isNarrowDesktop ? railFold.open() : railFold.setFolded(false))}
              aria-label={isNarrowDesktop ? t.common.railOpen : t.common.railExpand}
              title={isNarrowDesktop ? t.common.railOpen : t.common.railExpand}
              className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
            >
              <ChevronsRight className="h-[18px] w-[18px]" strokeWidth={2} aria-hidden="true" />
            </button>
          </div>
        ) : (
        <>
        <div className="flex shrink-0 items-center justify-between gap-2 px-3 py-3">
          <div className="flex min-w-0 items-center gap-2">
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[var(--radius-md)] bg-[var(--accent-primary)] text-[var(--accent-primary-fg)]">
              <ShieldCheck className="h-4 w-4" strokeWidth={2.2} aria-hidden="true" />
            </span>
            <span className="truncate text-[13.5px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
              {t.common.brandName}
            </span>
          </div>
          {/* A narrow window keeps the rail folded, so it has nothing to fold or unfold. */}
          {!isNarrowDesktop && (
            <button
              type="button"
              data-testid="rail-fold"
              onClick={() => railFold.setFolded(!railFold.folded)}
              aria-label={railFold.folded ? t.common.railExpand : t.common.railCollapse}
              title={railFold.folded ? t.common.railExpand : t.common.railCollapse}
              className="shrink-0 rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
            >
              {railFold.folded ? (
                <ChevronsRight className="h-[18px] w-[18px]" strokeWidth={2} aria-hidden="true" />
              ) : (
                <ChevronsLeft className="h-[18px] w-[18px]" strokeWidth={2} aria-hidden="true" />
              )}
            </button>
          )}
        </div>

        <nav
          aria-label={t.common.navAriaLabel}
          className="min-h-0 flex-1 space-y-4 overflow-y-auto px-2.5 py-4"
        >
          {NAV_GROUPS.map((groupKey) => {
            const groupItems = navItems.filter((item) => item.group === groupKey);
            if (groupItems.length === 0) return null;
            return (
              <div key={groupKey}>
                <div className="mb-1.5 px-2.5 text-[11px] font-semibold text-[var(--text-muted)]">
                  {t.rail.groups[groupKey]}
                </div>
                <div className="space-y-0.5">
                  {groupItems.map(({ id, Icon }) => {
                    const active = tab === id;
                    const label = t.rail.tabs[id];
                    const waiting =
                      id === "pending"
                        ? (pendingCount ?? 0) +
                          (pendingUserDeletionCount ?? 0) +
                          (pendingGroupCount ?? 0) +
                          (pendingReactivationCount ?? 0) +
                          (pendingDeviceResetCount ?? 0) +
                          (pendingRecoveryCount ?? 0)
                        : id === "reviews"
                          ? (pendingSkillCount ?? 0)
                          : 0;
                    const description =
                      waiting > 0 ? `${label}, ${t.rail.pendingBadge(waiting)}` : label;
                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={() => {
                          setLinkedSkillId(undefined);
                          setLinkedGroupId(undefined);
                          setTab(id);
                        }}
                        title={description}
                        aria-label={waiting > 0 ? description : undefined}
                        aria-current={active ? "page" : undefined}
                        className={`relative flex w-full items-center justify-between rounded-[var(--radius-md)] px-2.5 py-2 text-[12.5px] ${
                          active
                            ? "border border-[var(--nav-selected-border)] bg-[var(--nav-selected)] font-semibold text-[var(--text-primary)]"
                            : "border border-transparent font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <span className="flex min-w-0 items-center gap-2">
                          <Icon
                            className={`h-4 w-4 shrink-0 ${
                              active ? "text-[var(--text-primary)]" : "text-[var(--text-muted)]"
                            }`}
                            strokeWidth={2}
                            aria-hidden="true"
                          />
                          <span className="truncate">{label}</span>
                        </span>
                        {waiting > 0 && (
                          <span
                            data-testid="pending-badge"
                            aria-hidden="true"
                            className="tabular-nums min-w-5 rounded-full bg-[var(--count-bg)] px-1.5 py-0.5 text-center text-[11px] font-bold leading-[16px] text-[var(--count-fg)]"
                          >
                            {waiting}
                          </span>
                        )}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </nav>

        <div className="shrink-0 p-2.5" data-testid="rail-footer">
          {(() => {
            const avatar = admin.avatar ?? "initial";
            const permissions = permissionLabels(admin, language);
            const accountTitle = t.settings.sections.account.title;
            const logoutButton = (
              <button
                type="button"
                onClick={() => void signOut()}
                aria-label={t.common.logout}
                title={t.common.logout}
                className="shrink-0 rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
              >
                <LogOut className="mx-auto h-4 w-4" strokeWidth={2} aria-hidden="true" />
              </button>
            );
            return (
              <div className="flex items-center justify-between gap-1 rounded-[var(--radius-md)] bg-[var(--surface-subtle)] p-1.5">
                <button
                  type="button"
                  onClick={() => openSettings("account")}
                  title={accountTitle}
                  data-testid="rail-profile"
                  className="flex min-w-0 flex-1 items-center gap-2.5 rounded-[var(--radius-sm)] px-1.5 py-1 text-left transition-colors hover:bg-[var(--surface-hover)] focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--accent-primary)]"
                >
                  <Avatar avatar={avatar} loginId={admin.loginId} size={32} />
                  <span className="min-w-0">
                    <span className="block truncate text-[12.5px] font-semibold text-[var(--text-primary)]">
                      {admin.name}
                      <span className="text-[var(--text-muted)]">({admin.loginId})</span>
                    </span>
                    <span
                      data-testid="rail-permissions"
                      title={permissions.join(", ")}
                      className="block truncate text-[11px] text-[var(--text-muted)]"
                    >
                      {permissions.length > 1
                        ? t.rail.permissionsMore(permissions[0], permissions.length - 1)
                        : permissions[0]}
                    </span>
                  </span>
                </button>
                {logoutButton}
              </div>
            );
          })()}
          <div
            className="mt-2 flex justify-between gap-1 border-t border-[var(--border-default)] pt-2"
          >
            <button
              type="button"
              onClick={() => openSettings()}
              aria-label={t.rail.tabs.settings}
              title={t.rail.tabs.settings}
              className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] transition-colors hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
            >
              <Settings className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
            </button>
            {/* Shows nothing yet; what it should show is issue #75. */}
            <button
              type="button"
              disabled
              aria-label={t.rail.info}
              title={t.rail.infoSoon}
              className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] opacity-60"
            >
              <CircleHelp className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
            </button>
          </div>
        </div>
        </>
        )}
        </div>
      </aside>
      </div>

      <div className="flex h-full min-h-0 min-w-0 flex-col p-3">
        <main className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
          {failure && (
            <div className="shrink-0 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] px-6 py-3">
              <FailureBanner failure={failure} lang={language} onClose={() => setFailure(null)} />
            </div>
          )}

          {tab === "pending" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.pending.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.pending.subtitle}
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <BusyButton
                    {...whileRunning("bulk-approve")}
                    onClick={handleBulkApprove}
                    className="btn-outline rounded-[var(--radius-md)] px-3.5 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                    disabled={
                      selectedPendingIds.size + checkedPendingDeletions.size === 0 ||
                      running !== null
                    }
                  >
                    {t.pending.bulkApprove(selectedPendingIds.size + checkedPendingDeletions.size)}
                  </BusyButton>
                </div>
              </div>

              <ListToolbar>
                <FilterMenu<PendingKind>
                  label={t.pending.kindFilterLabel}
                  menuLabel={t.pending.kindAria}
                  value={pendingKind}
                  options={(
                    [
                      "",
                      "signup",
                      "resubmit",
                      "reactivation",
                      "device_reset",
                      ...(pendingRecoveryCount != null ? (["recovery"] as const) : []),
                      ...(pendingUserDeletionCount != null ? (["deletion"] as const) : []),
                      ...(canManageUsers ? (["group_create", "group_delete"] as const) : []),
                    ] as const
                  ).map((value) => ({
                    value,
                    label: pendingKindLabel(value),
                    // The kinds read in the menu as the pills they are in the list; `전체` stays text.
                    content: value ? (
                      <span className={PENDING_KIND_CHIP[value]}>{pendingKindLabel(value)}</span>
                    ) : undefined,
                  }))}
                  onChange={(value) => {
                    setSelectedPendingIds(new Set());
                    setCheckedPendingDeletions(new Set());
                    setSelectedPendingDetail(null);
                    setSelectedPendingDeletion(null);
                    setSelectedPendingGroupRequest(null);
                    setSelectedReactivation(null);
                    setSelectedDeviceReset(null);
                    setSelectedRecovery(null);
                    setPendingKind(value);
                  }}
                />
                <PeriodFilter
                  label={t.pending.periodLabel}
                  menuLabel={t.pending.periodAria}
                  value={pendingFilters.period}
                  initial={ALL_TIME}
                  onChange={(period) => setPendingFilters((f) => ({ ...f, period }))}
                  lang={language}
                />
                <ToolbarSearch
                  value={pendingSearch}
                  onChange={setPendingSearch}
                  onSubmit={(q) => setPendingFilters((f) => ({ ...f, q }))}
                  placeholder={t.pending.searchPlaceholder}
                  ariaLabel={t.pending.searchAria}
                  lang={language}
                />
              </ListToolbar>

              {pendingKind === "deletion" ? (
                <UserDeletionList
                  api={api}
                  lang={language}
                  query={pendingFilters.q}
                  period={pendingFilters.period}
                  pendingCount={pendingUserDeletionCount}
                  onDecided={() => void refreshSummary()}
                  onError={setFailure}
                  checked={checkedPendingDeletions}
                  onCheckedChange={setCheckedPendingDeletions}
                  onLoaded={(loaded) => {
                    setPendingDeletionItems(loaded);
                    setCheckedPendingDeletions(
                      (prev) => new Set([...prev].filter((id) => loaded.some((d) => d.id === id)))
                    );
                  }}
                  reloadToken={pendingDeletionReload}
                />
              ) : (
              <ResizableSplit
                open={
                  selectedPendingDetail !== null ||
                  selectedPendingDeletion !== null ||
                  selectedPendingGroupRequest !== null ||
                  selectedReactivation !== null ||
                  selectedDeviceReset !== null ||
                  selectedRecovery !== null
                }
                onClose={() => {
                  setSelectedPendingDetail(null);
                  setSelectedPendingDeletion(null);
                  setSelectedPendingGroupRequest(null);
                  setSelectedReactivation(null);
                  setSelectedDeviceReset(null);
                  setSelectedRecovery(null);
                }}
                closeLabel={t.common.closeDetail}
                storageKey="console:inspector-width"
                {...WIDE_INSPECTOR_SIZE}
                ariaLabel={t.pending.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="ledger-pane min-h-0 min-w-0">
                    <div className="ledger-scroll">
                      <table className="w-full border-collapse text-left text-[12.5px]">
                        <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                          <tr className="h-[38px]">
                            <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                              {t.pending.colSelect}
                            </th>
                            <th className="w-[14%] whitespace-nowrap px-4 py-2">
                              {t.pending.colKind}
                            </th>
                            <th className="px-4 py-2">{t.pending.colTarget}</th>
                            <th className="px-4 py-2">{t.pending.colInfo}</th>
                            <th className="whitespace-nowrap px-4 py-2">
                              {t.pending.colRequestedAt}
                            </th>
                          </tr>
                        </thead>
                        <tbody>
                          {pendingRows.length === 0 ? (
                            <tr>
                              <td
                                colSpan={5}
                                className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                              >
                                {t.pending.empty}
                              </td>
                            </tr>
                          ) : (
                            pendingRows.map((row) => {
                              if (row.kind === "group") {
                                const gr = row.request;
                                const open = selectedPendingGroupRequest?.id === gr.id;
                                const isDel = gr.kind === "DELETE";
                                const choose = () => {
                                  setSelectedPendingDetail(null);
                                  setSelectedPendingDeletion(null);
                                  setSelectedPendingGroupRequest(gr);
                                  setSelectedReactivation(null);
                                  setSelectedDeviceReset(null);
                                  setSelectedRecovery(null);
                                };
                                return (
                                  <tr
                                    key={`group:${gr.id}`}
                                    onClick={choose}
                                    aria-selected={open}
                                    className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                      open ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                    }`}
                                  >
                                    <td className="ledger-keep px-4 py-2.5 text-[var(--text-muted)]">
                                      -
                                    </td>
                                    <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                      <span className={isDel ? DANGER_CHIP : OK_CHIP}>
                                        {pendingKindLabel(isDel ? "group_delete" : "group_create")}
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                                      {gr.requestedName}
                                    </td>
                                    <td className="px-4 py-2.5 text-[12px] text-[var(--text-secondary)]">
                                      {gr.requesterName || "-"}{" "}
                                      {gr.requesterLoginId && (
                                        <span className="font-mono text-[var(--text-muted)]">
                                          ({gr.requesterLoginId})
                                        </span>
                                      )}
                                    </td>
                                    <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                      <Timestamp value={gr.createdAt} />
                                    </td>
                                  </tr>
                                );
                              }
                              if (row.kind === "reactivation") {
                                const r = row.request;
                                const open = selectedReactivation?.id === r.id;
                                const choose = () => {
                                  setSelectedPendingDetail(null);
                                  setSelectedPendingDeletion(null);
                                  setSelectedPendingGroupRequest(null);
                                  setSelectedDeviceReset(null);
                                  setSelectedRecovery(null);
                                  setSelectedReactivation(r);
                                };
                                return (
                                  <tr
                                    key={`reactivation:${r.id}`}
                                    onClick={choose}
                                    aria-selected={open}
                                    className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                      open ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                    }`}
                                  >
                                    <td className="ledger-keep px-4 py-2.5 text-[var(--text-muted)]">
                                      -
                                    </td>
                                    <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                      <span className={WARN_CHIP}>{pendingKindLabel("reactivation")}</span>
                                    </td>
                                    <td className="px-4 py-2.5">
                                      <span className="font-medium text-[var(--text-primary)]">
                                        {r.name || "-"}
                                      </span>{" "}
                                      <span className="font-mono text-[12px] text-[var(--text-muted)]">
                                        (<span>{r.loginId}</span>)
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5 text-[var(--text-secondary)]">
                                      {r.department ?? "-"}
                                    </td>
                                    <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                      <Timestamp value={r.requestedAt} />
                                    </td>
                                  </tr>
                                );
                              }
                              if (row.kind === "device_reset") {
                                const r = row.request;
                                const open = selectedDeviceReset?.id === r.id;
                                const choose = () => {
                                  setSelectedPendingDetail(null);
                                  setSelectedPendingDeletion(null);
                                  setSelectedPendingGroupRequest(null);
                                  setSelectedReactivation(null);
                                  setSelectedRecovery(null);
                                  setSelectedDeviceReset(r);
                                };
                                return (
                                  <tr
                                    key={`device_reset:${r.id}`}
                                    onClick={choose}
                                    aria-selected={open}
                                    className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                      open ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                    }`}
                                  >
                                    <td className="ledger-keep px-4 py-2.5 text-[var(--text-muted)]">
                                      -
                                    </td>
                                    <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                      <span className={WARN_CHIP}>{pendingKindLabel("device_reset")}</span>
                                    </td>
                                    <td className="px-4 py-2.5">
                                      <span className="font-medium text-[var(--text-primary)]">
                                        {r.name || "-"}
                                      </span>{" "}
                                      <span className="font-mono text-[12px] text-[var(--text-muted)]">
                                        (<span>{r.loginId}</span>)
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5 text-[var(--text-secondary)]">
                                      {r.department ?? "-"}
                                    </td>
                                    <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                      <Timestamp value={r.requestedAt} />
                                    </td>
                                  </tr>
                                );
                              }
                              if (row.kind === "recovery") {
                                const r = row.request;
                                const open = selectedRecovery?.id === r.id;
                                const choose = () => {
                                  setSelectedPendingDetail(null);
                                  setSelectedPendingDeletion(null);
                                  setSelectedPendingGroupRequest(null);
                                  setSelectedReactivation(null);
                                  setSelectedDeviceReset(null);
                                  setSelectedRecovery(r);
                                };
                                return (
                                  <tr
                                    key={`recovery:${r.id}`}
                                    onClick={choose}
                                    aria-selected={open}
                                    className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                      open ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                    }`}
                                  >
                                    <td className="ledger-keep px-4 py-2.5 text-[var(--text-muted)]">
                                      -
                                    </td>
                                    <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                      <span className={WARN_CHIP}>{pendingKindLabel("recovery")}</span>{" "}
                                      <span className="text-[12px] text-[var(--text-muted)]">
                                        {r.kind === "PASSWORD"
                                          ? t.pending.recoveryKindPassword
                                          : t.pending.recoveryKindLoginId}
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5">
                                      <span className="font-medium text-[var(--text-primary)]">
                                        {r.name || "-"}
                                      </span>{" "}
                                      <span className="font-mono text-[12px] text-[var(--text-muted)]">
                                        (<span>{r.loginId}</span>)
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5 text-[var(--text-secondary)]">
                                      {r.department ?? "-"}
                                    </td>
                                    <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                      <Timestamp value={r.requestedAt} />
                                    </td>
                                  </tr>
                                );
                              }
                              if (row.kind === "deletion") {
                                const r = row.request;
                                const open = selectedPendingDeletion?.id === r.id;
                                const choose = () => {
                                  setSelectedPendingDetail(null);
                                  setSelectedPendingGroupRequest(null);
                                  setSelectedReactivation(null);
                                  setSelectedDeviceReset(null);
                                  setSelectedRecovery(null);
                                  setSelectedPendingDeletion(r);
                                };
                                return (
                                  <tr
                                    key={`deletion:${r.id}`}
                                    onClick={choose}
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
                                        aria-label={t.pending.selectAria(r.loginId)}
                                        checked={checkedPendingDeletions.has(r.id)}
                                        onChange={(e) => {
                                          const next = new Set(checkedPendingDeletions);
                                          if (e.target.checked) next.add(r.id);
                                          else next.delete(r.id);
                                          setCheckedPendingDeletions(next);
                                        }}
                                      />
                                    </td>
                                    <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                      <span className={DANGER_CHIP}>{pendingKindLabel("deletion")}</span>
                                    </td>
                                    <td className="px-4 py-2.5">
                                      <span className="font-medium text-[var(--text-primary)]">
                                        {r.name || "-"}
                                      </span>{" "}
                                      <span className="font-mono text-[12px] text-[var(--text-muted)]">
                                        (<span>{r.loginId}</span>)
                                      </span>
                                    </td>
                                    <td className="px-4 py-2.5 text-[var(--text-secondary)]">
                                      {r.department ?? "-"}
                                    </td>
                                    <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                      <Timestamp value={r.requestedAt} />
                                    </td>
                                  </tr>
                                );
                              }
                              const u = row.user;
                              const selected = selectedPendingDetail?.id === u.id;
                              return (
                                <tr
                                  key={u.id}
                                  onClick={() => {
                                    setSelectedPendingDeletion(null);
                                    setSelectedPendingGroupRequest(null);
                                    setSelectedReactivation(null);
                                    setSelectedDeviceReset(null);
                                    setSelectedRecovery(null);
                                    setSelectedPendingResubmitted(Boolean(u.resubmitted));
                                    openUserDetail(u.id, t.common.detailLoadFailed(u.loginId), setSelectedPendingDetail);
                                  }}
                                  className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                    selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                  }`}
                                >
                                  <td
                                    className="ledger-keep px-4 py-2.5"
                                    onClick={(e) => e.stopPropagation()}
                                  >
                                    <input
                                      type="checkbox"
                                      aria-label={t.pending.selectAria(u.loginId)}
                                      checked={selectedPendingIds.has(u.id)}
                                      onChange={(e) => {
                                        const next = new Set(selectedPendingIds);
                                        if (e.target.checked) next.add(u.id);
                                        else next.delete(u.id);
                                        setSelectedPendingIds(next);
                                      }}
                                    />
                                  </td>
                                  <td className="ledger-keep whitespace-nowrap px-4 py-2.5">
                                    <span className={u.resubmitted ? WARN_CHIP : OK_CHIP}>
                                      {pendingKindLabel(u.resubmitted ? "resubmit" : "signup")}
                                    </span>
                                  </td>
                                  <td className="px-4 py-2.5">
                                    <span className="font-medium text-[var(--text-primary)]">
                                      {u.name}
                                    </span>{" "}
                                    <span className="font-mono text-[12px] text-[var(--text-muted)]">
                                      (<span>{u.loginId}</span>)
                                    </span>
                                  </td>
                                  <td className="px-4 py-2.5 text-[var(--text-secondary)]">
                                    <span className="inline-flex flex-wrap items-center gap-1.5">
                                      {u.requestedGroup && (
                                        <span className={OUTLINE_CHIP}>{u.requestedGroup.name}</span>
                                      )}
                                      <span>{u.department ?? (u.requestedGroup ? "" : "-")}</span>
                                    </span>
                                  </td>
                                  <td className="tabular-nums whitespace-nowrap px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                    <Timestamp value={u.createdAt} />
                                  </td>
                                </tr>
                              );
                            })
                          )}
                        </tbody>
                      </table>
                    </div>
                    <Pager
                      pager={pendingPager}
                      onPage={(index) => void pagePending(index)}
                      onRefresh={refreshPendingQueue}
                      lang={language}
                    />
                  </div>
                }
                right={
                  selectedRecovery ? (
                    <RecoveryRequestDetail
                      key={selectedRecovery.id}
                      api={api}
                      lang={language}
                      item={selectedRecovery}
                      adminId={admin.id}
                      isSystemAdmin={isSystemAdmin}
                      onClosed={async () => {
                        setSelectedRecovery(null);
                        await loadPending(false, pendingPager.page);
                      }}
                      onError={setFailure}
                    />
                  ) : selectedDeviceReset ? (
                    <DeviceResetDetail
                      key={selectedDeviceReset.id}
                      api={api}
                      lang={language}
                      item={selectedDeviceReset}
                      adminId={admin.id}
                      isSystemAdmin={isSystemAdmin}
                      onClosed={async () => {
                        setSelectedDeviceReset(null);
                        setSelectedRecovery(null);
                        await loadPending(false, pendingPager.page);
                      }}
                      onError={setFailure}
                    />
                  ) : selectedReactivation ? (
                    <ReactivationDetail
                      key={selectedReactivation.id}
                      api={api}
                      lang={language}
                      item={selectedReactivation}
                      onClosed={async () => {
                        setSelectedReactivation(null);
                        setSelectedDeviceReset(null);
                        setSelectedRecovery(null);
                        await loadPending(false, pendingPager.page);
                      }}
                      onError={setFailure}
                    />
                  ) : selectedPendingGroupRequest ? (
                    <GroupRequestDetail
                      key={selectedPendingGroupRequest.id}
                      api={api}
                      lang={language}
                      item={selectedPendingGroupRequest}
                      onClosed={async () => {
                        setSelectedPendingGroupRequest(null);
                        setSelectedReactivation(null);
                        setSelectedDeviceReset(null);
                        setSelectedRecovery(null);
                        await loadPending(false, pendingPager.page);
                      }}
                      onError={setFailure}
                    />
                  ) : selectedPendingDeletion ? (
                    <UserDeletionDetail
                      key={selectedPendingDeletion.id}
                      api={api}
                      lang={language}
                      item={selectedPendingDeletion}
                      onClosed={async () => {
                        setSelectedPendingDeletion(null);
                        await loadPending(false, pendingPager.page);
                      }}
                      onError={setFailure}
                    />
                  ) : selectedPendingDetail ? (
                    <InspectorPane
                      header={
                        <div>
                          {/* The kind of the request, as in the list; a locked account also says so. */}
                          <span className="inline-flex flex-wrap items-center gap-1.5">
                            <span className={selectedPendingResubmitted ? WARN_CHIP : OK_CHIP}>
                              {pendingKindLabel(selectedPendingResubmitted ? "resubmit" : "signup")}
                            </span>
                            {isDetailLocked(selectedPendingDetail) && (
                              <UserStatusInline
                                status={selectedPendingDetail.status}
                                locked
                                lang={language}
                                pill
                              />
                            )}
                          </span>
                          <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                            {selectedPendingDetail.name}
                          </h2>
                          <p className="font-mono text-[12px] text-[var(--text-muted)]">
                            {selectedPendingDetail.loginId}
                          </p>
                        </div>
                      }
                      footer={
                        <div className="flex flex-col gap-2">
                          <BusyButton
                            {...whileRunning(`approve:${selectedPendingDetail.id}`)}
                            onClick={() => void handleApprove(selectedPendingDetail)}
                            className="btn-outline w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
                          >
                            {t.pending.approveConfirm}
                          </BusyButton>
                          <button
                            type="button"
                            disabled={running !== null}
                            onClick={() => {
                              const matched = pendingUsers.find(
                                (item) => item.id === selectedPendingDetail.id
                              );
                              if (!matched) return;
                              setModalError(null);
                              setModalAction({ kind: "reject", user: matched });
                            }}
                            className="btn-danger w-full rounded-[var(--radius-md)] px-3.5 py-2 text-[12.5px] font-semibold disabled:opacity-40"
                          >
                            {t.pending.rejectReasonBtn}
                          </button>
                        </div>
                      }
                    >
                        <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
                          <dt className="text-[var(--text-muted)]">{t.pending.requestedAt}</dt>
                          <dd className="tabular-nums text-[var(--text-primary)]">
                            <Timestamp value={selectedPendingDetail.createdAt} />
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.pending.department}</dt>
                          <dd className="break-words text-[var(--text-primary)]">
                            {selectedPendingDetail.department ?? "-"}
                          </dd>
                          {/* Masked until the audited reveal (ADR-0026). */}
                          <ContactRows
                            key={`${selectedPendingDetail.id}:${selectedPendingDetail.version}`}
                            emailMasked={selectedPendingDetail.emailMasked}
                            phoneMasked={selectedPendingDetail.phoneMasked}
                            reveal={() => api.revealUserContact(selectedPendingDetail.id)}
                            lang={language}
                            onError={setFailure}
                            labelClassName="text-[var(--text-muted)]"
                            testIdPrefix="pending"
                          />
                          {/* A long purpose wraps within the value column, left-aligned under its first line. */}
                          <dt className="text-[var(--text-muted)]">{t.pending.purposeLabel}</dt>
                          <dd
                            data-testid="pending-purpose"
                            className="min-w-0 whitespace-pre-wrap break-words text-left text-[var(--text-primary)]"
                          >
                            {selectedPendingDetail.purpose || "-"}
                          </dd>
                          <TermsAgreement
                            key={selectedPendingDetail.id}
                            version={selectedPendingDetail.termsVersion}
                            text={selectedPendingDetail.termsText}
                            lang={language}
                          />
                          <dt className="text-[var(--text-muted)]">{t.pending.requestedGroupLabel}</dt>
                          <dd className="break-words text-[var(--text-primary)]">
                            {selectedPendingDetail.requestedGroup
                              ? selectedPendingDetail.requestedGroup.name
                              : t.pending.requestedGroupNone}
                          </dd>
                        </dl>
                    </InspectorPane>
                  ) : (
                    <InspectorPane />
                  )
                }
              />
              )}
            </section>
          )}

          {tab === "reviews" && (
            <SkillReviewPanel
              api={api}
              lang={language}
              onDecided={() => void refreshSummary()}
              onError={setFailure}
              pendingCount={pendingSkillCount}
              deletionsEnabled={deletionsEnabled}
            />
          )}

          {tab === "history" && (
            <HistoryPanel
              api={api}
              lang={language}
              targets={historyTargets}
              onOpenSkill={
                canManageSkills || isGroupLeader
                  ? (skillId) => {
                      setLinkedSkillId(skillId);
                      setTab("skills");
                    }
                  : undefined
              }
              onOpenGroup={(groupId) => {
                setLinkedGroupId(groupId);
                setTab("groups");
              }}
              onError={setFailure}
              deletableBy={isSystemAdmin ? admin.id : undefined}
              onOpenUser={
                canManageUsers
                  ? (userId) => {
                      setSelectedUser(null);
                      setTab("users");
                      openUserDetail(
                        userId,
                        t.common.screenLoadFailed(t.rail.tabs.users),
                        setSelectedUser
                      );
                    }
                  : undefined
              }
            />
          )}

          {tab === "users" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex flex-wrap items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.users.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.users.subtitle}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2.5">
                  <HeaderSummaryPill
                    testId="user-summary"
                    items={[
                      {
                        label: t.users.summaryTotalLabel,
                        value: userSummary
                          ? t.users.summaryTotalCount(
                              userSummary.total + (userSummary.deleted ?? 0)
                            )
                          : "-",
                      },
                      {
                        label: t.users.summaryActive,
                        value: userSummary ? userSummary.active : "-",
                        tone: "ok",
                      },
                      {
                        label: t.users.summaryInactive,
                        value: userSummary ? userSummary.revoked : "-",
                        tone: "muted",
                      },
                      {
                        label: t.users.summaryDeleted,
                        value: userSummary ? (userSummary.deleted ?? 0) : "-",
                        tone:
                          userSummary && (userSummary.deleted ?? 0) > 0 ? "danger" : "muted",
                      },
                    ]}
                  />
                </div>
              </div>

              {userSummary && userSummary.locked > 0 && (
                <ConditionalStatusBanner
                  testId="user-locked-banner"
                  tone="warn"
                  badge={t.users.lockedBannerBadge(userSummary.locked)}
                  message={t.users.lockedBannerHelp}
                />
              )}

              <ListToolbar>
                <FilterMenu
                  label={t.users.statusFilterLabel}
                  menuLabel={t.users.statusFilterAria}
                  value={statusFilter}
                  options={USER_STATUS_FILTERS.map((status) => ({
                    value: status,
                    label: status ? userStatusLabel(status, false, language) : t.users.statusAll,
                    content: status ? <UserStatusInline status={status} lang={language} /> : undefined,
                  }))}
                  onChange={setStatusFilter}
                />
                <FilterMenu
                  label={t.users.skillAccessFilterLabel}
                  menuLabel={t.users.skillAccessFilterAria}
                  value={skillAccessFilter}
                  options={[
                    { value: "", label: t.users.skillAccessFilterAll },
                    { value: "allowed", label: t.users.skillAccessAllowed },
                    { value: "blocked", label: t.users.skillAccessBlocked },
                  ]}
                  onChange={setSkillAccessFilter}
                />
                <ToolbarSearch
                  value={userSearch}
                  onChange={setUserSearch}
                  onSubmit={(q) => {
                    // The same text again still reloads, as the button promises.
                    if (q === userQuery) void pageUsers(0);
                    else setUserQuery(q);
                  }}
                  placeholder={t.users.searchPlaceholder}
                  ariaLabel={t.users.searchAria}
                  lang={language}
                />
              </ListToolbar>

              <ResizableSplit
                open={selectedUser !== null}
                onClose={() => setSelectedUser(null)}
                closeLabel={t.common.closeDetail}
                storageKey="console:inspector-width"
                {...WIDE_INSPECTOR_SIZE}
                ariaLabel={t.users.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="ledger-pane min-h-0 min-w-0">
                    <div className="ledger-scroll">
                      <table className="w-full border-collapse text-left text-[12.5px]">
                        <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                          <tr className="h-[38px]">
                            <th className="px-4 py-2">{t.users.colLoginId}</th>
                            <th className="px-4 py-2">{t.users.colName}</th>
                            <th className="px-4 py-2">{t.users.colStatus}</th>
                            <th className="px-4 py-2">{t.users.colRoles}</th>
                            <th className="px-4 py-2">{t.users.colLastLogin}</th>
                          </tr>
                        </thead>
                        <tbody>
                          {users.length === 0 ? (
                            <tr>
                              <td
                                colSpan={5}
                                className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                              >
                                {t.users.empty}
                              </td>
                            </tr>
                          ) : (
                            users.map((u) => {
                              const selected = selectedUser?.id === u.id;
                              return (
                                <tr
                                  key={u.id}
                                  onClick={() =>
                                    openUserDetail(u.id, t.common.detailLoadFailed(u.loginId), setSelectedUser)
                                  }
                                  className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                    selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                  }`}
                                >
                                  <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                                    {/* The status column carries the status; no second icon here. */}
                                    <span className="inline-flex items-center gap-1.5">
                                      <span>{u.loginId}</span>
                                      {!u.skillAccess && (
                                        <span
                                          data-testid="skill-blocked-badge"
                                          className="ledger-badge inline-flex items-center gap-1 rounded-full border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-1.5 py-px font-sans text-[10.5px] font-semibold text-[var(--status-danger)]"
                                        >
                                          <OctagonAlert className="h-3 w-3 shrink-0" strokeWidth={2.1} aria-hidden="true" />
                                          <span>{t.users.skillAccessBadge}</span>
                                        </span>
                                      )}
                                    </span>
                                  </td>
                                  <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                                    {u.name}
                                  </td>
                                  <td className="whitespace-nowrap px-4 py-2.5 text-[12px]">
                                    <UserStatusInline
                                      status={u.status}
                                      locked={u.locked}
                                      lang={language}
                                    />
                                  </td>
                                  <td className="px-4 py-2.5 text-[11.5px] text-[var(--text-muted)]">
                                    {u.roles.map((r) => roleLabel(r, language)).join(", ") || "-"}
                                  </td>
                                  <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                    <Timestamp value={u.lastLoginAt} />
                                  </td>
                                </tr>
                              );
                            })
                          )}
                        </tbody>
                      </table>
                    </div>
                    <Pager
                      pager={usersPager}
                      onPage={(index) => void pageUsers(index)}
                      onRefresh={refreshCurrentPage}
                      lang={language}
                    />
                  </div>
                }
                right={
                  selectedUser ? (
                    <InspectorPane
                      header={
                        <div>
                          <UserStatusInline
                            status={selectedUser.status}
                            locked={isDetailLocked(selectedUser)}
                            lang={language}
                          />
                          <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                            {selectedUser.name}
                          </h2>
                          <p className="font-mono text-[12px] text-[var(--text-muted)]">
                            {selectedUser.loginId}
                          </p>
                        </div>
                      }
                      footer={
                        <div className="space-y-2">
                          {selectedUser.status === "REVOKED" && (
                            <BusyButton
                              {...whileRunning(`reinstate:${selectedUser.id}`)}
                              onClick={() =>
                                void run(`reinstate:${selectedUser.id}`, () =>
                                  applyChange(
                                    () => api.reinstateUser(selectedUser.id, selectedUser.version),
                                    t.users.reinstateFailed(selectedUser.loginId),
                                    () => refreshUser(selectedUser.id)
                                  )
                                )
                              }
                              className="btn-outline w-full rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
                            >
                              {t.users.reinstate}
                            </BusyButton>
                          )}
                          <div className="grid grid-cols-2 gap-2">
                            <BusyButton
                              {...whileRunning(`reset:${selectedUser.id}`)}
                              onClick={() =>
                                void run(`reset:${selectedUser.id}`, () =>
                                  resetPassword(selectedUser.id, selectedUser.loginId)
                                )
                              }
                              className="btn-outline rounded-[var(--radius-md)] px-2.5 py-1.5 text-[12px] font-medium disabled:opacity-40"
                            >
                              {t.users.resetPassword}
                            </BusyButton>
                            <BusyButton
                              {...whileRunning(`sessions:${selectedUser.id}`)}
                              onClick={() =>
                                void run(`sessions:${selectedUser.id}`, () =>
                                  applyChange(
                                    () => api.revokeAllSessions(selectedUser.id),
                                    t.users.revokeSessionsFailed(selectedUser.loginId),
                                    () => refreshUser(selectedUser.id)
                                  )
                                )
                              }
                              className="btn-outline rounded-[var(--radius-md)] px-2.5 py-1.5 text-[12px] font-medium disabled:opacity-40"
                            >
                              {t.users.revokeSessions}
                            </BusyButton>
                          </div>
                          {isDetailLocked(selectedUser) && (
                            <BusyButton
                              {...whileRunning(`unlock:${selectedUser.id}`)}
                              onClick={() =>
                                void run(`unlock:${selectedUser.id}`, () =>
                                  applyChange(
                                    () => api.unlockUser(selectedUser.id),
                                    t.users.unlockFailed(selectedUser.loginId),
                                    () => refreshUser(selectedUser.id)
                                  )
                                )
                              }
                              className="btn-outline w-full rounded-[var(--radius-md)] px-2.5 py-1.5 text-[12px] font-medium disabled:opacity-40"
                            >
                              {t.users.unlock}
                            </BusyButton>
                          )}
                          {selectedUser.status === "ACTIVE" && (
                            <button
                              type="button"
                              onClick={() => {
                                setModalError(null);
                                setModalAction({
                                  kind: "skillAccess",
                                  user: selectedUser,
                                  allowed: !selectedUser.skillAccess,
                                });
                              }}
                              className="btn-outline w-full rounded-[var(--radius-md)] px-2.5 py-1.5 text-[12px] font-medium"
                            >
                              {selectedUser.skillAccess ? t.users.skillAccessOff : t.users.skillAccessOn}
                            </button>
                          )}
                          {selectedUser.twoFactorDevice && selectedUser.id !== admin?.id && (
                            <button
                              type="button"
                              onClick={() => {
                                setModalError(null);
                                setModalAction({ kind: "twoFactorReset", user: selectedUser });
                              }}
                              className="btn-outline w-full rounded-[var(--radius-md)] px-2.5 py-1.5 text-[12px] font-medium"
                            >
                              {t.users.twoFactorReset}
                            </button>
                          )}
                          <div className="flex gap-2 pt-1">
                            {selectedUser.status === "ACTIVE" && (
                              <button
                                type="button"
                                onClick={() => {
                                  setModalError(null);
                                  setModalAction({ kind: "revoke", user: selectedUser });
                                }}
                                className="flex-1 rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 text-[12px] font-semibold text-[var(--status-danger)]"
                              >
                                {t.users.revoke}
                              </button>
                            )}
                            <button
                              type="button"
                              onClick={() => {
                                setModalError(null);
                                setModalAction({ kind: "delete", user: selectedUser });
                              }}
                              className="flex-1 rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 text-[12px] font-semibold text-[var(--status-danger)]"
                            >
                              {t.users.delete}
                            </button>
                          </div>
                        </div>
                      }
                    >
                      <div className="space-y-4">
                        <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
                          <dt className="text-[var(--text-muted)]">{t.users.deptLabel}</dt>
                          <dd className="text-[var(--text-primary)]">
                            {selectedUser.department ?? "-"}
                          </dd>
                          {/* Masked until the audited reveal (ADR-0026). */}
                          <ContactRows
                            key={`${selectedUser.id}:${selectedUser.version}`}
                            emailMasked={selectedUser.emailMasked}
                            phoneMasked={selectedUser.phoneMasked}
                            reveal={() => api.revealUserContact(selectedUser.id)}
                            lang={language}
                            onError={setFailure}
                            labelClassName="text-[var(--text-muted)]"
                            testIdPrefix="user"
                          />
                          {/* A long purpose wraps within the value column, left-aligned under its first line. */}
                          <dt className="text-[var(--text-muted)]">{t.users.purposeLabel}</dt>
                          <dd
                            data-testid="user-purpose"
                            className="min-w-0 whitespace-pre-wrap break-words text-left text-[var(--text-primary)]"
                          >
                            {selectedUser.purpose || "-"}
                          </dd>
                          <TermsAgreement
                            key={selectedUser.id}
                            version={selectedUser.termsVersion}
                            text={selectedUser.termsText}
                            lang={language}
                          />
                          <dt className="text-[var(--text-muted)]">{t.users.twoFactorDeviceLabel}</dt>
                          <dd
                            data-testid="user-two-factor-device"
                            className="min-w-0 break-words text-[var(--text-primary)]"
                          >
                            {selectedUser.twoFactorDevice ? (
                              <>
                                {selectedUser.twoFactorDevice.name} ·{" "}
                                <Timestamp value={selectedUser.twoFactorDevice.registeredAt} />
                                {selectedUser.twoFactorDevice.lockedUntil && (
                                  <span className="text-[var(--status-danger)]">
                                    {" "}
                                    · {t.users.twoFactorDeviceLocked}
                                  </span>
                                )}
                              </>
                            ) : (
                              t.users.twoFactorDeviceNone
                            )}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.users.groupsLabel}</dt>
                          <dd className="text-[var(--text-primary)]">
                            {selectedUser.groups && selectedUser.groups.length > 0 ? (
                              <span className="inline-flex flex-wrap gap-1">
                                {selectedUser.groups.map((grp) => (
                                  <span key={grp.id} className={OUTLINE_CHIP}>
                                    {grp.name}
                                    {grp.isLeader ? ` · ${t.users.leaderBadge}` : ""}
                                  </span>
                                ))}
                              </span>
                            ) : (
                              "-"
                            )}
                          </dd>
                          {selectedUser.requestedGroup && (
                            <>
                              <dt className="text-[var(--text-muted)]">
                                {t.users.requestedGroupLabel}
                              </dt>
                              <dd className="text-[var(--text-primary)]">
                                {selectedUser.requestedGroup.name}
                              </dd>
                            </>
                          )}
                          {selectedUser.status === "REVOKED" && selectedUser.revokedReason && (
                            <>
                              <dt className="text-[var(--text-muted)]">
                                {t.users.revokedReasonLabel}
                              </dt>
                              <dd data-testid="user-revoked-reason" className="text-[var(--text-primary)]">
                                {selectedUser.revokedReason === "INACTIVITY"
                                  ? t.users.revokedReasonInactivity
                                  : t.users.revokedReasonAdmin}
                              </dd>
                            </>
                          )}
                          {selectedUser.lastActiveAt && (
                            <>
                              <dt className="text-[var(--text-muted)]">{t.users.lastActiveLabel}</dt>
                              <dd className="tabular-nums text-[var(--text-primary)]">
                                <Timestamp value={selectedUser.lastActiveAt} />
                              </dd>
                            </>
                          )}
                          <dt className="text-[var(--text-muted)]">{t.users.sessionsLabel}</dt>
                          <dd className="tabular-nums text-[var(--text-primary)]">
                            {countLabel(selectedUser.activeSessions.length, "건", "active", language)}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.users.skillAccessLabel}</dt>
                          <dd data-testid="skill-access-state" className="text-[var(--text-primary)]">
                            {selectedUser.skillAccess ? (
                              t.users.skillAccessAllowed
                            ) : (
                              <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-danger)]">
                                <OctagonAlert className="h-3.5 w-3.5" strokeWidth={2.1} aria-hidden="true" />
                                {t.users.skillAccessBlocked}
                              </span>
                            )}
                          </dd>
                          {!selectedUser.skillAccess && selectedUser.skillAccessReason && (
                            <>
                              <dt className="text-[var(--text-muted)]">{t.users.skillAccessReason}</dt>
                              <dd className="whitespace-pre-wrap text-[var(--text-secondary)]">
                                {selectedUser.skillAccessReason}
                              </dd>
                            </>
                          )}
                        </dl>

                        <DecisionFlow
                          api={api}
                          targetType="user"
                          targetId={selectedUser.id}
                          reloadKey={selectedUser.version}
                          lang={language}
                          onError={setFailure}
                        />

                        <div className="border-t border-[var(--border-default)] pt-3">
                          <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                            {t.users.adminRolesHeading}
                          </h3>
                          <div className="mt-2 flex flex-wrap gap-1.5">
                            {ALL_ROLES.map((role) => {
                              const checked = selectedUser.roles.includes(role);
                              return (
                                <button
                                  key={role}
                                  type="button"
                                  onClick={() => {
                                    const nextRoles = checked
                                      ? selectedUser.roles.filter((r) => r !== role)
                                      : [...selectedUser.roles, role];
                                    setModalError(null);
                                    setModalAction({ kind: "roles", user: selectedUser, nextRoles });
                                  }}
                                  className={
                                    checked
                                      ? "rounded-[var(--radius-sm)] border border-[var(--accent-primary)] bg-[var(--accent-soft)] px-2 py-0.5 text-[11px] font-semibold text-[var(--accent-ink)]"
                                      : "rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] text-[var(--text-muted)] hover:bg-[var(--surface-hover)]"
                                  }
                                >
                                  {roleLabel(role, language)}
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      </div>
                    </InspectorPane>
                  ) : (
                    <InspectorPane />
                  )
                }
              />
            </section>
          )}

          {tab === "groups" && (
            <GroupsPanel
              api={api}
              lang={language}
              isGroupAdmin={canManageUsers}
              isGroupLeader={isGroupLeader}
              canReadGroupFlow={holds(USER_HISTORY_ROLES)}
              canManageSkills={canManageSkills}
              initialGroupId={linkedGroupId}
              onOpenUser={
                canManageUsers
                  ? (userId) => {
                      setSelectedUser(null);
                      setTab("users");
                      openUserDetail(
                        userId,
                        t.common.screenLoadFailed(t.rail.tabs.users),
                        setSelectedUser
                      );
                    }
                  : undefined
              }
              onOpenSkill={
                canManageSkills || isGroupLeader
                  ? (skillId) => {
                      setLinkedSkillId(skillId);
                      setTab("skills");
                    }
                  : undefined
              }
              onChanged={() => {
                void refreshSummary();
                void api
                  .getMe()
                  .then((me) => {
                    if (me && Array.isArray(me.roles)) setAdmin(me);
                  })
                  .catch(() => undefined);
              }}
              onError={setFailure}
            />
          )}

          {tab === "skills" && (
            <SkillsPanel
              api={api}
              lang={language}
              initialSkillId={linkedSkillId}
              canManageAll={canManageSkills}
              leaderGroups={leaderGroups}
              onError={setFailure}
            />
          )}

          {tab === "settings" && (
            <section data-testid="settings-page" className="settings-enter flex min-h-0 flex-1 flex-col">
              {/* The heading and its X stay put; only the body below scrolls. The line under the
                  heading shows only once the body has scrolled under it. */}
              <div
                data-testid="settings-header"
                className={`flex shrink-0 items-center justify-between gap-4 border-b px-6 py-4 ${
                  settingsScrolled ? "border-[var(--border-default)]" : "border-transparent"
                }`}
              >
                <h1 className="min-w-0 text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                  {t.settings.sections[activeSettings].title}
                </h1>
                <button
                  type="button"
                  onClick={closeSettings}
                  aria-label={t.settings.close}
                  title={t.settings.close}
                  className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[var(--radius-sm)] bg-transparent text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                >
                  <X className="h-4 w-4" strokeWidth={2.1} aria-hidden="true" />
                </button>
              </div>

              <div
                key={activeSettings}
                data-testid="settings-scroll"
                onScroll={(event) =>
                  setScrolledSettings(event.currentTarget.scrollTop > 0 ? activeSettings : null)
                }
                className="min-h-0 flex-1 overflow-auto"
              >
                <div
                  data-testid="settings-body"
                  className={`mx-auto w-full p-6 ${
                    activeSettings === "account" ? "max-w-[1040px]" : "max-w-[720px]"
                  }`}
                >
                  {activeSettings === "display" && (
                    <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                      <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
                        <div>
                          <div className="font-semibold text-[var(--text-primary)]">
                            {t.settings.languageLabel}
                          </div>
                          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                            {t.settings.languageHelp}
                          </p>
                        </div>
                        <FilterMenu
                          menuLabel={t.settings.languageAria}
                          value={language}
                          options={[
                            { value: "ko", label: t.settings.languageKo },
                            { value: "en", label: t.settings.languageEn },
                          ]}
                          onChange={setLanguage}
                          emphasizeChange={false}
                          align="right"
                        />
                      </div>
                      <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
                        <div>
                          <div className="font-semibold text-[var(--text-primary)]">
                            {t.settings.themeLabel}
                          </div>
                          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                            {t.settings.themeHelp}
                          </p>
                        </div>
                        <FilterMenu
                          menuLabel={t.settings.themeAria}
                          value={theme}
                          options={[
                            { value: "light", label: t.settings.themeLight },
                            { value: "dark", label: t.settings.themeDark },
                          ]}
                          onChange={setTheme}
                          emphasizeChange={false}
                          align="right"
                        />
                      </div>
                    </div>
                  )}

                  {activeSettings === "inactivity" && (
                    <InactivitySettings api={api} lang={language} onError={setFailure} />
                  )}

                  {activeSettings === "integrations" && (
                    <IntegrationSettings api={api} lang={language} onError={setFailure} />
                  )}
                  {activeSettings === "twoFactor" && (
                    <TwoFactorSettings api={api} lang={language} onError={setFailure} />
                  )}

                  {activeSettings === "session" && (
                    <SessionSettings
                      api={api}
                      lang={language}
                      onError={setFailure}
                      onChanged={sessionChanged}
                    />
                  )}

                  {activeSettings === "account" && admin && (
                    <AccountSettings
                      api={api}
                      admin={admin}
                      lang={language}
                      onError={setFailure}
                      onSignedOut={() => onSessionEnd()}
                      onAvatarChanged={(avatar) =>
                        setAdmin((prev) => (prev ? { ...prev, avatar } : prev))
                      }
                      onNameChanged={(name) =>
                        setAdmin((prev) => (prev ? { ...prev, name } : prev))
                      }
                    />
                  )}

                  {(activeSettings === "policy" || activeSettings === "retention") && (
                    <PolicySettings
                      key={activeSettings}
                      api={api}
                      section={activeSettings}
                      lang={language}
                      onError={setFailure}
                    />
                  )}

                  {activeSettings === "terms" && (
                    <TermsSettings api={api} lang={language} onError={setFailure} />
                  )}

                  {activeSettings === "delegates" && (
                    <DelegateSettings
                      api={api}
                      adminId={admin.id}
                      lang={language}
                      onError={setFailure}
                    />
                  )}

                  {activeSettings === "server" && (
                    <ServerInfoSettings api={api} lang={language} onError={setFailure} />
                  )}

                  {activeSettings === "filterRules" && (
                    <FilterRuleSettings
                      api={api}
                      canEdit={isSystemAdmin}
                      lang={language}
                      onError={setFailure}
                    />
                  )}
                </div>
              </div>
            </section>
          )}

          {tab === "audit" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.audit.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.audit.subtitle}
                  </p>
                </div>
              </div>

              <ListToolbar>
                <FilterMenu
                  label={t.audit.outcomeLabel}
                  menuLabel={t.audit.outcomeAria}
                  value={auditFilters.outcome}
                  options={[
                    { value: "", label: t.audit.outcomeAll },
                    { value: "success", label: t.audit.outcomeSuccess },
                    { value: "other", label: t.audit.outcomeOther },
                  ]}
                  onChange={(outcome) => setAuditFilters((f) => ({ ...f, outcome }))}
                />
                <PeriodFilter
                  label={t.audit.periodLabel}
                  menuLabel={t.audit.periodAria}
                  value={auditFilters.period}
                  initial={AUDIT_DEFAULT_PERIOD}
                  onChange={(period) => setAuditFilters((f) => ({ ...f, period }))}
                  lang={language}
                />
                <ToolbarSearch
                  value={auditSearch}
                  onChange={setAuditSearch}
                  onSubmit={(q) => setAuditFilters((f) => ({ ...f, q }))}
                  placeholder={t.audit.searchPlaceholder}
                  ariaLabel={t.audit.searchAria}
                  lang={language}
                />
              </ListToolbar>

              <ResizableSplit
                open={selectedAudit !== null}
                onClose={() => setSelectedAudit(null)}
                closeLabel={t.common.closeDetail}
                storageKey="console:inspector-width"
                {...WIDE_INSPECTOR_SIZE}
                ariaLabel={t.audit.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="ledger-pane min-h-0 min-w-0">
                    <div className="ledger-scroll">
                      <table className="w-full border-collapse text-left text-[12.5px]">
                        <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                          <tr className="h-[38px]">
                            <th className="px-4 py-2">{t.audit.colTime}</th>
                            <th className="px-4 py-2">{t.audit.colAction}</th>
                            <th className="px-4 py-2">{t.audit.colActor}</th>
                            <th className="px-4 py-2">{t.audit.colTarget}</th>
                            <th className="px-4 py-2">{t.audit.colResult}</th>
                          </tr>
                        </thead>
                        <tbody>
                          {auditLogs.length === 0 ? (
                            <tr>
                              <td
                                colSpan={5}
                                className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                              >
                                {t.audit.empty}
                              </td>
                            </tr>
                          ) : (
                            auditLogs.map((log) => {
                              const selected = selectedAudit?.id === log.id;
                              return (
                                <tr
                                  key={log.id}
                                  onClick={() => setSelectedAudit(log)}
                                  className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                    selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                  }`}
                                >
                                  <td className="tabular-nums whitespace-nowrap px-4 py-2.5 font-mono text-[var(--text-muted)]">
                                    <Timestamp value={log.createdAt} />
                                  </td>
                                  <td className="px-4 py-2.5 font-mono text-[var(--text-primary)]">
                                    <span className="inline-flex items-center gap-1.5">
                                      <AuditActionIcon action={log.action} />
                                      <span>{log.action}</span>
                                    </span>
                                  </td>
                                  <td className="px-4 py-2.5 font-mono text-[var(--text-secondary)]">
                                    {log.actorId ?? "-"}
                                  </td>
                                  <td className="px-4 py-2.5 font-mono text-[var(--text-secondary)]">
                                    {log.targetType}:{log.targetId ?? "-"}
                                  </td>
                                  <td className="ledger-keep px-4 py-2.5 font-medium text-[var(--text-primary)]">
                                    {auditResultLabel(log.result, language)}
                                  </td>
                                </tr>
                              );
                            })
                          )}
                        </tbody>
                      </table>
                    </div>
                    <Pager
                      pager={auditPager}
                      onPage={(index) => void pageAudits(index)}
                      onRefresh={refreshCurrentPage}
                      lang={language}
                    />
                  </div>
                }
                right={
                  selectedAudit ? (
                    <InspectorPane
                      header={
                        <div>
                          <div className="inline-flex items-center gap-1.5 font-mono text-[13px] font-bold text-[var(--text-primary)]">
                            <AuditActionIcon action={selectedAudit.action} />
                            <span>{selectedAudit.action}</span>
                          </div>
                          <p className="tabular-nums mt-1 font-mono text-[11.5px] text-[var(--text-muted)]">
                            <Timestamp value={selectedAudit.createdAt} />
                          </p>
                        </div>
                      }
                    >
                      <div className="space-y-4">
                        <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-2 border-b border-[var(--border-default)] pb-3 text-[12px]">
                          <dt className="text-[var(--text-muted)]">{t.audit.logIdLabel}</dt>
                          <dd className="break-all font-mono text-[var(--text-primary)]">
                            {selectedAudit.id}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.audit.actorLabel}</dt>
                          <dd className="break-all font-mono text-[var(--text-secondary)]">
                            {selectedAudit.actorId ?? "-"}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.audit.targetLabel}</dt>
                          <dd className="break-all font-mono text-[var(--text-secondary)]">
                            {selectedAudit.targetType}:{selectedAudit.targetId ?? "-"}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.audit.resultLabel}</dt>
                          <dd className="font-semibold text-[var(--text-primary)]">
                            {auditResultLabel(selectedAudit.result, language)}
                          </dd>
                        </dl>
                        <p className="text-[11.5px] text-[var(--text-muted)]">
                          {t.audit.appendOnlyNotice}
                        </p>
                      </div>
                    </InspectorPane>
                  ) : (
                    <InspectorPane />
                  )
                }
              />
            </section>
          )}
        </main>
      </div>

      {bulkDeletionConfirm && (
        <ActionConfirmModal
          title={t.pending.bulkDeletionTitle}
          description={t.pending.bulkDeletionDesc(
            checkedPendingDeletions.size,
            selectedPendingIds.size
          )}
          confirmLabel={t.pending.bulkDeletionConfirm}
          destructive
          requireReauth
          submitting={submitting}
          errorMessage={modalError}
          lang={language}
          onCancel={() => setBulkDeletionConfirm(false)}
          onConfirm={confirmBulkWithDeletions}
        >
          {(() => {
            const owners = chosenPending().deletions.filter(
              (d) => d.ownedSkillCount > 0 || d.ownedArtifactCount > 0
            );
            return owners.length > 0 ? (
              <ul data-testid="bulk-owned" className="mt-3 space-y-1 text-[12px] text-[var(--text-secondary)]">
                {owners.map((d) => (
                  <li key={d.id}>
                    <span className="font-mono">{d.loginId}</span>{" "}
                    {t.pending.deletionOwned(d.ownedSkillCount, d.ownedArtifactCount)}
                  </li>
                ))}
              </ul>
            ) : null;
          })()}
        </ActionConfirmModal>
      )}
      {modalAction && (
        <ActionConfirmModal
          title={
            modalAction.kind === "reject"
              ? t.pending.rejectModalTitle
              : modalAction.kind === "revoke"
                ? t.users.revokeModalTitle
                : modalAction.kind === "skillAccess"
                  ? modalAction.allowed
                    ? t.users.skillAccessOnModalTitle
                    : t.users.skillAccessOffModalTitle
                  : modalAction.kind === "twoFactorReset"
                    ? t.users.twoFactorResetModalTitle
                    : modalAction.kind === "delete"
                      ? t.users.deleteModalTitle
                      : t.users.rolesModalTitle
          }
          description={
            modalAction.kind === "reject"
              ? t.pending.rejectModalDesc(modalAction.user.loginId)
              : modalAction.kind === "revoke"
                ? t.users.revokeModalDesc(modalAction.user.loginId)
                : modalAction.kind === "skillAccess"
                  ? modalAction.allowed
                    ? t.users.skillAccessOnModalDesc(modalAction.user.loginId)
                    : t.users.skillAccessOffModalDesc(modalAction.user.loginId)
                  : modalAction.kind === "twoFactorReset"
                    ? t.users.twoFactorResetModalDesc(modalAction.user.loginId)
                    : modalAction.kind === "delete"
                      ? t.users.deleteModalDesc(modalAction.user.loginId)
                      : t.users.rolesModalDesc(
                      modalAction.user.loginId,
                      modalAction.nextRoles.map((r) => roleLabel(r, language)).join(", ") ||
                        t.common.none
                    )
          }
          confirmLabel={
            modalAction.kind === "reject"
              ? t.pending.rejectModalConfirm
              : modalAction.kind === "revoke"
                ? t.users.revokeModalConfirm
                : modalAction.kind === "skillAccess"
                  ? modalAction.allowed
                    ? t.users.skillAccessOnModalConfirm
                    : t.users.skillAccessOffModalConfirm
                  : modalAction.kind === "twoFactorReset"
                    ? t.users.twoFactorResetModalConfirm
                    : modalAction.kind === "delete"
                      ? t.users.deleteModalConfirm
                      : t.users.rolesModalConfirm
          }
          destructive={
            modalAction.kind !== "roles" &&
            !(modalAction.kind === "skillAccess" && modalAction.allowed)
          }
          requireReason={
            modalAction.kind !== "roles" &&
            !(modalAction.kind === "skillAccess" && modalAction.allowed)
          }
          requireReauth={
            modalAction.kind === "delete" ||
            modalAction.kind === "roles" ||
            modalAction.kind === "twoFactorReset"
          }
          submitting={submitting}
          errorMessage={modalError}
          lang={language}
          onCancel={() => setModalAction(null)}
          onConfirm={handleModalConfirm}
        />
      )}

      {tempPassword && (
        <TempPasswordDialog
          key={tempPassword.issued.temporaryPassword}
          loginId={tempPassword.loginId}
          issued={tempPassword.issued}
          lang={language}
          onClose={() => setTempPassword(null)}
        />
      )}
    </div>
  );
}
