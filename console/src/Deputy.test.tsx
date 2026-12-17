import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type ApiAdminRole,
  type AdminUserListItemDto,
  type ApiApprovalTargetType,
  type DelegateDto,
} from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

beforeEach(() => {
  vi.stubEnv("TZ", "Asia/Seoul");
});

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  vi.unstubAllEnvs();
});

function signedIn(
  roles: ApiAdminRole[],
  delegations: ApiApprovalTargetType[] = []
): AdminMeResponse {
  return {
    id: "usr_me",
    loginId: "me.user",
    name: "Signed In",
    roles,
    delegations,
    csrfToken: "t",
  };
}


const BOB: DelegateDto = {
  id: "dlg_1",
  kind: "user",
  userId: "usr_bob",
  loginId: "bob.lee",
  name: "이밥",
  userStatus: "ACTIVE",
  grantedAt: "2026-12-04T00:00:00Z",
};

function person(id: string, loginId: string, name: string): AdminUserListItemDto {
  return {
    id,
    loginId,
    name,
    department: "Engineering",
    status: "ACTIVE",
    version: 1,
    locked: false,
    skillAccess: true,
    roles: id === "usr_me" ? ["SYSTEM_ADMIN"] : [],
    createdAt: "2026-12-01T00:00:00Z",
  };
}

