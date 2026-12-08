import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const mockAdmin: AdminMeResponse = {
  id: "usr_admin",
  loginId: "sysadmin",
  name: "System Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "csrf-token-abc",
};

describe("Console security and Stage 1 UX invariants", () => {
  it("renders untrusted payloads strictly as plain text (XSS defense)", () => {
    const payload = `<script>alert("xss")</script><img src=x onerror=alert(1)>`;
    render(<App initialAdmin={null} untrustedPreviewText={payload} />);
    const preview = screen.getByTestId("plain-text-preview");
    expect(preview.textContent).toBe(payload);
    expect(preview.querySelector("script")).toBeNull();
    expect(preview.querySelector("img")).toBeNull();
  });

  it("attaches same-origin credentials and X-CSRF-Token on mutating requests", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(JSON.stringify({ status: "ok", version: "0.1.0" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken("csrf-secret-123");

    await client.request("POST", "/admin/api/users/u1/approve", { version: 1 });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const init = fetchMock.mock.calls[0]?.[1];
    expect(init?.credentials).toBe("same-origin");
    const headers = init?.headers as Headers;
    expect(headers.get("X-CSRF-Token")).toBe("csrf-secret-123");
  });

  it("calls the default global fetch without rebinding it to the client", async () => {
    // Browsers throw "Illegal invocation" when `fetch` runs with any other receiver.
    vi.stubGlobal("fetch", function (this: unknown) {
      if (this !== undefined && this !== globalThis) {
        return Promise.reject(new TypeError("Illegal invocation"));
      }
      return Promise.resolve(new Response(null, { status: 204 }));
    });
    try {
      await expect(new AdminApiClient().request("GET", "/admin/api/auth/me")).resolves.toBeUndefined();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("disables submit until mandatory reason and reauth password are provided", () => {
    const onConfirm = vi.fn();
    render(
      <ActionConfirmModal
        title="사용자 영구 삭제"
        description="삭제 확인"
        confirmLabel="영구 삭제"
        destructive
        requireReason
        requireReauth
        submitting={false}
        onCancel={() => {}}
        onConfirm={onConfirm}
      />
    );

    const submitBtn = screen.getByRole("button", { name: "영구 삭제" }) as HTMLButtonElement;
    expect(submitBtn.disabled).toBe(true);

    fireEvent.change(screen.getByLabelText("사유 (필수)"), { target: { value: "퇴사 처리" } });
    expect(submitBtn.disabled).toBe(true);

    fireEvent.change(screen.getByLabelText("관리자 비밀번호 재확인 (필수)"), {
      target: { value: "CorpRootKey!2026" },
    });
    expect(submitBtn.disabled).toBe(false);
  });

  it("announces nothing for an approval, either before or after the server confirms", async () => {
    let resolveApprove: (() => void) | null = null;
    const fetchMock = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      if (url.includes("/approve") && init?.method === "POST") {
        await new Promise<void>((r) => {
          resolveApprove = r;
        });
        return new Response(null, { status: 200 });
      }
      return new Response(
        JSON.stringify({
          items: [
            {
              id: "usr_p1",
              loginId: "alice.kim",
              name: "<script>alert(1)</script>",
              department: "Engineering",
              status: "PENDING",
              version: 1,
              locked: false,
              skillAccess: true,
              roles: [],
              createdAt: "2026-12-01T00:00:00Z",
            },
          ],
        }),
        { status: 200, headers: { "Content-Type": "application/json" } }
      );
    });

    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);

    // Untrusted name in table renders as inert text
    expect(await screen.findByText("<script>alert(1)</script>")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "승인" }));

    // Before server resolves, confirmed notice MUST NOT appear
    expect(screen.queryByText(/승인했습니다/)).toBeNull();

    const lists = () => fetchMock.mock.calls.filter((c) => String(c[0]).includes("status=PENDING")).length;
    const before = lists();
    resolveApprove!();
    await waitFor(() => expect(lists()).toBe(before + 1));
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText(/승인했습니다/)).toBeNull();
  });

  it("toggles desktop rail collapse and respects narrow desktop auto-collapse", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(JSON.stringify({ items: [] }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(mockAdmin.csrfToken);

    vi.stubGlobal("matchMedia", () => ({
      matches: true,
      media: "(max-width: 1199px)",
      addEventListener: () => {},
      removeEventListener: () => {},
    }));

    try {
      const { container } = render(<App client={client} initialAdmin={mockAdmin} />);
      const shell = container.querySelector(".console-shell") as HTMLElement;
      expect(shell.style.getPropertyValue("--active-rail-width")).toBe(
        "var(--rail-collapsed-width)"
      );

      // Manual expand overrides narrow desktop auto-collapse
      fireEvent.click(screen.getByRole("button", { name: "사이드바 펼치기" }));
      // The narrow-desktop breakpoint width until the administrator picks one.
      expect(shell.style.getPropertyValue("--active-rail-width")).toBe("220px");
      expect(screen.getByRole("button", { name: "사이드바 접기" })).toBeTruthy();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("resizes the expanded rail within its bounds, remembers it, and resets to the breakpoint", async () => {
    window.localStorage.removeItem("console:rail-width");
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(JSON.stringify({ items: [] }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(mockAdmin.csrfToken);
    const innerWidth = window.innerWidth;
    // A 1280px window allows at most a quarter of it, 320px.
    Object.defineProperty(window, "innerWidth", { configurable: true, value: 1280 });
    // jsdom has no PointerEvent, which would drop the pointer position.
    vi.stubGlobal(
      "PointerEvent",
      class extends MouseEvent {
        pointerId: number;
        constructor(type: string, init: PointerEventInit = {}) {
          super(type, init);
          this.pointerId = init.pointerId ?? 0;
        }
      }
    );

    try {
      const { container } = render(<App client={client} initialAdmin={mockAdmin} />);
      const shell = container.querySelector(".console-shell") as HTMLElement;
      const width = () => shell.style.getPropertyValue("--active-rail-width");
      const handle = screen.getByRole("separator", { name: "사이드바 너비 조절" });
      expect(width()).toBe("220px");
      expect(handle.getAttribute("aria-valuemin")).toBe("200");
      expect(handle.getAttribute("aria-valuemax")).toBe("360");

      fireEvent.keyDown(handle, { key: "ArrowRight" });
      expect(width()).toBe("236px");
      expect(window.localStorage.getItem("console:rail-width")).toBe("236");

      // Dragging past either bound stops at it.
      fireEvent.pointerDown(handle, { button: 0, clientX: 236, pointerId: 1 });
      fireEvent.pointerMove(handle, { clientX: 900, pointerId: 1 });
      expect(width()).toBe("320px");
      expect(shell.className).toContain("console-shell-resizing");
      fireEvent.pointerUp(handle, { clientX: 900, pointerId: 1 });
      expect(shell.className).not.toContain("console-shell-resizing");
      fireEvent.pointerDown(handle, { button: 0, clientX: 320, pointerId: 1 });
      fireEvent.pointerUp(handle, { clientX: 0, pointerId: 1 });
      expect(width()).toBe("200px");
      expect(window.localStorage.getItem("console:rail-width")).toBe("200");

      fireEvent.doubleClick(handle);
      expect(width()).toBe("220px");
      expect(window.localStorage.getItem("console:rail-width")).toBeNull();

      // A collapsed rail has no handle.
      fireEvent.click(screen.getByRole("button", { name: "사이드바 접기" }));
      expect(screen.queryByRole("separator", { name: "사이드바 너비 조절" })).toBeNull();
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: innerWidth });
      window.localStorage.removeItem("console:rail-width");
      vi.unstubAllGlobals();
    }
  });

  it("translates API error messages into Korean by default on login failure", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(
        JSON.stringify({ code: "invalid_credentials", message: "Invalid login ID or password" }),
        { status: 401, headers: { "Content-Type": "application/json" } }
      )
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });

    render(<App client={client} initialAdmin={null} />);
    fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "admin" } });
    fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: "wrongpass" } });
    fireEvent.click(screen.getByRole("button", { name: "로그인" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("아이디 또는 비밀번호가 올바르지 않습니다.");
  });

  it("defaults to Korean and switches UI language via Settings menu", async () => {
    const fetchMock = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.includes("/admin/api/settings")) {
        return new Response(
          JSON.stringify({
            version: 1,
            signupEnabled: true,
            maxPendingSignups: 100,
            termsVersion: "2026-01",
            termsText: "약관",
            autoDeleteEnabled: true,
            retentionDays: 90,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } }
        );
      }
      return new Response(JSON.stringify({ items: [] }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    });
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);

    // Default Korean UI
    expect(screen.getByRole("heading", { name: "사용자 승인" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    expect(await screen.findByRole("heading", { name: "운영 정책 설정" })).toBeTruthy();

    const langSelect = screen.getByLabelText("언어 설정") as HTMLSelectElement;
    expect(langSelect.value).toBe("ko");

    const signupSwitch = screen.getByRole("switch", { name: "신규 가입 접수" });
    expect(signupSwitch.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(signupSwitch);
    expect(signupSwitch.getAttribute("aria-checked")).toBe("false");

    const themeSelect = screen.getByLabelText("모드 설정") as HTMLSelectElement;
    expect(themeSelect.value).toBe("light");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    fireEvent.change(themeSelect, { target: { value: "dark" } });
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(window.localStorage.getItem("console:theme")).toBe("dark");

    fireEvent.change(langSelect, { target: { value: "en" } });
    expect(window.localStorage.getItem("console:language")).toBe("en");
    expect(screen.getByRole("heading", { name: "System & Policy Settings" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "User Approvals" })).toBeTruthy();

      // Reset dark class for clean test isolation
    fireEvent.change(screen.getByLabelText("Appearance Mode"), { target: { value: "light" } });
  });

  it("keeps sidebar footer anchored and makes nav menu scrollable independently", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(JSON.stringify({ items: [] }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(mockAdmin.csrfToken);

    const { container } = render(<App client={client} initialAdmin={mockAdmin} />);
    const rail = container.querySelector(".console-shell > aside") as HTMLElement;
    const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
    const footer = rail.lastElementChild as HTMLElement;

    expect(rail.className).toContain("h-full");
    expect(rail.className).toContain("min-h-0");
    expect(nav.className).toContain("min-h-0");
    expect(nav.className).toContain("flex-1");
    expect(nav.className).toContain("overflow-y-auto");
    expect(footer.className).toContain("shrink-0");
  });
});
