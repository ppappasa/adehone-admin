import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Building2,
  CheckCircle2,
  ClipboardCopy,
  FileClock,
  KeyRound,
  Link2,
  LogOut,
  Moon,
  Package,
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
  type AdminUserDetailResponse,
  type AdminUserListItemDto,
  type ApiAdminRole,
  type AuditLogListResponse,
  type DepartmentDto,
} from "./lib/api-client";
import { isImeComposing } from "./lib/ime";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { ShareLinksPanel } from "./components/ShareLinksPanel";
import { SkillsPanel } from "./components/SkillsPanel";

type NavTab = "pending" | "users" | "departments" | "skills" | "shares" | "settings" | "audit";

const USER_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN"];
const SKILL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "SKILL_ADMIN"];

// Menu visibility only (docs/user-approval.md §9); the server enforces every permission.
const NAV_ITEMS = [
  { id: "pending", label: "승인 대기", Icon: UserCheck, roles: USER_ROLES },
  { id: "users", label: "사용자", Icon: Users, roles: USER_ROLES },
  { id: "departments", label: "부서", Icon: Building2, roles: USER_ROLES },
  { id: "skills", label: "스킬", Icon: Package, roles: SKILL_ROLES },
  { id: "shares", label: "공유 링크", Icon: Link2, roles: SKILL_ROLES },
  { id: "settings", label: "설정", Icon: Settings, roles: ["SYSTEM_ADMIN"] },
  { id: "audit", label: "감사 로그", Icon: FileClock, roles: ["SYSTEM_ADMIN", "AUDITOR"] },
] as const satisfies readonly { id: NavTab; roles: readonly ApiAdminRole[]; [key: string]: unknown }[];

export interface AppProps {
  client?: AdminApiClient;
  initialAdmin?: AdminMeResponse | null;
  untrustedPreviewText?: string;
}

const ALL_ROLES: ApiAdminRole[] = ["SYSTEM_ADMIN", "USER_ADMIN", "SKILL_ADMIN", "AUDITOR"];

