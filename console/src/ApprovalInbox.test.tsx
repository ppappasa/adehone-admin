import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { localDayBoundary, periodRange } from "./lib/datetime";
import { json, skillQueue, signupsAsUserQueue } from "./testing/json";
import { withSession } from "./testing/session";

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
  actorName: "Console Admin",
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

const HOSTILE_PURPOSE = `<b>bold</b> 사내 프로젝트 개발에 사용합니다`;

/** What Alice sent with her signup (ADR-0016). */
const ALICE_APPLICATION = {
  requestId: "ush_1",
  name: "Alice Kim",
  department: "Engineering",
  emailMasked: "a***@corp.example.com",
  phoneMasked: "+** **-****-5678",
  purpose: HOSTILE_PURPOSE,
  submittedAt: "2026-12-01T08:00:00Z",
};

const ALICE_FLOW = {
  targetType: "user",
  targetId: "usr_alice",
  targetDeleted: false,
  name: "Alice Kim",
  version: 4,
  user: { loginId: "alice.kim", department: "Engineering", status: "REJECTED" },
  entries: [
    {
      id: "ush_1",
      action: "REQUESTED",
      actorLoginId: "alice.kim",
      createdAt: "2026-12-01T08:00:00Z",
      application: ALICE_APPLICATION,
    },
    {
      id: "ush_2",
      action: "REJECTED",
      actorLoginId: "console.admin",
      reason: HOSTILE_REASON,
      createdAt: "2026-12-02T09:00:00Z",
      application: ALICE_APPLICATION,
    },
  ],
};

const ALICE_DETAIL = {
  id: "usr_alice",
  loginId: "alice.kim",
  name: "Alice Kim",
  department: "Engineering",
  purpose: HOSTILE_PURPOSE,
  status: "REJECTED",
  locked: false,
  version: 4,
  roles: [],
  activeSessions: [],
  skillAccess: true,
  createdAt: "2026-12-01T08:00:00Z",
  statusHistory: [],
  failedCount: 0,
  mustChangePassword: false,
};

/** A deleted account keeps its steps but neither its identity nor its submissions. */
const GONE_FLOW = {
  targetType: "user",
  targetId: "usr_gone",
  targetDeleted: true,
  version: 9,
  user: { status: "DELETED" },
  entries: [
    { id: "ush_7", action: "REQUESTED", createdAt: "2026-11-01T08:00:00Z" },
    { id: "ush_8", action: "APPROVED", actorLoginId: "console.admin", createdAt: "2026-11-02T08:00:00Z" },
    { id: "ush_9", action: "DELETED", actorLoginId: "console.admin", createdAt: "2026-12-01T09:00:00Z" },
  ],
};

