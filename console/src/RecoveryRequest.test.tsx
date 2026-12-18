// 찾기 요청 in 사용자 결재 (ADR-0044 decision 6, ADR-0053; TEST-RCV-006).
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const ADMIN: AdminMeResponse = {
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
};

const request = {
  id: "rcv_1",
  userId: "usr_alice",
  version: 2,
  kind: "PASSWORD" as "PASSWORD" | "LOGIN_ID",
  loginId: "alice.dev",
  name: "Alice <b>Dev</b>",
  department: "Engineering",
  requestedAt: "2026-12-18T00:00:00Z",
  accountIsProtected: false,
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function open(
  req: typeof request = request,
  admin: AdminMeResponse = ADMIN,
  approved: unknown = { kind: "PASSWORD", temporaryPassword: "Tmp-Pass-1234", expiresAt: "2026-12-19T00:00:00Z" }
) {
  const calls: Call[] = [];
  let decided = false;
  const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.startsWith("/admin/api/approvals/user-queue")) {
      return json({
        items: decided
          ? []
          : [{ kind: "RECOVERY", requestedAt: req.requestedAt, recoveryRequest: req }],
        total: decided ? 0 : 1,
      });
    }
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingRecoveryRequests: decided ? 0 : 1 });
    }
    if (url === "/admin/api/auth/reauth") return new Response(null, { status: 204 });
    if (method === "POST" && url.endsWith("/approve")) {
      decided = true;
      return json(approved);
    }
    if (method === "POST" && url.endsWith("/reject")) {
      decided = true;
      return new Response(null, { status: 204 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  render(<App client={client} initialAdmin={admin} />);
  return calls;
}

async function confirmWithPassword(buttonName: string) {
  const dialog = await screen.findByRole("dialog");
  const confirm = within(dialog).getByRole("button", { name: buttonName }) as HTMLButtonElement;
  expect(confirm.disabled).toBe(true);
  const password = dialog.querySelector('input[type="password"]') as HTMLInputElement;
  fireEvent.focus(password);
  fireEvent.change(password, { target: { value: "CorpRootKey!2026" } });
  fireEvent.click(confirm);
}

describe("찾기 요청 in 사용자 결재", () => {
  it("lists the request with what was asked for, counts it, and tells the decider to verify the person", async () => {
    open();
    const row = (await screen.findByText("alice.dev")).closest("tr") as HTMLElement;
    expect(within(row).getByText("찾기 요청")).toBeTruthy();
    expect(within(row).getByText("비밀번호")).toBeTruthy();
    // The name is text, never markup.
    expect(within(row).getByText(/Alice <b>Dev<\/b>/)).toBeTruthy();
    expect(row.querySelector("b")).toBeNull();
    fireEvent.click(row);
    await screen.findByRole("note");
    expect(screen.getAllByRole("note").some((n) => n.textContent?.includes("이 시스템 밖에서"))).toBe(true);
    expect(screen.getByRole("button", { name: "계정·그룹 결재, 대기 1건" })).toBeTruthy();
  });

  it("issues the temporary password only after the password, shows it once and refreshes when closed", async () => {
    const calls = open();
    fireEvent.click(await screen.findByText("alice.dev"));
    fireEvent.click(await screen.findByRole("button", { name: "임시 비밀번호 발급" }));
    expect(calls.some((c) => c.url.includes("recovery-requests/rcv_1"))).toBe(false);
    await confirmWithPassword("발급");

    // The one-time result, with the request still in the list behind it.
    expect(await screen.findByText("Tmp-Pass-1234")).toBeTruthy();
    expect(calls.find((c) => c.url === "/admin/api/users/recovery-requests/rcv_1/approve")?.body).toEqual({
      version: 2,
    });
    expect(calls.some((c) => c.url === "/admin/api/auth/reauth")).toBe(true);
    const listCalls = () => calls.filter((c) => c.url.startsWith("/admin/api/approvals/user-queue")).length;
    const before = listCalls();
    fireEvent.click(screen.getByRole("button", { name: "닫기" }));
    await waitFor(() => expect(screen.queryByText("Tmp-Pass-1234")).toBeNull());
    await waitFor(() => expect(listCalls()).toBeGreaterThan(before));
  });

  it("shows the login ID once for a login ID request", async () => {
    open({ ...request, kind: "LOGIN_ID" }, ADMIN, { kind: "LOGIN_ID", loginId: "alice.dev" });
    const row = (await screen.findByText("alice.dev")).closest("tr") as HTMLElement;
    expect(within(row).getByText("아이디")).toBeTruthy();
    fireEvent.click(row);
    fireEvent.click(await screen.findByRole("button", { name: "아이디 확인" }));
    await confirmWithPassword("확인");
    const dialog = await screen.findByRole("dialog", { name: "아이디" });
    expect(within(dialog).getByText("alice.dev", { selector: "code" })).toBeTruthy();
    expect(within(dialog).queryByText(/Tmp-Pass/)).toBeNull();
  });

  it("rejects only with a reason", async () => {
    const calls = open();
    fireEvent.click(await screen.findByText("alice.dev"));
    fireEvent.click(await screen.findByRole("button", { name: "반려 (사유 입력)" }));
    const dialog = await screen.findByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "반려 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "전화로 확인되지 않음" } });
    fireEvent.click(confirm);
    await waitFor(() =>
      expect(
        calls.find((c) => c.url === "/admin/api/users/recovery-requests/rcv_1/reject")?.body
      ).toEqual({ version: 2, reason: "전화로 확인되지 않음" })
    );
  });

  it("blocks deciding your own request, and a leader's or deputy's request for a user administrator", async () => {
    open({ ...request, userId: ADMIN.id });
    fireEvent.click(await screen.findByText("alice.dev"));
    expect(await screen.findByText(/본인의 요청은 직접 결정할 수 없습니다/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "임시 비밀번호 발급" }) as HTMLButtonElement).disabled).toBe(true);
    cleanup();

    open({ ...request, accountIsProtected: true }, { ...ADMIN, id: "usr_ua", roles: ["USER_ADMIN"] });
    fireEvent.click(await screen.findByText("alice.dev"));
    expect(await screen.findByText(/시스템 관리자만 결정할 수 있습니다/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "임시 비밀번호 발급" }) as HTMLButtonElement).disabled).toBe(true);
  });
});