export function App({ client: providedClient, initialAdmin, untrustedPreviewText }: AppProps) {
  const api = useMemo(() => providedClient ?? new AdminApiClient(), [providedClient]);

  const [darkMode, setDarkMode] = useState(false);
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
  const [pendingUsers, setPendingUsers] = useState<AdminUserListItemDto[]>([]);
  const [selectedPendingIds, setSelectedPendingIds] = useState<Set<string>>(new Set());
  const [users, setUsers] = useState<AdminUserListItemDto[]>([]);
  const [userSearch, setUserSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState<string>("");
  const [selectedUser, setSelectedUser] = useState<AdminUserDetailResponse | null>(null);
  const [departments, setDepartments] = useState<DepartmentDto[]>([]);
  const [newDeptName, setNewDeptName] = useState("");
  const [settings, setSettings] = useState<AdminSettingsDto | null>(null);
  const [auditLogs, setAuditLogs] = useState<AuditLogListResponse["items"]>([]);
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

  const loadPending = useCallback(async () => {
    const res = await api.listUsers({ status: "PENDING" });
    setPendingUsers(res.items);
    setSelectedPendingIds(new Set());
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

  async function handleApprove(user: AdminUserListItemDto) {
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
        <pre data-testid="plain-text-preview" className="text-xs">
          {untrustedPreviewText}
        </pre>
      </main>
    );
  }

  if (checkingSession) {
    return (
      <main className="flex min-h-screen items-center justify-center text-sm text-[var(--text-muted)]">
        세션 확인 중...
      </main>
    );
  }

  if (!admin) {
    return (
      <main className="mx-auto flex min-h-screen max-w-sm flex-col justify-center px-6">
        <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] p-6">
          <div className="flex items-center gap-2">
            <ShieldCheck className="h-5 w-5" aria-hidden="true" />
            <h1 className="text-base font-semibold">adehone-admin 콘솔 로그인</h1>
          </div>
          <p className="mt-1 text-xs text-[var(--text-muted)]">
            관리자 역할이 부여된 계정으로 로그인합니다.
          </p>

          <div className="mt-5 space-y-3">
            <div>
              <label htmlFor="admin-login-id" className="block text-xs font-medium">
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
                className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-2 text-sm"
              />
            </div>
            <div>
              <label htmlFor="admin-login-password" className="block text-xs font-medium">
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
                className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-2 text-sm"
              />
            </div>

            {loginError && (
              <p role="alert" className="text-xs text-[var(--status-destructive)]">
                {loginError}
              </p>
            )}

            <button
              type="button"
              onClick={() => void handleLoginSubmit()}
              disabled={loggingIn || !loginId.trim() || !loginPassword}
              className="w-full rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-sm font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
            >
              {loggingIn ? "확인 중..." : "로그인"}
            </button>
          </div>
        </div>
      </main>
    );
  }

  return (
    <div className="min-h-screen bg-[var(--surface-canvas)] text-[var(--text-primary)]">
      <header className="border-b border-[var(--border-default)] bg-[var(--surface-card)]">
        <div className="mx-auto flex max-w-6xl items-center justify-between px-6 py-3">
          <div className="flex items-center gap-6">
            <div className="flex items-center gap-2 font-semibold">
              <ShieldCheck className="h-5 w-5" aria-hidden="true" />
              <span>adehone-admin</span>
            </div>
            <nav aria-label="관리 메뉴" className="flex items-center gap-1 text-sm">
              {navItems.map(({ id, label, Icon }) => (
                <button
                  key={id}
                  type="button"
                  onClick={() => setTab(id)}
                  className={
                    tab === id
                      ? "flex items-center gap-1.5 rounded-[var(--radius-md)] bg-[var(--surface-subtle)] px-3 py-1.5 font-medium"
                      : "flex items-center gap-1.5 rounded-[var(--radius-md)] px-3 py-1.5 text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
                  }
                >
                  <Icon className="h-4 w-4" aria-hidden="true" />
                  <span>{label}</span>
                  {id === "pending" && pendingUsers.length > 0 && (
                    <span className="ml-1 rounded-full bg-[var(--status-selected)] px-1.5 py-0.5 text-[10px] text-white">
                      {pendingUsers.length}
                    </span>
                  )}
                </button>
              ))}
            </nav>
          </div>

          <div className="flex items-center gap-2 text-xs text-[var(--text-muted)]">
            <span>{admin.name}</span>
            <button
              type="button"
              onClick={() => setDarkMode((v) => !v)}
              aria-label="테마 전환"
              className="rounded p-1.5 hover:bg-[var(--surface-subtle)]"
            >
              {darkMode ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
            </button>
            <button
              type="button"
              onClick={() => void api.logout().then(() => setAdmin(null))}
              className="flex items-center gap-1 rounded px-2 py-1 hover:bg-[var(--surface-subtle)]"
            >
              <LogOut className="h-3.5 w-3.5" aria-hidden="true" />
              <span>로그아웃</span>
            </button>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-6xl px-6 py-6">
        {notice && (
          <div
            role="status"
            className="mb-4 flex items-center gap-2 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] px-4 py-2.5 text-sm"
          >
            <CheckCircle2 className="h-4 w-4 text-[var(--status-selected)]" aria-hidden="true" />
            <span>{notice}</span>
          </div>
        )}
        {errorBanner && (
          <div
            role="alert"
            className="mb-4 rounded-[var(--radius-md)] border border-[var(--status-destructive)] bg-[var(--surface-card)] px-4 py-2.5 text-sm text-[var(--status-destructive)]"
          >
            {errorBanner}
          </div>
        )}
        {tempPasswordBanner && (
          <div className="mb-4 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] p-4 text-sm">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 font-medium">
                <KeyRound className="h-4 w-4" aria-hidden="true" />
                <span>임시 비밀번호 (1회만 표시, 만료: {tempPasswordBanner.expiresAt})</span>
              </div>
              <button
                type="button"
                onClick={() => setTempPasswordBanner(null)}
                className="text-xs text-[var(--text-muted)] hover:underline"
              >
                닫기
              </button>
            </div>
            <div className="mt-2 flex items-center gap-2">
              <code className="rounded bg-[var(--surface-subtle)] px-2.5 py-1 font-mono text-xs">
                {tempPasswordBanner.temporaryPassword}
              </code>
              <button
                type="button"
                onClick={() =>
                  void navigator.clipboard?.writeText(tempPasswordBanner.temporaryPassword)
                }
                className="flex items-center gap-1 rounded border border-[var(--border-default)] px-2 py-1 text-xs"
              >
                <ClipboardCopy className="h-3.5 w-3.5" aria-hidden="true" />
                <span>복사</span>
              </button>
            </div>
          </div>
        )}

        {tab === "pending" && (
          <section>
            <div className="mb-4 flex items-center justify-between">
              <h1 className="text-base font-semibold">가입 승인 대기 ({pendingUsers.length})</h1>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void refreshActiveTab()}
                  className="flex items-center gap-1 rounded-[var(--radius-md)] px-3 py-1.5 text-xs text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
                >
                  <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
                  <span>새로고침</span>
                </button>
                <button
                  type="button"
                  disabled={selectedPendingIds.size === 0 || busyAction}
                  onClick={() => void handleBulkApprove()}
                  className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-1.5 text-xs font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
                >
                  선택 일괄 승인 ({selectedPendingIds.size})
                </button>
              </div>
            </div>

            <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
              <table className="w-full text-left text-sm">
                <thead className="border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-xs text-[var(--text-muted)]">
                  <tr>
                    <th className="w-10 px-3 py-2.5">선택</th>
                    <th className="px-3 py-2.5">아이디</th>
                    <th className="px-3 py-2.5">이름</th>
                    <th className="px-3 py-2.5">신청 시각</th>
                    <th className="px-3 py-2.5 text-right">처리</th>
                  </tr>
                </thead>
                <tbody>
                  {pendingUsers.length === 0 ? (
                    <tr>
                      <td colSpan={5} className="px-4 py-8 text-center text-xs text-[var(--text-muted)]">
                        승인 대기 중인 신청이 없습니다.
                      </td>
                    </tr>
                  ) : (
                    pendingUsers.map((u) => (
                      <tr key={u.id} className="border-b border-[var(--border-default)] last:border-0">
                        <td className="px-3 py-2.5">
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
                        <td className="px-3 py-2.5 font-mono text-xs">{u.loginId}</td>
                        <td className="px-3 py-2.5">{u.name}</td>
                        <td className="px-3 py-2.5 text-xs text-[var(--text-muted)]">{u.createdAt}</td>
                        <td className="px-3 py-2.5 text-right">
                          <div className="inline-flex gap-2">
                            <button
                              type="button"
                              disabled={busyAction}
                              onClick={() => void handleApprove(u)}
                              className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-2.5 py-1 text-xs font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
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
                              className="rounded-[var(--radius-md)] border border-[var(--status-destructive)] px-2.5 py-1 text-xs text-[var(--status-destructive)]"
                            >
                              반려
                            </button>
                          </div>
                        </td>
                      </tr>
                    ))
                  )}
                </tbody>
              </table>
            </div>
          </section>
        )}

        {tab === "users" && (
          <section className="grid gap-6 lg:grid-cols-[1fr_360px]">
            <div>
              <div className="mb-4 flex flex-wrap items-center gap-2">
                <div className="relative flex-1">
                  <Search
                    className="pointer-events-none absolute left-2.5 top-2.5 h-4 w-4 text-[var(--text-muted)]"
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
                    className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] py-2 pl-8 pr-3 text-sm"
                  />
                </div>
                <select
                  aria-label="상태 필터"
                  value={statusFilter}
                  onChange={(e) => setStatusFilter(e.target.value)}
                  className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] px-3 py-2 text-sm"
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
                  className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-2 text-xs font-medium text-[var(--accent-primary-fg)]"
                >
                  조회
                </button>
              </div>

              <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
                <table className="w-full text-left text-sm">
                  <thead className="border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-xs text-[var(--text-muted)]">
                    <tr>
                      <th className="px-3 py-2.5">아이디</th>
                      <th className="px-3 py-2.5">이름</th>
                      <th className="px-3 py-2.5">상태</th>
                      <th className="px-3 py-2.5">역할</th>
                      <th className="px-3 py-2.5">최근 접속</th>
                    </tr>
                  </thead>
                  <tbody>
                    {users.map((u) => (
                      <tr
                        key={u.id}
                        onClick={() => void api.getUserDetail(u.id).then(setSelectedUser)}
                        className="cursor-pointer border-b border-[var(--border-default)] hover:bg-[var(--surface-subtle)] last:border-0"
                      >
                        <td className="px-3 py-2.5 font-mono text-xs">{u.loginId}</td>
                        <td className="px-3 py-2.5">{u.name}</td>
                        <td className="px-3 py-2.5 text-xs">{u.status}</td>
                        <td className="px-3 py-2.5 text-xs text-[var(--text-muted)]">
                          {u.roles.join(", ") || "-"}
                        </td>
                        <td className="px-3 py-2.5 text-xs text-[var(--text-muted)]">
                          {u.lastLoginAt ?? "-"}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>

            <aside className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] p-4">
              {!selectedUser ? (
                <p className="text-xs text-[var(--text-muted)]">
                  목록에서 사용자를 선택하면 상세 정보와 통제 동작이 표시됩니다.
                </p>
              ) : (
                <div className="space-y-4">
                  <div>
                    <h2 className="text-sm font-semibold">{selectedUser.name}</h2>
                    <p className="font-mono text-xs text-[var(--text-muted)]">
                      {selectedUser.loginId} · {selectedUser.status}
                    </p>
                    <p className="mt-2 whitespace-pre-wrap text-xs text-[var(--text-muted)]">
                      {selectedUser.purpose}
                    </p>
                  </div>

                  <div className="flex flex-wrap gap-2">
                    {selectedUser.status === "ACTIVE" && (
                      <button
                        type="button"
                        onClick={() => {
                          setModalError(null);
                          setModalAction({ kind: "revoke", user: selectedUser });
                        }}
                        className="rounded-[var(--radius-md)] bg-[var(--status-destructive)] px-2.5 py-1 text-xs font-medium text-white"
                      >
                        승인 철회
                      </button>
                    )}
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
                        className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-2.5 py-1 text-xs font-medium text-[var(--accent-primary-fg)]"
                      >
                        재승인
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() =>
                        void api.resetPassword(selectedUser.id).then((res) => {
                          setTempPasswordBanner(res);
                          setNotice(`${selectedUser.loginId} 임시 비밀번호를 발급했습니다.`);
                        })
                      }
                      className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-2.5 py-1 text-xs"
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
                      className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-2.5 py-1 text-xs"
                    >
                      세션 강제 종료
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setModalError(null);
                        setModalAction({ kind: "delete", user: selectedUser });
                      }}
                      className="rounded-[var(--radius-md)] border border-[var(--status-destructive)] px-2.5 py-1 text-xs text-[var(--status-destructive)]"
                    >
                      삭제
                    </button>
                  </div>

                  <div className="border-t border-[var(--border-default)] pt-3">
                    <h3 className="text-xs font-medium">관리자 역할</h3>
                    <div className="mt-2 flex flex-wrap gap-2">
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
                                ? "rounded border border-[var(--status-selected)] px-2 py-0.5 text-[11px] font-medium text-[var(--status-selected)]"
                                : "rounded border border-[var(--border-default)] px-2 py-0.5 text-[11px] text-[var(--text-muted)]"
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
          </section>
        )}

        {tab === "departments" && (
          <section className="mx-auto max-w-[720px]">
            <h1 className="mb-4 text-base font-semibold">부서 관리</h1>
            <div className="mb-4 flex gap-2">
              <input
                type="text"
                value={newDeptName}
                onChange={(e) => setNewDeptName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !isImeComposing(e)) void handleCreateDepartment();
                }}
                placeholder="새 부서 이름"
                className="flex-1 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] px-3 py-2 text-sm"
              />
              <button
                type="button"
                disabled={!newDeptName.trim() || busyAction}
                onClick={() => void handleCreateDepartment()}
                className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-xs font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
              >
                추가
              </button>
            </div>
            <div className="divide-y divide-[var(--border-default)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
              {departments.map((d) => (
                <div key={d.id} className="flex items-center justify-between px-4 py-3 text-sm">
                  <span>{d.name}</span>
                  <button
                    type="button"
                    onClick={() =>
                      void api
                        .updateDepartment(d.id, { active: !d.active })
                        .then(() => loadDepartments())
                    }
                    className="text-xs text-[var(--text-muted)] hover:underline"
                  >
                    {d.active ? "사용 중지" : "다시 활성화"}
                  </button>
                </div>
              ))}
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
          <section className="mx-auto max-w-[720px]">
            <h1 className="mb-4 text-base font-semibold">운영 정책 설정</h1>
            <div className="divide-y divide-[var(--border-default)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
              <div className="flex items-center justify-between px-4 py-3 text-sm">
                <div>
                  <p className="font-medium">신규 가입 접수</p>
                  <p className="text-xs text-[var(--text-muted)]">비활성화하면 신규 가입이 차단됩니다.</p>
                </div>
                <input
                  type="checkbox"
                  checked={settings.signupEnabled}
                  onChange={(e) => setSettings({ ...settings, signupEnabled: e.target.checked })}
                />
              </div>
              <div className="flex items-center justify-between px-4 py-3 text-sm">
                <div>
                  <p className="font-medium">오프라인 허가증 유효 시간 (0~168시간)</p>
                  <p className="text-xs text-[var(--text-muted)]">0이면 항상 온라인 확인이 필요합니다.</p>
                </div>
                <input
                  type="number"
                  min={0}
                  max={168}
                  value={settings.leaseTtlHours}
                  onChange={(e) =>
                    setSettings({ ...settings, leaseTtlHours: Number(e.target.value) })
                  }
                  className="w-24 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-2 py-1 text-right text-sm"
                />
              </div>
              <div className="px-4 py-3 text-sm">
                <label className="block font-medium">약관 버전</label>
                <input
                  type="text"
                  value={settings.termsVersion}
                  onChange={(e) => setSettings({ ...settings, termsVersion: e.target.value })}
                  className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-1.5 text-sm"
                />
                <label className="mt-3 block font-medium">약관 문구</label>
                <textarea
                  rows={3}
                  value={settings.termsText}
                  onChange={(e) => setSettings({ ...settings, termsText: e.target.value })}
                  className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-3 py-1.5 text-sm"
                />
              </div>
            </div>
            <div className="mt-4 flex justify-end">
              <button
                type="button"
                disabled={busyAction}
                onClick={() => void handleSaveSettings()}
                className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-4 py-2 text-sm font-medium text-[var(--accent-primary-fg)] disabled:opacity-40"
              >
                {busyAction ? "저장 중..." : "설정 저장"}
              </button>
            </div>
          </section>
        )}

        {tab === "audit" && (
          <section>
            <h1 className="mb-4 text-base font-semibold">감사 로그</h1>
            <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
              <table className="w-full text-left text-xs">
                <thead className="border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[var(--text-muted)]">
                  <tr>
                    <th className="px-3 py-2">시각</th>
                    <th className="px-3 py-2">행위</th>
                    <th className="px-3 py-2">행위자</th>
                    <th className="px-3 py-2">대상</th>
                    <th className="px-3 py-2">결과</th>
                  </tr>
                </thead>
                <tbody>
                  {auditLogs.map((log) => (
                    <tr key={log.id} className="border-b border-[var(--border-default)] last:border-0">
                      <td className="px-3 py-2 font-mono">{log.createdAt}</td>
                      <td className="px-3 py-2 font-mono">{log.action}</td>
                      <td className="px-3 py-2 font-mono">{log.actorId ?? "-"}</td>
                      <td className="px-3 py-2 font-mono">
                        {log.targetType}:{log.targetId ?? "-"}
                      </td>
                      <td className="px-3 py-2">{log.result}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </section>
        )}
      </main>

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