/** An approved account whose skill access was switched off and back on (ADR-0011). */
const BOB_FLOW = {
  targetType: "user",
  targetId: "usr_bob",
  targetDeleted: false,
  name: "Bob Lee",
  version: 7,
  user: { loginId: "bob.lee", department: "Engineering", status: "ACTIVE" },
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

/** Bob's approval predates submission records, so it carries none. */
const BOB_APPROVED = {
  id: "ush_4",
  targetType: "user",
  targetId: "usr_bob",
  targetDeleted: false,
  targetLoginId: "bob.lee",
  targetName: "Bob Lee",
  action: "APPROVED",
  actorId: "usr_admin",
  actorLoginId: "console.admin",
  createdAt: "2026-12-01T09:00:00Z",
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
/** A pending signup row for paging tests. */
function pendingRow(n: number) {
  return {
    id: `usr_p${n}`,
    loginId: `pending.${n}`,
    name: `Pending ${n}`,
    status: "PENDING",
    version: 1,
    locked: false,
    skillAccess: true,
    roles: [],
    createdAt: "2026-12-01T00:00:00Z",
  };
}

function fakeApi(
  options: { pending?: number; summaryStatus?: () => number; pendingPages?: boolean } = {}
) {
  const calls: string[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input) => {
    const url = String(input);
    calls.push(url);
    if (url === "/admin/api/users/summary") {
      return json({ total: 12, active: 9, revoked: 2, locked: 1, deleted: 1 });
    }
    if (options.pendingPages && url.startsWith("/admin/api/users?status=PENDING")) {
      // 51 requests: a full first page and one more.
      return url.includes("cursor=")
        ? json({ items: [pendingRow(51)], total: 51 })
        : json({
            items: Array.from({ length: 50 }, (_, i) => pendingRow(i + 1)),
            nextCursor: "page-2",
            total: 51,
          });
    }
    if (url.includes("/approvals/summary")) {
      const status = options.summaryStatus?.() ?? 200;
      if (status !== 200) return json({ code: "unauthorized", message: "expired" }, status);
      return json({ pendingUsers: options.pending ?? 0 });
    }
    if (url.endsWith("/applications/ush_1/contact")) {
      return json({ email: "alice.kim@corp.example.com", phone: "+82 10-1234-5678" });
    }
    if (url.includes("/approvals/history/user/usr_bob")) return json(BOB_FLOW);
    if (url.includes("/approvals/history/user/usr_gone")) return json(GONE_FLOW);
    if (url.includes("/approvals/history/user/")) return json(ALICE_FLOW);
    if (url.includes("/approvals/history") && url.includes("action=SKILL_ACCESS_REVOKED")) {
      return json({ items: [BOB_REVOKED] });
    }
    if (url.includes("/approvals/history") && url.includes("action=APPROVED")) {
      return json({ items: [BOB_APPROVED] });
    }
    if (url === "/admin/api/users/usr_alice") return json(ALICE_DETAIL);
    if (url.includes("/approvals/history")) {
      if (url.includes("cursor=")) return json({ items: [DELETED], total: 2 });
      return json({ items: [REJECTED], nextCursor: "next-page", total: 2 });
    }
    return json({ items: [] });
  });
  return { calls, client: new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchImpl)) }) };
}

