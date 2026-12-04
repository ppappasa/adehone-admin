import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Building2,
  CheckCircle2,
  ClipboardCopy,
  Clock,
  FileClock,
  History,
  KeyRound,
  Link2,
  LogOut,
  OctagonAlert,
  Package,
  PackageCheck,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  UserCheck,
  Users,
} from "lucide-react";
import {
  AdminApiClient,
  ApiClientError,
  type AdminMeResponse,
  type AdminPasswordResetResponse,
  type AdminSettingsDto,
  type AdminSystemStatusResponse,
  type AdminUserDetailResponse,
  type AdminUserListItemDto,
  type ApiAdminRole,
  type ApiApprovalTargetType,
  type AuditLogListResponse,
  type DepartmentDto,
} from "./lib/api-client";
import { errorMessage } from "./lib/admin-errors";
import { formatDateTime } from "./lib/datetime";
import {
  auditResultLabel,
  countLabel,
  getMessages,
  readStoredLanguage,
  readStoredTheme,
  roleLabel,
  userStatusLabel,
  writeStoredLanguage,
  writeStoredTheme,
  type ConsoleLanguage,
  type ConsoleTheme,
} from "./lib/i18n";
import { isImeComposing } from "./lib/ime";
import { isValidRetentionDays, widensDeletion } from "./lib/retention";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { HistoryPanel } from "./components/HistoryPanel";
import { ResizableSplit } from "./components/ResizableSplit";
import { RetentionSettings } from "./components/RetentionSettings";
import { ShareLinksPanel } from "./components/ShareLinksPanel";
import { SkillReviewPanel } from "./components/SkillReviewPanel";
import { SkillsPanel } from "./components/SkillsPanel";
import { Timestamp } from "./components/Timestamp";
import { ToggleSwitch } from "./components/ToggleSwitch";
import {
  AuditActionIcon,
  UserStatusIcon,
  UserStatusInline,
} from "./components/StatusIndicator";

type NavTab =
  | "pending"
  | "reviews"
  | "history"
  | "users"
  | "departments"
  | "skills"
  | "shares"
  | "settings"
  | "audit";
type NavGroupKey = "inbox" | "content" | "operations";

const USER_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN"];
const SKILL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN"];
const AUDIT_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "AUDITOR"];
const USER_HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "AUDITOR"];
const SKILL_HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN", "AUDITOR"];
const HISTORY_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "SKILL_ADMIN", "AUDITOR"];
const SUMMARY_POLL_MS = 60_000;

