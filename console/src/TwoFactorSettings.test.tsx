// 설정 > 인증 and the device reset in the user detail (issue #94, ADR-0049; TEST-2FA-012).
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function signedIn(roles: ApiAdminRole[]): AdminMeResponse {
  return {
    id: "usr_admin",
    loginId: "console.admin",
    name: "Console Admin",
    roles,
    delegations: [],
    csrfToken: "t",
  };
}

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeServer(
  options: { enabled?: boolean; reauthNeeded?: boolean; deviceRequired?: boolean } = {}
) {
  const calls: Call[] = [];
  let version = 1;
  let enabled = options.enabled ?? true;
  let deviceRequired = options.deviceRequired ?? true;
  let reauthNeeded = options.reauthNeeded ?? false;
  const settings = () => ({
    version,
    methods: [{ method: "app", enabled, available: true, registeredDevices: 12 }],
    device: { required: deviceRequired, registeredAccounts: 12, unregisteredAccounts: 3 },
  });
  const fetchImpl = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url === "/admin/api/settings/two-factor") {
      if (method === "PUT") {
        if (reauthNeeded) {
          return json({ code: "reauth_required", message: "Recent re-authentication required" }, 403);
        }
        enabled = body.methods[0].enabled;
        if (body.deviceRequired !== undefined) deviceRequired = body.deviceRequired;
        version += 1;
      }
      return json(settings());
    }
    if (url === "/admin/api/auth/reauth") {
      reauthNeeded = false;
      return new Response(null, { status: 204 });
    }
    if (url === "/admin/api/auth/session") return json({ idleMinutes: 30, remainingSeconds: 1800 });
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingSkills: 0, pendingSkillDeletions: 0 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return { client, calls };
}

function openTwoFactor() {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
  fireEvent.click(within(nav).getByRole("button", { name: "인증" }));
}

function typePassword(dialog: HTMLElement) {
  const password = dialog.querySelector('input[type="password"]') as HTMLInputElement;
  fireEvent.focus(password);
  fireEvent.change(password, { target: { value: "CorpRootKey!2026" } });
}

describe("설정 > 인증", () => {
  it("is in the system administrator's settings only", async () => {
    const admin = fakeServer();
    render(<App client={admin.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    expect(
      within(screen.getByRole("navigation", { name: "설정 메뉴" })).getByRole("button", {
        name: "인증",
      })
    ).toBeTruthy();
    cleanup();

    for (const role of ["USER_ADMIN", "SKILL_ADMIN", "AUDITOR"] as const) {
      const other = fakeServer();
      render(<App client={other.client} initialAdmin={signedIn([role])} />);
      fireEvent.click(screen.getByRole("button", { name: "설정" }));
      const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
      expect(within(nav).queryByRole("button", { name: "인증" })).toBeNull();
      cleanup();
    }
  });

  it("shows the app method with its explanation under the name", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();

    expect(await screen.findByRole("heading", { name: "인증" })).toBeTruthy();
    const page = await screen.findByTestId("two-factor-settings");
    expect(within(page).getByText("앱 숫자 매칭")).toBeTruthy();
    // The explanation sits under the name; there is no separate explanation button.
    expect(within(page).getByText(/웹에 보이는 4자리 숫자/)).toBeTruthy();
    expect(within(page).queryByRole("button", { name: /설명/ })).toBeNull();
    expect(
      within(page).getByRole("switch", { name: "앱 숫자 매칭" }).getAttribute("aria-checked")
    ).toBe("true");
    // No text message or email row yet (issue #93).
    expect(within(page).queryByText(/문자|이메일|SMS/i)).toBeNull();
  });

  it("turns off only after a reason and the password, and shows what the server confirmed", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    const toggle = await within(await screen.findByTestId("two-factor-settings")).findByRole(
      "switch",
      { name: "앱 숫자 매칭" }
    );

    fireEvent.click(toggle);
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/등록된 기기는 그대로 남아/)).toBeTruthy();
    // Nothing was sent, and the switch did not move.
    expect(api.calls.some((c) => c.method === "PUT")).toBe(false);
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    // Both the reason and the password are needed.
    const confirm = within(dialog).getByRole("button", { name: "끄기" });
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "클라이언트 준비 전" } });
    typePassword(dialog);
    fireEvent.click(confirm);

    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "PUT")?.body).toEqual({
        version: 1,
        methods: [{ method: "app", enabled: false }],
        reason: "클라이언트 준비 전",
      })
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("switch", { name: "앱 숫자 매칭" }).getAttribute("aria-checked")).toBe(
      "false"
    );
  });

  it("turns on at once, asking for the password only when the server wants it", async () => {
    const api = fakeServer({ enabled: false });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    const toggle = await within(await screen.findByTestId("two-factor-settings")).findByRole(
      "switch",
      { name: "앱 숫자 매칭" }
    );
    fireEvent.click(toggle);

    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "앱 숫자 매칭" }).getAttribute("aria-checked")).toBe(
        "true"
      )
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(api.calls.find((c) => c.method === "PUT")?.body).toEqual({
      version: 1,
      methods: [{ method: "app", enabled: true }],
    });
  });

  it("asks for the password when turning on needs a recent sign-in check", async () => {
    const api = fakeServer({ enabled: false, reauthNeeded: true });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    fireEvent.click(
      await within(await screen.findByTestId("two-factor-settings")).findByRole("switch", {
        name: "앱 숫자 매칭",
      })
    );

    const dialog = await screen.findByRole("dialog");
    // The switch has not moved while the server has not agreed.
    const appSwitch = () => screen.getByRole("switch", { name: "앱 숫자 매칭" });
    expect(appSwitch().getAttribute("aria-checked")).toBe("false");
    typePassword(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "켜기" }));
    await waitFor(() => expect(appSwitch().getAttribute("aria-checked")).toBe("true"));
    expect(api.calls.some((c) => c.url === "/admin/api/auth/reauth")).toBe(true);
  });
});

