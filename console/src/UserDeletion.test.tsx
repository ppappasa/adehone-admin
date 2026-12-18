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
import { json, userQueue } from "./testing/json";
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
    reauthFails?: boolean;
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
      // Decided in bulk or one by one, the request leaves the queue.
      return json({ items: decided ? [] : [request], total: decided ? 0 : 1 });
    }
    if (url.startsWith("/admin/api/approvals/user-queue")) {
      const signups = [pendingUser("carol.new", false), pendingUser("dave.again", true)];
      return json(userQueue(signups, decided ? [] : [request]));
    }
    if (url.startsWith("/admin/api/users?status=PENDING")) {
      const items = [pendingUser("carol.new", false), pendingUser("dave.again", true)];
      return json({ items, total: items.length });
    }
    if (url.startsWith("/admin/api/users?status=ACTIVE")) return json({ items: [BOB], total: 1 });
    if (method === "GET" && /^\/admin\/api\/users\/usr_[^/?]+$/.test(url)) {
      const login = url.split("/usr_")[1]!;
      return json({ ...pendingUser(login, login === "dave.again"), purpose: "", activeSessions: [] });
    }
    if (url === "/admin/api/auth/reauth") {
      return options.reauthFails
        ? json({ code: "invalid_credentials", message: "x" }, 401)
        : new Response(null, { status: 204 });
    }
    if (url === "/admin/api/users/bulk-approve") {
      const items = (JSON.parse(String(init?.body)) as { items: { userId: string }[] }).items;
      return json({ results: items.map((i) => ({ userId: i.userId, ok: true })) });
    }
    if (url === "/admin/api/users/deletion-requests/bulk-approve") {
      decided = true;
      const items = (JSON.parse(String(init?.body)) as { items: { userId: string; requestId: string }[] })
        .items;
      return json({ results: items.map((i) => ({ ...i, ok: true })) });
    }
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
  it("refresh clears every tick and the open detail, then reloads the list", async () => {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(await screen.findByText("alice.dev"));
    expect(await screen.findByTestId("deletion-reason")).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: "alice.dev 선택" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "carol.new 선택" }));
    expect(screen.getByRole("button", { name: "선택 승인 (2)" })).toBeTruthy();
    const loads = () => api.calls.filter((c) => c.url.startsWith("/admin/api/approvals/user-queue")).length;
    const before = loads();

    fireEvent.click(screen.getByRole("button", { name: "새로고침" }));
    await waitFor(() => expect(loads()).toBe(before + 1));
    expect(screen.queryByTestId("deletion-reason")).toBeNull();
    for (const name of ["alice.dev 선택", "carol.new 선택", "dave.again 선택"]) {
      expect((screen.getByRole("checkbox", { name }) as HTMLInputElement).checked).toBe(false);
    }
    expect((screen.getByRole("button", { name: "선택 승인 (0)" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("approves a ticked deletion with signups after the password, naming what is disposed of (ADR-0028)", async () => {
    const api = fakeApi({ request: { ...REQUEST, ownedSkillCount: 2, ownedArtifactCount: 1 } });
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "alice.dev 선택" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "carol.new 선택" }));
    fireEvent.click(screen.getByRole("button", { name: "선택 승인 (2)" }));

    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByText(/계정 폐기 신청 1건을 승인하면 .*되돌릴 수 없습니다/)).toBeTruthy();
    expect(within(dialog).getByText(/가입 신청 1건도 함께 승인합니다/)).toBeTruthy();
    expect(within(dialog).getByTestId("bulk-owned").textContent).toBe("alice.dev 스킬 2개, 아티팩트 1개");
    expect(api.calls.some((c) => c.method === "POST")).toBe(false);
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "선택 승인 확정" }));

    await waitFor(() =>
      expect(api.calls.some((c) => c.url === "/admin/api/users/deletion-requests/bulk-approve")).toBe(true)
    );
    const posts = api.calls.filter((c) => c.method === "POST");
    expect(posts.map((c) => c.url)).toEqual([
      "/admin/api/auth/reauth",
      "/admin/api/users/bulk-approve",
      "/admin/api/users/deletion-requests/bulk-approve",
    ]);
    expect(posts[1].body).toEqual({ items: [{ userId: "usr_carol.new", version: 1 }] });
    expect(posts[2].body).toEqual({ items: [{ userId: "usr_alice", requestId: "udr_1", version: 2 }] });
    await waitFor(() => expect(screen.queryByRole("row", { name: /alice\.dev/ })).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps a wrong password in the dialog and approves nothing", async () => {
    const api = fakeApi({ reauthFails: true });
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "alice.dev 선택" }));
    fireEvent.click(screen.getByRole("button", { name: "선택 승인 (1)" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "wrong" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "선택 승인 확정" }));
    await waitFor(() => expect(api.calls.some((c) => c.url === "/admin/api/auth/reauth")).toBe(true));
    await waitFor(() =>
      expect((within(dialog).getByRole("button", { name: "선택 승인 확정" }) as HTMLButtonElement).disabled).toBe(
        false
      )
    );
    expect(screen.getByRole("dialog")).toBe(dialog);
    expect(api.calls.some((c) => c.url.includes("bulk-approve"))).toBe(false);
  });

  it("lists deletion requests among signups under 전체 and decides them there (issue #61)", async () => {
    let resolve: (r: Response) => void = () => {};
    const api = fakeApi({ decision: () => new Promise<Response>((r) => (resolve = r)) });
    const { container } = render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    expect(screen.getByRole("button", { name: /^구분:/ }).textContent).toBe("구분:전체");
    const alice = await screen.findByText("alice.dev");
    const row = alice.closest("tr")!;
    expect(within(row).getByText("폐기")).toBeTruthy();
    // Newest first: the deletion request (12/02) before the signups (12/01).
    const order = screen.getAllByRole("row").slice(1).map((r) => r.textContent);
    expect(order[0]).toContain("alice.dev");
    expect(order.slice(1).join()).toContain("carol.new");
    // Deletion requests can be ticked for bulk approval too (ADR-0028).
    expect(within(row).getByRole("checkbox", { name: "alice.dev 선택" })).toBeTruthy();
    expect(screen.getByRole("checkbox", { name: "carol.new 선택" })).toBeTruthy();

    fireEvent.click(alice);
    expect((await screen.findByTestId("deletion-reason")).textContent).toBe(HOSTILE);
    expect(container.querySelector("img")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "폐기 승인" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "폐기 확정" }));
    await waitFor(() => expect(api.calls.some((c) => c.url.endsWith("/approve"))).toBe(true));
    expect(api.calls.find((c) => c.url.endsWith("/approve"))?.url).toBe(
      "/admin/api/users/usr_alice/deletion-requests/udr_1/approve"
    );
    // The row stays until the server confirms.
    expect(screen.getByRole("row", { name: /alice\.dev/ })).toBeTruthy();

    resolve(new Response(null, { status: 204 }));
    await waitFor(() => expect(screen.queryByRole("row", { name: /alice\.dev/ })).toBeNull());
    expect(screen.getByText("carol.new")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });


  it("tells signups from resubmissions and filters by kind", async () => {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    const carol = await screen.findByText("carol.new");
    // Columns run 선택, 구분, 대상, 요청 정보, 신청 시각, and the login ID has no icon before it.
    const table = carol.closest("table")!;
    expect([...table.querySelectorAll("thead th")].map((th) => th.textContent)).toEqual([
      "선택",
      "구분",
      "대상",
      "요청 정보",
      "신청 시각",
    ]);
    expect(carol.querySelector("svg")).toBeNull();
    expect(carol.nextElementSibling?.textContent).not.toBe("신규");
    // The kind column is a share of the width (not fixed pixels) and its pill is never clipped.
    expect(table.querySelectorAll("thead th")[1]!.className).toMatch(/w-\[\d+%\]/);
    expect(within(carol.closest("tr")!).getByText("신규").closest("td")!.className).toContain("ledger-keep");
    // A new signup reads as positive (green), a resubmission needs a look (orange).
    expect(within(carol.closest("tr")!).getByText("신규").className).toContain("--pill-ok-");
    const dave = screen.getByText("dave.again");
    expect(within(dave.closest("tr")!).getByText("재신청").className).toContain("--pill-warn-");

    fireEvent.click(screen.getByRole("button", { name: /^구분:/ }));
    const options = within(screen.getByRole("menu"))
      .getAllByRole("menuitemradio")
      .map((o) => o.textContent);
    expect(options).toEqual(["전체", "신규", "재신청", "활성화 요청", "기기 초기화", "폐기", "그룹 생성", "그룹 삭제"]);
    // The menu draws the kinds as the same pills as the list; `전체` stays plain text.
    const items = within(screen.getByRole("menu")).getAllByRole("menuitemradio");
    const pillOf = (name: string) =>
      items.find((o) => o.textContent === name)!.querySelector("span[class*='rounded-full']")?.className ?? "";
    expect(pillOf("신규")).toContain("--pill-ok-");
    expect(pillOf("재신청")).toContain("--pill-warn-");
    expect(pillOf("폐기")).toContain("--pill-danger-");
    expect(pillOf("전체")).toBe("");
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitemradio", { name: "재신청" }));
    await waitFor(() =>
      expect(api.calls.some((c) => c.url.includes("status=PENDING") && c.url.includes("kind=resubmit"))).toBe(true)
    );
  });

  it("heads a signup's detail with the request kind, as in the list, instead of its status", async () => {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(await screen.findByText("carol.new"));
    const header = await screen.findByTestId("inspector-header");
    await waitFor(() => expect(within(header).getByRole("heading").textContent).toBe("Name carol.new"));
    expect(within(header).getByText("신규").className).toContain("--pill-ok-");
    expect(within(header).queryByText("승인 대기")).toBeNull();

    fireEvent.click(screen.getByText("dave.again"));
    await waitFor(() => expect(within(screen.getByTestId("inspector-header")).getByRole("heading").textContent).toBe("Name dave.again"));
    expect(within(screen.getByTestId("inspector-header")).getByText("재신청").className).toContain("--pill-warn-");
  });

  it("shows the request as inert text with what the account owns", async () => {
    const { container } = await openDeletion(
      fakeApi({ request: { ...REQUEST, roles: ["USER_ADMIN"], ownedSkillCount: 2, ownedArtifactCount: 1 } })
    );
    expect(screen.getByTestId("deletion-reason").textContent).toBe(HOSTILE);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByTestId("deletion-owned").textContent).toBe("스킬 2개, 아티팩트 1개");
    expect(screen.getByText(/관리자 역할이 있는 계정입니다/)).toBeTruthy();
    // Deletion requests can be ticked here too (ADR-0028); nothing is ticked yet.
    expect((screen.getByRole("button", { name: "선택 승인 (0)" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("approves ticked requests in bulk from the 폐기 view after the password (ADR-0028)", async () => {
    const api = fakeApi({ request: { ...REQUEST, ownedArtifactCount: 3 } });
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    await waitFor(() => expect(screen.getByTestId("pending-badge").textContent).toBe("3"));
    pick("구분", "폐기");
    fireEvent.click(await screen.findByRole("checkbox", { name: "alice.dev 선택" }));
    fireEvent.click(screen.getByRole("button", { name: "선택 승인 (1)" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByTestId("bulk-owned").textContent).toBe("alice.dev 스킬 0개, 아티팩트 3개");
    expect(within(dialog).queryByText(/가입 신청 .*건도 함께/)).toBeNull();
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "선택 승인 확정" }));

    expect(await screen.findByText("대기 중인 폐기 신청이 없습니다.")).toBeTruthy();
    const posts = api.calls.filter((c) => c.method === "POST");
    expect(posts.map((c) => c.url)).toEqual([
      "/admin/api/auth/reauth",
      "/admin/api/users/deletion-requests/bulk-approve",
    ]);
    expect(posts[1].body).toEqual({ items: [{ userId: "usr_alice", requestId: "udr_1", version: 2 }] });
    expect(screen.queryByRole("alert")).toBeNull();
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
