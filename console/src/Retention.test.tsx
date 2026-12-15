import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { wideningOf, widensDeletion } from "./lib/retention";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, delegations: [], csrfToken: "t" };
}


const SETTINGS = {
  version: 3,
  signupEnabled: true,
  maxPendingSignups: 100,
  autoDeleteEnabled: true,
  userApprovalRetentionDays: 90,
  skillApprovalRetentionDays: 90,
  readNotificationRetentionDays: 30,
  unreadNotificationRetentionDays: 90,
};

function decision(targetId: string, loginId: string) {
  return {
    id: `ush_${targetId}`,
    targetType: "user",
    targetId,
    targetDeleted: false,
    targetLoginId: loginId,
    action: "REJECTED",
    actorLoginId: "console.admin",
    createdAt: "2026-12-02T09:00:00Z",
  };
}

function flow(targetId: string, loginId: string, status: string) {
  return {
    targetType: "user",
    targetId,
    targetDeleted: false,
    name: loginId,
    user: { loginId, status },
    version: 4,
    entries: [{ id: `ush_${targetId}`, action: "REJECTED", createdAt: "2026-12-02T09:00:00Z" }],
  };
}

const TARGETS = [
  flow("usr_spam", "spam.user", "REJECTED"),
  flow("usr_real", "real.user", "ACTIVE"),
  flow("usr_wait", "wait.user", "PENDING"),
  flow("usr_admin", "console.admin", "ACTIVE"),
];

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(
  options: {
    deleteResponse?: () => Promise<Response>;
    saveResponse?: (body: { version: number }) => Promise<Response>;
  } = {}
) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url.includes("/admin/api/settings")) {
      if (method !== "PUT") return json(SETTINGS);
      return options.saveResponse?.(body) ?? json({ ...body, version: body.version + 1 });
    }
    if (url.includes("/auth/reauth")) return new Response(null, { status: 204 });
    if (method === "DELETE") {
      return options.deleteResponse?.() ?? new Response(null, { status: 204 });
    }
    const target = TARGETS.find((t) => url.endsWith(`/history/user/${t.targetId}`));
    if (target) return json(target);
    if (url.includes("/approvals/history")) {
      return json({ items: TARGETS.map((t) => decision(t.targetId, t.user.loginId)) });
    }
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
    return json({ items: [] });
  });
  const saves = () => calls.filter((c) => c.method === "PUT");
  return { calls, saves, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

describe("Server policy settings apply without a save button", () => {
  /** Opens one settings page from the settings menu; each page shows only its own fields. */
  async function openSettings(
    options: Parameters<typeof fakeApi>[0] = {},
    page: "접근 정책" | "데이터 보존" = "데이터 보존"
  ) {
    const api = fakeApi(options);
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
    fireEvent.click(within(menu).getByRole("button", { name: page }));
    await screen.findByRole("switch");
    // Changes apply at once without saying so on the page.
    expect(screen.queryByText("변경하면 바로 적용됩니다.")).toBeNull();
    // Fields of the other page are not on the screen.
    const field = (label: string) => screen.queryByLabelText(label) as HTMLInputElement;
    const days = field("사용자 결재 보존 기간");
    const skillDays = field("스킬 결재 보존 기간");
    const readDays = field("읽은 알림");
    const unreadDays = field("읽지 않은 알림");
    const toggle = screen.queryByRole("switch", { name: "자동 삭제" }) as HTMLElement;
    const signup = screen.queryByRole("switch", { name: "신규 가입 접수" }) as HTMLElement;
    if (page === "데이터 보존") {
      for (const f of [days, skillDays, readDays, unreadDays]) expect(f).not.toBeNull();
      expect(toggle).not.toBeNull();
      expect(signup).toBeNull();
    } else {
      expect(signup).not.toBeNull();
      for (const f of [days, skillDays, readDays, unreadDays]) expect(f).toBeNull();
      expect(toggle).toBeNull();
    }
    /** Real focus moves, flushed like any other user action. */
    const focus = (el: HTMLElement) => act(() => el.focus());
    const leave = (el: HTMLElement) => act(() => el.blur());
    /** Types a value and moves on, as finishing a field does. */
    const finish = (el: HTMLInputElement, value: string) => {
      focus(el);
      fireEvent.change(el, { target: { value } });
      leave(el);
    };
    return { ...api, days, skillDays, readDays, unreadDays, toggle, signup, focus, leave, finish };
  }

  it("groups approval records and always-applied notifications on the retention page", async () => {
    await openSettings();
    const approvals = screen.getByRole("region", { name: "결재 기록" });
    expect(within(approvals).getByRole("switch", { name: "자동 삭제" })).toBeTruthy();
    expect(within(approvals).getByLabelText("사용자 결재 보존 기간")).toBeTruthy();
    expect(within(approvals).getByLabelText("스킬 결재 보존 기간")).toBeTruthy();
    // Notifications sit apart, with no switch of their own.
    const notices = screen.getByRole("region", { name: "사용자 알림 (항상 적용)" });
    expect(within(notices).queryByRole("switch")).toBeNull();
    expect((within(notices).getByLabelText("읽은 알림") as HTMLInputElement).value).toBe("30");
    expect((within(notices).getByLabelText("읽지 않은 알림") as HTMLInputElement).value).toBe("90");
  });

  it("applies a switch at once and shows nothing about it, neither saving nor success", async () => {
    let resolve: (r: Response) => void = () => {};
    const { days, skillDays, readDays, toggle, saves } = await openSettings({
      saveResponse: () => new Promise<Response>((r) => (resolve = r)),
    });
    expect(screen.queryByRole("button", { name: "설정 저장" })).toBeNull();
    expect(toggle.getAttribute("aria-checked")).toBe("true");

    // Turning deletion off cannot delete anything, so it needs no confirmation.
    fireEvent.click(toggle);
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({
      autoDeleteEnabled: false,
      userApprovalRetentionDays: 90,
      skillApprovalRetentionDays: 90,
      version: 3,
    });
    // The approval periods are off with deletion, not locked by the save; notifications go on.
    expect(days.disabled).toBe(true);
    expect(skillDays.disabled).toBe(true);
    expect(days.value).toBe("90");
    expect(readDays.disabled).toBe(false);
    expect(screen.queryByText("저장 중...")).toBeNull();

    await act(async () => resolve(json({ ...SETTINGS, autoDeleteEnabled: false, version: 4 })));
    expect(screen.queryByText("저장 중...")).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("applies a number only once it is finished, and never an invalid or half-typed one", async () => {
    const { days, focus, leave, finish, saves } = await openSettings();
    focus(days);
    fireEvent.change(days, { target: { value: "9" } });
    expect(saves()).toHaveLength(0);
    expect(screen.queryByRole("dialog")).toBeNull();
    // Switching to another window blurs the field but leaves it focused.
    fireEvent.blur(days);
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.change(days, { target: { value: "90" } });
    leave(days);

    for (const invalid of ["", "0", "366", "3650", "1.5"]) {
      finish(days, invalid);
      expect(await screen.findByText(/보존 기간은 1부터 365까지/)).toBeTruthy();
      expect(days.value).toBe("90");
    }
    expect(saves()).toHaveLength(0);

    focus(days);
    fireEvent.change(days, { target: { value: "120" } });
    fireEvent.keyDown(days, { key: "Enter", isComposing: true });
    expect(saves()).toHaveLength(0);
    fireEvent.keyDown(days, { key: "Enter" });
    leave(days);
    await waitFor(() => expect(saves()).toHaveLength(1));
    // Only the field that changed differs from what the server holds.
    expect(saves()[0]?.body).toMatchObject({
      userApprovalRetentionDays: 120,
      skillApprovalRetentionDays: 90,
      readNotificationRetentionDays: 30,
      unreadNotificationRetentionDays: 90,
    });
  });

  it("applies each period on its own field", async () => {
    const { skillDays, readDays, unreadDays, finish, saves } = await openSettings();
    // Lengthening needs no confirmation.
    finish(skillDays, "120");
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({ skillApprovalRetentionDays: 120, userApprovalRetentionDays: 90 });
    finish(readDays, "45");
    await waitFor(() => expect(saves()).toHaveLength(2));
    expect(saves()[1]?.body).toMatchObject({ readNotificationRetentionDays: 45, skillApprovalRetentionDays: 120 });
    finish(unreadDays, "100");
    await waitFor(() => expect(saves()).toHaveLength(3));
    expect(saves()[2]?.body).toMatchObject({ unreadNotificationRetentionDays: 100, readNotificationRetentionDays: 45 });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("asks before widening deletion, and restores the value when cancelled", async () => {
    const { days, finish, saves } = await openSettings();
    finish(days, "30");
    let dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("30일");
    expect(dialog.textContent).toContain("가입 신청");
    expect(saves()).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));
    expect(days.value).toBe("90");
    expect(saves()).toHaveLength(0);

    finish(days, "30");
    dialog = screen.getByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "저장 확정" }));
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({ userApprovalRetentionDays: 30, version: 3 });

    // Lengthening relative to the newly confirmed value needs no confirmation.
    finish(days, "60");
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(saves()).toHaveLength(2));
    expect(saves()[1]?.body).toMatchObject({ userApprovalRetentionDays: 60, version: 4 });
  });

  it("names what each shortened period deletes", async () => {
    const { skillDays, readDays, unreadDays, finish, saves } = await openSettings();
    finish(skillDays, "10");
    let dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("10일이 지난 반려·취소된 스킬 요청");
    expect(dialog.textContent).not.toContain("가입 신청");
    fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));
    expect(skillDays.value).toBe("90");

    finish(readDays, "7");
    dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("읽은 지 7일이 지난 알림");
    fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));
    expect(readDays.value).toBe("30");

    finish(unreadDays, "14");
    dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("받은 지 14일이 지난 읽지 않은 알림");
    fireEvent.click(within(dialog).getByRole("button", { name: "저장 확정" }));
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({
      unreadNotificationRetentionDays: 14,
      readNotificationRetentionDays: 30,
    });
  });

  it("asks before turning deletion on, naming both approval periods", async () => {
    const { toggle, saves } = await openSettings();
    fireEvent.click(toggle);
    await waitFor(() => expect(saves()).toHaveLength(1));
    await waitFor(() => expect(toggle.getAttribute("aria-checked")).toBe("false"));
    fireEvent.click(toggle);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("자동 삭제를 켜면");
    expect(dialog.textContent).toContain("사용자 결재는 90일, 스킬 결재는 90일");
    expect(saves()).toHaveLength(1);
    fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));
    expect(toggle.getAttribute("aria-checked")).toBe("false");
  });

  it("sends quick changes one after another, each on the version just returned", async () => {
    const waiting: (() => void)[] = [];
    const { signup, saves } = await openSettings(
      {
        saveResponse: (body) =>
          new Promise<Response>((r) =>
            waiting.push(() => r(json({ ...body, version: body.version + 1 })))
          ),
      },
      "접근 정책"
    );
    // Two quick changes: the second waits for the first and is sent on the version it returned.
    fireEvent.click(signup);
    fireEvent.click(signup);
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({ signupEnabled: false });
    waiting[0]!();
    await waitFor(() => expect(saves()).toHaveLength(2));
    expect(saves()[1]?.body).toMatchObject({ version: 4, signupEnabled: true });
    await act(async () => waiting[1]!());
  });

  it("shows the server values again when a change is refused, and drops the queued ones", async () => {
    const { signup, saves } = await openSettings(
      { saveResponse: async () => json({ code: "version_conflict", message: "x" }, 409) },
      "접근 정책"
    );
    fireEvent.click(signup);
    fireEvent.click(signup);
    const alert = await screen.findByRole("alert");
    expect([...alert.querySelectorAll("p")].map((p) => p.textContent)).toEqual([
      "신규 가입 접수 설정을 바꾸지 못했습니다.",
      "다른 곳에서 먼저 변경되어 처리하지 않았습니다.",
      "다시 불러온 내용을 확인해 주세요.",
      "이어서 바꾼 설정 1건도 보내지 않았습니다.",
    ]);
    await waitFor(() => expect(signup.getAttribute("aria-checked")).toBe("true"));
    expect(saves()).toHaveLength(1);
  });

  it("treats enabling and shortening as widening deletion", () => {
    const on = {
      autoDeleteEnabled: true,
      userApprovalRetentionDays: 90,
      skillApprovalRetentionDays: 90,
      readNotificationRetentionDays: 30,
      unreadNotificationRetentionDays: 90,
    };
    const off = { ...on, autoDeleteEnabled: false };
    expect(widensDeletion(off, on)).toBe(true);
    expect(widensDeletion(on, { ...on, userApprovalRetentionDays: 89 })).toBe(true);
    expect(widensDeletion(on, { ...on, skillApprovalRetentionDays: 89 })).toBe(true);
    expect(widensDeletion(on, { ...on, userApprovalRetentionDays: 91 })).toBe(false);
    expect(widensDeletion(on, off)).toBe(false);
    expect(widensDeletion(on, on)).toBe(false);
    // Notifications are deleted whatever the switch says, so shortening them always counts.
    expect(widensDeletion(on, { ...on, readNotificationRetentionDays: 29 })).toBe(true);
    expect(widensDeletion(off, { ...off, unreadNotificationRetentionDays: 89 })).toBe(true);
    expect(widensDeletion(on, { ...on, readNotificationRetentionDays: 31 })).toBe(false);
    // With deletion off, a shorter approval period deletes nothing.
    expect(widensDeletion(off, { ...off, userApprovalRetentionDays: 10 })).toBe(false);
    expect(wideningOf(on, { ...on, skillApprovalRetentionDays: 10 })).toEqual({ skillDays: 10 });
    expect(wideningOf(off, { ...on, userApprovalRetentionDays: 20 })).toEqual({
      enabled: { userDays: 20, skillDays: 90 },
    });
  });
});

