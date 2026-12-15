import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  vi.unstubAllGlobals();
});

const me = (extra: Partial<AdminMeResponse> = {}): AdminMeResponse => ({
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
  avatar: "face-04",
  ...extra,
});

function fakeServer(admin: AdminMeResponse) {
  const calls: { method: string; url: string }[] = [];
  let signedOut = false;
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url });
    if (url === "/admin/api/auth/logout") {
      signedOut = true;
      return new Response(null, { status: 204 });
    }
    if (signedOut && url.startsWith("/admin/api/")) {
      return json({ code: "unauthorized", message: "Sign in" }, 401);
    }
    if (url === "/admin/api/auth/me") return json(admin);
    if (url === "/admin/api/auth/account") {
      return json({
        id: admin.id,
        loginId: admin.loginId,
        name: admin.name,
        avatar: admin.avatar ?? "initial",
        groups: [],
      });
    }
    if (url === "/admin/api/auth/avatar" && method === "PUT") {
      return json({ avatar: "face-09" });
    }
    if (url.startsWith("/admin/api/auth/activity")) return json({ items: [] });
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({
        pendingUsers: 0,
        pendingSkills: 0,
        pendingSkillDeletions: 0,
      });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return { client, calls };
}

describe("Sidebar footer", () => {
  it("shows the avatar beside name and role, a logout icon, and a rule over the settings and info icons", async () => {
    const admin = me();
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);

    const footer = screen.getByTestId("rail-footer");
    // No rule over the footer any more; one rule sits over the icon row instead.
    expect(footer.className).not.toContain("border-t");
    const profile = within(footer).getByTestId("rail-profile");
    expect(
      profile
        .querySelector('[data-testid="avatar"]')!
        .getAttribute("data-avatar"),
    ).toBe("face-04");
    // Name and login ID on one line, then what the account was granted.
    expect(profile.textContent).toContain("Console Admin(console.admin)");
    // The login ID has the name's font and weight (semibold); only its colour is muted.
    const idSpan = within(profile).getByText("(console.admin)");
    expect(idSpan.className).not.toMatch(/font-(normal|mono|medium|light)/);
    expect(idSpan.className).toContain("--text-muted");
    expect(idSpan.parentElement!.className).toContain("font-semibold");
    expect(within(profile).getByTestId("rail-permissions").textContent).toBe(
      "시스템 관리자",
    );

    // Logout is an icon at the card's right end; the old text button is gone.
    const logout = within(footer).getByRole("button", { name: "로그아웃" });
    expect(logout.textContent).toBe("");
    expect(logout.getAttribute("title")).toBe("로그아웃");
    expect(profile.parentElement!.lastElementChild).toBe(logout);
    expect(within(footer).queryByText("로그아웃")).toBeNull();

    // The icon row under the rule: settings, then information (not working yet).
    const settings = within(footer).getByRole("button", { name: "설정" });
    const info = within(footer).getByRole("button", { name: "정보" });
    expect((info as HTMLButtonElement).disabled).toBe(true);
    expect(info.getAttribute("title")).toBe("정보 (추후 제공)");
    const row = settings.parentElement!;
    expect(row.contains(info)).toBe(true);
    expect(row.className).toContain("border-t");
    expect(row.className).toContain("border-[var(--border-default)]");
    // Settings at the left end, information at the right end.
    expect(row.className).toContain("justify-between");
    expect([...row.children]).toEqual([settings, info]);
  });

  it("opens the settings from the gear, and the account page from the profile", async () => {
    const admin = me();
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);

    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    expect(
      await screen.findByRole("heading", { name: "콘솔 표시", level: 1 }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "콘솔로 돌아가기" }));

    fireEvent.click(screen.getByTestId("rail-profile"));
    expect(
      await screen.findByRole("heading", { name: "계정", level: 1 }),
    ).toBeTruthy();
    expect(
      within(screen.getByRole("navigation", { name: "설정 메뉴" }))
        .getByRole("button", { name: "계정" })
        .getAttribute("aria-current"),
    ).toBe("page");
  });

  it("signs out from the icon, and says so when the server does not end the session", async () => {
    const admin = me();
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);
    fireEvent.click(
      within(screen.getByTestId("rail-footer")).getByRole("button", {
        name: "로그아웃",
      }),
    );
    expect(await screen.findByRole("button", { name: "로그인" })).toBeTruthy();
    expect(
      api.calls.filter((c) => c.url === "/admin/api/auth/logout"),
    ).toHaveLength(1);

    cleanup();
    const failing = new AdminApiClient({
      fetchImpl: withSession(
        vi.fn<typeof fetch>(async (input) => {
          const url = String(input);
          if (url === "/admin/api/auth/logout")
            return json({ code: "internal_error", message: "x" }, 500);
          if (url === "/admin/api/auth/me") return json(admin);
          return json({
            items: [],
            pendingUsers: 0,
            pendingSkills: 0,
            pendingSkillDeletions: 0,
          });
        }),
      ),
    });
    failing.setCsrfToken("t");
    render(<App client={failing} initialAdmin={admin} />);
    fireEvent.click(
      within(screen.getByTestId("rail-footer")).getByRole("button", {
        name: "로그아웃",
      }),
    );
    expect(await screen.findByText("로그아웃하지 못했습니다.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
  });

  it("draws the initial for an account that never picked an avatar, and follows a change at once", async () => {
    const admin = me({ avatar: undefined });
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);
    const avatarOf = () =>
      within(screen.getByTestId("rail-profile"))
        .getByTestId("avatar")
        .getAttribute("data-avatar");
    expect(avatarOf()).toBe("initial");

    fireEvent.click(screen.getByTestId("rail-profile"));
    fireEvent.click(await screen.findByRole("button", { name: "아바타 변경" }));
    fireEvent.click(screen.getByRole("radio", { name: "얼굴 9" }));
    fireEvent.click(screen.getByRole("button", { name: "저장" }));
    // The sidebar is behind the settings; it already holds the new one when they close.
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "콘솔로 돌아가기" }));
    expect(avatarOf()).toBe("face-09");
  });

  it("shows the whole footer in the rail that floats open from the strip on a narrow window", async () => {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: true,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      dispatchEvent: () => false,
    }));
    const admin = me();
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);
    // The strip holds only the way to open the rail: no footer yet.
    expect(screen.queryByTestId("rail-footer")).toBeNull();
    fireEvent.focus(screen.getByRole("button", { name: "사이드바 열기" }));
    const footer = await screen.findByTestId("rail-footer");
    const profile = within(footer).getByTestId("rail-profile");
    expect(profile.textContent).toContain("Console Admin(console.admin)");
    expect(within(footer).getByRole("button", { name: "로그아웃" })).toBeTruthy();
    expect(within(footer).getByRole("button", { name: "설정" })).toBeTruthy();
    expect(within(footer).getByRole("button", { name: "정보" })).toBeTruthy();
    fireEvent.click(profile);
    expect(
      await screen.findByRole("heading", { name: "계정", level: 1 }),
    ).toBeTruthy();
  });

  it("shows the first permission and how many more, with the whole list as its tooltip", () => {
    const admin = me({
      roles: ["SYSTEM_ADMIN", "AUDITOR", "SKILL_ADMIN"],
      delegations: ["user", "skill"],
    });
    const api = fakeServer(admin);
    render(<App client={api.client} initialAdmin={admin} />);
    const permissions = screen.getByTestId("rail-permissions");
    const full =
      "시스템 관리자, 감사자, 스킬 관리자, 사용자 승인 대리자, 스킬 승인 대리자";
    // The first permission and how many more; the whole list is the tooltip.
    expect(permissions.textContent).toBe("시스템 관리자 외 4");
    expect(permissions.getAttribute("title")).toBe(full);
    // Always one line, so the card never grows taller.
    expect(permissions.className).toContain("truncate");

    cleanup();
    // A deputy with no admin role shows the appointment, nothing more.
    const deputy = me({ roles: [], delegations: ["skill"] });
    render(<App client={fakeServer(deputy).client} initialAdmin={deputy} />);
    expect(screen.getByTestId("rail-permissions").textContent).toBe(
      "스킬 승인 대리자",
    );
    expect(screen.getByTestId("rail-permissions").getAttribute("title")).toBe(
      "스킬 승인 대리자",
    );

    // Two permissions already read as the first and one more.
    cleanup();
    const two = me({ roles: ["AUDITOR"], delegations: ["user"] });
    render(<App client={fakeServer(two).client} initialAdmin={two} />);
    expect(screen.getByTestId("rail-permissions").textContent).toBe(
      "감사자 외 1",
    );
  });
});
