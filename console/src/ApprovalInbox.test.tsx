import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";

beforeEach(() => {
  vi.stubEnv("TZ", "Asia/Seoul");
});

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, delegations: [], csrfToken: "t" };
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

const HOSTILE_REASON = `<img src=x onerror=alert(1)> 목적 불명확`;

const REJECTED = {
  id: "ush_2",
  targetType: "user",
  targetId: "usr_alice",
  targetDeleted: false,
  targetLoginId: "alice.kim",
  targetName: "Alice Kim",
  action: "REJECTED",
  actorId: "usr_admin",
  actorLoginId: "console.admin",
  reason: HOSTILE_REASON,
  createdAt: "2026-12-02T09:00:00Z",
};

const DELETED = {
  id: "ush_9",
  targetType: "user",
  targetId: "usr_gone",
  targetDeleted: true,
  action: "DELETED",
  actorId: "usr_admin",
  actorLoginId: "console.admin",
  createdAt: "2026-12-01T09:00:00Z",
};

const ALICE_FLOW = {
  targetType: "user",
  targetId: "usr_alice",
  targetDeleted: false,
  name: "Alice Kim",
  version: 4,
  user: { loginId: "alice.kim", departmentName: "Engineering", status: "REJECTED" },
  entries: [
    { id: "ush_1", action: "REQUESTED", actorLoginId: "alice.kim", createdAt: "2026-12-01T08:00:00Z" },
    {
      id: "ush_2",
      action: "REJECTED",
      actorLoginId: "console.admin",
      reason: HOSTILE_REASON,
      createdAt: "2026-12-02T09:00:00Z",
    },
  ],
};

/** An approved account whose skill access was switched off and back on (ADR-0011). */
const BOB_FLOW = {
  targetType: "user",
  targetId: "usr_bob",
  targetDeleted: false,
  name: "Bob Lee",
  version: 7,
  user: { loginId: "bob.lee", departmentName: "Engineering", status: "ACTIVE" },
  entries: [
    { id: "ush_3", action: "REQUESTED", actorLoginId: "bob.lee", createdAt: "2026-12-01T08:00:00Z" },
    { id: "ush_4", action: "APPROVED", actorLoginId: "console.admin", createdAt: "2026-12-01T09:00:00Z" },
    {
      id: "usk_1",
      action: "SKILL_ACCESS_REVOKED",
      actorLoginId: "console.admin",
      reason: HOSTILE_REASON,
      createdAt: "2026-12-03T09:00:00Z",
    },
    {
      id: "usk_2",
      action: "SKILL_ACCESS_GRANTED",
      actorLoginId: "console.admin",
      createdAt: "2026-12-04T09:00:00Z",
    },
  ],
};

const BOB_REVOKED = {
  id: "usk_1",
  targetType: "user",
  targetId: "usr_bob",
  targetDeleted: false,
  targetLoginId: "bob.lee",
  targetName: "Bob Lee",
  action: "SKILL_ACCESS_REVOKED",
  actorId: "usr_admin",
  actorLoginId: "console.admin",
  reason: HOSTILE_REASON,
  createdAt: "2026-12-03T09:00:00Z",
};

/** A fake admin API; `calls` records every requested URL. */
function fakeApi(options: { pending?: number; summaryStatus?: () => number } = {}) {
  const calls: string[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input) => {
    const url = String(input);
    calls.push(url);
    if (url.includes("/approvals/summary")) {
      const status = options.summaryStatus?.() ?? 200;
      if (status !== 200) return json({ code: "unauthorized", message: "expired" }, status);
      return json({ pendingUsers: options.pending ?? 0 });
    }
    if (url.includes("/approvals/history/user/usr_bob")) return json(BOB_FLOW);
    if (url.includes("/approvals/history/user/")) return json(ALICE_FLOW);
    if (url.includes("/approvals/history") && url.includes("action=SKILL_ACCESS_REVOKED")) {
      return json({ items: [BOB_REVOKED] });
    }
    if (url.includes("/approvals/history")) {
      if (url.includes("cursor=")) return json({ items: [DELETED] });
      return json({ items: [REJECTED], nextCursor: "next-page" });
    }
    return json({ items: [] });
  });
  return { calls, client: new AdminApiClient({ fetchImpl }) };
}

function menuLabels() {
  const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
  return within(nav)
    .getAllByRole("button")
    .map((b) => b.getAttribute("title")?.split(",")[0]);
}

