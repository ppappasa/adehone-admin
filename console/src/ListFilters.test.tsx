import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { localDayBoundary, periodRange } from "./lib/datetime";
import { json } from "./testing/json";

afterEach(() => {
  cleanup();
});

const ADMIN: AdminMeResponse = {
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "csrf",
} as AdminMeResponse;

/** Opens the console on `menu` with every list empty; `calls` records each requested URL. */
async function open(menu?: string) {
  const calls: string[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input) => {
    const url = String(input);
    calls.push(url);
    if (url.endsWith("/summary") && url.includes("/users/")) {
      return json({ total: 0, active: 0, revoked: 0, locked: 0 });
    }
    if (url.endsWith("/skills/summary")) {
      return json({ total: 0, approved: 0, versions: 0, blockedVersions: 0 });
    }
    if (url.endsWith("/skill-shares/summary")) {
      return json({ total: 0, active: 0, expired: 0, revoked: 0 });
    }
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0, pendingSkills: 0 });
    return json({ items: [] });
  });
  render(<App client={new AdminApiClient({ fetchImpl })} initialAdmin={ADMIN} />);
  if (menu) fireEvent.click(screen.getByRole("button", { name: menu }));
  await waitFor(() => expect(calls.length).toBeGreaterThan(0));
  return { calls };
}

/** The query of the last request whose path starts with `path`. */
function lastQuery(calls: string[], path: string): URLSearchParams {
  const url = [...calls].reverse().find((u) => u.startsWith(`${path}?`) || u === path);
  expect(url, `no request to ${path}`).toBeDefined();
  return new URL(url!, "http://console").searchParams;
}

function filterButton(label: string) {
  return screen.getByRole("button", { name: new RegExp(`^${label}:`) });
}

function pick(label: string, value: string) {
  fireEvent.click(filterButton(label));
  const popup = screen.getByRole("menu");
  fireEvent.click(within(popup).getByRole("menuitemradio", { name: value }));
}

function pickPeriod(label: string, value: string) {
  fireEvent.click(filterButton(label));
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: value }));
}

/** Filter buttons come first, then the search box, then `조회`. */
function expectToolbarOrder(labels: string[]) {
  const search = screen.getByRole("searchbox");
  const query = screen.getByRole("button", { name: "조회" });
  const before = (a: Element, b: Element) =>
    Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
  const buttons = labels.map(filterButton);
  buttons.forEach((button, i) => {
    if (i > 0) expect(before(buttons[i - 1]!, button)).toBe(true);
    expect(before(button, search)).toBe(true);
  });
  expect(before(search, query)).toBe(true);
  // Refresh is an icon in the list footer, not a header button.
  const refresh = screen.getAllByRole("button", { name: "새로고침" });
  expect(refresh).toHaveLength(1);
  expect(refresh[0]!.closest("nav")?.getAttribute("aria-label")).toBe("목록 페이지");
  // The rows scroll in their own box, so both scroll bars sit above the page bar.
  const footer = refresh[0]!.closest("nav")!;
  const rows = footer.previousElementSibling;
  expect(rows?.className).toContain("ledger-scroll");
  expect(rows?.querySelector("table")).toBeTruthy();
  expect(footer.parentElement?.className).toContain("ledger-pane");
}

function search(text: string) {
  const box = screen.getByRole("searchbox");
  fireEvent.change(box, { target: { value: text } });
  fireEvent.keyDown(box, { key: "Enter" });
}

describe("List toolbars", () => {
  it("filter signups by period and search, all time by default", async () => {
    const { calls } = await open();
    expectToolbarOrder(["기간"]);
    expect(filterButton("기간").textContent).toBe("기간:전체");
    expect(lastQuery(calls, "/admin/api/users").has("from")).toBe(false);

    pickPeriod("기간", "최근 7일");
    const week = periodRange({ kind: "7d" });
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/users").get("from")).toBe(
        localDayBoundary(week.from, "start")
      )
    );
    search("kim");
    await waitFor(() => expect(lastQuery(calls, "/admin/api/users").get("q")).toBe("kim"));
    expect(lastQuery(calls, "/admin/api/users").get("status")).toBe("PENDING");
  });

  it("filter skill requests by kind and period", async () => {
    const { calls } = await open("스킬 승인");
    await waitFor(() => lastQuery(calls, "/admin/api/approvals/skills"));
    expectToolbarOrder(["구분", "기간"]);
    expect(filterButton("기간").textContent).toBe("기간:전체");
    pick("구분", "새 버전");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/approvals/skills").get("kind")).toBe("new_version")
    );
  });

  it("filter users by status and skill access, searching only on Enter or 조회", async () => {
    const { calls } = await open("사용자");
    await waitFor(() => lastQuery(calls, "/admin/api/users"));
    expectToolbarOrder(["상태", "스킬 사용"]);
    pick("스킬 사용", "차단됨");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/users").get("skillAccess")).toBe("blocked")
    );
    const before = calls.length;
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "lee" } });
    expect(calls.length).toBe(before);
    fireEvent.click(screen.getByRole("button", { name: "조회" }));
    await waitFor(() => expect(lastQuery(calls, "/admin/api/users").get("q")).toBe("lee"));
  });

  it("filter skills by status, starting on skills in use", async () => {
    const { calls } = await open("스킬");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/skills").get("status")).toBe("ACTIVE")
    );
    expectToolbarOrder(["상태"]);
    expect(filterButton("상태").textContent).toBe("상태:사용 중");
    pick("상태", "삭제됨");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/skills").get("status")).toBe("DELETED")
    );
  });

  it("filter share links by state, period and skill or creator", async () => {
    const { calls } = await open("공유 링크");
    await waitFor(() => lastQuery(calls, "/admin/api/skill-shares"));
    expectToolbarOrder(["상태", "기간"]);
    expect(filterButton("기간").textContent).toBe("기간:전체");
    pick("상태", "만료");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/skill-shares").get("state")).toBe("expired")
    );
    search("alpha");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/skill-shares").get("q")).toBe("alpha")
    );
    expect(lastQuery(calls, "/admin/api/skill-shares").has("from")).toBe(false);
  });

  it("filter audit logs by result and period, the last 30 days by default", async () => {
    const { calls } = await open("감사 로그");
    const month = periodRange({ kind: "30d" });
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/audit-logs").get("from")).toBe(
        localDayBoundary(month.from, "start")
      )
    );
    expectToolbarOrder(["결과", "기간"]);
    expect(filterButton("기간").textContent).toBe("기간:최근 30일");
    pick("결과", "성공 외");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/audit-logs").get("outcome")).toBe("other")
    );
    search("console.admin");
    await waitFor(() =>
      expect(lastQuery(calls, "/admin/api/audit-logs").get("q")).toBe("console.admin")
    );
  });
});