const PEOPLE = [
  person("usr_me", "me.user", "Signed In"),
  person("usr_bob", "bob.lee", "이밥"),
  person("usr_carol", "carol.park", "박캐럴"),
];

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(
  options: {
    delegates?: DelegateDto[];
    change?: () => Promise<Response>;
    summary?: () => Response;
    me?: () => Response;
  } = {}
) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.includes("/approvals/summary")) return options.summary?.() ?? json({ pendingUsers: 0 });
    if (url.includes("/auth/me")) return options.me?.() ?? json({}, 401);
    if (url.includes("/auth/reauth")) return new Response(null, { status: 204 });
    if (url.startsWith("/admin/api/users?")) {
      const q = new URL(url, "http://console").searchParams.get("q")?.toLowerCase() ?? "";
      return json({ items: PEOPLE.filter((u) => `${u.loginId} ${u.name}`.includes(q)) });
    }
    if (url.startsWith("/admin/api/delegates")) {
      if (method === "GET") return json({ items: options.delegates ?? [] });
      return (
        options.change?.() ??
        (method === "POST" ? json(BOB, 201) : new Response(null, { status: 204 }))
      );
    }
    if (url.includes("/admin/api/settings")) {
      return json({
        version: 1,
        signupEnabled: true,
        maxPendingSignups: 100,
        autoDeleteEnabled: true,
        userApprovalRetentionDays: 90,
        skillApprovalRetentionDays: 90,
        readNotificationRetentionDays: 30,
        unreadNotificationRetentionDays: 90,
      });
    }
    return json({ items: [] });
  });
  const writes = () => calls.filter((c) => c.url.startsWith("/admin/api/delegates") && c.method !== "GET");
  return { calls, writes, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

/** Opens the settings, and then `page` from the settings menu when given. */
const openSettings = (page?: string) => {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  if (page) {
    const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
    fireEvent.click(within(menu).getByRole("button", { name: page }));
  }
};

const menus = () =>
  within(screen.getByRole("navigation", { name: "관리 메뉴" }))
    .getAllByRole("button")
    .map((b) => b.getAttribute("title")?.split(",")[0]);

function confirmWithPassword(button: string) {
  const dialog = screen.getByRole("dialog");
  const confirm = within(dialog).getByRole("button", { name: button }) as HTMLButtonElement;
  expect(confirm.disabled).toBe(true);
  fireEvent.change(within(dialog).getByLabelText("관리자 비밀번호 재확인 (필수)"), {
    target: { value: "CorpRootKey!2026" },
  });
  fireEvent.click(confirm);
  return dialog;
}

describe("Deputy appointment settings", () => {
  async function open(api = fakeApi()) {
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openSettings("대리 승인");
    const section = await screen.findByRole("region", { name: "사용자 승인 대리자" });
    // No introduction above the deputies; the page description says what this is.
    expect(screen.queryByText(/자리를 비울 때 대신할 사용자를 지정합니다/)).toBeNull();
    const search = within(section).getByRole("combobox", {
      name: "사용자 승인 대리자 검색",
    }) as HTMLInputElement;
    const until = within(section).getByLabelText("사용자 승인 대리자 종료일");
    const appoint = within(section).getByRole("button", {
      name: "사용자 승인 대리자 지정",
    }) as HTMLButtonElement;
    /** Searches and picks the row showing `loginId`. */
    const pick = async (query: string, loginId: string) => {
      fireEvent.focus(search);
      fireEvent.change(search, { target: { value: query } });
      const row = await within(section).findByRole("option", { name: new RegExp(loginId) });
      fireEvent.click(row);
    };
    return { ...api, section, search, until, appoint, pick };
  }

  it("lists each appointment with how long it lasts", async () => {
    const skill: DelegateDto = {
      ...BOB,
      id: "dlg_2",
      kind: "skill",
      expiresAt: "2026-12-20T14:59:59Z",
    };
    const { section } = await open(fakeApi({ delegates: [BOB, skill] }));
    expect(await within(section).findByText("해제할 때까지")).toBeTruthy();
    const skills = screen.getByRole("region", { name: "스킬 승인 대리자" });
    expect(within(skills).getByText("2026-12-20 23:59")).toBeTruthy();
    expect(screen.queryByRole("switch", { name: /대리/ })).toBeNull();
  });

  it("appoints until the end of the chosen local day, after the password", async () => {
    let resolve: (r: Response) => void = () => {};
    const { until, appoint, pick, writes } = await open(
      fakeApi({ change: () => new Promise<Response>((r) => (resolve = r)) })
    );
    expect(appoint.disabled).toBe(true);
    await pick("bob", "bob.lee");
    fireEvent.change(until, { target: { value: "2000-01-01" } });
    expect(appoint.disabled).toBe(true);
    fireEvent.change(until, { target: { value: "2099-12-20" } });

    fireEvent.click(appoint);
    const text = screen.getByRole("dialog").textContent;
    expect(text).toContain("이밥(bob.lee)");
    expect(text).toContain("2099-12-20 23:59까지 유효합니다");
    confirmWithPassword("지정 확정");

    await waitFor(() => expect(writes()).toHaveLength(1));
    expect(writes()[0]?.body).toEqual({
      kind: "user",
      loginId: "bob.lee",
      expiresAt: "2099-12-20T14:59:59Z",
    });
    expect(screen.getByRole("dialog")).toBeTruthy();
    resolve(json(BOB, 201));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("omits the end when no date is chosen, and keeps the dialog on a refused target", async () => {
    const { appoint, pick, writes } = await open(
      fakeApi({
        change: async () => json({ code: "invalid_delegate_target", message: "x" }, 400),
      })
    );
    await pick("carol", "carol.park");
    fireEvent.click(appoint);
    confirmWithPassword("지정 확정");
    expect(
      await screen.findByText("사용 승인 상태인 사용자의 아이디만 대리자로 지정할 수 있습니다.")
    ).toBeTruthy();
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(writes()[0]?.body).toEqual({ kind: "user", loginId: "carol.park" });
  });

  it("searches active users by name, and offers neither oneself nor a current deputy", async () => {
    const { section, search, appoint, calls } = await open(fakeApi({ delegates: [BOB] }));
    await within(section).findByText("해제할 때까지");
    fireEvent.focus(search);
    const rows = await within(section).findAllByRole("option");
    expect(rows.map((r) => r.getAttribute("aria-disabled"))).toEqual(["true", "true", "false"]);
    expect(rows[0]?.textContent).toContain("본인");
    expect(rows[1]?.textContent).toContain("이미 지정됨");
    expect(rows[2]?.textContent).toContain("Engineering");
    expect(calls.some((c) => c.url === "/admin/api/users?status=ACTIVE")).toBe(true);
    fireEvent.click(rows[1]!);
    expect(appoint.disabled).toBe(true);

    fireEvent.change(search, { target: { value: "캐럴" } });
    await within(section).findByRole("option", { name: /carol\.park/ });
    expect(
      calls.some((c) => c.url === `/admin/api/users?status=ACTIVE&q=${encodeURIComponent("캐럴")}`)
    ).toBe(true);
    // The Enter that finishes a Hangul syllable must not pick anyone.
    fireEvent.keyDown(search, { key: "Enter", isComposing: true });
    expect(appoint.disabled).toBe(true);
    fireEvent.keyDown(search, { key: "ArrowDown" });
    fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => expect(appoint.disabled).toBe(false));
    expect(within(section).queryByRole("combobox")).toBeNull();
    expect(document.activeElement).toBe(appoint);

    fireEvent.click(
      within(section).getByRole("button", { name: "사용자 승인 대리자 검색 선택 해제" })
    );
    expect(appoint.disabled).toBe(true);
    const again = within(section).getByRole("combobox") as HTMLInputElement;
    expect(again.value).toBe("");
    fireEvent.change(again, { target: { value: "없는사람" } });
    expect(await within(section).findByText("일치하는 사용 승인 사용자가 없습니다.")).toBeTruthy();
    fireEvent.keyDown(again, { key: "Escape" });
    expect(within(section).queryByRole("listbox")).toBeNull();
  });

  it("releases after the password and reloads when it was already gone", async () => {
    const api = fakeApi({
      delegates: [BOB],
      change: async () => json({ code: "not_found", message: "x" }, 404),
    });
    await open(api);
    fireEvent.click(
      await screen.findByRole("button", { name: "bob.lee 사용자 승인 대리자 해제" })
    );
    const lists = () =>
      api.calls.filter((c) => c.method === "GET" && c.url === "/admin/api/delegates").length;
    const before = lists();
    confirmWithPassword("해제 확정");
    expect(await screen.findByText("요청한 대상을 찾을 수 없습니다.")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("bob.lee 계정의 대리자 지정을 해제하지 못했습니다.")).toBeTruthy();
    await waitFor(() => expect(lists()).toBe(before + 1));
    expect(api.writes()[0]?.url).toBe("/admin/api/delegates/dlg_1");
  });

  it("is offered to system administrators only", async () => {
    const { client, calls } = fakeApi();
    render(<App client={client} initialAdmin={signedIn(["USER_ADMIN"])} />);
    openSettings();
    await screen.findByText("언어 설정");
    expect(screen.queryByText("대리 승인")).toBeNull();
    expect(calls.some((c) => c.url.startsWith("/admin/api/delegates"))).toBe(false);
  });
});

describe("Deputy console", () => {
  it("shows a user deputy only the queue, the history, and display settings", async () => {
    const { client, calls } = fakeApi();
    render(<App client={client} initialAdmin={signedIn([], ["user"])} />);
    expect(menus()).toEqual(["계정·그룹 결재", "그룹", "처리 이력"]);
    expect(screen.getByRole("heading", { name: "계정·그룹 결재" })).toBeTruthy();
    // The sidebar names the appointment the same way the account page does.
    expect(screen.getByTestId("rail-permissions").textContent).toBe("사용자 승인 대리자");

    openSettings();
    await screen.findByText("언어 설정");
    expect(screen.queryByText("대리 승인")).toBeNull();
    expect(screen.queryByText("데이터 보존")).toBeNull();
    const allowed = /^\/admin\/api\/(approvals\/|users\?status=PENDING)/;
    expect(calls.map((c) => c.url).filter((u) => !allowed.test(u))).toEqual([]);
  });

  it("lands a skill deputy on the skill queue", () => {
    const { client } = fakeApi({ summary: () => json({ pendingSkills: 2 }) });
    render(<App client={client} initialAdmin={signedIn([], ["skill"])} />);
    expect(menus()).toEqual(["스킬 결재", "그룹", "처리 이력"]);
    expect(screen.getByRole("heading", { name: "스킬 결재" })).toBeTruthy();
  });

  it("rebuilds the menu when an appointment lapses", async () => {
    let lapsed = false;
    const { client } = fakeApi({
      summary: () => json(lapsed ? { pendingSkills: 0 } : { pendingUsers: 0, pendingSkills: 0 }),
      me: () => json(signedIn([], ["skill"])),
    });
    render(<App client={client} initialAdmin={signedIn([], ["user", "skill"])} />);
    expect(menus()).toEqual(["계정·그룹 결재", "스킬 결재", "그룹", "처리 이력"]);

    lapsed = true;
    fireEvent.focus(window);
    await waitFor(() => expect(menus()).toEqual(["스킬 결재", "그룹", "처리 이력"]));
  });

  it("shows nothing of the previous sign-in to the next person", async () => {
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      if (init?.method === "PUT") return json({ code: "internal_error", message: "x" }, 500);
      if (url.includes("/auth/logout")) return new Response(null, { status: 204 });
      if (url.includes("/auth/login")) return json(signedIn([], ["user"]));
      if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
      if (url.includes("/admin/api/settings")) {
        return json({
          version: 1,
          signupEnabled: true,
          maxPendingSignups: 100,
          autoDeleteEnabled: true,
          userApprovalRetentionDays: 90,
          skillApprovalRetentionDays: 90,
          readNotificationRetentionDays: 30,
          unreadNotificationRetentionDays: 90,
        });
      }
      return json({ items: [] });
    });
    render(<App client={new AdminApiClient({ fetchImpl: withSession(fetchImpl) })} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openSettings("접근 정책");
    fireEvent.click(await screen.findByRole("switch", { name: "신규 가입 접수" }));
    await screen.findByRole("alert");

    // Signing out is on the console's rail, not in the settings.
    fireEvent.click(screen.getByRole("button", { name: "콘솔로 돌아가기" }));
    fireEvent.click(screen.getByRole("button", { name: "로그아웃" }));
    fireEvent.change(await screen.findByLabelText("아이디"), { target: { value: "me.user" } });
    fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: "DemoUserPass!2026" } });
    fireEvent.click(screen.getByRole("button", { name: "로그인" }));

    // The next person starts on their own first screen, with no leftover message or policy.
    expect(await screen.findByRole("heading", { name: "계정·그룹 결재" })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    openSettings();
    await screen.findByText("언어 설정");
    expect(screen.queryByText("데이터 보존")).toBeNull();
    expect(screen.queryByRole("switch", { name: "신규 가입 접수" })).toBeNull();
  });

  it("returns to sign-in once no permission is left", async () => {
    let gone = false;
    const { client } = fakeApi({
      summary: () => (gone ? json({ code: "forbidden", message: "x" }, 403) : json({ pendingUsers: 0 })),
    });
    render(<App client={client} initialAdmin={signedIn([], ["user"])} />);
    expect(menus()).toEqual(["계정·그룹 결재", "그룹", "처리 이력"]);

    gone = true;
    fireEvent.focus(window);
    expect(await screen.findByRole("button", { name: "로그인" })).toBeTruthy();
  });
});