describe("Approval inbox navigation", () => {
  it("groups the inbox first and puts user management and history under operations", async () => {
    const { client } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);

    expect(menuLabels()).toEqual([
      "사용자 승인",
      "스킬 승인",
      "스킬",
      "공유 링크",
      "감사 로그",
      "사용자",
      "부서",
      "처리 이력",
    ]);
    expect(screen.getByText("결재함")).toBeTruthy();
    expect(screen.queryByText("접근 통제")).toBeNull();
  });

  it("shows the server's exact pending count, and a dot when the rail is collapsed", async () => {
    const { client } = fakeApi({ pending: 73 });
    render(<App client={client} initialAdmin={adminWith("USER_ADMIN")} />);

    // The ledger page is empty here: the badge must come from the count endpoint.
    expect((await screen.findByTestId("pending-badge")).textContent).toBe("73");
    expect(screen.getByRole("button", { name: "사용자 승인, 대기 73건" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "사이드바 접기" }));
    expect(screen.queryByTestId("pending-badge")).toBeNull();
    expect(screen.getByTestId("pending-dot")).toBeTruthy();
    expect(screen.getByRole("button", { name: "사용자 승인, 대기 73건" })).toBeTruthy();
  });

  it("returns to sign-in when the count poll finds the session expired", async () => {
    let status = 200;
    const { client } = fakeApi({ pending: 2, summaryStatus: () => status });
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    await screen.findByTestId("pending-badge");

    status = 401;
    fireEvent.focus(window);
    expect(await screen.findByRole("button", { name: "로그인" })).toBeTruthy();
  });

  it("gives auditors read-only history without queues, counts, or account links", async () => {
    const { client, calls } = fakeApi({ pending: 5 });
    render(<App client={client} initialAdmin={adminWith("AUDITOR")} />);

    expect(menuLabels()).toEqual(["감사 로그", "처리 이력"]);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    fireEvent.click(await screen.findByText("alice.kim"));
    expect(await screen.findByText("처리 흐름")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "사용자 상세로 이동" })).toBeNull();
    expect(calls.some((u) => u.includes("/approvals/summary"))).toBe(false);
  });

  it("offers skill administrators the skill queue and history, never the user queue", () => {
    const { client } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SKILL_ADMIN")} />);
    expect(menuLabels()).toEqual(["스킬 승인", "스킬", "공유 링크", "처리 이력"]);
    expect(screen.getByRole("heading", { name: "스킬 승인" })).toBeTruthy();
  });
});

describe("Decision history screen", () => {
  async function openHistory() {
    const api = fakeApi();
    const view = render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    await screen.findByText("alice.kim");
    return { ...api, ...view };
  }

  it("shows the target's flow with the chosen decision marked and reasons as plain text", async () => {
    const { container } = await openHistory();
    fireEvent.click(screen.getByText("alice.kim"));

    expect(await screen.findByRole("heading", { name: "Alice Kim" })).toBeTruthy();
    // Ledger and timeline show local time to the minute, never the raw server string.
    expect(screen.getAllByText("2026-12-02 18:00")).toHaveLength(2);
    expect(screen.getByText("2026-12-01 17:00")).toBeTruthy();
    expect(container.textContent).not.toMatch(/\d{2}T\d{2}:\d{2}/);
    expect(screen.getAllByTitle("2026-12-02 18:00:00 (UTC+09:00)")).toHaveLength(2);
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps.map((s) => s.getAttribute("aria-current"))).toEqual([null, "true"]);
    expect(steps[0]?.textContent).toContain("가입 신청");
    expect(steps[1]?.textContent).toContain(HOSTILE_REASON);
    // The chosen step is labelled in words on a neutral background, not in a status-like color.
    expect(within(steps[1]!).getByText("선택")).toBeTruthy();
    expect(within(steps[0]!).queryByText("선택")).toBeNull();
    expect(steps[1]?.innerHTML).not.toContain("--accent-soft");
    // Each step's dot takes the decision's status color.
    const dots = screen.getAllByTestId("timeline-dot").map((d) => d.className);
    expect(dots[0]).toContain("bg-[var(--status-warn)]");
    expect(dots[1]).toContain("bg-[var(--status-danger)]");
    expect(container.querySelector("img")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "사용자 상세로 이동" }));
    expect(screen.getByRole("heading", { name: "사용자 관리" })).toBeTruthy();
  });

  it("shows skill access switches in the ledger and in the account's timeline", async () => {
    const { calls, container } = await openHistory();

    fireEvent.click(
      within(screen.getByRole("group", { name: "처리 종류 필터" })).getByRole("button", {
        name: "스킬 사용 차단",
      })
    );
    await waitFor(() =>
      expect(calls.some((u) => u.includes("action=SKILL_ACCESS_REVOKED"))).toBe(true)
    );
    fireEvent.click(await screen.findByText("bob.lee"));

    expect(await screen.findByRole("heading", { name: "Bob Lee" })).toBeTruthy();
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps).toHaveLength(4);
    expect(steps[2]?.textContent).toContain("스킬 사용 차단");
    expect(steps[2]?.textContent).toContain(HOSTILE_REASON);
    expect(steps[2]?.getAttribute("aria-current")).toBe("true");
    expect(steps[3]?.textContent).toContain("스킬 사용 허용");
    const dots = screen.getAllByTestId("timeline-dot").map((d) => d.className);
    expect(dots[2]).toContain("bg-[var(--status-danger)]");
    expect(dots[3]).toContain("bg-[var(--status-ok)]");
    expect(container.querySelector("img")).toBeNull();
  });

  it("filters by decision, ignores Enter during Korean composition, and pages", async () => {
    const { calls } = await openHistory();

    fireEvent.click(screen.getByRole("button", { name: "반려" }));
    await waitFor(() => expect(calls.some((u) => u.includes("action=REJECTED"))).toBe(true));

    const search = screen.getByLabelText("대상 아이디 또는 이름 검색");
    fireEvent.change(search, { target: { value: "김" } });
    fireEvent.keyDown(search, { key: "Enter", keyCode: 229, isComposing: true });
    expect(calls.some((u) => u.includes("q="))).toBe(false);
    fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => expect(calls.some((u) => u.includes("q=%EA%B9%80"))).toBe(true));

    fireEvent.change(screen.getByLabelText("시작일"), { target: { value: "2026-12-01" } });
    // The chosen day is the administrator's local day, sent to the server in UTC.
    await waitFor(() =>
      expect(calls.some((u) => u.includes("from=2026-11-30T15%3A00%3A00Z"))).toBe(true)
    );
    fireEvent.change(screen.getByLabelText("종료일"), { target: { value: "2026-12-01" } });
    await waitFor(() =>
      expect(calls.some((u) => u.includes("to=2026-12-01T14%3A59%3A59Z"))).toBe(true)
    );

    fireEvent.click(await screen.findByRole("button", { name: "더 보기" }));
    expect(await screen.findByText("삭제된 사용자")).toBeTruthy();
    expect(screen.getByText("alice.kim")).toBeTruthy();
  });
});

