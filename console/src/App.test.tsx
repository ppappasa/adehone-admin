import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json, signupsAsUserQueue } from "./testing/json";
import { withSession } from "./testing/session";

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
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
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

  it("keeps the reauth password empty and read-only until focused, so the browser cannot fill it", () => {
    render(
      <ActionConfirmModal
        title="사용자 영구 삭제"
        description="삭제 확인"
        confirmLabel="영구 삭제"
        destructive
        requireReauth
        submitting={false}
        onCancel={() => {}}
        onConfirm={vi.fn()}
      />
    );
    const password = screen.getByLabelText("관리자 비밀번호 재확인 (필수)") as HTMLInputElement;
    expect(password.value).toBe("");
    expect(password.readOnly).toBe(true);
    expect(password.getAttribute("autocomplete")).toBe("off");
    expect(password.hasAttribute("data-1p-ignore")).toBe(true);
    fireEvent.focus(password);
    expect(password.readOnly).toBe(false);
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
      if (url === "/admin/api/users/usr_p1") {
        return json({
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
          purpose: "",
          activeSessions: [],
        });
      }
      return json({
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
        });
    });

    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);

    // Untrusted name in table renders as inert text
    expect(await screen.findByText("<script>alert(1)</script>")).toBeTruthy();

    // Decisions are made in the detail; the list has no per-row buttons.
    expect(screen.queryByRole("button", { name: "승인" })).toBeNull();
    expect(screen.queryByRole("columnheader", { name: "처리" })).toBeNull();
    fireEvent.click(screen.getByText("alice.kim"));
    fireEvent.click(await screen.findByRole("button", { name: "승인 확정" }));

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

  it("shows the department in the pending list, and the department and agreed terms in its detail", async () => {
    const item = {
      id: "usr_p1",
      loginId: "alice.kim",
      name: "Alice",
      department: "백엔드개발팀",
      status: "PENDING",
      version: 1,
      locked: false,
      skillAccess: true,
      roles: [],
      createdAt: "2026-12-01T00:00:00Z",
    };
    const detail = {
      ...item,
      purpose: "Internal tooling",
      emailMasked: "j***@corp.example.com",
      phoneMasked: "***-****-5678",
      mustChangePassword: false,
      failedCount: 0,
      termsVersion: "2026-12-v1",
      termsText: "사내 정책 준수",
      termsAgreedAt: "2026-12-01T00:00:00Z",
      statusHistory: [],
      activeSessions: [],
    };
    const fetchMock = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.endsWith("/admin/api/users/usr_p1/contact")) {
        return json({ email: "jane.doe@corp.example.com", phone: "010-1234-5678" });
      }
      if (url.endsWith("/admin/api/users/usr_p1")) return json(detail);
      return json({ items: [item], total: 1 });
    });
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);

    expect(await screen.findByRole("columnheader", { name: "요청 정보" })).toBeTruthy();
    fireEvent.click(await screen.findByText("백엔드개발팀"));

    const version = await screen.findByTestId("terms-version");
    expect(version.textContent).toBe("2026-12-v1");
    expect(version.parentElement!.querySelector("time")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "약관 2026-12-v1 열람" }));
    expect(screen.getByTestId("terms-text").textContent).toContain("사내 정책 준수");

    // The purpose comes just before the terms row in the same list, beside a title set like the
    // other labels, wrapping within the value column, without a box or a dividing line of its own.
    const title = screen.getByText("사용 목적");
    const purpose = screen.getByTestId("pending-purpose");
    expect(purpose.textContent).toBe("Internal tooling");
    expect(purpose.className).not.toMatch(/border|bg-|rounded|p-3|col-span/);
    expect(title.className).not.toContain("col-span");
    expect(purpose.className).toContain("whitespace-pre-wrap");
    const list = version.closest("dl")!;
    expect(title.closest("dl")).toBe(list);
    expect(purpose.closest("dl")).toBe(list);
    expect(purpose.compareDocumentPosition(version) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(purpose.nextElementSibling?.textContent).toBe("약관 동의");
    expect(title.className).toContain(screen.getByText("약관 동의").className);
    expect(title.className).not.toMatch(/font-semibold|text-\[11\.5px\]/);
    expect(list.className).not.toMatch(/border-y|border-b/);
    // The version uses the same font as the other values.
    expect(version.className).not.toContain("font-mono");
    expect(screen.getAllByText("백엔드개발팀")).toHaveLength(2);
    // The contact details sit between the department and the purpose, masked until the audited
    // reveal, as plain text (ADR-0026).
    const email = screen.getByTestId("pending-email");
    expect(email.textContent).toBe("j***@corp.example.com");
    expect(email.previousElementSibling?.textContent).toBe("이메일");
    expect(screen.getByTestId("pending-phone").textContent).toBe("***-****-5678");
    expect(
      email.compareDocumentPosition(purpose) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(screen.getByText("보면 감사 로그에 기록됩니다")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "연락처 보기" }));
    await waitFor(() =>
      expect(screen.getByTestId("pending-email").textContent).toBe("jane.doe@corp.example.com")
    );
    expect(screen.getByTestId("pending-phone").textContent).toBe("010-1234-5678");
    const revealCall = fetchMock.mock.calls.find(([u]) => String(u).endsWith("/usr_p1/contact"));
    expect(revealCall?.[1]?.method).toBe("POST");
    fireEvent.click(screen.getByRole("button", { name: "가리기" }));
    expect(screen.getByTestId("pending-email").textContent).toBe("j***@corp.example.com");
    expect(screen.queryByText("v1")).toBeNull();

    // The status and name stay at the top and the decision at the bottom; the facts scroll between.
    const header = screen.getByTestId("inspector-header");
    const footer = screen.getByTestId("inspector-footer");
    expect(within(header).getByRole("heading").textContent).toBe(item.name);
    expect(screen.getByTestId("inspector-body").contains(list)).toBe(true);
    expect(within(footer).getByRole("button", { name: "승인 확정" })).toBeTruthy();
    expect(within(footer).getByRole("button", { name: "반려 사유 입력" })).toBeTruthy();
  });

  it("folds the console rail to a strip on a narrow desktop, with no button to unfold it for good", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      json({ items: [] })
    );
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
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
        "var(--rail-strip-width)"
      );

      // Only the way to float the rail open is left; nothing folds it or unfolds it for good, and
      // a folded rail has no handle to widen it.
      expect(screen.getByRole("button", { name: "사이드바 열기" })).toBeTruthy();
      expect(screen.queryByRole("button", { name: "사이드바 접기" })).toBeNull();
      expect(screen.queryByRole("button", { name: "사이드바 펼치기" })).toBeNull();
      expect(screen.queryByRole("separator", { name: "사이드바 너비 조절" })).toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("resizes the expanded rail within its bounds, remembers it, and resets to the breakpoint", async () => {
    window.localStorage.removeItem("console:rail-width");
    const fetchMock = vi.fn<typeof fetch>(async () =>
      json({ items: [] })
    );
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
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
      expect(width()).toBe("240px");
      expect(handle.getAttribute("aria-valuemin")).toBe("200");
      expect(handle.getAttribute("aria-valuemax")).toBe("360");

      fireEvent.keyDown(handle, { key: "ArrowRight" });
      expect(width()).toBe("256px");
      expect(window.localStorage.getItem("console:rail-width")).toBe("256");

      // Dragging past either bound stops at it.
      fireEvent.pointerDown(handle, { button: 0, clientX: 256, pointerId: 1 });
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
      expect(width()).toBe("240px");
      expect(window.localStorage.getItem("console:rail-width")).toBeNull();

      // A wide window can fold the rail.
      expect(screen.getByRole("button", { name: "사이드바 접기" })).toBeTruthy();
    } finally {
      Object.defineProperty(window, "innerWidth", { configurable: true, value: innerWidth });
      window.localStorage.removeItem("console:rail-width");
      vi.unstubAllGlobals();
    }
  });

  it("keeps the sign-in password empty and read-only until focused, so the browser cannot fill it", () => {
    const client = new AdminApiClient({ fetchImpl: withSession(vi.fn<typeof fetch>()) });
    render(<App client={client} initialAdmin={null} />);
    const password = screen.getByLabelText("비밀번호") as HTMLInputElement;
    expect(password.value).toBe("");
    expect(password.readOnly).toBe(true);
    expect(password.getAttribute("autocomplete")).toBe("off");
    expect(password.hasAttribute("data-1p-ignore")).toBe(true);
    fireEvent.focus(password);
    expect(password.readOnly).toBe(false);
  });

  it("translates API error messages into Korean by default on login failure", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(
        JSON.stringify({ code: "invalid_credentials", message: "Invalid login ID or password" }),
        { status: 401, headers: { "Content-Type": "application/json" } }
      )
    );
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });

    render(<App client={client} initialAdmin={null} />);
    fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "admin" } });
    fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: "wrongpass" } });
    fireEvent.click(screen.getByRole("button", { name: "로그인" }));

    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toBe("아이디 또는 비밀번호가 올바르지 않습니다.");
  });

  describe("sign-in of an account that is not approved (ADR-0044)", () => {
    function signInAs(status: number, body: object) {
      const fetchMock = vi.fn<typeof fetch>(
        async () =>
          new Response(JSON.stringify(body), {
            status,
            headers: { "Content-Type": "application/json" },
          })
      );
      const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
      render(<App client={client} initialAdmin={null} />);
      fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "jane.doe" } });
      fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: "ApplicantPass!99" } });
      fireEvent.click(screen.getByRole("button", { name: "로그인" }));
    }

    it("says a pending account awaits approval, in words and not as an error", async () => {
      signInAs(403, { code: "account_pending", message: "Your account is awaiting administrator approval" });
      const notice = await screen.findByRole("status");
      expect(notice.textContent).toContain("승인 대기 중입니다");
      expect(notice.textContent).toContain("승인되면 로그인할 수 있습니다");
      expect(screen.queryByRole("alert")).toBeNull();
      expect(notice.querySelector("a")).toBeNull();
      // The password is not kept on screen after the answer.
      expect((screen.getByLabelText("비밀번호") as HTMLInputElement).value).toBe("");
    });

    it("shows a rejection's reason as plain text and offers to send the request again", async () => {
      signInAs(403, {
        code: "account_rejected",
        message: "Your signup application was rejected",
        details: { reason: "<b>사용 목적</b>을 구체적으로 적어 주세요" },
      });
      const notice = await screen.findByRole("status");
      expect(notice.textContent).toContain("가입 신청이 반려되었습니다");
      expect(notice.textContent).toContain("반려 사유: <b>사용 목적</b>을 구체적으로 적어 주세요");
      expect(notice.querySelector("b")).toBeNull();
      // The card stops at the reason: no advice line after it.
      expect(notice.textContent).not.toContain("고쳐서");
      const resubmit = screen.getByRole("link", { name: "다시 신청하기" });
      // The button sits at the bottom right of the card.
      expect(resubmit.parentElement!.className).toContain("justify-end");
      expect(notice.lastElementChild).toBe(resubmit.parentElement);
      expect(resubmit.getAttribute("href")).toBe("/signup/resubmit");
      // Nothing about the account or the reason travels in the link.
      expect(resubmit.getAttribute("href")).not.toMatch(/[?#]/);
      expect(screen.queryByRole("alert")).toBeNull();
    });

    it("tells a revoked account so, and keeps a wrong password an error with no state in it", async () => {
      signInAs(403, { code: "account_revoked", message: "Your access approval has been revoked" });
      expect((await screen.findByRole("status")).textContent).toContain("계정이 비활성화되었습니다");
      cleanup();
      signInAs(401, { code: "invalid_credentials", message: "Invalid login ID or password" });
      expect((await screen.findByRole("alert")).textContent).toBe(
        "아이디 또는 비밀번호가 올바르지 않습니다."
      );
      expect(screen.queryByRole("status")).toBeNull();
    });

    it("has links to forgot login ID, forgot password and sign up, in that order, under a rule below the sign-in button", () => {
      render(<App initialAdmin={null} />);
      const nav = screen.getByRole("navigation", { name: "계정 도움말" });
      const links = Array.from(nav.querySelectorAll("a")).map((a) => [a.textContent, a.getAttribute("href")]);
      expect(links).toEqual([
        ["아이디 찾기", "/recovery/login-id"],
        ["비밀번호 찾기", "/recovery/password"],
        ["회원가입", "/signup"],
      ]);
      // A rule separates them from the sign-in button above.
      expect(nav.className).toMatch(/\bborder-t\b/);
      expect(nav.previousElementSibling?.textContent).toContain("로그인");
      // The first link sits at the left edge, the second in the middle, the third at the right edge.
      const [first, second, third] = Array.from(nav.querySelectorAll("a"));
      expect(first.className).toContain("justify-self-start");
      expect(second.className).toContain("justify-self-center");
      expect(third.className).toContain("justify-self-end");
    });

    it("offers Korean and English on the login screen, Korean by default, and remembers the choice", () => {
      render(<App initialAdmin={null} />);
      const group = screen.getByRole("group", { name: "언어 설정" });
      const ko = within(group).getByRole("button", { name: "한국어" });
      const en = within(group).getByRole("button", { name: "English" });
      expect(ko.getAttribute("aria-pressed")).toBe("true");
      expect(en.getAttribute("aria-pressed")).toBe("false");
      // Same fixed-width faces as the signup page's control.
      expect(ko.className).toMatch(/\bw-\[72px\]/);
      expect(en.className).toMatch(/\bw-\[72px\]/);
      fireEvent.click(en);
      expect(screen.getByLabelText("ID")).toBeTruthy();
      expect(screen.getByRole("button", { name: "Sign In" })).toBeTruthy();
      const nav = screen.getByRole("navigation", { name: "Account help" });
      expect(Array.from(nav.querySelectorAll("a")).map((a) => a.textContent)).toEqual([
        "Forgot ID",
        "Forgot password",
        "Sign up",
      ]);
      expect(window.localStorage.getItem("console:language")).toBe("en");
      fireEvent.click(screen.getByRole("button", { name: "한국어" }));
      expect(screen.getByLabelText("아이디")).toBeTruthy();
    });

    it("shows the login screen in the language already chosen", () => {
      window.localStorage.setItem("console:language", "en");
      render(<App initialAdmin={null} />);
      expect(screen.getByLabelText("ID")).toBeTruthy();
      expect(
        within(screen.getByRole("group", { name: "Language" })).getByRole("button", { name: "English" }).getAttribute("aria-pressed")
      ).toBe("true");
    });
  });

  describe("remember ID on the login screen", () => {
    const KEY = "console:remembered-login-id";

    function app(loginStatus: number) {
      const fetchImpl = vi.fn<typeof fetch>(async (input) => {
        const url = String(input);
        if (url.includes("/auth/login")) {
          return loginStatus === 200
            ? json(mockAdmin)
            : json({ code: "invalid_credentials", message: "x" }, loginStatus);
        }
        return json({ items: [] });
      });
      const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
      render(<App client={client} initialAdmin={null} />);
    }

    function signIn(id: string, password: string, remember: boolean) {
      fireEvent.change(screen.getByLabelText("아이디"), { target: { value: id } });
      fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: password } });
      const box = screen.getByRole("checkbox", { name: "아이디 저장" }) as HTMLInputElement;
      if (box.checked !== remember) fireEvent.click(box);
      fireEvent.click(screen.getByRole("button", { name: "로그인" }));
    }

    it("is off by default, sits under the password and keeps nothing until someone signs in", () => {
      app(200);
      const box = screen.getByRole("checkbox", { name: "아이디 저장" }) as HTMLInputElement;
      expect(box.checked).toBe(false);
      const password = screen.getByLabelText("비밀번호");
      expect(
        password.compareDocumentPosition(box) & Node.DOCUMENT_POSITION_FOLLOWING
      ).toBeTruthy();
      expect(window.localStorage.getItem(KEY)).toBeNull();
    });

    it("keeps the login ID, never the password, after a successful sign-in with the box ticked", async () => {
      app(200);
      signIn("sysadmin", "SecretPass!2026", true);
      await waitFor(() => expect(window.localStorage.getItem(KEY)).toBe("sysadmin"));
      expect(JSON.stringify({ ...window.localStorage })).not.toContain("SecretPass!2026");
    });

    it("fills the ID and ticks the box on the next visit, and forgets it when the box is cleared", () => {
      window.localStorage.setItem(KEY, "sysadmin");
      app(200);
      expect((screen.getByLabelText("아이디") as HTMLInputElement).value).toBe("sysadmin");
      const box = screen.getByRole("checkbox", { name: "아이디 저장" }) as HTMLInputElement;
      expect(box.checked).toBe(true);
      fireEvent.click(box);
      expect(window.localStorage.getItem(KEY)).toBeNull();
    });

    it("keeps nothing when the box is not ticked, and nothing after a wrong password", async () => {
      app(200);
      signIn("sysadmin", "SecretPass!2026", false);
      // Signed in: the login form is gone.
      await waitFor(() => expect(screen.queryByLabelText("아이디")).toBeNull());
      expect(window.localStorage.getItem(KEY)).toBeNull();
      cleanup();
      app(401);
      signIn("typo.id", "WrongPass!2026", true);
      await screen.findByRole("alert");
      expect(window.localStorage.getItem(KEY)).toBeNull();
    });

    it("is in the language of the screen", () => {
      window.localStorage.setItem("console:language", "en");
      app(200);
      expect(screen.getByRole("checkbox", { name: "Remember ID" })).toBeTruthy();
    });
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
            userApprovalRetentionDays: 90,
            skillApprovalRetentionDays: 90,
            readNotificationRetentionDays: 30,
            unreadNotificationRetentionDays: 90,
          }),
          { status: 200, headers: { "Content-Type": "application/json" } }
        );
      }
      return json({ items: [] });
    });
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);

    // Default Korean UI
    expect(screen.getByRole("heading", { name: "계정·그룹 결재" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    // The settings replace the rail's menu, open on the display page, and title it with its name.
    expect(await screen.findByRole("heading", { name: "콘솔 표시", level: 1 })).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "관리 메뉴" })).toBeNull();
    const settingsMenu = screen.getByRole("navigation", { name: "설정 메뉴" });
    expect(within(settingsMenu).getAllByRole("button").map((b) => b.textContent)).toEqual([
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
    ]);
    expect(
      within(settingsMenu).getByRole("button", { name: "콘솔 표시" }).getAttribute("aria-current")
    ).toBe("page");
    // Each page shows only its own settings.
    expect(screen.queryByRole("switch", { name: "신규 가입 접수" })).toBeNull();
    // The settings menu and page rise into place when the settings open.
    expect(screen.getByTestId("settings-nav").className).toContain("settings-enter");
    expect(screen.getByTestId("settings-page").className).toContain("settings-enter");

    // Language and mode use the same menu button as the list filters, without the filter's
    // "언어:" prefix: the row title already names the setting, and the button keeps it in its
    // accessible name.
    const choose = (button: RegExp, value: string) => {
      fireEvent.click(screen.getByRole("button", { name: button }));
      fireEvent.click(screen.getByRole("menuitemradio", { name: value }));
    };
    const langButton = screen.getByRole("button", { name: "언어 설정: 한국어" });
    expect(langButton.textContent).toBe("한국어");
    expect(langButton.getAttribute("aria-haspopup")).toBe("menu");
    // A chosen setting is not a narrowed filter, so the button never reads stronger.
    expect(langButton.className).not.toContain("border-strong");

    expect(screen.getByRole("button", { name: /^모드 설정:/ }).textContent).toBe("라이트 모드");
    expect(document.documentElement.classList.contains("dark")).toBe(false);
    choose(/^모드 설정:/, "다크 모드");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(window.localStorage.getItem("console:theme")).toBe("dark");
    expect(screen.getByRole("button", { name: /^모드 설정:/ }).className).not.toContain("border-strong");

    choose(/^언어 설정:/, "English");
    expect(window.localStorage.getItem("console:language")).toBe("en");
    expect(screen.getByRole("heading", { name: "Console Display", level: 1 })).toBeTruthy();
    // Reset dark class for clean test isolation
    choose(/^Appearance Mode:/, "Light mode");

    // Another page from the settings menu.
    fireEvent.click(screen.getByRole("button", { name: "Access Policy" }));
    expect(screen.getByRole("heading", { name: "Access Policy", level: 1 })).toBeTruthy();
    const signupSwitch = await screen.findByRole("switch", { name: "Allow New Signups" });
    expect(signupSwitch.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(signupSwitch);
    expect(signupSwitch.getAttribute("aria-checked")).toBe("false");
    expect(screen.queryByRole("button", { name: /^Language:/ })).toBeNull();

    // The way back returns to the screen the settings were opened from, with its menu.
    fireEvent.click(screen.getByRole("button", { name: "Back to console" }));
    expect(screen.getByRole("heading", { name: "Account & Group Approvals", level: 1 })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "Admin navigation" })).toBeTruthy();
    expect(screen.queryByRole("navigation", { name: "Settings menu" })).toBeNull();
  });

  it("returns from the settings to the screen they were opened from, and shows others only the display page", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () => json({ items: [], total: 0 }));
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    render(
      <App client={client} initialAdmin={{ ...mockAdmin, roles: ["USER_ADMIN"] }} />
    );
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));
    expect(await screen.findByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
    // Server settings and deputies are the system administrator's; the account, the own session
    // and the display are everyone's.
    expect(within(menu).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "계정",
      "콘솔 표시",
      "로그인 세션",
    ]);
    // The admin footer and the collapse button belong to the console's rail only.
    expect(screen.queryByRole("button", { name: "로그아웃" })).toBeNull();
    expect(screen.queryByRole("button", { name: "설정" })).toBeNull();
    expect(screen.queryByRole("button", { name: /사이드바|메뉴 접기|메뉴 펼치기/ })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "콘솔로 돌아가기" }));
    expect(screen.getByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "관리 메뉴" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "로그아웃" })).toBeTruthy();
  });

  it("closes the settings with the X at the heading's right, which stays put while the body scrolls", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () => json({ items: [], total: 0 }));
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    render(<App client={client} initialAdmin={{ ...mockAdmin, roles: ["USER_ADMIN"] }} />);
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));
    expect(await screen.findByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    const page = screen.getByTestId("settings-page");
    const heading = within(page).getByRole("heading", { name: "콘솔 표시", level: 1 });
    const close = within(page).getByRole("button", { name: "설정 닫기" });
    // The heading row holds the title and the X, with no description; it never shrinks or
    // scrolls, the body below does.
    const header = within(page).getByTestId("settings-header");
    expect(header.contains(heading)).toBe(true);
    expect(header.contains(close)).toBe(true);
    expect(header.querySelector("p")).toBeNull();
    expect(header.className).toContain("shrink-0");
    const body = within(page).getByTestId("settings-scroll");
    expect(body.className).toContain("overflow-auto");
    expect(body.className).toContain("flex-1");

    // No line under the heading until the body scrolls under it, and none again back at the top.
    expect(header.className).toContain("border-transparent");
    body.scrollTop = 40;
    fireEvent.scroll(body);
    expect(header.className).not.toContain("border-transparent");
    expect(header.className).toContain("border-[var(--border-default)]");
    body.scrollTop = 0;
    fireEvent.scroll(body);
    expect(header.className).toContain("border-transparent");

    // Another settings page starts at the top, without the line.
    const scrolled = within(page).getByTestId("settings-scroll");
    scrolled.scrollTop = 40;
    fireEvent.scroll(scrolled);
    fireEvent.click(
      within(screen.getByRole("navigation", { name: "설정 메뉴" })).getByRole("button", {
        name: "로그인 세션",
      })
    );
    expect(within(page).getByTestId("settings-header").className).toContain("border-transparent");
    fireEvent.click(
      within(screen.getByRole("navigation", { name: "설정 메뉴" })).getByRole("button", {
        name: "콘솔 표시",
      })
    );
    // Every settings page's content sits in the middle of the sheet across, at the top down.
    expect(within(page).getByTestId("settings-body").className).toContain("mx-auto");

    // The X does what "콘솔로 돌아가기" does: back to the screen the settings were opened from.
    fireEvent.click(close);
    expect(screen.getByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();
    expect(screen.getByRole("navigation", { name: "관리 메뉴" })).toBeTruthy();
    expect(screen.queryByTestId("settings-page")).toBeNull();
  });

  it("keeps sidebar footer anchored and makes nav menu scrollable independently", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      json({ items: [] })
    );
    const client = new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchMock)) });
    client.setCsrfToken(mockAdmin.csrfToken);

    render(<App client={client} initialAdmin={mockAdmin} />);
    const rail = screen.getByTestId("rail");
    const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
    const footer = within(rail).getByTestId("rail-footer");

    expect(rail.className).toContain("h-full");
    expect(rail.className).toContain("min-h-0");
    expect(nav.className).toContain("min-h-0");
    expect(nav.className).toContain("flex-1");
    expect(nav.className).toContain("overflow-y-auto");
    expect(footer.className).toContain("shrink-0");
  });
});
