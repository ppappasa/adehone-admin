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

/** A server whose password endpoint answers with `refuse` when given, else records the change. */
function fakeServer(options: { me?: AdminMeResponse; refuse?: [number, string, string, unknown?] } = {}) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url === "/admin/api/auth/me") return json(options.me ?? signedIn(["SYSTEM_ADMIN"]));
    if (url === "/admin/api/auth/password") {
      if (method === "POST") {
        if (options.refuse) {
          const [status, code, message, details] = options.refuse;
          return json({ code, message, details }, status);
        }
        return json({ changedAt: "2026-12-11T05:03:00Z" });
      }
      return json({ code: "not_found", message: "Not found" }, 404);
    }
    if (url === "/admin/api/auth/account") {
      return json({
        id: "usr_admin",
        loginId: "console.admin",
        name: "Console Admin",
        avatar: "initial",
        groups: [],
      });
    }
    if (url.startsWith("/admin/api/auth/activity")) return json({ items: [] });
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingSkills: 0, pendingSkillDeletions: 0 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return { client, calls, posts: () => calls.filter((c) => c.method === "POST") };
}

/** 설정 > 계정, then the account page's button that opens the password dialog. */
async function openPasswordSettings() {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  fireEvent.click(
    within(await screen.findByRole("navigation", { name: "설정 메뉴" })).getByRole("button", {
      name: "계정",
    })
  );
  fireEvent.click(await screen.findByRole("button", { name: "비밀번호 변경" }));
  await screen.findByRole("heading", { name: "비밀번호 변경", level: 2 });
}

const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement;
/** The dialog's button; the account page has one with the same name behind it. */
const submitButton = () =>
  within(screen.getByRole("dialog")).getByRole("button", { name: "비밀번호 변경" }) as HTMLButtonElement;

function fill(current: string, next: string, confirm: string) {
  // The current password field opens for typing only once focused.
  fireEvent.focus(field("현재 비밀번호"));
  fireEvent.change(field("현재 비밀번호"), { target: { value: current } });
  fireEvent.change(field("새 비밀번호"), { target: { value: next } });
  fireEvent.change(field("새 비밀번호 확인"), { target: { value: confirm } });
}