describe("Open queues follow the polled count (issue #13)", () => {
  const applicant = (id: string, loginId: string) => ({
    id,
    loginId,
    name: loginId,
    departmentId: "dep_1",
    status: "PENDING",
    version: 1,
    locked: false,
    skillAccess: true,
    roles: [],
    createdAt: "2026-12-01T00:00:00Z",
  });

  function queueApi() {
    const state = { users: [applicant("usr_a", "alice.kim")], listFails: false };
    const calls: string[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      calls.push(url);
      if (url.includes("/approvals/summary")) return json({ pendingUsers: state.users.length });
      if (url.includes("/admin/api/users?") && url.includes("status=PENDING")) {
        if (state.listFails) return json({ code: "internal", message: "down" }, 500);
        return json({ items: state.users });
      }
      return json({ items: [] });
    });
    return { state, calls, client: new AdminApiClient({ fetchImpl }) };
  }

  const listLoads = (calls: string[]) =>
    calls.filter((u) => u.includes("/admin/api/users?") && u.includes("status=PENDING")).length;

  it("reloads the open user queue when a poll finds a new request, keeping checked rows", async () => {
    const { state, client } = queueApi();
    render(<App client={client} initialAdmin={adminWith("USER_ADMIN")} />);
    const alice = (await screen.findByRole("checkbox", { name: "alice.kim 선택" })) as HTMLInputElement;
    fireEvent.click(alice);
    expect(alice.checked).toBe(true);

    state.users = [...state.users, applicant("usr_b", "bob.lee")];
    fireEvent.focus(window);

    expect(await screen.findByRole("checkbox", { name: "bob.lee 선택" })).toBeTruthy();
    expect((screen.getByRole("checkbox", { name: "alice.kim 선택" }) as HTMLInputElement).checked).toBe(
      true
    );
    expect((await screen.findByTestId("pending-badge")).textContent).toBe("2");
  });

  it("leaves the queue alone when the count is unchanged, and stays quiet if a reload fails", async () => {
    const { state, calls, client } = queueApi();
    render(<App client={client} initialAdmin={adminWith("USER_ADMIN")} />);
    await screen.findByRole("checkbox", { name: "alice.kim 선택" });
    await waitFor(() => expect(listLoads(calls)).toBe(1));

    fireEvent.focus(window);
    await waitFor(() => expect(calls.filter((u) => u.includes("/approvals/summary")).length).toBe(3));
    expect(listLoads(calls)).toBe(1);

    state.listFails = true;
    state.users = [...state.users, applicant("usr_b", "bob.lee")];
    fireEvent.focus(window);
    await waitFor(() => expect(listLoads(calls)).toBe(2));
    expect(screen.getByRole("checkbox", { name: "alice.kim 선택" })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("reloads the open skill queue when a poll finds a new request", async () => {
    const request = (skillId: string, skillName: string) => ({
      skillId,
      skillName,
      versionId: `ver_${skillId}`,
      version: 1,
      ownerId: "usr_alice",
      ownerLoginId: "alice.dev",
      ownerName: "Alice",
      ownerStatus: "ACTIVE",
      requestKind: "NEW_SKILL",
      hasScripts: false,
      requestedAt: "2026-12-02T00:00:00Z",
    });
    let items = [request("pkg_1", "corp.guard")];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.includes("/approvals/summary")) return json({ pendingSkills: items.length });
      if (url.startsWith("/admin/api/approvals/skills")) return json({ items });
      return json({ items: [] });
    });
    render(
      <App client={new AdminApiClient({ fetchImpl })} initialAdmin={adminWith("SKILL_ADMIN")} />
    );
    await screen.findByRole("button", { name: "corp.guard" });

    items = [...items, request("pkg_2", "corp.lint")];
    fireEvent.focus(window);
    expect(await screen.findByRole("button", { name: "corp.lint" })).toBeTruthy();
  });
});