// Menu visibility only (docs/user-approval.md §9); the server enforces every permission.
const NAV_ITEMS = [
  { id: "pending", group: "inbox", Icon: UserCheck, roles: USER_ROLES },
  { id: "reviews", group: "inbox", Icon: PackageCheck, roles: SKILL_ROLES },
  { id: "history", group: "inbox", Icon: History, roles: HISTORY_ROLES },
  { id: "skills", group: "content", Icon: Package, roles: SKILL_ROLES },
  { id: "shares", group: "content", Icon: Link2, roles: SKILL_ROLES },
  { id: "audit", group: "content", Icon: FileClock, roles: AUDIT_ROLES },
  { id: "users", group: "operations", Icon: Users, roles: USER_ROLES },
  { id: "departments", group: "operations", Icon: Building2, roles: USER_ROLES },
] as const satisfies readonly {
  id: NavTab;
  group: NavGroupKey;
  roles: readonly ApiAdminRole[];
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

export function App({ client: providedClient, initialAdmin, untrustedPreviewText }: AppProps) {
  const api = useMemo(() => providedClient ?? new AdminApiClient(), [providedClient]);

  const [language, setLanguage] = useState<ConsoleLanguage>(() => readStoredLanguage());
  const t = useMemo(() => getMessages(language), [language]);

  const [theme, setTheme] = useState<ConsoleTheme>(() => readStoredTheme());
  const [isNarrowDesktop, setIsNarrowDesktop] = useState<boolean>(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
    return window.matchMedia("(max-width: 1199px)").matches;
  });
  const [manualRailCollapsed, setManualRailCollapsed] = useState<boolean | null>(null);
  const railCollapsed = manualRailCollapsed ?? isNarrowDesktop;

  const [admin, setAdmin] = useState<AdminMeResponse | null>(initialAdmin ?? null);
  const [checkingSession, setCheckingSession] = useState(initialAdmin === undefined);
  const [loginId, setLoginId] = useState("");
  const [loginPassword, setLoginPassword] = useState("");
  const [loginError, setLoginError] = useState<string | null>(null);
  const [loggingIn, setLoggingIn] = useState(false);

  const [selectedTab, setTab] = useState<NavTab>("pending");
  const [notice, setNotice] = useState<string | null>(null);
  const [errorBanner, setErrorBanner] = useState<string | null>(null);

  // Data state
  const [systemStatus, setSystemStatus] = useState<AdminSystemStatusResponse | null>(null);
  const [pendingUsers, setPendingUsers] = useState<AdminUserListItemDto[]>([]);
  const [pendingCursor, setPendingCursor] = useState<string | null>(null);
  // Exact server count; the pending list itself is paginated.
  const [pendingCount, setPendingCount] = useState<number | null>(null);
  const [pendingSkillCount, setPendingSkillCount] = useState<number | null>(null);
  // The skill to show when another screen links to the skill list.
  const [linkedSkillId, setLinkedSkillId] = useState<string | undefined>(undefined);
  const summarySeq = useRef(0);
  const [selectedPendingIds, setSelectedPendingIds] = useState<Set<string>>(new Set());
  const [selectedPendingDetail, setSelectedPendingDetail] =
    useState<AdminUserDetailResponse | null>(null);
  const [users, setUsers] = useState<AdminUserListItemDto[]>([]);
  const [userSearch, setUserSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<string>("");
  const [selectedUser, setSelectedUser] = useState<AdminUserDetailResponse | null>(null);
  const [departments, setDepartments] = useState<DepartmentDto[]>([]);
  const [newDeptName, setNewDeptName] = useState("");
  const [settings, setSettings] = useState<AdminSettingsDto | null>(null);
  // The last server-confirmed values, to tell whether a save would delete more than before.
  const [savedSettings, setSavedSettings] = useState<AdminSettingsDto | null>(null);
  const [confirmingRetention, setConfirmingRetention] = useState(false);
  const [auditLogs, setAuditLogs] = useState<AuditItem[]>([]);
  const [selectedAudit, setSelectedAudit] = useState<AuditItem | null>(null);
  const [tempPasswordBanner, setTempPasswordBanner] = useState<AdminPasswordResetResponse | null>(
    null
  );
  const [busyAction, setBusyAction] = useState(false);

  const isSystemAdmin = admin?.roles.includes("SYSTEM_ADMIN") ?? false;
  const canDecideUsers = admin?.roles.some((r) => USER_ROLES.includes(r)) ?? false;
  const canDecideSkills = admin?.roles.some((r) => SKILL_ROLES.includes(r)) ?? false;
  const canDecide = canDecideUsers || canDecideSkills;
  const historyTargets: ApiApprovalTargetType[] = [
    ...(admin?.roles.some((r) => USER_HISTORY_ROLES.includes(r)) ? (["user"] as const) : []),
    ...(admin?.roles.some((r) => SKILL_HISTORY_ROLES.includes(r)) ? (["skill"] as const) : []),
  ];
  const navItems = NAV_ITEMS.filter((item) =>
    item.roles.some((role) => admin?.roles.includes(role))
  );
  const tab: NavTab =
    selectedTab === "settings" || navItems.some((item) => item.id === selectedTab)
      ? selectedTab
      : (navItems[0]?.id ?? selectedTab);

  // Modal state
  const [modalAction, setModalAction] = useState<
    | { kind: "reject"; user: AdminUserListItemDto }
    | { kind: "revoke"; user: AdminUserDetailResponse }
    | { kind: "delete"; user: AdminUserDetailResponse }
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
    document.title = language === "en" ? "adehone-admin Console" : "adehone-admin 콘솔";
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

  useEffect(() => {
    if (!admin) {
      setSystemStatus(null);
      return;
    }
    const canViewSystem = admin.roles.some((r) => r === "SYSTEM_ADMIN" || r === "AUDITOR");
    if (!canViewSystem) return;
    let active = true;
    api
      .getSystemStatus()
      .then((res) => {
        if (active && res && typeof res.masterKeyKid === "string") {
          setSystemStatus(res);
        }
      })
      .catch(() => {
        // Non-blocking: sidebar monolith falls back gracefully if status cannot be loaded.
      });
    return () => {
      active = false;
    };
  }, [admin, api]);

  const refreshSummary = useCallback(async () => {
    const seq = ++summarySeq.current;
    if (!canDecide) {
      setPendingCount(null);
      setPendingSkillCount(null);
      return;
    }
    try {
      const res = await api.getApprovalSummary();
      if (seq === summarySeq.current) {
        setPendingCount(res.pendingUsers ?? null);
        setPendingSkillCount(res.pendingSkills ?? null);
      }
    } catch (e) {
      // Polling does not keep the session alive, so it is also how an idle expiry shows up.
      if (seq === summarySeq.current && e instanceof ApiClientError && e.status === 401) {
        setAdmin(null);
      }
      // Other failures leave the last confirmed count; the active screen reports its own errors.
    }
  }, [api, canDecide]);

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

  const loadPending = useCallback(async () => {
    void refreshSummary();
    const res = await api.listUsers({ status: "PENDING" });
    setPendingUsers(res.items);
    setPendingCursor(res.nextCursor ?? null);
    setSelectedPendingIds(new Set());
    setSelectedPendingDetail((prev) =>
      prev && res.items.some((u) => u.id === prev.id) ? prev : null
    );
  }, [api, refreshSummary]);

  async function loadMorePending(cursor: string) {
    try {
      const res = await api.listUsers({ status: "PENDING", cursor });
      setPendingUsers((prev) => [...prev, ...res.items]);
      setPendingCursor(res.nextCursor ?? null);
    } catch (e) {
      setErrorBanner(errorMessage(e, t.common.loadingFailed, language));
    }
  }

  const loadUsers = useCallback(async () => {
    const res = await api.listUsers({
      status: statusFilter || undefined,
      q: userSearch.trim() || undefined,
    });
    setUsers(res.items);
  }, [api, statusFilter, userSearch]);

  const loadDepartments = useCallback(async () => {
    const res = await api.listDepartments();
    setDepartments(res.items);
  }, [api]);

  const loadSettings = useCallback(async () => {
    const res = await api.getSettings();
    setSettings(res);
    setSavedSettings(res);
  }, [api]);

  const loadAudits = useCallback(async () => {
    const res = await api.listAuditLogs();
    setAuditLogs(res.items);
  }, [api]);

  const refreshActiveTab = useCallback(async () => {
    if (!admin) return;
    setErrorBanner(null);
    try {
      if (tab === "pending") await loadPending();
      if (tab === "users") await Promise.all([loadUsers(), loadDepartments()]);
      if (tab === "departments") await loadDepartments();
      if (tab === "settings" && isSystemAdmin) await loadSettings();
      if (tab === "audit") await loadAudits();
    } catch (e) {
      setErrorBanner(errorMessage(e, t.common.loadingFailed, language));
    }
  }, [
    admin,
    tab,
    isSystemAdmin,
    loadPending,
    loadUsers,
    loadDepartments,
    loadSettings,
    loadAudits,
    language,
    t.common.loadingFailed,
  ]);

  useEffect(() => {
    if (admin) {
      void refreshActiveTab();
    }
  }, [admin, refreshActiveTab]);

  async function handleLoginSubmit() {
    if (!loginId.trim() || !loginPassword || loggingIn) return;
    setLoggingIn(true);
    setLoginError(null);
    try {
      const me = await api.login(loginId.trim(), loginPassword);
      setLoginPassword("");
      setAdmin(me);
    } catch (e) {
      setLoginError(errorMessage(e, t.login.fallbackError, language));
    } finally {
      setLoggingIn(false);
    }
  }

  async function handleApprove(user: Pick<AdminUserListItemDto, "id" | "loginId" | "version">) {
    setBusyAction(true);
    setErrorBanner(null);
    setNotice(null);
    try {
      await api.approveUser(user.id, user.version);
      await loadPending();
      setNotice(t.pending.approveSuccess(user.loginId));
    } catch (e) {
      setErrorBanner(errorMessage(e, t.pending.approveFailed, language));
    } finally {
      setBusyAction(false);
    }
  }

  async function handleBulkApprove() {
    const items = pendingUsers
      .filter((u) => selectedPendingIds.has(u.id))
      .map((u) => ({ userId: u.id, version: u.version }));
    if (items.length === 0) return;
    setBusyAction(true);
    setErrorBanner(null);
    setNotice(null);
    try {
      const res = await api.bulkApprove({ items });
      const okCount = res.results.filter((r) => r.ok).length;
      const failCount = res.results.length - okCount;
      await loadPending();
      setNotice(t.pending.bulkApproveResult(okCount, failCount));
    } catch (e) {
      setErrorBanner(errorMessage(e, t.pending.bulkApproveFailed, language));
    } finally {
      setBusyAction(false);
    }
  }

  async function handleModalConfirm(payload: { reason: string; reauthPassword: string }) {
    if (!modalAction) return;
    setBusyAction(true);
    setModalError(null);
    try {
      if (modalAction.kind === "reject") {
        await api.rejectUser(modalAction.user.id, modalAction.user.version, payload.reason);
        setModalAction(null);
        await loadPending();
        setNotice(t.pending.rejectSuccess(modalAction.user.loginId));
      } else if (modalAction.kind === "revoke") {
        await api.revokeUser(modalAction.user.id, modalAction.user.version, payload.reason);
        setModalAction(null);
        const detail = await api.getUserDetail(modalAction.user.id);
        setSelectedUser(detail);
        await loadUsers();
        setNotice(t.users.revokeSuccess(modalAction.user.loginId));
      } else if (modalAction.kind === "delete") {
        await api.reauth(payload.reauthPassword);
        await api.deleteUser(modalAction.user.id, {
          version: modalAction.user.version,
          reason: payload.reason,
          assetDisposition: "dispose",
        });
        setModalAction(null);
        setSelectedUser(null);
        await loadUsers();
        void refreshSummary();
        setNotice(t.users.deleteSuccess(modalAction.user.loginId));
      } else if (modalAction.kind === "roles") {
        await api.reauth(payload.reauthPassword);
        await api.updateRoles(modalAction.user.id, modalAction.user.version, modalAction.nextRoles);
        setModalAction(null);
        const detail = await api.getUserDetail(modalAction.user.id);
        setSelectedUser(detail);
        await loadUsers();
        setNotice(t.users.rolesSuccess(modalAction.user.loginId));
      }
    } catch (e) {
      setModalError(errorMessage(e, t.common.requestFailed, language));
    } finally {
      setBusyAction(false);
    }
  }

  async function handleCreateDepartment() {
    if (!newDeptName.trim() || busyAction) return;
    setBusyAction(true);
    setErrorBanner(null);
    try {
      const created = await api.createDepartment(newDeptName.trim());
      setNewDeptName("");
      await loadDepartments();
      setNotice(t.departments.addSuccess(created.name));
    } catch (e) {
      setErrorBanner(errorMessage(e, t.departments.addFailed, language));
    } finally {
      setBusyAction(false);
    }
  }

  async function handleSaveSettings(retentionConfirmed = false) {
    if (!settings || busyAction || !isValidRetentionDays(settings.retentionDays)) return;
    if (!retentionConfirmed && savedSettings && widensDeletion(savedSettings, settings)) {
      setConfirmingRetention(true);
      return;
    }
    setConfirmingRetention(false);
    setBusyAction(true);
    setErrorBanner(null);
    setNotice(null);
    try {
      const updated = await api.updateSettings({
        version: settings.version,
        leaseTtlHours: settings.leaseTtlHours,
        signupEnabled: settings.signupEnabled,
        maxPendingSignups: settings.maxPendingSignups,
        termsVersion: settings.termsVersion,
        termsText: settings.termsText,
        autoDeleteEnabled: settings.autoDeleteEnabled,
        retentionDays: settings.retentionDays,
      });
      setSettings(updated);
      setSavedSettings(updated);
      setNotice(t.settings.saveSuccess);
    } catch (e) {
      setErrorBanner(errorMessage(e, t.settings.saveFailed, language));
    } finally {
      setBusyAction(false);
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
        <div className="w-full max-w-sm rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-6">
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
                autoComplete="current-password"
                value={loginPassword}
                onChange={(e) => setLoginPassword(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !isImeComposing(e)) void handleLoginSubmit();
                }}
                className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
              />
            </div>

            {loginError && (
              <p
                role="alert"
                className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3 py-2 text-[12px] text-[var(--status-danger)]"
              >
                {loginError}
              </p>
            )}

            <button
              type="button"
              onClick={() => void handleLoginSubmit()}
              disabled={loggingIn || !loginId.trim() || !loginPassword}
              className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-[13px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
            >
              {loggingIn ? t.login.submitting : t.login.submit}
            </button>
          </div>
        </div>
      </main>
    );
  }

  const departmentNameMap = new Map(departments.map((d) => [d.id, d.name]));
  const activeUserCount = users.filter((u) => u.status === "ACTIVE" && !u.locked).length;
  const lockedUserCount = users.filter((u) => u.locked).length;
  const revokedUserCount = users.filter((u) => u.status === "REVOKED").length;

  const shellStyle = {
    "--active-rail-width": railCollapsed ? "var(--rail-collapsed-width)" : "var(--rail-width)",
  } as CSSProperties;

  return (
    <div className="console-shell" style={shellStyle}>
      <aside className="flex h-full min-h-0 flex-col overflow-hidden border-r border-[var(--border-default)] bg-[var(--surface-rail)]">
        <div
          className={`flex shrink-0 items-center border-b border-[var(--border-default)] px-3 py-3 ${
            railCollapsed ? "flex-col gap-2" : "justify-between"
          }`}
        >
          <div className="flex min-w-0 items-center gap-2">
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[var(--radius-md)] bg-[var(--accent-primary)] text-[var(--accent-primary-fg)]">
              <ShieldCheck className="h-4 w-4" strokeWidth={2.2} aria-hidden="true" />
            </span>
            {!railCollapsed && (
              <span className="truncate text-[13.5px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
                {t.common.brandName}
              </span>
            )}
          </div>
          <button
            type="button"
            onClick={() => setManualRailCollapsed(!railCollapsed)}
            aria-label={railCollapsed ? t.common.sidebarExpand : t.common.sidebarCollapse}
            title={railCollapsed ? t.common.sidebarExpand : t.common.sidebarCollapse}
            className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            {railCollapsed ? (
              <PanelLeftOpen className="h-4 w-4" aria-hidden="true" />
            ) : (
              <PanelLeftClose className="h-4 w-4" aria-hidden="true" />
            )}
          </button>
        </div>

        <div className="shrink-0 px-2.5 pt-3">
          {railCollapsed ? (
            <div
              title={
                systemStatus
                  ? t.rail.serverHealthyTitle(systemStatus.masterKeyKid)
                  : t.rail.serverConnected
              }
              className="flex items-center justify-center rounded-[var(--radius-md)] border border-[var(--monolith-border)] bg-[var(--monolith-bg)] py-2"
            >
              <CheckCircle2
                className="h-4 w-4 text-[var(--status-ok)]"
                strokeWidth={2.2}
                aria-hidden="true"
              />
            </div>
          ) : (
            <div className="rounded-[var(--radius-md)] border border-[var(--monolith-border)] bg-[var(--monolith-bg)] p-3 text-[var(--monolith-text)]">
              <div className="flex items-center justify-between gap-2 text-[12px] font-semibold">
                <span className="inline-flex items-center gap-1.5">
                  <CheckCircle2
                    className="h-3.5 w-3.5 text-[var(--status-ok)]"
                    strokeWidth={2.2}
                    aria-hidden="true"
                  />
                  <span>{t.rail.serverHealthy}</span>
                </span>
                {systemStatus?.serverVersion && (
                  <span className="tabular-nums font-mono text-[11px] text-[var(--monolith-muted)]">
                    v{systemStatus.serverVersion}
                  </span>
                )}
              </div>
              <dl className="mt-2 space-y-1 text-[11px]">
                <div className="flex items-center justify-between gap-2">
                  <dt className="text-[var(--monolith-muted)]">{t.rail.masterKey}</dt>
                  <dd className="truncate font-mono text-[var(--monolith-text)]">
                    {systemStatus?.masterKeyKid ?? t.rail.connectedConfirmed}
                  </dd>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <dt className="text-[var(--monolith-muted)]">{t.rail.storageEngine}</dt>
                  <dd className="font-mono text-[var(--monolith-text)]">
                    {systemStatus?.dbEngine ?? "sqlite-wal"}
                  </dd>
                </div>
              </dl>
            </div>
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
                {!railCollapsed && (
                  <div className="mb-1.5 px-2.5 text-[11px] font-semibold text-[var(--text-muted)]">
                    {t.rail.groups[groupKey]}
                  </div>
                )}
                <div className="space-y-0.5">
                  {groupItems.map(({ id, Icon }) => {
                    const active = tab === id;
                    const label = t.rail.tabs[id];
                    const waiting =
                      id === "pending"
                        ? (pendingCount ?? 0)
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
                          setTab(id);
                        }}
                        title={description}
                        aria-label={waiting > 0 ? description : undefined}
                        aria-current={active ? "page" : undefined}
                        className={`relative flex w-full items-center rounded-[var(--radius-md)] py-2 text-[12.5px] ${
                          railCollapsed ? "justify-center px-2" : "justify-between px-2.5"
                        } ${
                          active
                            ? "border border-[var(--border-default)] bg-[var(--surface-sheet)] font-semibold text-[var(--text-primary)]"
                            : "border border-transparent font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <span className="flex min-w-0 items-center gap-2">
                          <Icon
                            className={`h-4 w-4 shrink-0 ${
                              active ? "text-[var(--accent-primary)]" : "text-[var(--text-muted)]"
                            }`}
                            strokeWidth={2}
                            aria-hidden="true"
                          />
                          <span className={railCollapsed ? "sr-only" : "truncate"}>{label}</span>
                        </span>
                        {waiting > 0 &&
                          (railCollapsed ? (
                            <span
                              data-testid="pending-dot"
                              aria-hidden="true"
                              className="absolute right-2 top-1 h-2 w-2 rounded-full bg-[var(--accent-primary)]"
                            />
                          ) : (
                            <span
                              data-testid="pending-badge"
                              aria-hidden="true"
                              className="tabular-nums rounded-full bg-[var(--accent-soft)] px-1.5 py-0.5 text-[11px] font-bold text-[var(--accent-ink)]"
                            >
                              {waiting}
                            </span>
                          ))}
                      </button>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </nav>

        <div className="shrink-0 border-t border-[var(--border-default)] p-2.5">
          {!railCollapsed && (
            <div className="mb-2 flex items-center justify-between gap-2 rounded-[var(--radius-md)] bg-[var(--surface-subtle)] px-2.5 py-2">
              <div className="min-w-0">
                <div className="truncate text-[12.5px] font-semibold text-[var(--text-primary)]">
                  {admin.name}
                </div>
                <div className="truncate text-[11px] text-[var(--text-muted)]">
                  {admin.roles[0] ? roleLabel(admin.roles[0], language) : admin.loginId}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setTab("settings")}
                aria-label={t.rail.tabs.settings}
                title={t.rail.tabs.settings}
                className={`shrink-0 rounded-[var(--radius-sm)] p-1.5 transition-colors ${
                  tab === "settings"
                    ? "border border-[var(--border-default)] bg-[var(--surface-sheet)] text-[var(--accent-primary)]"
                    : "text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                }`}
              >
                <Settings className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
              </button>
            </div>
          )}
          <div className={`flex items-center gap-1 ${railCollapsed ? "flex-col" : ""}`}>
            {railCollapsed && (
              <button
                type="button"
                onClick={() => setTab("settings")}
                aria-label={t.rail.tabs.settings}
                title={t.rail.tabs.settings}
                className={`inline-flex w-full items-center justify-center rounded-[var(--radius-md)] border p-1.5 ${
                  tab === "settings"
                    ? "border-[var(--border-default)] bg-[var(--surface-sheet)] text-[var(--accent-primary)]"
                    : "border-[var(--border-default)] bg-[var(--surface-sheet)] text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                }`}
              >
                <Settings className="h-4 w-4" strokeWidth={2} aria-hidden="true" />
              </button>
            )}
            <button
              type="button"
              onClick={() => void api.logout().then(() => setAdmin(null))}
              title={t.common.logout}
              className={`inline-flex items-center justify-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] ${
                railCollapsed ? "w-full px-1.5" : "flex-1 px-2.5"
              }`}
            >
              <LogOut className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span className={railCollapsed ? "sr-only" : ""}>{t.common.logout}</span>
            </button>
          </div>
        </div>
      </aside>

      <div className="flex h-full min-h-0 min-w-0 flex-col p-3">
        <main className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[var(--radius-lg)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
          {(notice || errorBanner || tempPasswordBanner) && (
            <div className="space-y-2 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] px-6 py-3">
              {notice && (
                <div
                  role="status"
                  className="flex items-center gap-2 rounded-[var(--radius-md)] border border-[var(--status-ok)] bg-[var(--status-ok-soft)] px-3.5 py-2 text-[12.5px] font-medium text-[var(--status-ok)]"
                >
                  <CheckCircle2 className="h-4 w-4 shrink-0" strokeWidth={2.1} aria-hidden="true" />
                  <span>{notice}</span>
                </div>
              )}
              {errorBanner && (
                <div
                  role="alert"
                  className="flex items-center gap-2 rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-medium text-[var(--status-danger)]"
                >
                  <OctagonAlert className="h-4 w-4 shrink-0" strokeWidth={2.1} aria-hidden="true" />
                  <span>{errorBanner}</span>
                </div>
              )}
              {tempPasswordBanner && (
                <div className="rounded-[var(--radius-md)] border border-[var(--status-info)] bg-[var(--status-info-soft)] p-3.5 text-[12.5px]">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2 font-semibold text-[var(--status-info)]">
                      <KeyRound className="h-4 w-4 shrink-0" strokeWidth={2.1} aria-hidden="true" />
                      <span>{t.banners.tempPasswordHeader(formatDateTime(tempPasswordBanner.expiresAt))}</span>
                    </div>
                    <button
                      type="button"
                      onClick={() => setTempPasswordBanner(null)}
                      className="text-[12px] text-[var(--text-muted)] hover:underline"
                    >
                      {t.common.close}
                    </button>
                  </div>
                  <div className="mt-2 flex items-center gap-2">
                    <code className="rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 font-mono text-[12px] text-[var(--text-primary)]">
                      {tempPasswordBanner.temporaryPassword}
                    </code>
                    <button
                      type="button"
                      onClick={() =>
                        void navigator.clipboard?.writeText(tempPasswordBanner.temporaryPassword)
                      }
                      className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                    >
                      <ClipboardCopy className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>{t.common.copy}</span>
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {tab === "pending" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.pending.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.pending.subtitle}
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void refreshActiveTab()}
                    className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                  >
                    <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                    <span>{t.common.refresh}</span>
                  </button>
                  <button
                    type="button"
                    disabled={selectedPendingIds.size === 0 || busyAction}
                    onClick={() => void handleBulkApprove()}
                    className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                  >
                    {t.pending.bulkApprove(selectedPendingIds.size)}
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.pending.telemetryPending}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
                    {countLabel(pendingCount ?? pendingUsers.length, "건", "pending", language)}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.pending.telemetrySelected}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
                    {countLabel(selectedPendingIds.size, "건", "selected", language)}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.pending.telemetryPolicy}
                  </div>
                  <div className="mt-0.5 text-[13px] font-semibold text-[var(--text-primary)]">
                    {t.pending.telemetryPolicyVal}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.pending.telemetryAudit}
                  </div>
                  <div className="mt-0.5 text-[13px] font-semibold text-[var(--status-ok)]">
                    {t.pending.telemetryAuditVal}
                  </div>
                </div>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel={t.pending.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="min-h-0 min-w-0 overflow-auto">
                    <table className="w-full border-collapse text-left text-[12.5px]">
                      <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                        <tr className="h-[38px]">
                          <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">
                            {t.pending.colSelect}
                          </th>
                          <th className="px-4 py-2">{t.pending.colLoginId}</th>
                          <th className="px-4 py-2">{t.pending.colName}</th>
                          <th className="px-4 py-2">{t.pending.colRequestedAt}</th>
                          <th className="px-4 py-2 text-right">{t.pending.colAction}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {pendingUsers.length === 0 ? (
                          <tr className="border-b border-[var(--border-soft)]">
                            <td
                              colSpan={5}
                              className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                            >
                              {t.pending.empty}
                            </td>
                          </tr>
                        ) : (
                          pendingUsers.map((u) => {
                            const selected = selectedPendingDetail?.id === u.id;
                            return (
                              <tr
                                key={u.id}
                                onClick={() =>
                                  void api
                                    .getUserDetail(u.id)
                                    .then(setSelectedPendingDetail)
                                    .catch((e) =>
                                      setErrorBanner(
                                        errorMessage(e, t.common.loadingFailed, language)
                                      )
                                    )
                                }
                                className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                  selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                }`}
                              >
                                <td className="px-4 py-2.5" onClick={(e) => e.stopPropagation()}>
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
                                <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                                  <span className="inline-flex items-center gap-1.5">
                                    <Clock
                                      className="h-3.5 w-3.5 shrink-0 text-[var(--status-warn)]"
                                      strokeWidth={2.1}
                                      aria-hidden="true"
                                    />
                                    <span>{u.loginId}</span>
                                  </span>
                                </td>
                                <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                                  {u.name}
                                </td>
                                <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                  <Timestamp value={u.createdAt} />
                                </td>
                                <td
                                  className="px-4 py-1.5 text-right"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  <div className="inline-flex gap-1.5">
                                    <button
                                      type="button"
                                      disabled={busyAction}
                                      onClick={() => void handleApprove(u)}
                                      className="rounded-[var(--radius-sm)] bg-[var(--accent-primary)] px-2.5 py-1 text-[11.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                                    >
                                      {t.pending.approve}
                                    </button>
                                    <button
                                      type="button"
                                      disabled={busyAction}
                                      onClick={() => {
                                        setModalError(null);
                                        setModalAction({ kind: "reject", user: u });
                                      }}
                                      className="rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1 text-[11.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                                    >
                                      {t.pending.reject}
                                    </button>
                                  </div>
                                </td>
                              </tr>
                            );
                          })
                        )}
                      </tbody>
                    </table>
                    {pendingCursor && (
                      <div className="flex justify-center py-3">
                        <button
                          type="button"
                          onClick={() => void loadMorePending(pendingCursor)}
                          className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                        >
                          {t.common.loadMore}
                        </button>
                      </div>
                    )}
                  </div>
                }
                right={
                  <aside className="min-h-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
                    {!selectedPendingDetail ? (
                      <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                        {t.pending.inspectorEmpty}
                      </div>
                    ) : (
                      <div className="space-y-4">
                        <div>
                          <UserStatusInline
                            status={selectedPendingDetail.status}
                            locked={isDetailLocked(selectedPendingDetail)}
                            lang={language}
                          />
                          <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                            {selectedPendingDetail.name}
                          </h2>
                          <p className="font-mono text-[12px] text-[var(--text-muted)]">
                            {selectedPendingDetail.loginId}
                          </p>
                        </div>

                        <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
                          <dt className="text-[var(--text-muted)]">{t.pending.requestedAt}</dt>
                          <dd className="tabular-nums text-[var(--text-primary)]">
                            <Timestamp value={selectedPendingDetail.createdAt} />
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.pending.version}</dt>
                          <dd className="tabular-nums font-mono text-[var(--text-secondary)]">
                            v{selectedPendingDetail.version}
                          </dd>
                        </dl>

                        <div>
                          <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                            {t.pending.purposeLabel}
                          </div>
                          <p className="mt-1.5 whitespace-pre-wrap rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3 text-[12.5px] text-[var(--text-primary)]">
                            {selectedPendingDetail.purpose || "-"}
                          </p>
                        </div>

                        <div className="flex flex-col gap-2 border-t border-[var(--border-default)] pt-4">
                          <button
                            type="button"
                            disabled={busyAction}
                            onClick={() => void handleApprove(selectedPendingDetail)}
                            className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                          >
                            {t.pending.approveConfirm}
                          </button>
                          <button
                            type="button"
                            disabled={busyAction}
                            onClick={() => {
                              const matched = pendingUsers.find(
                                (item) => item.id === selectedPendingDetail.id
                              );
                              if (!matched) return;
                              setModalError(null);
                              setModalAction({ kind: "reject", user: matched });
                            }}
                            className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                          >
                            {t.pending.rejectReasonBtn}
                          </button>
                        </div>
                      </div>
                    )}
                  </aside>
                }
              />
            </section>
          )}

          {tab === "reviews" && (
            <SkillReviewPanel
              api={api}
              lang={language}
              onDecided={() => void refreshSummary()}
              onNotice={setNotice}
              onError={setErrorBanner}
            />
          )}

          {tab === "history" && (
            <HistoryPanel
              api={api}
              lang={language}
              targets={historyTargets}
              onOpenSkill={
                canDecideSkills
                  ? (skillId) => {
                      setLinkedSkillId(skillId);
                      setTab("skills");
                    }
                  : undefined
              }
              onNotice={setNotice}
              onError={setErrorBanner}
              deletableBy={isSystemAdmin ? admin.id : undefined}
              onOpenUser={
                canDecideUsers
                  ? (userId) => {
                      setSelectedUser(null);
                      setTab("users");
                      void api
                        .getUserDetail(userId)
                        .then(setSelectedUser)
                        .catch((e) =>
                          setErrorBanner(errorMessage(e, t.common.loadingFailed, language))
                        );
                    }
                  : undefined
              }
            />
          )}

          {tab === "users" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.users.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.users.subtitle}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void refreshActiveTab()}
                  className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  <span>{t.common.refresh}</span>
                </button>
              </div>

              <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.users.telemetryTotal}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
                    {countLabel(users.length, "명", "users", language)}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.users.telemetryActive}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-ok)]">
                    {countLabel(activeUserCount, "명", "active", language)}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.users.telemetryLocked}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
                    {countLabel(lockedUserCount, "명", "locked", language)}
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">
                    {t.users.telemetryRevoked}
                  </div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-danger)]">
                    {countLabel(revokedUserCount, "명", "revoked", language)}
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-2 border-b border-[var(--border-default)] px-6 py-3">
                <div className="relative w-full max-w-[340px]">
                  <Search
                    className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
                    aria-hidden="true"
                  />
                  <input
                    type="search"
                    value={userSearch}
                    onChange={(e) => setUserSearch(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !isImeComposing(e)) void loadUsers();
                    }}
                    placeholder={t.users.searchPlaceholder}
                    className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
                  />
                </div>
                <select
                  aria-label={t.users.statusFilterAria}
                  value={statusFilter}
                  onChange={(e) => setStatusFilter(e.target.value)}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12.5px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                >
                  <option value="">{t.users.allStatuses}</option>
                  <option value="ACTIVE">{userStatusLabel("ACTIVE", false, language)}</option>
                  <option value="PENDING">{userStatusLabel("PENDING", false, language)}</option>
                  <option value="REJECTED">{userStatusLabel("REJECTED", false, language)}</option>
                  <option value="REVOKED">{userStatusLabel("REVOKED", false, language)}</option>
                </select>
                <button
                  type="button"
                  onClick={() => void loadUsers()}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                >
                  {t.common.query}
                </button>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel={t.users.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="min-h-0 min-w-0 overflow-auto">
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
                          <tr className="border-b border-[var(--border-soft)]">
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
                                  void api
                                    .getUserDetail(u.id)
                                    .then(setSelectedUser)
                                    .catch((e) =>
                                      setErrorBanner(
                                        errorMessage(e, t.common.loadingFailed, language)
                                      )
                                    )
                                }
                                className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                  selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                                }`}
                              >
                                <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                                  <span className="inline-flex items-center gap-1.5">
                                    <UserStatusIcon status={u.status} locked={u.locked} />
                                    <span>{u.loginId}</span>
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
                }
                right={
                  <aside className="min-h-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
                    {!selectedUser ? (
                      <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                        {t.users.inspectorEmpty}
                      </div>
                    ) : (
                      <div className="space-y-4">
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

                        <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
                          <dt className="text-[var(--text-muted)]">{t.users.deptLabel}</dt>
                          <dd className="text-[var(--text-primary)]">
                            {departmentNameMap.get(selectedUser.departmentId) ??
                              selectedUser.departmentId}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.users.sessionsLabel}</dt>
                          <dd className="tabular-nums text-[var(--text-primary)]">
                            {countLabel(selectedUser.activeSessions.length, "건", "active", language)}
                          </dd>
                          <dt className="text-[var(--text-muted)]">{t.users.devicesLabel}</dt>
                          <dd className="tabular-nums text-[var(--text-primary)]">
                            {countLabel(selectedUser.devices.length, "대", "devices", language)}
                          </dd>
                        </dl>

                        <div>
                          <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                            {t.users.purposeLabel}
                          </div>
                          <p className="mt-1.5 whitespace-pre-wrap rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-3 text-[12px] text-[var(--text-secondary)]">
                            {selectedUser.purpose || "-"}
                          </p>
                        </div>

                        <div className="space-y-2 border-t border-[var(--border-default)] pt-3">
                          {selectedUser.status === "REVOKED" && (
                            <button
                              type="button"
                              onClick={() =>
                                void api
                                  .reinstateUser(selectedUser.id, selectedUser.version)
                                  .then(() => api.getUserDetail(selectedUser.id))
                                  .then((d) => {
                                    setSelectedUser(d);
                                    setNotice(t.users.reinstateSuccess(d.loginId));
                                    return loadUsers();
                                  })
                                  .catch((e) =>
                                    setErrorBanner(
                                      errorMessage(e, t.common.requestFailed, language)
                                    )
                                  )
                              }
                              className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-1.5 text-[12px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)]"
                            >
                              {t.users.reinstate}
                            </button>
                          )}
                          <div className="grid grid-cols-2 gap-2">
                            <button
                              type="button"
                              onClick={() =>
                                void api
                                  .resetPassword(selectedUser.id)
                                  .then((res) => {
                                    setTempPasswordBanner(res);
                                    setNotice(t.users.resetPasswordSuccess(selectedUser.loginId));
                                  })
                                  .catch((e) =>
                                    setErrorBanner(
                                      errorMessage(e, t.common.requestFailed, language)
                                    )
                                  )
                              }
                              className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                            >
                              {t.users.resetPassword}
                            </button>
                            <button
                              type="button"
                              onClick={() =>
                                void api
                                  .revokeAllSessions(selectedUser.id)
                                  .then(() => {
                                    setNotice(t.users.revokeSessionsSuccess(selectedUser.loginId));
                                  })
                                  .catch((e) =>
                                    setErrorBanner(
                                      errorMessage(e, t.common.requestFailed, language)
                                    )
                                  )
                              }
                              className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                            >
                              {t.users.revokeSessions}
                            </button>
                          </div>
                          {isDetailLocked(selectedUser) && (
                            <button
                              type="button"
                              onClick={() =>
                                void api
                                  .unlockUser(selectedUser.id)
                                  .then(() => api.getUserDetail(selectedUser.id))
                                  .then((d) => {
                                    setSelectedUser(d);
                                    setNotice(t.users.unlockSuccess(d.loginId));
                                    return loadUsers();
                                  })
                                  .catch((e) =>
                                    setErrorBanner(
                                      errorMessage(e, t.common.requestFailed, language)
                                    )
                                  )
                              }
                              className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                            >
                              {t.users.unlock}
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
                    )}
                  </aside>
                }
              />
            </section>
          )}

          {tab === "departments" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="shrink-0 border-b border-[var(--border-default)] px-6 py-4">
                <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                  {t.departments.title}
                </h1>
                <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                  {t.departments.subtitle}
                </p>
              </div>

              <div className="min-h-0 flex-1 overflow-auto">
                <div className="w-full max-w-[720px] p-6">
                <div className="mb-4 flex gap-2">
                  <input
                    type="text"
                    value={newDeptName}
                    onChange={(e) => setNewDeptName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !isImeComposing(e)) void handleCreateDepartment();
                    }}
                    placeholder={t.departments.newPlaceholder}
                    className="flex-1 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={!newDeptName.trim() || busyAction}
                    onClick={() => void handleCreateDepartment()}
                    className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                  >
                    {t.departments.add}
                  </button>
                </div>

                <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                  {departments.map((d) => (
                    <div
                      key={d.id}
                      className="flex items-center justify-between px-4 py-3 text-[13px]"
                    >
                      <span className="inline-flex items-center gap-2 font-medium text-[var(--text-primary)]">
                        <UserStatusIcon status={d.active ? "ACTIVE" : "REVOKED"} />
                        <span>{d.name}</span>
                      </span>
                      <button
                        type="button"
                        onClick={() =>
                          void api
                            .updateDepartment(d.id, { active: !d.active })
                            .then(() => loadDepartments())
                            .catch((e) =>
                              setErrorBanner(errorMessage(e, t.common.requestFailed, language))
                            )
                        }
                        className="rounded-[var(--radius-sm)] border border-[var(--border-default)] px-2.5 py-1 text-[12px] text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                      >
                        {d.active ? t.departments.deactivate : t.departments.reactivate}
                      </button>
                    </div>
                  ))}
                </div>
              </div>
              </div>
            </section>
          )}

          {tab === "skills" && (
            <SkillsPanel
              api={api}
              lang={language}
              initialSkillId={linkedSkillId}
              onNotice={setNotice}
              onError={setErrorBanner}
            />
          )}

          {tab === "shares" && (
            <ShareLinksPanel
              api={api}
              lang={language}
              onNotice={setNotice}
              onError={setErrorBanner}
            />
          )}

          {tab === "settings" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="shrink-0 border-b border-[var(--border-default)] px-6 py-4">
                <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                  {t.settings.title}
                </h1>
                <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                  {t.settings.subtitle}
                </p>
              </div>

              <div className="min-h-0 flex-1 overflow-auto">
                <div className="w-full max-w-[720px] space-y-6 p-6">
                <div>
                  <h2 className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]">
                    {t.settings.languageSectionTitle}
                  </h2>
                  <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                    <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
                      <div>
                        <label
                          htmlFor="console-language-select"
                          className="font-semibold text-[var(--text-primary)]"
                        >
                          {t.settings.languageLabel}
                        </label>
                        <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                          {t.settings.languageHelp}
                        </p>
                      </div>
                      <select
                        id="console-language-select"
                        aria-label={t.settings.languageAria}
                        value={language}
                        onChange={(e) =>
                          setLanguage(e.target.value === "en" ? "en" : "ko")
                        }
                        className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] font-medium text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                      >
                        <option value="ko">{t.settings.languageKo}</option>
                        <option value="en">{t.settings.languageEn}</option>
                      </select>
                    </div>
                    <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
                      <div>
                        <label
                          htmlFor="console-theme-select"
                          className="font-semibold text-[var(--text-primary)]"
                        >
                          {t.settings.themeLabel}
                        </label>
                        <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                          {t.settings.themeHelp}
                        </p>
                      </div>
                      <select
                        id="console-theme-select"
                        aria-label={t.settings.themeAria}
                        value={theme}
                        onChange={(e) =>
                          setTheme(e.target.value === "dark" ? "dark" : "light")
                        }
                        className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] font-medium text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                      >
                        <option value="light">{t.settings.themeLight}</option>
                        <option value="dark">{t.settings.themeDark}</option>
                      </select>
                    </div>
                  </div>
                </div>

                {settings && (
                  <div>
                    <h2 className="mb-2 text-[12px] font-semibold text-[var(--text-muted)]">
                      {t.settings.policySectionTitle}
                    </h2>
                    <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                      <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
                        <div>
                          <p
                            id="settings-signup-enabled-label"
                            className="font-semibold text-[var(--text-primary)]"
                          >
                            {t.settings.signupEnabledLabel}
                          </p>
                          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                            {t.settings.signupEnabledHelp}
                          </p>
                        </div>
                        <ToggleSwitch
                          checked={settings.signupEnabled}
                          labelledBy="settings-signup-enabled-label"
                          onChange={(next) =>
                            setSettings({ ...settings, signupEnabled: next })
                          }
                        />
                      </div>
                      <div className="flex items-center justify-between px-4 py-3.5 text-[13px]">
                        <div>
                          <p className="font-semibold text-[var(--text-primary)]">
                            {t.settings.leaseTtlLabel}
                          </p>
                          <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                            {t.settings.leaseTtlHelp}
                          </p>
                        </div>
                        <input
                          type="number"
                          min={0}
                          max={168}
                          value={settings.leaseTtlHours}
                          onChange={(e) =>
                            setSettings({ ...settings, leaseTtlHours: Number(e.target.value) })
                          }
                          className="tabular-nums w-24 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-right text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                        />
                      </div>
                      <div className="px-4 py-3.5 text-[13px]">
                        <label className="block font-semibold text-[var(--text-primary)]">
                          {t.settings.termsVersionLabel}
                        </label>
                        <input
                          type="text"
                          value={settings.termsVersion}
                          onChange={(e) => setSettings({ ...settings, termsVersion: e.target.value })}
                          className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                        />
                        <label className="mt-3.5 block font-semibold text-[var(--text-primary)]">
                          {t.settings.termsTextLabel}
                        </label>
                        <textarea
                          rows={3}
                          value={settings.termsText}
                          onChange={(e) => setSettings({ ...settings, termsText: e.target.value })}
                          className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                        />
                      </div>
                    </div>
                    <div className="mt-6">
                      <RetentionSettings
                        enabled={settings.autoDeleteEnabled}
                        days={settings.retentionDays}
                        lang={language}
                        onChange={(next) => setSettings({ ...settings, ...next })}
                      />
                    </div>
                    <div className="mt-4 flex justify-end">
                      <button
                        type="button"
                        disabled={busyAction || !isValidRetentionDays(settings.retentionDays)}
                        onClick={() => void handleSaveSettings()}
                        className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                      >
                        {busyAction ? t.settings.saving : t.settings.save}
                      </button>
                    </div>
                  </div>
                )}
              </div>
              </div>
            </section>
          )}

          {tab === "audit" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    {t.audit.title}
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    {t.audit.subtitle}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void refreshActiveTab()}
                  className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  <span>{t.common.refresh}</span>
                </button>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel={t.audit.inspectorResizeLabel}
                resizeTitle={t.common.dragToResizeTitle}
                left={
                  <div className="min-h-0 min-w-0 overflow-auto">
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
                          <tr className="border-b border-[var(--border-soft)]">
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
                                <td className="px-4 py-2.5 font-medium text-[var(--text-primary)]">
                                  {auditResultLabel(log.result, language)}
                                </td>
                              </tr>
                            );
                          })
                        )}
                      </tbody>
                    </table>
                  </div>
                }
                right={
                  <aside className="min-h-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
                    {!selectedAudit ? (
                      <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                        {t.audit.inspectorEmpty}
                      </div>
                    ) : (
                      <div className="space-y-4">
                        <div>
                          <div className="inline-flex items-center gap-1.5 font-mono text-[13px] font-bold text-[var(--text-primary)]">
                            <AuditActionIcon action={selectedAudit.action} />
                            <span>{selectedAudit.action}</span>
                          </div>
                          <p className="tabular-nums mt-1 font-mono text-[11.5px] text-[var(--text-muted)]">
                            <Timestamp value={selectedAudit.createdAt} />
                          </p>
                        </div>
                        <dl className="grid grid-cols-[80px_minmax(0,1fr)] gap-y-2 border-y border-[var(--border-default)] py-3 text-[12px]">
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
                    )}
                  </aside>
                }
              />
            </section>
          )}
        </main>
      </div>

      {confirmingRetention && settings && (
        <ActionConfirmModal
          title={t.retention.confirmTitle}
          description={t.retention.confirmDesc(settings.retentionDays)}
          confirmLabel={t.retention.confirmButton}
          destructive
          submitting={busyAction}
          lang={language}
          onCancel={() => setConfirmingRetention(false)}
          onConfirm={() => handleSaveSettings(true)}
        />
      )}

      {modalAction && (
        <ActionConfirmModal
          title={
            modalAction.kind === "reject"
              ? t.pending.rejectModalTitle
              : modalAction.kind === "revoke"
                ? t.users.revokeModalTitle
                : modalAction.kind === "delete"
                  ? t.users.deleteModalTitle
                  : t.users.rolesModalTitle
          }
          description={
            modalAction.kind === "reject"
              ? t.pending.rejectModalDesc(modalAction.user.loginId)
              : modalAction.kind === "revoke"
                ? t.users.revokeModalDesc(modalAction.user.loginId)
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
                : modalAction.kind === "delete"
                  ? t.users.deleteModalConfirm
                  : t.users.rolesModalConfirm
          }
          destructive={modalAction.kind !== "roles"}
          requireReason={modalAction.kind !== "roles"}
          requireReauth={modalAction.kind === "delete" || modalAction.kind === "roles"}
          submitting={busyAction}
          errorMessage={modalError}
          lang={language}
          onCancel={() => setModalAction(null)}
          onConfirm={handleModalConfirm}
        />
      )}
    </div>
  );
}
