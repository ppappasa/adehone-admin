import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { EXTEND_INTERVAL_MS, MAX_WAIT_MS } from "./lib/idle-sign-out";
import { json } from "./testing/json";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  window.localStorage.clear();
});

function signedIn(
  roles: ApiAdminRole[],
  delegations: AdminMeResponse["delegations"] = []
): AdminMeResponse {
  return {
    id: "usr_admin",
    loginId: "console.admin",
    name: "Console Admin",
    roles,
    delegations,
    csrfToken: "t",
  };
}

interface Call {
  method: string;
  url: string;
  body?: Record<string, unknown>;
}

/**
 * A fake server holding one session that ends `idle` minutes after its last use. `end` ends it at
 * once, as an administrator could; `useElsewhere` uses it from another tab.
 */
function fakeServer(
  options: { idle?: number; refuseChange?: boolean; me?: AdminMeResponse } = {}
) {
  let idle = options.idle ?? 30;
  let expiresAt = Date.now() + idle * 60_000;
  let ended = false;
  const calls: Call[] = [];
  const left = () => Math.ceil((expiresAt - Date.now()) / 1000);
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url === "/admin/api/auth/me") return json(options.me ?? signedIn(["SYSTEM_ADMIN"]));
    if (url.startsWith("/admin/api/auth/")) {
      if (ended || left() <= 0) {
        return json({ code: "unauthorized", message: "Admin session has expired" }, 401);
      }
      if (url === "/admin/api/auth/idle-timeout") {
        if (options.refuseChange) {
          return json({ code: "validation_error", message: "idleMinutes must be one of" }, 400);
        }
        idle = body.idleMinutes;
        expiresAt = Date.now() + idle * 60_000;
      }
      if (url === "/admin/api/auth/session/extend") expiresAt = Date.now() + idle * 60_000;
      return json({ idleMinutes: idle, remainingSeconds: left() });
    }
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingSkills: 0, pendingSkillDeletions: 0 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl });
  client.setCsrfToken("t");
  const sessionCalls = () =>
    calls.filter((c) => c.url.startsWith("/admin/api/auth/")).map((c) => `${c.method} ${c.url}`);
  return {
    client,
    calls,
    sessionCalls,
    end: () => {
      ended = true;
    },
    useElsewhere: () => {
      expiresAt = Date.now() + idle * 60_000;
    },
  };
}

const advance = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });

/** Names no time, so the next person at the login screen does not learn the setting. */
const NOTICE = "세션 만료 시간이 초과되었습니다.";

function openSessionSettings() {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  fireEvent.click(
    within(screen.getByRole("navigation", { name: "설정 메뉴" })).getByRole("button", {
      name: "로그인 세션",
    })
  );
}

describe("Session timeout setting", () => {
  it("lets the account choose its own timeout from the presets in the language setting's menu", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    openSessionSettings();
    expect(await screen.findByRole("heading", { name: "로그인 세션", level: 1 })).toBeTruthy();

    const button = await screen.findByRole("button", { name: "세션 만료 시간: 30분" });
    expect(button.closest("div.flex")?.textContent).toContain(
      "클릭·입력·스크롤·마우스 이동이 없는 상태로 이 시간이 지나면 로그아웃됩니다. (기본값: 30분)"
    );
    // Beside the long description the value must stay on one line (`6시` / `간` was seen).
    expect(button.className).toContain("whitespace-nowrap");
    expect(button.className).toContain("shrink-0");
    fireEvent.click(button);
    const menu = screen.getByRole("menu", { name: "세션 만료 시간" });
    // No "no limit" choice (ADR-0023).
    expect(within(menu).getAllByRole("menuitemradio").map((o) => o.textContent)).toEqual([
      "15분",
      "30분",
      "1시간",
      "3시간",
      "6시간",
    ]);
    fireEvent.click(within(menu).getByRole("menuitemradio", { name: "6시간" }));

    expect(await screen.findByRole("button", { name: "세션 만료 시간: 6시간" })).toBeTruthy();
    expect(api.calls.filter((c) => c.method === "PUT")).toEqual([
      { method: "PUT", url: "/admin/api/auth/idle-timeout", body: { idleMinutes: 360 } },
    ]);
    // It is not a server setting.
    expect(api.calls.some((c) => c.url === "/admin/api/settings")).toBe(false);
  });

  it("is offered to every console account, deputies included", async () => {
    const cases: [AdminMeResponse, string[]][] = [
      [signedIn(["AUDITOR"]), ["계정", "콘솔 표시", "로그인 세션", "서버 정보"]],
      [signedIn(["SKILL_ADMIN"]), ["계정", "콘솔 표시", "로그인 세션", "필터 규칙"]],
      [signedIn([], ["user"]), ["계정", "콘솔 표시", "로그인 세션"]],
      [
        signedIn(["SYSTEM_ADMIN"]),
        [
          "계정",
          "콘솔 표시",
          "로그인 세션",
          "접근 정책",
          "인증",
          "연동",
          "계정 비활성화",
          "약관 관리",
          "데이터 보존",
          "대리 승인",
          "필터 규칙",
          "서버 정보",
        ],
      ],
    ];
    for (const [admin, menus] of cases) {
      const api = fakeServer({ me: admin });
      render(<App client={api.client} initialAdmin={admin} />);
      fireEvent.click(screen.getByRole("button", { name: "설정" }));
      const nav = await screen.findByRole("navigation", { name: "설정 메뉴" });
      expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual(menus);
      cleanup();
    }
  });

  it("reports a refused change and keeps the value the server holds", async () => {
    const api = fakeServer({ refuseChange: true });
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    openSessionSettings();
    fireEvent.click(await screen.findByRole("button", { name: "세션 만료 시간: 30분" }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "15분" }));

    expect(await screen.findByText("세션 만료 시간을 바꾸지 못했습니다.")).toBeTruthy();
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "세션 만료 시간: 30분" })).toBeTruthy()
    );
  });
});

