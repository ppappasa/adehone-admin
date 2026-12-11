import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type AdminUserDeletionRequestDto,
  type AdminUserListItemDto,
  type ApiAdminRole,
} from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const HOSTILE = `<img src=x onerror=alert(1)> 퇴사`;

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, delegations: [], csrfToken: "t" };
}

const REQUEST: AdminUserDeletionRequestDto = {
  id: "udr_1",
  version: 2,
  userId: "usr_alice",
  loginId: "alice.dev",
  name: "Alice",
  department: "Platform",
  userStatus: "ACTIVE",
  roles: [],
  reason: HOSTILE,
  ownedSkillCount: 0,
  ownedArtifactCount: 0,
  requestedAt: "2026-12-02T00:00:00Z",
};

function pendingUser(loginId: string, resubmitted: boolean): AdminUserListItemDto {
  return {
    id: `usr_${loginId}`,
    loginId,
    name: `Name ${loginId}`,
    status: "PENDING",
    version: 1,
    locked: false,
    skillAccess: true,
    roles: [],
    createdAt: "2026-12-01T00:00:00Z",
    resubmitted,
  };
}

const BOB: AdminUserListItemDto = {
  ...pendingUser("bob.dev", false),
  id: "usr_bob",
  status: "ACTIVE",
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(
  options: {
    summary?: object;
    request?: AdminUserDeletionRequestDto;
    decision?: (url: string) => Response | Promise<Response>;
  } = {}
) {
  const calls: Call[] = [];
  let decided = false;
  const request = options.request ?? REQUEST;
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.includes("/approvals/summary")) {
      return json(options.summary ?? { pendingUsers: 2, pendingUserDeletions: decided ? 0 : 1 });
    }
    if (url.startsWith("/admin/api/approvals/user-deletions")) {
      return json({ items: decided ? [] : [request], total: decided ? 0 : 1 });
    }
    if (url.startsWith("/admin/api/users?status=PENDING")) {
      const items = [pendingUser("carol.new", false), pendingUser("dave.again", true)];
      return json({ items, total: items.length });
    }
    if (url.startsWith("/admin/api/users?status=ACTIVE")) return json({ items: [BOB], total: 1 });
    if (url === "/admin/api/auth/reauth") return new Response(null, { status: 204 });
    if (method === "POST") {
      const response = await (options.decision?.(url) ?? new Response(null, { status: 204 }));
      if (response.ok) decided = true;
      return response;
    }
    return json({ items: [] });
  });
  return { calls, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

function pick(label: string, value: string) {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${label}:`) }));
  fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitemradio", { name: value }));
}

async function openDeletion(api = fakeApi()) {
  const view = render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
  await waitFor(() => expect(screen.getByTestId("pending-badge").textContent).toBe("3"));
  pick("구분", "폐기");
  fireEvent.click(await screen.findByText("alice.dev"));
  return { ...api, ...view };
}

describe("Account deletion requests in the user approval screen", () => {
  it("tells signups from resubmissions and filters by kind", async () => {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    const carol = await screen.findByText("carol.new");
    expect(within(carol.closest("tr")!).getByText("가입 신청")).toBeTruthy();
    const dave = screen.getByText("dave.again");
    expect(within(dave.closest("tr")!).getByText("재신청")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: /^구분:/ }));
    const options = within(screen.getByRole("menu"))
      .getAllByRole("menuitemradio")
      .map((o) => o.textContent);
    expect(options).toEqual(["전체", "가입 신청", "재신청", "폐기"]);
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitemradio", { name: "재신청" }));
    await waitFor(() =>
      expect(api.calls.some((c) => c.url.includes("status=PENDING") && c.url.includes("kind=resubmit"))).toBe(true)
    );
  });

  it("shows the request as inert text with what the account owns", async () => {
    const { container } = await openDeletion(
      fakeApi({ request: { ...REQUEST, roles: ["USER_ADMIN"], ownedSkillCount: 2, ownedArtifactCount: 1 } })
    );
    expect(screen.getByTestId("deletion-reason").textContent).toBe(HOSTILE);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByTestId("deletion-owned").textContent).toBe("스킬 2개, 아티팩트 1개");
    expect(screen.getByText(/관리자 역할이 있는 계정입니다/)).toBeTruthy();
    // Bulk approval is for signups only.
    expect(screen.queryByRole("button", { name: /선택 승인/ })).toBeNull();
  });

  it("asks for the password before approving, then reloads only after the server confirms", async () => {
    let resolve: (r: Response) => void = () => {};
    const { calls } = await openDeletion(
      fakeApi({ decision: () => new Promise<Response>((r) => (resolve = r)) })
    );
    fireEvent.click(await screen.findByRole("button", { name: "폐기 승인" }));
    const dialog = screen.getByRole("dialog");
    // Nothing is owned, so there is nothing to choose.
    expect(within(dialog).queryByRole("button", { name: /^소유 스킬·아티팩트 처리/ })).toBeNull();
    const confirm = within(dialog).getByRole("button", { name: "폐기 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    fireEvent.click(confirm);

    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/approve"))).toBe(true));
    expect(calls.find((c) => c.url === "/admin/api/auth/reauth")?.body).toEqual({ password: "pw-1234" });
    const post = calls.find((c) => c.url.endsWith("/approve"));
    expect(post?.url).toBe("/admin/api/users/usr_alice/deletion-requests/udr_1/approve");
    expect(post?.body).toEqual({ version: 2, assetDisposition: "dispose" });
    expect(screen.queryByText("대기 중인 폐기 신청이 없습니다.")).toBeNull();

    resolve(new Response(null, { status: 204 }));
    expect(await screen.findByText("대기 중인 폐기 신청이 없습니다.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("transfers owned content only once a recipient is chosen", async () => {
    const { calls } = await openDeletion(fakeApi({ request: { ...REQUEST, ownedSkillCount: 1 } }));
    fireEvent.click(await screen.findByRole("button", { name: "폐기 승인" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    const confirm = within(dialog).getByRole("button", { name: "폐기 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(false);

    pick("소유 스킬·아티팩트 처리", "다른 사용자에게 이관");
    expect(confirm.disabled).toBe(true);
    const search = within(dialog).getByRole("combobox", { name: /이관 받을 사용자/ });
    fireEvent.focus(search);
    fireEvent.change(search, { target: { value: "bob" } });
    fireEvent.click(await within(dialog).findByRole("option", { name: /bob\.dev/ }));
    expect(confirm.disabled).toBe(false);
    fireEvent.click(confirm);

    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/approve"))).toBe(true));
    expect(calls.find((c) => c.url.endsWith("/approve"))?.body).toEqual({
      version: 2,
      assetDisposition: "transfer",
      transferToUserId: "usr_bob",
    });
  });

  it("requires a reason to reject", async () => {
    const { calls } = await openDeletion();
    fireEvent.click(await screen.findByRole("button", { name: "반려 사유 입력" }));
    const dialog = screen.getByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "반려 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "프로젝트 진행 중" } });
    fireEvent.click(confirm);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const post = calls.find((c) => c.url.endsWith("/reject"));
    expect(post?.url).toBe("/admin/api/users/usr_alice/deletion-requests/udr_1/reject");
    expect(post?.body).toEqual({ version: 2, reason: "프로젝트 진행 중" });
  });

  it("reloads and explains when the request was already decided", async () => {
    await openDeletion(
      fakeApi({ decision: () => json({ code: "deletion_request_closed", message: "x" }, 409) })
    );
    fireEvent.click(await screen.findByRole("button", { name: "반려 사유 입력" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "사유" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "반려 확정" }));
    expect(await screen.findByText(/이미 처리되었거나 취소된 신청/)).toBeTruthy();
  });

  it("offers no deletion filter to a user administrator, who cannot decide deletions", async () => {
    const api = fakeApi({ summary: { pendingUsers: 2 } });
    render(<App client={api.client} initialAdmin={adminWith("USER_ADMIN")} />);
    await waitFor(() => expect(screen.getByTestId("pending-badge").textContent).toBe("2"));
    fireEvent.click(screen.getByRole("button", { name: /^구분:/ }));
    const menu = screen.getByRole("menu");
    expect(within(menu).queryByRole("menuitemradio", { name: "폐기" })).toBeNull();
    expect(within(menu).getByRole("menuitemradio", { name: "재신청" })).toBeTruthy();
  });
});
