import { type CSSProperties, useCallback, useEffect, useMemo, useState } from "react";
import {
  Building2,
  CheckCircle2,
  ClipboardCopy,
  Clock,
  FileClock,
  KeyRound,
  Link2,
  LogOut,
  Moon,
  OctagonAlert,
  Package,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  Sun,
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
  type AuditLogListResponse,
  type DepartmentDto,
} from "./lib/api-client";
import { isImeComposing } from "./lib/ime";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { ResizableSplit } from "./components/ResizableSplit";
import { ShareLinksPanel } from "./components/ShareLinksPanel";
import { SkillsPanel } from "./components/SkillsPanel";
import {
  AuditActionIcon,
  UserStatusIcon,
  UserStatusInline,
} from "./components/StatusIndicator";

type NavTab = "pending" | "users" | "departments" | "skills" | "shares" | "settings" | "audit";
type NavGroup = "접근 통제" | "콘텐츠 통제" | "운영";

const USER_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN"];
const SKILL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN"];
const AUDIT_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "AUDITOR"];

// Menu visibility only (docs/user-approval.md §9); the server enforces every permission.
const NAV_ITEMS = [
  { id: "pending", group: "접근 통제", label: "승인 대기", Icon: UserCheck, roles: USER_ROLES },
  { id: "users", group: "접근 통제", label: "사용자", Icon: Users, roles: USER_ROLES },
  { id: "skills", group: "콘텐츠 통제", label: "스킬", Icon: Package, roles: SKILL_ROLES },
  { id: "shares", group: "콘텐츠 통제", label: "공유 링크", Icon: Link2, roles: SKILL_ROLES },
  { id: "audit", group: "콘텐츠 통제", label: "감사 로그", Icon: FileClock, roles: AUDIT_ROLES },
  { id: "departments", group: "운영", label: "부서", Icon: Building2, roles: USER_ROLES },
  { id: "settings", group: "운영", label: "설정", Icon: Settings, roles: ["SYSTEM_ADMIN"] },
] as const satisfies readonly {
  id: NavTab;
  group: NavGroup;
  label: string;
  roles: readonly ApiAdminRole[];
  [key: string]: unknown;
}[];

