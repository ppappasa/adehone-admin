import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { widensDeletion } from "./lib/retention";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, csrfToken: "t" };
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

const SETTINGS = {
  version: 3,
  leaseTtlHours: 24,
  signupEnabled: true,
  maxPendingSignups: 100,
  termsVersion: "v1",
  termsText: "terms",
  autoDeleteEnabled: true,
  retentionDays: 90,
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

function fakeApi(options: { deleteResponse?: () => Promise<Response> } = {}) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url.includes("/admin/api/settings")) {
      return json(method === "PUT" ? { ...body, version: body.version + 1 } : SETTINGS);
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
  return { calls, saves, client: new AdminApiClient({ fetchImpl }) };
}

describe("Data retention settings", () => {
  async function openSettings() {
    const api = fakeApi();
    render(<App client={api.client} initialAdmin={adminWith("SYSTEM_ADMIN")} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const days = (await screen.findByLabelText("보존 기간 (일)")) as HTMLInputElement;
    const toggle = screen.getByRole("switch", { name: "자동 삭제" });
    const save = () => screen.getByRole("button", { name: "설정 저장" }) as HTMLButtonElement;
    return { ...api, days, toggle, save };
  }

  it("shows the server values and keeps the period while deletion is off", async () => {
    const { days, toggle, save, saves } = await openSettings();
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    expect(days.value).toBe("90");

    fireEvent.click(toggle);
    expect(days.disabled).toBe(true);
    expect(days.value).toBe("90");

    // Turning deletion off cannot delete anything, so it saves without a second confirmation.
    fireEvent.click(save());
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({ autoDeleteEnabled: false, retentionDays: 90 });
  });

  it("asks for confirmation before a shorter period is saved, and blocks invalid input", async () => {
    const { days, save, saves } = await openSettings();
    for (const invalid of ["", "0", "3651", "1.5"]) {
      fireEvent.change(days, { target: { value: invalid } });
      expect(save().disabled).toBe(true);
    }

    fireEvent.change(days, { target: { value: "30" } });
    fireEvent.click(save());
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("30일");
    expect(saves()).toHaveLength(0);

    fireEvent.click(within(dialog).getByRole("button", { name: "저장 확정" }));
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(saves()[0]?.body).toMatchObject({ retentionDays: 30, version: 3 });

    // Lengthening relative to the newly confirmed value needs no confirmation.
    await screen.findByText("설정을 저장했습니다.");
    fireEvent.change(days, { target: { value: "60" } });
    fireEvent.click(save());
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(saves()).toHaveLength(2));
  });

  it("treats enabling and shortening as widening deletion", () => {
    const on = { autoDeleteEnabled: true, retentionDays: 90 };
    const off = { autoDeleteEnabled: false, retentionDays: 90 };
    expect(widensDeletion(off, on)).toBe(true);
    expect(widensDeletion(on, { ...on, retentionDays: 89 })).toBe(true);
    expect(widensDeletion(on, { ...on, retentionDays: 91 })).toBe(false);
    expect(widensDeletion(on, off)).toBe(false);
    expect(widensDeletion(on, on)).toBe(false);
  });
});

describe("Decision history deletion", () => {
  async function select(loginId: string, api = fakeApi(), roles: ApiAdminRole[] = ["SYSTEM_ADMIN"]) {
    render(<App client={api.client} initialAdmin={adminWith(...roles)} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    fireEvent.click((await screen.findAllByText(loginId, { selector: "td span" }))[0]!);
    await screen.findByText("처리 흐름");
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

  it("states what is removed and claims success only after the server confirms", async () => {
    let finish: (response: Response) => void = () => {};
    const api = await select(
      "spam.user",
      fakeApi({ deleteResponse: () => new Promise<Response>((r) => (finish = r)) })
    );
    fireEvent.click(deleteButton()!);
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("가입 신청 정보와 처리 이력을 모두 삭제합니다");
    const confirm = within(dialog).getByRole("button", { name: "삭제 확정" }) as HTMLButtonElement;
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "스팸" } });
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("관리자 비밀번호 재확인 (필수)"), {
      target: { value: "pw" },
    });
    fireEvent.click(confirm);

    await waitFor(() => expect(api.calls.some((c) => c.method === "DELETE")).toBe(true));
    expect(screen.queryByText(/삭제를 완료했습니다/)).toBeNull();
    finish(new Response(null, { status: 204 }));
    expect(await screen.findByText("spam.user의 처리 이력 삭제를 완료했습니다.")).toBeTruthy();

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
    expect(screen.queryByText(/삭제를 완료했습니다/)).toBeNull();
  });
});