/** Opens a history filter (`처리`, `대상`) and picks one value from its menu. */
function pickFilter(filter: string, value: string) {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${filter}:`) }));
  const menu = screen.getByRole("menu");
  fireEvent.click(within(menu).getByRole("menuitemradio", { name: value }));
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
      "계정·그룹 결재",
      "스킬 결재",
      "스킬",
      "감사 로그",
      "사용자",
      "그룹",
      "처리 이력",
    ]);
    expect(screen.getByText("결재함")).toBeTruthy();
    expect(screen.queryByText("접근 통제")).toBeNull();
  });

  it("shows the server's exact pending count, also on a rail that floats open from the strip", async () => {
    const { client } = fakeApi({ pending: 73 });
    const view = render(<App client={client} initialAdmin={adminWith("USER_ADMIN")} />);

    // The ledger page is empty here: the badge must come from the count endpoint.
    expect((await screen.findByTestId("pending-badge")).textContent).toBe("73");
    expect(screen.getByRole("button", { name: "계정·그룹 결재, 대기 73건" })).toBeTruthy();
    // The badge is ink black with white digits (tokens), not a white pill with an edge.
    const badgeClass = screen.getByTestId("pending-badge").className;
    expect(badgeClass).toContain("bg-[var(--count-bg)]");
    expect(badgeClass).toContain("text-[var(--count-fg)]");
    expect(badgeClass).not.toContain("border");

    // A narrow desktop window folds the rail to a strip: no menu shows until it floats open.
    view.unmount();
    vi.stubGlobal("matchMedia", () => ({
      matches: true,
      media: "(max-width: 1199px)",
      addEventListener: () => {},
      removeEventListener: () => {},
    }));
    render(<App client={client} initialAdmin={adminWith("USER_ADMIN")} />);
    expect(screen.queryByTestId("pending-badge")).toBeNull();
    fireEvent.focus(screen.getByRole("button", { name: "사이드바 열기" }));
    expect((await screen.findByTestId("pending-badge")).textContent).toBe("73");
    expect(screen.getByRole("button", { name: "계정·그룹 결재, 대기 73건" })).toBeTruthy();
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

    expect(menuLabels()).toEqual(["감사 로그", "그룹", "처리 이력"]);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    fireEvent.click(await screen.findByText("(alice.kim)"));
    // Without access to the user screen, the flow stays here.
    expect(await screen.findByText("처리 흐름")).toBeTruthy();
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps.map((s) => s.getAttribute("aria-current"))).toEqual([null, "true"]);
    expect(steps[0]?.textContent).toContain("가입 신청");
    // The chosen step is labelled in words on a neutral background, not in a status-like color.
    expect(within(steps[1]!).getByText("선택")).toBeTruthy();
    expect(within(steps[0]!).queryByText("선택")).toBeNull();
    expect(steps[1]?.innerHTML).not.toContain("--accent-soft");
    // Every dot is the same quiet gray; the status color is on the result's words.
    const dots = screen.getAllByTestId("timeline-dot").map((d) => d.className);
    expect(dots[0]).toContain("bg-[var(--border-strong)]");
    expect(dots[1]).toBe(dots[0]);
    // Auditors read the submission too (ADR-0016), as inert text, outlined on the panel's
    // background, every submitted value in the same color (the reveal button row is not a value).
    expect(within(steps[0]!).getByText(HOSTILE_PURPOSE)).toBeTruthy();
    const submitted = within(steps[0]!).getByTestId("signup-application");
    expect(submitted.className).toContain("bg-[var(--surface-subtle)]");
    expect(submitted.className).toContain("border-[var(--border-soft)]");
    const values = Array.from(submitted.querySelectorAll("dd:not(.col-start-2)"));
    expect(values.map((dd) => dd.className.includes("text-[var(--text-primary)]"))).toEqual([
      true,
      true,
      true,
      true,
      true,
    ]);
    expect(screen.queryByRole("button", { name: "사용자 상세로 이동" })).toBeNull();
    expect(calls.some((u) => u.includes("/approvals/summary"))).toBe(false);
  });

  it("offers skill administrators the skill queue and history, never the user queue", () => {
    const { client } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SKILL_ADMIN")} />);
    expect(menuLabels()).toEqual(["스킬 결재", "스킬", "그룹", "처리 이력"]);
    expect(screen.getByRole("heading", { name: "스킬 결재" })).toBeTruthy();
  });
});

describe("History filter menus", () => {
  it("start at all, open a menu of values on click, and close on Escape or a click elsewhere", async () => {
    const { client } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    await screen.findByText("(alice.kim)");

    const target = screen.getByRole("button", { name: /^대상:/ });
    const action = screen.getByRole("button", { name: /^처리:/ });
    expect(target.textContent).toBe("대상:전체");
    expect(action.textContent).toBe("처리:전체");
    expect(screen.queryByRole("menu")).toBeNull();

    fireEvent.click(action);
    expect(action.getAttribute("aria-expanded")).toBe("true");
    const menu = screen.getByRole("menu", { name: "처리 종류 필터" });
    const items = within(menu).getAllByRole("menuitemradio");
    expect(items[0]?.textContent).toBe("전체");
    expect(items[0]?.getAttribute("aria-checked")).toBe("true");
    expect(document.activeElement).toBe(items[0]);
    // Each decision reads with its status icon, as in the ledger.
    expect(items[1]?.querySelector("svg")).toBeTruthy();
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);
    fireEvent.keyDown(menu, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(document.activeElement).toBe(action);

    fireEvent.click(target);
    expect(
      within(screen.getByRole("menu", { name: "대상 필터" }))
        .getAllByRole("menuitemradio")
        .map((i) => i.textContent)
    ).toEqual(["전체", "사용자", "스킬", "그룹"]);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("History period filter", () => {
  const listCalls = (calls: string[]) =>
    calls
      .filter((u) => u.startsWith("/admin/api/approvals/history?") || u === "/admin/api/approvals/history")
      .map((u) => new URL(u, "http://console").searchParams);

  async function open() {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    await screen.findByText("(alice.kim)");
    const button = () => screen.getByRole("button", { name: /^기간:/ });
    return { ...api, button };
  }

  it("starts on the last 30 days and applies a preset at once", async () => {
    const { calls, button } = await open();
    expect(button().textContent).toBe("기간:최근 30일");
    const { from, to } = periodRange({ kind: "30d" });
    const first = listCalls(calls)[0]!;
    expect(first.get("from")).toBe(localDayBoundary(from, "start"));
    expect(first.get("to")).toBe(localDayBoundary(to, "end"));

    fireEvent.click(button());
    const popup = screen.getByRole("dialog", { name: "기간 필터" });
    const presets = within(within(popup).getByRole("group", { name: "빠른 기간 선택" })).getAllByRole(
      "button"
    );
    expect(presets.map((p) => p.textContent)).toEqual([
      "전체",
      "오늘",
      "최근 7일",
      "최근 30일",
      "최근 90일",
    ]);
    expect(presets[3]?.getAttribute("aria-pressed")).toBe("true");
    expect(document.activeElement).toBe(presets[3]);

    fireEvent.click(presets[0]!);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button().textContent).toBe("기간:전체");
    await waitFor(() => {
      const last = listCalls(calls).at(-1)!;
      expect(last.has("from") || last.has("to")).toBe(false);
    });
  });

  it("applies picked local days only on Apply, refuses a reversed range, and closes on Escape", async () => {
    const { calls, button } = await open();
    fireEvent.click(button());
    let popup = screen.getByRole("dialog", { name: "기간 필터" });
    // The picked days start from the current period.
    const from = within(popup).getByLabelText("시작일") as HTMLInputElement;
    const to = within(popup).getByLabelText("종료일") as HTMLInputElement;
    expect(from.value).toBe(periodRange({ kind: "30d" }).from);

    const before = calls.length;
    fireEvent.change(from, { target: { value: "2026-12-02" } });
    fireEvent.change(to, { target: { value: "2026-12-01" } });
    expect(calls.length).toBe(before);
    const apply = within(popup).getByRole("button", { name: "적용" }) as HTMLButtonElement;
    expect(apply.disabled).toBe(true);
    expect(within(popup).getByText("시작일이 종료일보다 늦습니다. 날짜를 다시 고르세요.")).toBeTruthy();

    fireEvent.change(from, { target: { value: "2026-12-01" } });
    expect(apply.disabled).toBe(false);
    fireEvent.click(apply);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(button().textContent).toBe("기간:2026-12-01 ~ 2026-12-01");
    // The chosen day is the administrator's local day, sent to the server in UTC.
    await waitFor(() => {
      const last = listCalls(calls).at(-1)!;
      expect(last.get("from")).toBe(localDayBoundary("2026-12-01", "start"));
      expect(last.get("to")).toBe(localDayBoundary("2026-12-01", "end"));
    });

    // Clearing empties the days and leaves nothing to apply; Escape keeps the period.
    fireEvent.click(button());
    popup = screen.getByRole("dialog", { name: "기간 필터" });
    fireEvent.click(within(popup).getByRole("button", { name: "초기화" }));
    expect((within(popup).getByLabelText("시작일") as HTMLInputElement).value).toBe("");
    expect((within(popup).getByRole("button", { name: "적용" }) as HTMLButtonElement).disabled).toBe(
      true
    );
    fireEvent.keyDown(popup, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(button());
    expect(button().textContent).toBe("기간:2026-12-01 ~ 2026-12-01");
  });
});

describe("User status filter", () => {
  it("uses the history filter button, sits before the search, and reloads on a choice", async () => {
    const { client, calls } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));

    const filter = await screen.findByRole("button", { name: /^상태:/ });
    expect(filter.textContent).toBe("상태:전체");
    expect(filter.getAttribute("aria-haspopup")).toBe("menu");
    const search = screen.getByPlaceholderText(/검색/);
    expect(
      Boolean(filter.compareDocumentPosition(search) & Node.DOCUMENT_POSITION_FOLLOWING)
    ).toBe(true);
    expect(screen.queryByRole("combobox", { name: "상태 필터" })).toBeNull();

    fireEvent.click(filter);
    const menu = screen.getByRole("menu", { name: "상태 필터" });
    const items = within(menu).getAllByRole("menuitemradio");
    // Pending and rejected signups were never approved: they are decided on the approval screen
    // and read in the history, so the list has no filter for them (ADR-0039).
    expect(items.map((i) => i.textContent)).toEqual(["전체", "사용 승인", "승인 철회", "삭제됨"]);
    // Each status reads with its icon, as in the list.
    expect(items[2]?.querySelector("svg")).toBeTruthy();
    fireEvent.click(items[2]!);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(filter.textContent).toBe("상태:승인 철회");
    await waitFor(() =>
      expect(calls.some((u) => u.startsWith("/admin/api/users?") && u.includes("status=REVOKED"))).toBe(
        true
      )
    );
    // Every list request asks for the accounts approved at least once.
    const listCalls = calls.filter((u) => u.startsWith("/admin/api/users?") && !u.includes("status=PENDING"));
    expect(listCalls.length).toBeGreaterThan(0);
    for (const u of listCalls) expect(u).toContain("managed=true");
  });
});

describe("User summary", () => {
  it("counts all users from the server, in order, whatever the list shows", async () => {
    const { client, calls } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));
    const summary = await screen.findByTestId("user-summary");
    const items = () =>
      Array.from(summary.children).map((el) => el.textContent?.replace(/^·/, "").trim());
    await waitFor(() =>
      expect(items()).toEqual(["총 13명", "활성화 9", "비활성화 2", "폐기 1"])
    );
    const lockedBanner = await screen.findByTestId("user-locked-banner");
    expect(within(lockedBanner).getByText("일시 잠금 1명")).toBeTruthy();
    // The list below is empty and filtered; the summary does not follow it.
    fireEvent.click(screen.getByRole("button", { name: /^상태:/ }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "승인 철회" }));
    await waitFor(() => expect(calls.some((u) => u.includes("status=REVOKED"))).toBe(true));
    expect(items()[0]).toBe("총 13명");
    expect(calls.filter((u) => u === "/admin/api/users/summary").length).toBeGreaterThan(1);
  });
});

describe("List pages", () => {
  it("move between pending pages, keeping the total and clearing checks", async () => {
    const { client, calls } = fakeApi({ pending: 51, pendingPages: true });
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    await screen.findByText("pending.1");
    const page = () =>
      screen
        .getByRole("navigation", { name: "목록 페이지" })
        .querySelector('[aria-current="page"]')?.textContent;
    expect(page()).toBe("1");
    // The footer shows no total count.
    expect(screen.getByRole("navigation", { name: "목록 페이지" }).textContent).not.toContain("총");
    fireEvent.click(screen.getByRole("checkbox", { name: "pending.1 선택" }));
    // Page numbers for every page; the current one is marked and cannot be clicked.
    const current = screen.getByRole("button", { name: "1페이지" });
    expect(current.getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "2페이지" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "이전" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "2페이지" }));
    expect(await screen.findByText("pending.51")).toBeTruthy();
    expect(screen.queryByText("pending.1")).toBeNull();
    expect(page()).toBe("2");
    expect(calls.at(-1)).toContain("cursor=page-2");

    fireEvent.click(screen.getByRole("button", { name: "이전" }));
    expect(await screen.findByText("pending.1")).toBeTruthy();
    expect(page()).toBe("1");
    expect(
      (screen.getByRole("checkbox", { name: "pending.1 선택" }) as HTMLInputElement).checked
    ).toBe(false);
  });

  it("keep refresh in the footer of an empty list, with no page numbers", async () => {
    const { client, calls } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    await screen.findByText("승인 대기 중인 신청이 없습니다.");
    const footer = screen.getByRole("navigation", { name: "목록 페이지" });
    expect(within(footer).queryByRole("button", { name: "1페이지" })).toBeNull();
    // The header has no refresh button any more; the footer icon reloads the list.
    expect(screen.getAllByRole("button", { name: "새로고침" })).toHaveLength(1);
    const before = calls.filter((u) => u.includes("status=PENDING")).length;
    fireEvent.click(within(footer).getByRole("button", { name: "새로고침" }));
    await waitFor(() =>
      expect(calls.filter((u) => u.includes("status=PENDING")).length).toBe(before + 1)
    );
  });
});

describe("Empty lists", () => {
  it("draw no line under the empty notice, while rows with data keep theirs", async () => {
    const { client } = fakeApi();
    render(<App client={client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    const notice = await screen.findByText("승인 대기 중인 신청이 없습니다.");
    expect(notice.closest("tr")?.className ?? "").not.toContain("border-b");

    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    const row = (await screen.findByText("(alice.kim)")).closest("tr");
    expect(row?.className).toContain("border-b");
  });
});

describe("Decision history screen", () => {
  async function openHistory(role: ApiAdminRole = "SYSTEM_ADMIN") {
    const api = fakeApi();
    const view = render(<App client={api.client} initialAdmin={adminWith(role)} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    await screen.findByText("(alice.kim)");
    return { ...api, ...view };
  }

  it("lists the kind, decision, target and time, telling users from skills", async () => {
    await openHistory();
    const table = screen.getByRole("table");
    expect(
      within(table)
        .getAllByRole("columnheader")
        .map((h) => h.textContent)
    ).toEqual(["종류", "처리", "대상", "처리 시각"]);
    const row = screen.getByText("(alice.kim)").closest("tr")!;
    expect(Array.from(row.cells).map((c) => c.textContent)).toEqual([
      "사용자",
      "반려",
      "Alice Kim(alice.kim)",
      "2026-12-02 18:00",
    ]);
    // The target reads `name(loginId)` like the actor: the name in the body color, the login ID
    // after it in the ID font.
    const target = within(row).getByTestId("history-target");
    expect(target.firstElementChild?.textContent).toBe("Alice Kim");
    expect(target.lastElementChild?.className).toContain("font-mono");
    // The kind reads with its menu icon, and the words carry it too.
    expect(row.cells[0]?.querySelector("svg")).toBeTruthy();
    // Who decided and why are in the detail, not the list.
    expect(within(table).queryByText(HOSTILE_REASON)).toBeNull();

    fireEvent.click(await screen.findByRole("button", { name: "다음" }));
    const gone = (await screen.findByText("삭제된 사용자", { selector: "td span" })).closest("tr")!;
    expect(gone.cells[2]?.textContent).toBe("삭제된 사용자");
  });

  it("shows the chosen decision and the submission it decided, as plain text, without the flow", async () => {
    const { container } = await openHistory();
    fireEvent.click(screen.getByText("(alice.kim)"));

    expect(await screen.findByRole("heading", { name: "Alice Kim" })).toBeTruthy();
    const decision = screen.getByRole("region", { name: "선택한 처리" });
    expect(within(decision).getByText("반려")).toBeTruthy();
    expect(within(decision).getByText(HOSTILE_REASON)).toBeTruthy();
    // Who decided reads `name(loginId)`, as in the flow.
    const actor = within(decision).getByTestId("history-actor");
    expect(actor.textContent).toBe("Console Admin(console.admin)");
    expect(actor.previousElementSibling?.textContent).toBe("처리자");
    expect(actor.querySelector(".font-mono")?.textContent).toBe("(console.admin)");
    expect(within(decision).getByText("가입 신청 내용")).toBeTruthy();
    const submitted = within(decision).getByTestId("signup-application");
    expect(within(submitted).getByText(HOSTILE_PURPOSE)).toBeTruthy();
    // The submission carries the contact details it was sent with, masked until revealed (ADR-0026).
    expect(within(submitted).getByText("a***@corp.example.com")).toBeTruthy();
    expect(within(submitted).getByText("+** **-****-5678")).toBeTruthy();
    fireEvent.click(within(submitted).getByRole("button", { name: "연락처 보기" }));
    expect(await within(submitted).findByText("alice.kim@corp.example.com")).toBeTruthy();
    expect(within(submitted).getByText("+82 10-1234-5678")).toBeTruthy();
    // Ledger and detail show local time to the minute, never the raw server string.
    expect(screen.getAllByText("2026-12-02 18:00")).toHaveLength(2);
    expect(within(submitted).getByText("2026-12-01 17:00")).toBeTruthy();
    expect(container.textContent).not.toMatch(/\d{2}T\d{2}:\d{2}/);
    expect(screen.getAllByTitle("2026-12-02 18:00:00 (UTC+09:00)")).toHaveLength(2);
    // The flow moved to the user detail panel.
    expect(screen.queryByText("처리 흐름")).toBeNull();
    expect(container.querySelector("img, b")).toBeNull();
  });

  it("says when a decision's submission predates its recording", async () => {
    await openHistory();
    pickFilter("처리", "승인");
    fireEvent.click(await screen.findByText("(bob.lee)"));
    expect(
      await screen.findByText("기록 기능을 도입하기 전의 신청이라 신청 내용이 남아 있지 않습니다.")
    ).toBeTruthy();
  });

  it("keeps a deleted account's flow here, since it has no user detail", async () => {
    await openHistory();
    fireEvent.click(await screen.findByRole("button", { name: "다음" }));
    fireEvent.click(await screen.findByText("삭제된 사용자", { selector: "td span" }));
    expect(await screen.findByText("처리 흐름")).toBeTruthy();
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps).toHaveLength(3);
    expect(steps[2]?.getAttribute("aria-current")).toBe("true");
    expect(screen.queryByRole("button", { name: "사용자 상세로 이동" })).toBeNull();
  });

  it("opens the user detail with the latest step, and expands the whole flow in a bounded box", async () => {
    const { container } = await openHistory();
    fireEvent.click(screen.getByText("(alice.kim)"));
    fireEvent.click(await screen.findByRole("button", { name: "사용자 상세로 이동" }));
    // The page title matches its menu name.
    expect(screen.getByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();

    const flow = await screen.findByRole("region", { name: "처리 흐름" });
    await waitFor(() => expect(within(flow).getAllByRole("listitem")).toHaveLength(1));
    // The flow sits right under the signup purpose, and the admin roles right under the flow.
    const follows = (a: Element, b: Element) =>
      Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
    const purpose = screen.getByText("사용 목적");
    const roles = screen.getByText("관리자 역할");
    expect(follows(purpose, flow) && follows(flow, roles)).toBe(true);
    expect(follows(roles, screen.getByRole("button", { name: "삭제" }))).toBe(true);
    expect(within(flow).getByRole("listitem").textContent).toContain("반려");
    expect(within(flow).getByRole("listitem").textContent).toContain(HOSTILE_REASON);
    // Folded steps above show as a short stub of the line ending at the latest step's dot.
    const stub = within(flow).getByTestId("timeline-continues");
    expect(stub.closest("li")).toBe(within(flow).getByRole("listitem"));
    // A plain segment of the same line, without a gradient.
    expect(stub.className).toContain("bg-[var(--border-default)]");
    expect(stub.className).not.toMatch(/gradient|bg-linear|from-|to-\[/);

    const toggle = within(flow).getByRole("button", { name: "전체 보기 (2건)" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(toggle);
    const steps = within(flow).getAllByRole("listitem");
    expect(steps).toHaveLength(2);
    expect(within(flow).queryByTestId("timeline-continues")).toBeNull();
    expect(steps[0]?.textContent).toContain("가입 신청");
    // The detail already shows the account's values above, so the flow lists the steps only;
    // the submissions stay on the decision history screen.
    expect(within(flow).queryByTestId("signup-application")).toBeNull();
    expect(within(flow).queryByText(HOSTILE_PURPOSE)).toBeNull();
    expect(within(flow).queryByRole("button", { name: "연락처 보기" })).toBeNull();
    expect(within(flow).getByTestId("decision-flow-scroll").className).toContain("max-h-[320px]");
    expect(within(flow).getByTestId("decision-flow-scroll").className).toContain("overflow-y-auto");
    // The scrollbar shows only while the pointer is over the flow (issue #84).
    expect(within(flow).getByTestId("decision-flow-scroll").className).toContain("scroll-on-hover");

    fireEvent.click(within(flow).getByRole("button", { name: "접기" }));
    expect(within(flow).getAllByRole("listitem")).toHaveLength(1);
    expect(within(flow).getByTestId("timeline-continues")).toBeTruthy();
    expect(container.querySelector("img, b")).toBeNull();
  });

  it("shows skill access switches in the ledger and in the account's timeline", async () => {
    // Auditors see the timeline on this screen.
    const { calls, container } = await openHistory("AUDITOR");

    pickFilter("처리", "스킬 사용 차단");
    await waitFor(() =>
      expect(calls.some((u) => u.includes("action=SKILL_ACCESS_REVOKED"))).toBe(true)
    );
    fireEvent.click(await screen.findByText("(bob.lee)"));

    expect(await screen.findByRole("heading", { name: "Bob Lee" })).toBeTruthy();
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps).toHaveLength(4);
    expect(steps[2]?.textContent).toContain("스킬 사용 차단");
    expect(steps[2]?.textContent).toContain(HOSTILE_REASON);
    expect(steps[2]?.getAttribute("aria-current")).toBe("true");
    expect(steps[3]?.textContent).toContain("스킬 사용 허용");
    const dots = screen.getAllByTestId("timeline-dot").map((d) => d.className);
    expect(dots[2]).toBe(dots[3]);
    expect(dots[3]).toContain("bg-[var(--border-strong)]");
    expect(container.querySelector("img")).toBeNull();
  });

  it("filters by decision, ignores Enter during Korean composition, and pages", async () => {
    const { calls } = await openHistory();

    pickFilter("처리", "반려");
    await waitFor(() => expect(calls.some((u) => u.includes("action=REJECTED"))).toBe(true));
    // The menu closes on choice, and the button shows the chosen value.
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.getByRole("button", { name: /^처리:/ }).textContent).toBe("처리:반려");

    const search = screen.getByLabelText("대상 아이디 또는 이름 검색");
    fireEvent.change(search, { target: { value: "김" } });
    fireEvent.keyDown(search, { key: "Enter", keyCode: 229, isComposing: true });
    expect(calls.some((u) => u.includes("q="))).toBe(false);
    fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => expect(calls.some((u) => u.includes("q=%EA%B9%80"))).toBe(true));


    // Pages replace each other, stating the total and the rows on screen.
    const page = () =>
      screen
        .getByRole("navigation", { name: "목록 페이지" })
        .querySelector('[aria-current="page"]')?.textContent;
    expect(page()).toBe("1");
    // Arrows show only where there is a page to go to.
    expect(screen.queryByRole("button", { name: "이전" })).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: "다음" }));
    expect(await screen.findByText("삭제된 사용자")).toBeTruthy();
    expect(screen.queryByText("(alice.kim)")).toBeNull();
    expect(page()).toBe("2");
    expect(screen.queryByRole("button", { name: "다음" })).toBeNull();
    expect(screen.getByRole("button", { name: "2페이지" }).getAttribute("aria-current")).toBe(
      "page"
    );
    fireEvent.click(screen.getByRole("button", { name: "1페이지" }));
    expect(await screen.findByText("(alice.kim)")).toBeTruthy();
    expect(page()).toBe("1");
    // The way back loads the first page again, with no cursor.
    expect(calls.filter((u) => u.startsWith("/admin/api/approvals/history?")).at(-1)).not.toContain(
      "cursor="
    );
  });
});

describe("Open queues follow the polled count (issue #13)", () => {
  const applicant = (id: string, loginId: string) => ({
    id,
    loginId,
    name: loginId,
    department: "Engineering",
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
    return { state, calls, client: new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchImpl)) }) };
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
      scanWarningCount: 0,
      requestedAt: "2026-12-02T00:00:00Z",
    });
    let items = [request("pkg_1", "corp.guard")];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.includes("/approvals/summary")) return json({ pendingSkills: items.length });
      if (url.startsWith("/admin/api/approvals/skill-queue")) return json(skillQueue(items));
      if (url.startsWith("/admin/api/approvals/skills")) return json({ items });
      return json({ items: [] });
    });
    render(
      <App client={new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchImpl)) })} initialAdmin={adminWith("SKILL_ADMIN")} />
    );
    await screen.findByRole("button", { name: "corp.guard" });

    items = [...items, request("pkg_2", "corp.lint")];
    fireEvent.focus(window);
    expect(await screen.findByRole("button", { name: "corp.lint" })).toBeTruthy();
  });
});