describe("Decision history deletion", () => {
  async function select(loginId: string, api = fakeApi(), roles: ApiAdminRole[] = ["SYSTEM_ADMIN"]) {
    render(<App client={api.client} initialAdmin={adminWith(...roles)} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    fireEvent.click((await screen.findAllByText(loginId, { selector: "td span" }))[0]!);
    await screen.findByRole("region", { name: "선택한 처리" });
    return api;
  }

  const deleteButton = () =>
    screen.queryByRole("button", { name: "처리 이력 삭제" }) as HTMLButtonElement | null;

  it("is offered to system administrators only", async () => {
    await select("spam.user", fakeApi(), ["USER_ADMIN"]);
    expect(deleteButton()).toBeNull();
  });

  it("is blocked for pending requests and one's own account", async () => {
    await select("wait.user");
    expect(deleteButton()?.disabled).toBe(true);
    expect(screen.getByText(/먼저 승인하거나 반려하세요/)).toBeTruthy();

    fireEvent.click(screen.getAllByText("console.admin", { selector: "td:nth-child(3) span" })[0]!);
    expect(await screen.findByText("자기 계정의 처리 이력은 삭제할 수 없습니다.")).toBeTruthy();
    expect(deleteButton()?.disabled).toBe(true);
  });

  it("states what is removed and closes only after the server confirms", async () => {
    let finish: (response: Response) => void = () => {};
    const api = await select(
      "spam.user",
      fakeApi({ deleteResponse: () => new Promise<Response>((r) => (finish = r)) })
    );
    fireEvent.click(deleteButton()!);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("가입 신청 정보와 처리 이력을 모두 삭제합니다");
    // The flow is not on this screen any more, so the dialog says how much goes.
    expect(dialog.textContent).toMatch(/처리 이력 \d+건이 함께 삭제됩니다/);
    const confirm = within(dialog).getByRole("button", { name: "삭제 확정" }) as HTMLButtonElement;
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "스팸" } });
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("관리자 비밀번호 재확인 (필수)"), {
      target: { value: "pw" },
    });
    fireEvent.click(confirm);

    await waitFor(() => expect(api.calls.some((c) => c.method === "DELETE")).toBe(true));
    expect(screen.getByRole("dialog")).toBeTruthy();
    finish(new Response(null, { status: 204 }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();

    const mutations = api.calls.filter((c) => c.method !== "GET");
    expect(mutations.map((c) => c.method)).toEqual(["POST", "DELETE"]);
    expect(mutations[1]?.url).toBe("/admin/api/approvals/history/user/usr_spam");
    expect(mutations[1]?.body).toEqual({ version: 4, reason: "스팸" });
  });

  it("keeps the account in the wording for approved users and reloads on conflict", async () => {
    const api = await select(
      "real.user",
      fakeApi({
        deleteResponse: async () => json({ code: "version_conflict", message: "changed" }, 409),
      })
    );
    fireEvent.click(deleteButton()!);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("계정은 그대로 유지됩니다");
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "정리" } });
    fireEvent.change(within(dialog).getByLabelText("관리자 비밀번호 재확인 (필수)"), {
      target: { value: "pw" },
    });
    const listCalls = () => api.calls.filter((c) => /approvals\/history(\?|$)/.test(c.url) && c.method === "GET").length;
    const before = listCalls();
    fireEvent.click(within(dialog).getByRole("button", { name: "삭제 확정" }));

    expect(await screen.findByText(/다른 곳에서 먼저 변경되어/)).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(listCalls()).toBeGreaterThan(before));
    expect(screen.getByText("real.user의 처리 이력을 삭제하지 못했습니다.")).toBeTruthy();
  });
});