describe("Idle sign-out", () => {
  it("signs out when the server says the unused session ended, and says why", async () => {
    vi.useFakeTimers();
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await advance(0);
    expect(api.sessionCalls()).toEqual(["GET /admin/api/auth/session"]);

    // It asks every five minutes at most, never extending, until the time is up.
    await advance(30 * 60_000 - 1);
    expect(api.sessionCalls()).toHaveLength(1 + Math.floor((30 * 60_000 - 1) / MAX_WAIT_MS));
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
    await advance(1);

    expect(api.sessionCalls().every((c) => c === "GET /admin/api/auth/session")).toBe(true);
    expect(screen.getByRole("button", { name: "로그인" })).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe(NOTICE);
  });

  it("keeps the console when another tab kept the session alive", async () => {
    vi.useFakeTimers();
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    await advance(20 * 60_000);
    api.useElsewhere();
    await advance(15 * 60_000);
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
    await advance(15 * 60_000);
    expect(screen.getByRole("status").textContent).toBe(NOTICE);
  });

  it("notices within five minutes when the session was ended elsewhere", async () => {
    vi.useFakeTimers();
    const api = fakeServer({ idle: 360 });
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    await advance(0);
    api.end();
    await advance(MAX_WAIT_MS);
    expect(screen.getByRole("button", { name: "로그인" })).toBeTruthy();
  });

  it("counts anew from a changed timeout", async () => {
    vi.useFakeTimers();
    const api = fakeServer({ idle: 360 });
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    openSessionSettings();
    await advance(0);
    fireEvent.click(screen.getByRole("button", { name: "세션 만료 시간: 6시간" }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: "15분" }));
    await advance(0);
    expect(screen.getByRole("button", { name: "세션 만료 시간: 15분" })).toBeTruthy();

    // The clicks were use; after the trailing extension, nothing more.
    await advance(15 * 60_000 + EXTEND_INTERVAL_MS);
    expect(screen.getByRole("status").textContent).toBe(NOTICE);
  });

  it("extends the session on use, at most once a minute, without losing the last use", async () => {
    vi.useFakeTimers();
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await advance(0);
    const extensions = () => api.sessionCalls().filter((c) => c.startsWith("POST")).length;

    // No use, no extension.
    await advance(5 * 60_000);
    expect(extensions()).toBe(0);

    fireEvent.pointerMove(document.body);
    await advance(0);
    expect(extensions()).toBe(1);

    // Typing and scrolling within the same minute wait for its end, then extend once.
    await advance(10_000);
    fireEvent.keyDown(document.body, { key: "a" });
    fireEvent.wheel(document.body);
    fireEvent.scroll(window);
    await advance(0);
    expect(extensions()).toBe(1);
    await advance(EXTEND_INTERVAL_MS - 10_000);
    expect(extensions()).toBe(2);

    // Quiet again: no more extensions, and the session lasts its full time from the last use.
    await advance(30 * 60_000 - 1);
    expect(extensions()).toBe(2);
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
    await advance(1);
    expect(screen.getByRole("button", { name: "로그인" })).toBeTruthy();
  });

  it("does not count events in a hidden tab as use", async () => {
    vi.useFakeTimers();
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await advance(0);
    const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    fireEvent.pointerMove(document.body);
    await advance(EXTEND_INTERVAL_MS);
    expect(api.sessionCalls().filter((c) => c.startsWith("POST"))).toHaveLength(0);

    // Coming back checks the session without extending it.
    visibility.mockReturnValue("visible");
    fireEvent(document, new Event("visibilitychange"));
    await advance(0);
    expect(api.sessionCalls()).toEqual([
      "GET /admin/api/auth/session",
      "GET /admin/api/auth/session",
    ]);
  });

  it("does not show the idle notice after signing out by hand", async () => {
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.startsWith("/admin/api/auth/session")) {
        return json({ idleMinutes: 30, remainingSeconds: 1800 });
      }
      if (url === "/admin/api/auth/logout") return new Response(null, { status: 204 });
      return json({ items: [] });
    });
    const client = new AdminApiClient({ fetchImpl });
    client.setCsrfToken("t");
    render(<App client={client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    fireEvent.click(screen.getByRole("button", { name: "로그아웃" }));
    expect(await screen.findByRole("button", { name: "로그인" })).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
  });
});
