// 기기 초기화 requests in 사용자 결재 (issue #94, ADR-0050 decision 5; TEST-2FA-017).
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
  id: "drr_1",
  userId: "usr_alice",
  version: 3,
  loginId: "alice.dev",
  name: "Alice Dev",
  department: "Engineering",
  reason: "노트북을 분실했습니다 <b>급함</b>",
  deviceName: "ALICE-PC <i>Windows</i>",
  deviceRegisteredAt: "2026-12-10T01:00:00Z",
  requestedAt: "2026-12-18T00:00:00Z",
  requesterIsAdmin: false,
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function open(req: typeof request = request, admin: AdminMeResponse = ADMIN) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.startsWith("/admin/api/approvals/user-queue")) {
      return json({
        items: [{ kind: "DEVICE_RESET", requestedAt: request.requestedAt, deviceResetRequest: req }],
        total: 1,
      });
    }
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingDeviceResets: 1 });
    }
    if (url === "/admin/api/auth/reauth") return new Response(null, { status: 204 });
    if (method === "POST" && url.startsWith("/admin/api/users/device-reset-requests/")) {
      return new Response(null, { status: 204 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  render(<App client={client} initialAdmin={admin} />);
  return calls;
}

describe("기기 초기화 in 사용자 결재", () => {
  it("lists the request with its kind, counts it, and shows the device and reason as plain text", async () => {
    open();
    const row = (await screen.findByText("alice.dev")).closest("tr") as HTMLElement;
    expect(within(row).getByText("기기 초기화")).toBeTruthy();
    fireEvent.click(row);

    const reason = await screen.findByText(/노트북을 분실했습니다/);
    expect(reason.textContent).toContain("<b>급함</b>");
    expect(reason.querySelector("b")).toBeNull();
    expect(screen.getByText(/ALICE-PC <i>Windows<\/i>/)).toBeTruthy();
    // The decider is told to verify the person outside the system.
    expect(screen.getByRole("note").textContent).toContain("이 시스템 밖에서");
    // The rail counts it.
    expect(screen.getByRole("button", { name: "계정·그룹 결재, 대기 1건" })).toBeTruthy();
  });

  it("approves only after the password, as the version it was read at", async () => {
    const calls = open();
    fireEvent.click(await screen.findByText("alice.dev"));
    fireEvent.click(await screen.findByRole("button", { name: "초기화 승인" }));
    const dialog = await screen.findByRole("dialog");
    expect(calls.some((c) => c.url.includes("device-reset-requests/drr_1"))).toBe(false);
    const confirm = within(dialog).getByRole("button", { name: "초기화 승인" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    const password = dialog.querySelector('input[type="password"]') as HTMLInputElement;
    fireEvent.focus(password);
    fireEvent.change(password, { target: { value: "CorpRootKey!2026" } });
    fireEvent.click(confirm);

    await waitFor(() =>
      expect(
        calls.find((c) => c.url === "/admin/api/users/device-reset-requests/drr_1/approve")?.body
      ).toEqual({ version: 3 })
    );
    expect(calls.some((c) => c.url === "/admin/api/auth/reauth")).toBe(true);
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
        calls.find((c) => c.url === "/admin/api/users/device-reset-requests/drr_1/reject")?.body
      ).toEqual({ version: 3, reason: "전화로 확인되지 않음" })
    );
  });

  it("blocks deciding your own request and says who decides it", async () => {
    open({ ...request, userId: ADMIN.id, requesterIsAdmin: true });
    fireEvent.click(await screen.findByText("alice.dev"));
    expect(await screen.findByText(/본인의 요청은 직접 결정할 수 없습니다/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "초기화 승인" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "반려 (사유 입력)" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("blocks a user administrator from deciding an administrator account's request", async () => {
    open(
      { ...request, requesterIsAdmin: true },
      { ...ADMIN, id: "usr_ua", roles: ["USER_ADMIN"] }
    );
    fireEvent.click(await screen.findByText("alice.dev"));
    expect(await screen.findByText(/시스템 관리자만 결정할 수 있습니다/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "초기화 승인" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("lets a system administrator decide an administrator account's request", async () => {
    open({ ...request, requesterIsAdmin: true });
    fireEvent.click(await screen.findByText("alice.dev"));
    await screen.findByText(/노트북을 분실했습니다/);
    expect((screen.getByRole("button", { name: "초기화 승인" }) as HTMLButtonElement).disabled).toBe(false);
  });
});