describe("설정 > 인증 > 기기 등록 필수", () => {
  const deviceSwitch = () => screen.getByRole("switch", { name: "기기 등록 필수" });

  it("shows the device requirement on, with how many accounts have a device", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    const page = await screen.findByTestId("two-factor-settings");
    expect(within(page).getByRole("heading", { name: "기기" })).toBeTruthy();
    expect(within(page).getByRole("heading", { name: "인증 방법" })).toBeTruthy();
    expect(within(page).getByText(/등록 12명 \/ 미등록 3명/)).toBeTruthy();
    expect(deviceSwitch().getAttribute("aria-checked")).toBe("true");
    // Nothing to warn about while it is on.
    expect(within(page).queryByTestId("device-required-off-note")).toBeNull();
  });

  it("turns off only after a reason and the password, and keeps saying it is off", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    await screen.findByTestId("two-factor-settings");
    fireEvent.click(deviceSwitch());

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/비밀번호만으로 어느 PC에서나 로그인/)).toBeTruthy();
    expect(api.calls.some((c) => c.method === "PUT")).toBe(false);
    expect(deviceSwitch().getAttribute("aria-checked")).toBe("true");
    const confirm = within(dialog).getByRole("button", { name: "끄기" });
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "클라이언트 배포 전" } });
    typePassword(dialog);
    fireEvent.click(confirm);

    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "PUT")?.body).toEqual({
        version: 1,
        methods: [{ method: "app", enabled: true }],
        deviceRequired: false,
        reason: "클라이언트 배포 전",
      })
    );
    await waitFor(() => expect(deviceSwitch().getAttribute("aria-checked")).toBe("false"));
    // The standing note stays while it is off.
    expect((await screen.findByTestId("device-required-off-note")).textContent).toContain(
      "비밀번호만으로 어느 PC에서나 로그인"
    );
  });

  it("turns on after a confirmation that names the accounts without a device, with no reason", async () => {
    const api = fakeServer({ deviceRequired: false });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openTwoFactor();
    await screen.findByTestId("two-factor-settings");
    fireEvent.click(deviceSwitch());

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/기기를 등록하지 않은 3개 계정/)).toBeTruthy();
    // No reason box: only the password.
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    expect(api.calls.some((c) => c.method === "PUT")).toBe(false);
    typePassword(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "켜기" }));

    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "PUT")?.body).toEqual({
        version: 1,
        methods: [{ method: "app", enabled: true }],
        deviceRequired: true,
      })
    );
    await waitFor(() => expect(deviceSwitch().getAttribute("aria-checked")).toBe("true"));
    expect(screen.queryByTestId("device-required-off-note")).toBeNull();
  });
});

describe("2차 인증 기기 in the user detail", () => {
  function openUser(device: Record<string, unknown> | undefined) {
    const writes: { url: string; body: Record<string, unknown> }[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      if (init?.method && init.method !== "GET") {
        writes.push({ url, body: JSON.parse(String(init.body ?? "{}")) });
        return new Response(null, { status: url.endsWith("/auth/reauth") ? 204 : 200 });
      }
      const item = {
        id: "usr_a",
        loginId: "alice.kim",
        name: "alice.kim",
        department: "Engineering",
        status: "ACTIVE",
        version: 4,
        locked: false,
        skillAccess: true,
        roles: [],
        createdAt: "2026-12-01T00:00:00Z",
      };
      if (url === "/admin/api/users/usr_a") {
        return json({ ...item, purpose: "x", activeSessions: [], twoFactorDevice: device });
      }
      if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
      if (url.startsWith("/admin/api/users")) return json({ items: [item] });
      return json({ items: [] });
    });
    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    client.setCsrfToken("t");
    render(<App client={client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));
    return writes;
  }

  async function choose() {
    fireEvent.click(await screen.findByText("alice.kim", { selector: "td span" }));
    await screen.findByRole("heading", { name: "alice.kim", level: 2 });
  }

  it("shows the device as plain text and resets it only with a reason and the password", async () => {
    const writes = openUser({
      name: "<b>Alice 노트북</b>",
      registeredAt: "2026-12-10T01:00:00Z",
      lockedUntil: "2026-12-18T02:00:00Z",
    });
    await choose();

    const row = screen.getByTestId("user-two-factor-device");
    expect(row.textContent).toContain("<b>Alice 노트북</b>");
    expect(row.querySelector("b")).toBeNull();
    expect(row.textContent).toContain("승인 잠금 중");

    fireEvent.click(screen.getByRole("button", { name: "2차 인증 기기 초기화" }));
    const dialog = await screen.findByRole("dialog");
    expect(writes).toHaveLength(0);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "기기 분실" } });
    typePassword(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "초기화" }));

    await waitFor(() =>
      expect(writes.find((w) => w.url.endsWith("/two-factor/reset"))?.body).toEqual({
        reason: "기기 분실",
      })
    );
    expect(writes.some((w) => w.url === "/admin/api/auth/reauth")).toBe(true);
  });

  it("offers no reset when no device is registered", async () => {
    openUser(undefined);
    await choose();
    expect(screen.getByTestId("user-two-factor-device").textContent).toBe("등록 안 됨");
    expect(screen.queryByRole("button", { name: "2차 인증 기기 초기화" })).toBeNull();
  });
});