const NAV_GROUPS: readonly NavGroup[] = ["접근 통제", "콘텐츠 통제", "운영"];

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

  const [darkMode, setDarkMode] = useState(false);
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
  const [auditLogs, setAuditLogs] = useState<AuditItem[]>([]);
  const [selectedAudit, setSelectedAudit] = useState<AuditItem | null>(null);
  const [tempPasswordBanner, setTempPasswordBanner] = useState<AdminPasswordResetResponse | null>(
    null
  );
  const [busyAction, setBusyAction] = useState(false);

  const navItems = NAV_ITEMS.filter((item) =>
    item.roles.some((role) => admin?.roles.includes(role))
  );
  const tab: NavTab = navItems.some((item) => item.id === selectedTab)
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
    document.documentElement.classList.toggle("dark", darkMode);
  }, [darkMode]);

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

  const loadPending = useCallback(async () => {
    const res = await api.listUsers({ status: "PENDING" });
    setPendingUsers(res.items);
    setSelectedPendingIds(new Set());
    setSelectedPendingDetail((prev) =>
      prev && res.items.some((u) => u.id === prev.id) ? prev : null
    );
  }, [api]);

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
      if (tab === "settings") await loadSettings();
      if (tab === "audit") await loadAudits();
    } catch (e) {
      setErrorBanner(e instanceof ApiClientError ? e.body.message : "데이터 조회에 실패했습니다.");
    }
  }, [admin, tab, loadPending, loadUsers, loadDepartments, loadSettings, loadAudits]);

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
      setLoginError(
        e instanceof ApiClientError ? e.body.message : "로그인에 실패했습니다. 다시 시도해 주세요."
      );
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
      setNotice(`${user.loginId} 사용자를 승인했습니다.`);
    } catch (e) {
      setErrorBanner(e instanceof ApiClientError ? e.body.message : "승인 처리에 실패했습니다.");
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
      setNotice(`일괄 승인 결과: 성공 ${okCount}건, 실패 ${failCount}건`);
    } catch (e) {
      setErrorBanner(e instanceof ApiClientError ? e.body.message : "일괄 승인에 실패했습니다.");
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
        setNotice(`${modalAction.user.loginId} 신청을 반려했습니다.`);
      } else if (modalAction.kind === "revoke") {
        await api.revokeUser(modalAction.user.id, modalAction.user.version, payload.reason);
        setModalAction(null);
        const detail = await api.getUserDetail(modalAction.user.id);
        setSelectedUser(detail);
        await loadUsers();
        setNotice(`${modalAction.user.loginId} 승인을 철회했습니다.`);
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
        setNotice(`${modalAction.user.loginId} 사용자를 삭제했습니다.`);
      } else if (modalAction.kind === "roles") {
        await api.reauth(payload.reauthPassword);
        await api.updateRoles(modalAction.user.id, modalAction.user.version, modalAction.nextRoles);
        setModalAction(null);
        const detail = await api.getUserDetail(modalAction.user.id);
        setSelectedUser(detail);
        await loadUsers();
        setNotice(`${modalAction.user.loginId} 관리자 역할을 변경했습니다.`);
      }
    } catch (e) {
      setModalError(e instanceof ApiClientError ? e.body.message : "요청 처리에 실패했습니다.");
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
      setNotice(`부서 '${created.name}'을(를) 추가했습니다.`);
    } catch (e) {
      setErrorBanner(e instanceof ApiClientError ? e.body.message : "부서 추가에 실패했습니다.");
    } finally {
      setBusyAction(false);
    }
  }

  async function handleSaveSettings() {
    if (!settings || busyAction) return;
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
      });
      setSettings(updated);
      setNotice("설정을 저장했습니다.");
    } catch (e) {
      setErrorBanner(e instanceof ApiClientError ? e.body.message : "설정 저장에 실패했습니다.");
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
        세션 확인 중...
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
                adehone-admin 콘솔 로그인
              </h1>
              <p className="text-[12px] text-[var(--text-muted)]">
                관리자 역할이 부여된 계정으로 로그인합니다.
              </p>
            </div>
          </div>

          <div className="mt-5 space-y-3.5">
            <div>
              <label
                htmlFor="admin-login-id"
                className="block text-[12px] font-semibold text-[var(--text-primary)]"
              >
                아이디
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
                비밀번호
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
              {loggingIn ? "확인 중..." : "로그인"}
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
      <aside className="flex min-h-screen flex-col border-r border-[var(--border-default)] bg-[var(--surface-rail)]">
        <div
          className={`flex items-center border-b border-[var(--border-default)] px-3 py-3 ${
            railCollapsed ? "flex-col gap-2" : "justify-between"
          }`}
        >
          <div className="flex min-w-0 items-center gap-2">
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[var(--radius-md)] bg-[var(--accent-primary)] text-[var(--accent-primary-fg)]">
              <ShieldCheck className="h-4 w-4" strokeWidth={2.2} aria-hidden="true" />
            </span>
            {!railCollapsed && (
              <span className="truncate text-[13.5px] font-bold tracking-[-0.02em] text-[var(--text-primary)]">
                adehone-admin
              </span>
            )}
          </div>
          <button
            type="button"
            onClick={() => setManualRailCollapsed(!railCollapsed)}
            aria-label={railCollapsed ? "사이드바 펼치기" : "사이드바 접기"}
            title={railCollapsed ? "사이드바 펼치기" : "사이드바 접기"}
            className="rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
          >
            {railCollapsed ? (
              <PanelLeftOpen className="h-4 w-4" aria-hidden="true" />
            ) : (
              <PanelLeftClose className="h-4 w-4" aria-hidden="true" />
            )}
          </button>
        </div>

        <div className="px-2.5 pt-3">
          {railCollapsed ? (
            <div
              title={
                systemStatus
                  ? `사내 서버 정상 (${systemStatus.masterKeyKid})`
                  : "사내 서버 연결됨"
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
                  <span>사내 서버 정상</span>
                </span>
                {systemStatus?.serverVersion && (
                  <span className="tabular-nums font-mono text-[11px] text-[var(--monolith-muted)]">
                    v{systemStatus.serverVersion}
                  </span>
                )}
              </div>
              <dl className="mt-2 space-y-1 text-[11px]">
                <div className="flex items-center justify-between gap-2">
                  <dt className="text-[var(--monolith-muted)]">마스터 키</dt>
                  <dd className="truncate font-mono text-[var(--monolith-text)]">
                    {systemStatus?.masterKeyKid ?? "연결 확인됨"}
                  </dd>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <dt className="text-[var(--monolith-muted)]">저장소</dt>
                  <dd className="font-mono text-[var(--monolith-text)]">
                    {systemStatus?.dbEngine ?? "sqlite-wal"}
                  </dd>
                </div>
              </dl>
            </div>
          )}
        </div>

        <nav aria-label="관리 메뉴" className="flex-1 space-y-4 overflow-y-auto px-2.5 py-4">
          {NAV_GROUPS.map((group) => {
            const groupItems = navItems.filter((item) => item.group === group);
            if (groupItems.length === 0) return null;
            return (
              <div key={group}>
                {!railCollapsed && (
                  <div className="mb-1.5 px-2.5 text-[11px] font-semibold text-[var(--text-muted)]">
                    {group}
                  </div>
                )}
                <div className="space-y-0.5">
                  {groupItems.map(({ id, label, Icon }) => {
                    const active = tab === id;
                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={() => setTab(id)}
                        title={label}
                        className={`flex w-full items-center rounded-[var(--radius-md)] py-2 text-[12.5px] ${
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
                        {!railCollapsed && id === "pending" && pendingUsers.length > 0 && (
                          <span className="tabular-nums rounded-full bg-[var(--accent-soft)] px-1.5 py-0.5 text-[11px] font-bold text-[var(--accent-ink)]">
                            {pendingUsers.length}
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

        <div className="border-t border-[var(--border-default)] p-2.5">
          {!railCollapsed && (
            <div className="mb-2 rounded-[var(--radius-md)] bg-[var(--surface-subtle)] px-2.5 py-2">
              <div className="truncate text-[12.5px] font-semibold text-[var(--text-primary)]">
                {admin.name}
              </div>
              <div className="truncate font-mono text-[11px] text-[var(--text-muted)]">
                {admin.roles[0] ?? admin.loginId}
              </div>
            </div>
          )}
          <div className={`flex items-center gap-1 ${railCollapsed ? "flex-col" : ""}`}>
            <button
              type="button"
              onClick={() => setDarkMode((v) => !v)}
              aria-label="테마 전환"
              title="테마 전환"
              className="inline-flex items-center justify-center rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
            >
              {darkMode ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
            <button
              type="button"
              onClick={() => void api.logout().then(() => setAdmin(null))}
              title="로그아웃"
              className={`inline-flex items-center justify-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] ${
                railCollapsed ? "w-full px-1.5" : "flex-1 px-2.5"
              }`}
            >
              <LogOut className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span className={railCollapsed ? "sr-only" : ""}>로그아웃</span>
            </button>
          </div>
        </div>
      </aside>

      <div className="flex min-h-screen min-w-0 flex-col p-3">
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
                      <span>
                        임시 비밀번호 (1회만 표시, 만료 {tempPasswordBanner.expiresAt})
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => setTempPasswordBanner(null)}
                      className="text-[12px] text-[var(--text-muted)] hover:underline"
                    >
                      닫기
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
                      <span>복사</span>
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
                    가입 승인 대기
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    신규 가입 신청자의 신원과 사용 목적을 확인한 뒤 승인하거나 사유를 적어 반려합니다.
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => void refreshActiveTab()}
                    className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                  >
                    <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                    <span>새로고침</span>
                  </button>
                  <button
                    type="button"
                    disabled={selectedPendingIds.size === 0 || busyAction}
                    onClick={() => void handleBulkApprove()}
                    className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3.5 py-1.5 text-[12px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                  >
                    선택 일괄 승인 ({selectedPendingIds.size})
                  </button>
                </div>
              </div>

              <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">승인 대기</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
                    {pendingUsers.length}건
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">일괄 선택</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
                    {selectedPendingIds.size}건
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">처리 원칙</div>
                  <div className="mt-0.5 text-[13px] font-semibold text-[var(--text-primary)]">
                    서버 확정 후 반영
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">감사 기록</div>
                  <div className="mt-0.5 text-[13px] font-semibold text-[var(--status-ok)]">
                    트랜잭션 원자 기록
                  </div>
                </div>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel="승인 대기 상세 패널 너비 조절"
                left={
                  <div className="min-w-0 overflow-auto">
                  <table className="w-full border-collapse text-left text-[12.5px]">
                    <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                      <tr className="h-[38px]">
                        <th className="w-16 min-w-16 whitespace-nowrap px-4 py-2">선택</th>
                        <th className="px-4 py-2">아이디</th>
                        <th className="px-4 py-2">이름</th>
                        <th className="px-4 py-2">신청 시각</th>
                        <th className="px-4 py-2 text-right">처리</th>
                      </tr>
                    </thead>
                    <tbody>
                      {pendingUsers.length === 0 ? (
                        <tr className="border-b border-[var(--border-soft)]">
                          <td
                            colSpan={5}
                            className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                          >
                            승인 대기 중인 신청이 없습니다.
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
                                  .catch(() => {})
                              }
                              className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                                selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                              }`}
                            >
                              <td
                                className="px-4 py-2.5"
                                onClick={(e) => e.stopPropagation()}
                              >
                                <input
                                  type="checkbox"
                                  aria-label={`${u.loginId} 선택`}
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
                                {u.createdAt}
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
                                    승인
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
                                    반려
                                  </button>
                                </div>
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
                  {!selectedPendingDetail ? (
                    <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                      신청 행을 선택하면 신청 목적과 상세 정보를 확인할 수 있습니다.
                    </div>
                  ) : (
                    <div className="space-y-4">
                      <div>
                        <UserStatusInline
                          status={selectedPendingDetail.status}
                          locked={isDetailLocked(selectedPendingDetail)}
                        />
                        <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                          {selectedPendingDetail.name}
                        </h2>
                        <p className="font-mono text-[12px] text-[var(--text-muted)]">
                          {selectedPendingDetail.loginId}
                        </p>
                      </div>

                      <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
                        <dt className="text-[var(--text-muted)]">신청 시각</dt>
                        <dd className="tabular-nums text-[var(--text-primary)]">
                          {selectedPendingDetail.createdAt}
                        </dd>
                        <dt className="text-[var(--text-muted)]">버전</dt>
                        <dd className="tabular-nums font-mono text-[var(--text-secondary)]">
                          v{selectedPendingDetail.version}
                        </dd>
                      </dl>

                      <div>
                        <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                          신청 목적 (일반 텍스트)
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
                          승인 확정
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
                          반려 사유 입력
                        </button>
                      </div>
                    </div>
                  )}
                </aside>
                }
              />
            </section>
          )}

          {tab === "users" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    사용자 관리
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    사용자 계정 상태, 기기·허가증, 관리자 역할을 조회하고 철회·세션 종료를 실행합니다.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void refreshActiveTab()}
                  className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  <span>새로고침</span>
                </button>
              </div>

              <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">조회 사용자</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
                    {users.length}명
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">사용 승인</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-ok)]">
                    {activeUserCount}명
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">일시 잠금</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
                    {lockedUserCount}명
                  </div>
                </div>
                <div className="px-5 py-2.5">
                  <div className="text-[11.5px] text-[var(--text-muted)]">승인 철회</div>
                  <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-danger)]">
                    {revokedUserCount}명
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
                    placeholder="아이디 또는 이름 검색"
                    className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
                  />
                </div>
                <select
                  aria-label="상태 필터"
                  value={statusFilter}
                  onChange={(e) => setStatusFilter(e.target.value)}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12.5px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                >
                  <option value="">전체 상태</option>
                  <option value="ACTIVE">ACTIVE</option>
                  <option value="PENDING">PENDING</option>
                  <option value="REJECTED">REJECTED</option>
                  <option value="REVOKED">REVOKED</option>
                </select>
                <button
                  type="button"
                  onClick={() => void loadUsers()}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                >
                  조회
                </button>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel="사용자 상세 패널 너비 조절"
                left={
                  <div className="min-w-0 overflow-auto">
                  <table className="w-full border-collapse text-left text-[12.5px]">
                    <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                      <tr className="h-[38px]">
                        <th className="px-4 py-2">아이디</th>
                        <th className="px-4 py-2">이름</th>
                        <th className="px-4 py-2">상태</th>
                        <th className="px-4 py-2">역할</th>
                        <th className="px-4 py-2">최근 접속</th>
                      </tr>
                    </thead>
                    <tbody>
                      {users.length === 0 ? (
                        <tr className="border-b border-[var(--border-soft)]">
                          <td
                            colSpan={5}
                            className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                          >
                            조건에 맞는 사용자가 없습니다.
                          </td>
                        </tr>
                      ) : (
                        users.map((u) => {
                          const selected = selectedUser?.id === u.id;
                          return (
                            <tr
                              key={u.id}
                              onClick={() => void api.getUserDetail(u.id).then(setSelectedUser)}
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
                                <UserStatusInline status={u.status} locked={u.locked} />
                              </td>
                              <td className="px-4 py-2.5 font-mono text-[11.5px] text-[var(--text-muted)]">
                                {u.roles.join(", ") || "-"}
                              </td>
                              <td className="tabular-nums px-4 py-2.5 text-[12px] text-[var(--text-muted)]">
                                {u.lastLoginAt ?? "-"}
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
                      목록에서 사용자를 선택하면 상세 정보와 통제 동작이 표시됩니다.
                    </div>
                  ) : (
                    <div className="space-y-4">
                      <div>
                        <UserStatusInline
                          status={selectedUser.status}
                          locked={isDetailLocked(selectedUser)}
                        />
                        <h2 className="mt-1.5 text-[15.5px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                          {selectedUser.name}
                        </h2>
                        <p className="font-mono text-[12px] text-[var(--text-muted)]">
                          {selectedUser.loginId}
                        </p>
                      </div>

                      <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-y-1.5 border-y border-[var(--border-default)] py-3 text-[12px]">
                        <dt className="text-[var(--text-muted)]">부서</dt>
                        <dd className="text-[var(--text-primary)]">
                          {departmentNameMap.get(selectedUser.departmentId) ??
                            selectedUser.departmentId}
                        </dd>
                        <dt className="text-[var(--text-muted)]">활성 세션</dt>
                        <dd className="tabular-nums text-[var(--text-primary)]">
                          {selectedUser.activeSessions.length}건
                        </dd>
                        <dt className="text-[var(--text-muted)]">등록 기기</dt>
                        <dd className="tabular-nums text-[var(--text-primary)]">
                          {selectedUser.devices.length}대
                        </dd>
                      </dl>

                      <div>
                        <div className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                          가입 목적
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
                                  setNotice(`${d.loginId} 사용자를 재승인했습니다.`);
                                  return loadUsers();
                                })
                            }
                            className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-1.5 text-[12px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)]"
                          >
                            재승인
                          </button>
                        )}
                        <div className="grid grid-cols-2 gap-2">
                          <button
                            type="button"
                            onClick={() =>
                              void api.resetPassword(selectedUser.id).then((res) => {
                                setTempPasswordBanner(res);
                                setNotice(`${selectedUser.loginId} 임시 비밀번호를 발급했습니다.`);
                              })
                            }
                            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                          >
                            비밀번호 초기화
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              void api.revokeAllSessions(selectedUser.id).then(() => {
                                setNotice(`${selectedUser.loginId} 세션을 모두 종료했습니다.`);
                              })
                            }
                            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                          >
                            세션 강제 종료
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
                                  setNotice(`${d.loginId} 계정 잠금을 해제했습니다.`);
                                  return loadUsers();
                                })
                            }
                            className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                          >
                            잠금 해제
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
                              승인 철회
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
                            삭제
                          </button>
                        </div>
                      </div>

                      <div className="border-t border-[var(--border-default)] pt-3">
                        <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
                          관리자 역할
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
                                    ? "rounded-[var(--radius-sm)] border border-[var(--accent-primary)] bg-[var(--accent-soft)] px-2 py-0.5 font-mono text-[11px] font-semibold text-[var(--accent-ink)]"
                                    : "rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-muted)] hover:bg-[var(--surface-hover)]"
                                }
                              >
                                {role}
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
            <section className="flex min-h-0 flex-1 flex-col overflow-auto">
              <div className="border-b border-[var(--border-default)] px-6 py-4">
                <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                  부서 관리
                </h1>
                <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                  가입 신청 시 사용자가 선택할 조직 부서 목록을 관리합니다.
                </p>
              </div>

              <div className="w-full max-w-[720px] p-6">
                <div className="mb-4 flex gap-2">
                  <input
                    type="text"
                    value={newDeptName}
                    onChange={(e) => setNewDeptName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !isImeComposing(e)) void handleCreateDepartment();
                    }}
                    placeholder="새 부서 이름"
                    className="flex-1 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                  />
                  <button
                    type="button"
                    disabled={!newDeptName.trim() || busyAction}
                    onClick={() => void handleCreateDepartment()}
                    className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                  >
                    추가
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
                        }
                        className="rounded-[var(--radius-sm)] border border-[var(--border-default)] px-2.5 py-1 text-[12px] text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                      >
                        {d.active ? "사용 중지" : "다시 활성화"}
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </section>
          )}

          {tab === "skills" && (
            <SkillsPanel api={api} onNotice={setNotice} onError={setErrorBanner} />
          )}

          {tab === "shares" && (
            <ShareLinksPanel api={api} onNotice={setNotice} onError={setErrorBanner} />
          )}

          {tab === "settings" && settings && (
            <section className="flex min-h-0 flex-1 flex-col overflow-auto">
              <div className="border-b border-[var(--border-default)] px-6 py-4">
                <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                  운영 정책 설정
                </h1>
                <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                  신규 가입 접수 여부, 오프라인 허가증 유효 시간, 약관 문구를 관리합니다.
                </p>
              </div>

              <div className="w-full max-w-[720px] p-6">
                <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
                  <div className="flex items-center justify-between px-4 py-3.5 text-[13px]">
                    <div>
                      <p className="font-semibold text-[var(--text-primary)]">신규 가입 접수</p>
                      <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                        비활성화하면 신규 가입이 차단됩니다.
                      </p>
                    </div>
                    <input
                      type="checkbox"
                      checked={settings.signupEnabled}
                      onChange={(e) =>
                        setSettings({ ...settings, signupEnabled: e.target.checked })
                      }
                    />
                  </div>
                  <div className="flex items-center justify-between px-4 py-3.5 text-[13px]">
                    <div>
                      <p className="font-semibold text-[var(--text-primary)]">
                        오프라인 허가증 유효 시간 (0~168시간)
                      </p>
                      <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                        0이면 항상 온라인 확인이 필요합니다.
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
                      약관 버전
                    </label>
                    <input
                      type="text"
                      value={settings.termsVersion}
                      onChange={(e) => setSettings({ ...settings, termsVersion: e.target.value })}
                      className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                    />
                    <label className="mt-3.5 block font-semibold text-[var(--text-primary)]">
                      약관 문구
                    </label>
                    <textarea
                      rows={3}
                      value={settings.termsText}
                      onChange={(e) => setSettings({ ...settings, termsText: e.target.value })}
                      className="mt-1.5 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[13px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                    />
                  </div>
                </div>
                <div className="mt-4 flex justify-end">
                  <button
                    type="button"
                    disabled={busyAction}
                    onClick={() => void handleSaveSettings()}
                    className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-[12.5px] font-semibold text-[var(--accent-primary-fg)] hover:bg-[var(--accent-primary-hover)] disabled:opacity-40"
                  >
                    {busyAction ? "저장 중..." : "설정 저장"}
                  </button>
                </div>
              </div>
            </section>
          )}

          {tab === "audit" && (
            <section className="flex min-h-0 flex-1 flex-col">
              <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
                <div>
                  <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
                    감사 로그
                  </h1>
                  <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
                    로그인, 승인, 키 발급, 평문 열람, 차단 및 폐기 이력을 시간 순으로 조회합니다.
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void refreshActiveTab()}
                  className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  <span>새로고침</span>
                </button>
              </div>

              <ResizableSplit
                storageKey="console:inspector-width"
                ariaLabel="감사 로그 상세 패널 너비 조절"
                left={
                  <div className="min-w-0 overflow-auto">
                  <table className="w-full border-collapse text-left text-[12.5px]">
                    <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                      <tr className="h-[38px]">
                        <th className="px-4 py-2">시각</th>
                        <th className="px-4 py-2">행위</th>
                        <th className="px-4 py-2">행위자</th>
                        <th className="px-4 py-2">대상</th>
                        <th className="px-4 py-2">결과</th>
                      </tr>
                    </thead>
                    <tbody>
                      {auditLogs.length === 0 ? (
                        <tr className="border-b border-[var(--border-soft)]">
                          <td
                            colSpan={5}
                            className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                          >
                            표시할 감사 로그가 없습니다.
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
                                {log.createdAt}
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
                                {log.result}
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
                      감사 행을 선택하면 상세 내역이 표시됩니다. 비밀번호와 토큰 원문은 기록하지 않습니다.
                    </div>
                  ) : (
                    <div className="space-y-4">
                      <div>
                        <div className="inline-flex items-center gap-1.5 font-mono text-[13px] font-bold text-[var(--text-primary)]">
                          <AuditActionIcon action={selectedAudit.action} />
                          <span>{selectedAudit.action}</span>
                        </div>
                        <p className="tabular-nums mt-1 font-mono text-[11.5px] text-[var(--text-muted)]">
                          {selectedAudit.createdAt}
                        </p>
                      </div>
                      <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-y-2 border-y border-[var(--border-default)] py-3 text-[12px]">
                        <dt className="text-[var(--text-muted)]">로그 ID</dt>
                        <dd className="break-all font-mono text-[var(--text-primary)]">
                          {selectedAudit.id}
                        </dd>
                        <dt className="text-[var(--text-muted)]">행위자</dt>
                        <dd className="break-all font-mono text-[var(--text-secondary)]">
                          {selectedAudit.actorId ?? "-"}
                        </dd>
                        <dt className="text-[var(--text-muted)]">대상</dt>
                        <dd className="break-all font-mono text-[var(--text-secondary)]">
                          {selectedAudit.targetType}:{selectedAudit.targetId ?? "-"}
                        </dd>
                        <dt className="text-[var(--text-muted)]">결과</dt>
                        <dd className="font-semibold text-[var(--text-primary)]">
                          {selectedAudit.result}
                        </dd>
                      </dl>
                      <p className="text-[11.5px] text-[var(--text-muted)]">
                        감사 로그는 추가만 가능하며, 비밀번호·토큰·복호화 키 원문은 저장되지 않습니다.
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

      {modalAction && (
        <ActionConfirmModal
          title={
            modalAction.kind === "reject"
              ? "가입 신청 반려"
              : modalAction.kind === "revoke"
                ? "사용자 승인 철회"
                : modalAction.kind === "delete"
                  ? "사용자 영구 삭제"
                  : "관리자 역할 변경"
          }
          description={
            modalAction.kind === "reject"
              ? `${modalAction.user.loginId} 신청을 반려합니다.`
              : modalAction.kind === "revoke"
                ? `${modalAction.user.loginId}의 모든 세션이 즉시 종료됩니다.`
                : modalAction.kind === "delete"
                  ? `${modalAction.user.loginId} 계정을 삭제하고 개인정보를 지웁니다. 복구할 수 없습니다.`
                  : `${modalAction.user.loginId}의 관리자 역할을 [${modalAction.nextRoles.join(", ") || "없음"}](으)로 변경합니다.`
          }
          confirmLabel={
            modalAction.kind === "reject"
              ? "반려 확정"
              : modalAction.kind === "revoke"
                ? "철회 확정"
                : modalAction.kind === "delete"
                  ? "영구 삭제"
                  : "역할 저장"
          }
          destructive={modalAction.kind !== "roles"}
          requireReason={modalAction.kind !== "roles"}
          requireReauth={modalAction.kind === "delete" || modalAction.kind === "roles"}
          submitting={busyAction}
          errorMessage={modalError}
          onCancel={() => setModalAction(null)}
          onConfirm={handleModalConfirm}
        />
      )}
    </div>
  );
}