describe("Password change dialog", () => {
  it("changes the account's own password without showing when it last changed", async () => {
    const api = fakeServer({ me: signedIn(["AUDITOR"]) });
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    await openPasswordSettings();

    // No last-change line: the page does not ask for it.
    expect(screen.queryByText("마지막 변경")).toBeNull();
    expect(screen.queryByText("변경한 적 없음")).toBeNull();
    expect(api.calls.some((c) => c.url === "/admin/api/auth/password")).toBe(false);
    for (const name of ["현재 비밀번호", "새 비밀번호", "새 비밀번호 확인"]) {
      expect(field(name).type).toBe("password");
    }
    // The browser must not fill in the password saved at sign-in: autocomplete off, read-only
    // until focused, and marked for password managers to skip.
    const current = field("현재 비밀번호");
    expect(current.value).toBe("");
    expect(current.autocomplete).toBe("off");
    expect(current.readOnly).toBe(true);
    for (const attr of ["data-1p-ignore", "data-lpignore", "data-bwignore"]) {
      expect(current.hasAttribute(attr)).toBe(true);
    }
    fireEvent.focus(current);
    expect(field("현재 비밀번호").readOnly).toBe(false);
    expect(field("새 비밀번호").autocomplete).toBe("new-password");
    expect(
      screen.getByText(
        "10자 이상 128자 이하로 입력합니다. 아이디가 들어간 비밀번호와 흔히 쓰이는 비밀번호는 쓸 수 없습니다."
      )
    ).toBeTruthy();
    expect(submitButton().disabled).toBe(true);

    // The confirmation is compared on screen only.
    fill("Old-Harbor-Lantern-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-8");
    expect(screen.getByText("새 비밀번호와 확인이 일치하지 않습니다.")).toBeTruthy();
    expect(submitButton().disabled).toBe(true);
    fireEvent.change(field("새 비밀번호 확인"), { target: { value: "Fresh-Harbor-Lantern-9" } });
    expect(screen.queryByText("새 비밀번호와 확인이 일치하지 않습니다.")).toBeNull();
    expect(submitButton().disabled).toBe(false);

    fireEvent.click(submitButton());

    // The server confirmed: the dialog closes, with no success words (ADR-0010, ADR-0024).
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.posts()).toEqual([
      {
        method: "POST",
        url: "/admin/api/auth/password",
        body: { currentPassword: "Old-Harbor-Lantern-1", newPassword: "Fresh-Harbor-Lantern-9" },
      },
    ]);
    expect(screen.queryByText(/변경했습니다/)).toBeNull();
    expect(screen.queryByText("마지막 변경")).toBeNull();
    expect(screen.queryByRole("time")).toBeNull();
    // Opened again, the form is empty and read-only until focused.
    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    for (const name of ["현재 비밀번호", "새 비밀번호", "새 비밀번호 확인"]) {
      expect(field(name).value).toBe("");
    }
    expect(field("현재 비밀번호").readOnly).toBe(true);
    expect(submitButton().disabled).toBe(true);
    // Still signed in to the console.
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
  });

  it("shows and hides each password with its own eye button", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();
    fill("Old-Harbor-Lantern-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-9");

    const fields = ["현재 비밀번호", "새 비밀번호", "새 비밀번호 확인"];
    for (const name of fields) {
      const show = screen.getByRole("button", { name: `${name} 보기` });
      expect(show.getAttribute("aria-pressed")).toBe("false");
      expect(show.getAttribute("type")).toBe("button");
      fireEvent.click(show);

      // Only this field turns to plain text; the value stays.
      expect(field(name).type).toBe("text");
      for (const other of fields.filter((f) => f !== name)) {
        expect(field(other).type).toBe("password");
      }
      const hide = screen.getByRole("button", { name: `${name} 숨기기` });
      expect(hide.getAttribute("aria-pressed")).toBe("true");
      fireEvent.click(hide);
      expect(field(name).type).toBe("password");
      expect(screen.getByRole("button", { name: `${name} 보기` })).toBeTruthy();
    }
    // Pressing an eye sends nothing.
    expect(api.posts()).toEqual([]);

    // A confirmed change closes the dialog; opened again, every field is hidden.
    for (const name of fields) fireEvent.click(screen.getByRole("button", { name: `${name} 보기` }));
    fireEvent.click(submitButton());
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    for (const name of fields) expect(field(name).type).toBe("password");
  });

  it("is open to deputies, and Enter sends the form", async () => {
    const deputy = signedIn([], ["skill"]);
    const api = fakeServer({ me: deputy });
    render(<App client={api.client} initialAdmin={deputy} />);
    await openPasswordSettings();

    fill("Old-Harbor-Lantern-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-9");
    fireEvent.keyDown(field("새 비밀번호 확인"), { key: "Enter" });

    await waitFor(() => expect(api.posts()).toHaveLength(1));
  });

  it("writes a wrong current password in red under the fields, with which try it was", async () => {
    const api = fakeServer({
      refuse: [
        401,
        "invalid_credentials",
        "Current password is incorrect",
        { failedAttempts: 2, maxAttempts: 5 },
      ],
    });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();
    fill("Wrong-Current-Pass-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-9");
    fireEvent.click(submitButton());

    const dialog = screen.getByRole("dialog");
    const message = await within(dialog).findByRole("alert");
    expect(message.textContent).toBe("현재 비밀번호가 올바르지 않습니다. 다시 입력해 주세요. (2/5)");
    expect(message.className).toContain("text-[var(--status-danger)]");
    // Under the fields and above the buttons, not in the notice at the top of the page.
    expect(
      field("새 비밀번호 확인").compareDocumentPosition(message) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(
      message.compareDocumentPosition(submitButton()) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(screen.queryByText("비밀번호를 바꾸지 못했습니다.")).toBeNull();
    expect(screen.queryByText("아이디 또는 비밀번호가 올바르지 않습니다.")).toBeNull();
    expect(field("새 비밀번호").value).toBe("Fresh-Harbor-Lantern-9");
    // A refused change is not a lost session.
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();

    // Typing the current password again takes the message away.
    fireEvent.change(field("현재 비밀번호"), { target: { value: "Another-Pass-1" } });
    expect(within(dialog).queryByRole("alert")).toBeNull();
  });

  it("warns above the form that the linked client must sign in again", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();

    const dialog = screen.getByRole("dialog");
    const note = within(dialog).getByRole("note");
    expect(note.textContent).toBe(
      "비밀번호가 변경되면 연계 클라이언트에서 다시 로그인해야 합니다. 이 화면을 뺀 다른 콘솔 로그인도 모두 끝납니다.",
    );
    // Above the first field, so it is read before the password is typed.
    const first = within(dialog).getByLabelText("현재 비밀번호");
    expect(
      note.compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    // Nothing is sent by opening the dialog.
    expect(api.calls.some((c) => c.url === "/admin/api/auth/password")).toBe(false);
  });

  it("writes the lock under the fields with 5/5, the time left and that the sign-in stays", async () => {
    const api = fakeServer({
      refuse: [
        429,
        "too_many_attempts",
        "Too many attempts; please retry later",
        { retryAfterSeconds: 300, failedAttempts: 5, maxAttempts: 5 },
      ],
    });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();
    fill("Whatever-Pass-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-9");
    fireEvent.click(submitButton());

    const message = await within(screen.getByRole("dialog")).findByRole("alert");
    expect(message.textContent).toBe(
      "현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다 (5/5). 5분 뒤에 다시 시도해 주세요. 로그인은 유지되며 다른 화면은 그대로 쓸 수 있습니다.",
    );
    expect(message.className).toContain("text-[var(--status-danger)]");
    expect(screen.queryByText("비밀번호를 바꾸지 못했습니다.")).toBeNull();
    expect(field("새 비밀번호").value).toBe("Fresh-Harbor-Lantern-9");
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
    // Sending again is off while the lock lasts, and the button behind the dialog is off too.
    expect(submitButton().disabled).toBe(true);
    // The dialog cannot be closed while a request runs; cancel works once that has settled.
    await waitFor(() => {
      const dialog = screen.queryByRole("dialog");
      if (dialog) fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(
      screen.getByRole("button", { name: "비밀번호 변경" }).getAttribute("aria-disabled"),
    ).toBe("true");
  });

  it("still sends any other refusal to the notice at the top", async () => {
    const api = fakeServer({
      refuse: [400, "validation_error", "Invalid password: password is too common"],
    });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();
    fill("Old-Harbor-Lantern-1", "password1234", "password1234");
    fireEvent.click(submitButton());

    expect(await screen.findByText("비밀번호를 바꾸지 못했습니다.")).toBeTruthy();
    expect(within(screen.getByRole("dialog")).queryByRole("alert")).toBeNull();
  });

  it("explains a password the policy refuses", async () => {
    const api = fakeServer({
      refuse: [400, "validation_error", "Invalid password: password is too common"],
    });
    render(<App client={api.client} initialAdmin={signedIn(["USER_ADMIN"])} />);
    await openPasswordSettings();
    fill("Old-Harbor-Lantern-1", "password1234", "password1234");
    fireEvent.click(submitButton());

    expect(await screen.findByText("비밀번호를 바꾸지 못했습니다.")).toBeTruthy();
    expect(screen.getByText("흔히 쓰이는 비밀번호는 쓸 수 없습니다.")).toBeTruthy();
  });

  it("is no longer a settings menu item, and closes by cancel, the X and Escape", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openPasswordSettings();
    expect(
      within(screen.getByRole("navigation", { name: "설정 메뉴" })).queryByRole("button", {
        name: "비밀번호 변경",
      })
    ).toBeNull();

    fill("Old-Harbor-Lantern-1", "Fresh-Harbor-Lantern-9", "Fresh-Harbor-Lantern-9");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "취소" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "닫기" }));
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    // Closing sends nothing, and what was typed is gone with the dialog.
    expect(api.posts()).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    expect(field("새 비밀번호").value).toBe("");
  });
});
