// Active / inactive states, activation requests and the inactivity setting (issue #88, ADR-0047).
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

const ADMIN: AdminMeResponse = {
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeClient(answer: (url: string, method: string) => Response | undefined) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    return answer(url, method) ?? json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return { client, calls };
}

function signIn(details: Record<string, unknown>) {
  const fake = fakeClient((url) => {
    if (url === "/admin/api/auth/login") {
      return json({ code: "account_dormant", message: "inactive", details }, 403);
    }
    if (url === "/v1/synapse-lab/reactivation-requests") {
      return json({ requestedAt: "2026-12-17T00:00:00Z" }, 202);
    }
    return undefined;
  });
  render(<App client={fake.client} initialAdmin={null} />);
  fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "alice.dev" } });
  const password = screen.getByLabelText("비밀번호");
  fireEvent.focus(password);
  fireEvent.change(password, { target: { value: "AliceSkillPass!26" } });
  fireEvent.click(screen.getByRole("button", { name: "로그인" }));
  return fake;
}

afterEach(cleanup);

describe("Sign-in of an account made inactive from disuse", () => {
  it("sends an activation request with the reason and then says it is waiting", async () => {
    const { calls } = signIn({ requestPending: false, rejectionReason: "<b>팀 확인 필요</b>" });
    const notice = await screen.findByRole("status");
    expect(notice.textContent).toContain("오래 사용하지 않아 계정이 비활성화되었습니다");
    // The rejection reason is plain text.
    expect(notice.textContent).toContain("<b>팀 확인 필요</b>");
    expect(notice.querySelector("b")).toBeNull();
    const send = screen.getByRole("button", { name: "활성화 요청" }) as HTMLButtonElement;
    expect(send.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("요청 사유 (필수)"), { target: { value: "복귀했습니다" } });
    fireEvent.click(send);
    await waitFor(() =>
      expect(screen.getByRole("status").textContent).toContain("활성화 요청을 보냈습니다")
    );
    expect(calls.find((c) => c.url === "/v1/synapse-lab/reactivation-requests")?.body).toEqual({
      loginId: "alice.dev",
      password: "AliceSkillPass!26",
      reason: "복귀했습니다",
    });
    expect(screen.queryByRole("button", { name: "활성화 요청" })).toBeNull();
  });

  it("offers no form while a request is waiting", async () => {
    signIn({ requestPending: true, rejectionReason: null });
    const notice = await screen.findByRole("status");
    expect(notice.textContent).toContain("활성화 요청을 보냈습니다");
    expect(screen.queryByRole("button", { name: "활성화 요청" })).toBeNull();
  });
});

describe("Activation requests in the approval screen", () => {
  const request = {
    id: "urr_1",
    userId: "usr_alice",
    version: 1,
    loginId: "alice.dev",
    name: "Alice Dev",
    department: "Engineering",
    reason: "복귀했습니다",
    lastActiveAt: "2026-11-01T00:00:00Z",
    requestedAt: "2026-12-17T00:00:00Z",
  };

  function open() {
    const fake = fakeClient((url, method) => {
      if (url.startsWith("/admin/api/approvals/user-queue")) {
        return json({
          items: [
            { kind: "REACTIVATION", requestedAt: request.requestedAt, reactivationRequest: request },
          ],
        });
      }
      if (method === "POST" && url.startsWith("/admin/api/users/reactivation-requests/")) {
        return new Response(null, { status: 204 });
      }
      return undefined;
    });
    render(<App client={fake.client} initialAdmin={ADMIN} />);
    return fake;
  }

  it("approves the request as the version it was read at", async () => {
    const { calls } = open();
    fireEvent.click(await screen.findByText("alice.dev"));
    fireEvent.click(await screen.findByRole("button", { name: "활성화 승인" }));
    await waitFor(() =>
      expect(
        calls.find((c) => c.url === "/admin/api/users/reactivation-requests/urr_1/approve")?.body
      ).toEqual({ version: 1 })
    );
  });

  it("rejects only with a reason", async () => {
    const { calls } = open();
    fireEvent.click(await screen.findByText("alice.dev"));
    fireEvent.click(await screen.findByRole("button", { name: "반려 (사유 입력)" }));
    const dialog = await screen.findByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "반려 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "팀에 문의" } });
    fireEvent.click(confirm);
    await waitFor(() =>
      expect(
        calls.find((c) => c.url === "/admin/api/users/reactivation-requests/urr_1/reject")?.body
      ).toEqual({ version: 1, reason: "팀에 문의" })
    );
  });
});

describe("Inactivity setting", () => {
  it("changes the period only after a reason and the password", async () => {
    const { client, calls } = fakeClient((url, method) => {
      if (url === "/admin/api/settings/inactivity") {
        return json(method === "PUT" ? { version: 2, days: 60 } : { version: 1, days: 30 });
      }
      if (url === "/admin/api/auth/reauth") return new Response(null, { status: 204 });
      return undefined;
    });
    render(<App client={client} initialAdmin={ADMIN} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    fireEvent.click(await screen.findByRole("button", { name: "계정 비활성화" }));
    fireEvent.click(await screen.findByRole("button", { name: /30일/ }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "60일" }));
    const dialog = await screen.findByRole("dialog");
    expect(calls.some((c) => c.method === "PUT")).toBe(false);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "분기 정책" } });
    const password = dialog.querySelector('input[type="password"]') as HTMLInputElement;
    fireEvent.focus(password);
    fireEvent.change(password, { target: { value: "CorpRootKey!2026" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "변경 확정" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "PUT")?.body).toEqual({
        version: 1,
        days: 60,
        reason: "분기 정책",
      })
    );
    expect(await screen.findByRole("button", { name: /60일/ })).toBeTruthy();
  });
});

describe("Deactivating a group", () => {
  const group = {
    id: "grp_1",
    name: "Platform",
    description: null,
    leader: null,
    memberCount: 0,
    skillCount: 0,
    isLeader: false,
    isMember: false,
    hasPendingDeletionRequest: false,
    status: "ACTIVE",
    version: 3,
    createdAt: "2026-12-16T00:00:00Z",
    updatedAt: "2026-12-16T00:00:00Z",
  };

  it("asks for a reason and shows the inactive group the server returns", async () => {
    const { client, calls } = fakeClient((url, method) => {
      if (url === "/admin/api/groups/grp_1") return json({ group, members: [], skills: [] });
      if (url === "/admin/api/groups/grp_1/disable" && method === "POST") {
        return json({ group: { ...group, status: "DISABLED", version: 4 }, members: [], skills: [] });
      }
      if (url.startsWith("/admin/api/groups/summary")) {
        return json({
          total: 1,
          active: 1,
          inactive: 0,
          deleted: 0,
          leaderAssigned: 0,
          leaderUnassigned: 0,
          deletionPending: 0,
        });
      }
      if (url.startsWith("/admin/api/groups")) return json({ items: [group] });
      return undefined;
    });
    render(<App client={client} initialAdmin={ADMIN} />);
    fireEvent.click(screen.getByRole("button", { name: "그룹" }));
    fireEvent.click(await screen.findByText("Platform"));
    fireEvent.click(await screen.findByRole("button", { name: "비활성화" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "조직 개편" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "비활성화 확정" }));
    expect(await screen.findByRole("button", { name: "활성화" })).toBeTruthy();
    expect(screen.getByRole("note").textContent).toContain("비활성화된 그룹입니다");
    expect(calls.find((c) => c.url === "/admin/api/groups/grp_1/disable")?.body).toEqual({
      version: 3,
      reason: "조직 개편",
    });
  });
});
