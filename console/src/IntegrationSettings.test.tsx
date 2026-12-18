// 설정 > 연동: the mail (SMTP) connection (issue #93, ADR-0051; TEST-MAIL-008).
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
import {
  AdminApiClient,
  type AdminMeResponse,
  type ApiAdminRole,
} from "./lib/api-client";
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
  body: Record<string, unknown> | undefined;
}

interface Mail {
  version: number;
  configured: boolean;
  available: boolean;
  hasPassword: boolean;
  host?: string;
  port?: number;
  security?: string;
  username?: string;
  fromAddress?: string;
  fromName?: string;
  testedAt?: string;
  outbox?: {
    queued: number;
    sentLast24Hours: number;
    failedLast24Hours: number;
    lastFailure?: string;
  };
}

const NO_MAIL_SENT = { queued: 0, sentLast24Hours: 0, failedLast24Hours: 0 };

function fakeServer(initial: Partial<Mail> = {}, testFails?: string) {
  const calls: Call[] = [];
  let mail: Mail = {
    version: 0,
    configured: false,
    available: false,
    hasPassword: false,
    ...initial,
  };
  const fetchImpl = vi.fn(
    async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      if (url === "/admin/api/settings/mail") {
        if (method === "PUT") {
          mail = {
            version: mail.version + 1,
            configured: true,
            available: false,
            hasPassword:
              Boolean(body.password) ||
              (mail.hasPassword && Boolean(body.username)),
            host: body.host,
            port: body.port,
            security: body.security,
            username: body.username,
            fromAddress: body.fromAddress,
            fromName: body.fromName,
          };
        }
        if (method === "DELETE") {
          mail = {
            version: mail.version + 1,
            configured: false,
            available: false,
            hasPassword: false,
          };
        }
        return json({ outbox: NO_MAIL_SENT, ...mail });
      }
      if (url === "/admin/api/settings/mail/test") {
        if (testFails)
          return json({ ok: false, failure: testFails, settings: { outbox: NO_MAIL_SENT, ...mail } });
        mail = { ...mail, available: true, testedAt: "2026-12-18T01:00:00Z" };
        return json({ ok: true, settings: { outbox: NO_MAIL_SENT, ...mail } });
      }
      if (url === "/admin/api/auth/reauth")
        return new Response(null, { status: 204 });
      if (url === "/admin/api/auth/session")
        return json({ idleMinutes: 30, remainingSeconds: 1800 });
      if (url.startsWith("/admin/api/approvals/summary")) {
        return json({
          pendingUsers: 0,
          pendingSkills: 0,
          pendingSkillDeletions: 0,
        });
      }
      return json({ items: [] });
    },
  );
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return { client, calls };
}

async function openIntegrations() {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
  fireEvent.click(within(nav).getByRole("button", { name: "연동" }));
  return screen.findByTestId("integration-settings");
}

function typePassword(dialog: HTMLElement) {
  const password = dialog.querySelector(
    "#action-reauth-input",
  ) as HTMLInputElement;
  fireEvent.focus(password);
  fireEvent.change(password, { target: { value: "CorpRootKey!2026" } });
}

function type(dialog: HTMLElement, selector: string, value: string) {
  fireEvent.change(dialog.querySelector(selector) as HTMLElement, {
    target: { value },
  });
}

describe("설정 > 연동", () => {
  it("is in the system administrator's settings only", async () => {
    const admin = fakeServer();
    render(
      <App client={admin.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    expect(
      within(screen.getByRole("navigation", { name: "설정 메뉴" })).getByRole(
        "button",
        { name: "연동" },
      ),
    ).toBeTruthy();
    cleanup();

    for (const role of ["USER_ADMIN", "SKILL_ADMIN", "AUDITOR"] as const) {
      const other = fakeServer();
      render(<App client={other.client} initialAdmin={signedIn([role])} />);
      fireEvent.click(screen.getByRole("button", { name: "설정" }));
      const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
      expect(within(nav).queryByRole("button", { name: "연동" })).toBeNull();
      cleanup();
    }
  });

  it("says nothing is set up and that every feature still works", async () => {
    const api = fakeServer();
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    expect(within(page).getByTestId("mail-status").textContent).toBe(
      "등록되지 않음",
    );
    expect(
      within(page).getByText(/등록하지 않아도 모든 기능은 그대로 동작/),
    ).toBeTruthy();
    expect(within(page).getByText(/문자 연동은 메일 다음에 추가/)).toBeTruthy();
    expect(
      within(page).getByRole("button", { name: "메일 서버 등록" }),
    ).toBeTruthy();
    expect(
      within(page).queryByRole("button", { name: "시험 발송" }),
    ).toBeNull();
  });

  it("saves only with a reason and the password, and never shows the password back", async () => {
    const api = fakeServer();
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(
      within(page).getByRole("button", { name: "메일 서버 등록" }),
    );
    const dialog = await screen.findByRole("dialog");
    const save = within(dialog).getByRole("button", {
      name: "저장",
    }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);

    type(dialog, "#mail-host", "mail.corp.example");
    type(dialog, "#mail-username", "mailer");
    type(dialog, "#mail-password", "s3cret-smtp-pw");
    type(dialog, "#mail-from-address", "noreply@corp.example");
    type(dialog, "#action-reason-input", "최초 등록");
    expect(save.disabled).toBe(true); // the password to confirm is still missing
    typePassword(dialog);
    fireEvent.click(save);

    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "PUT")?.body).toBeTruthy(),
    );
    expect(api.calls.find((c) => c.method === "PUT")?.body).toEqual({
      version: 0,
      host: "mail.corp.example",
      port: 587,
      security: "STARTTLS",
      username: "mailer",
      password: "s3cret-smtp-pw",
      fromAddress: "noreply@corp.example",
      reason: "최초 등록",
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const summary = within(await screen.findByTestId("integration-settings"));
    expect(summary.getByTestId("mail-status").textContent).toBe(
      "등록됨, 시험 발송 전",
    );
    expect(summary.getByText("mail.corp.example:587")).toBeTruthy();
    expect(summary.getByText(/비밀번호 저장됨/)).toBeTruthy();
    expect(document.body.textContent).not.toContain("s3cret-smtp-pw");
  });

  it("keeps the saved password when the form leaves it empty", async () => {
    const api = fakeServer({
      version: 1,
      configured: true,
      hasPassword: true,
      host: "mail.corp.example",
      port: 587,
      security: "STARTTLS",
      username: "mailer",
      fromAddress: "noreply@corp.example",
    });
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(await within(page).findByRole("button", { name: "수정" }));
    const dialog = await screen.findByRole("dialog");
    expect((dialog.querySelector("#mail-host") as HTMLInputElement).value).toBe(
      "mail.corp.example",
    );
    expect(
      (dialog.querySelector("#mail-password") as HTMLInputElement).value,
    ).toBe("");
    type(dialog, "#mail-port", "2587");
    type(dialog, "#action-reason-input", "포트 변경");
    typePassword(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "저장" }));
    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "PUT")).toBeTruthy(),
    );
    const body = api.calls.find((c) => c.method === "PUT")?.body;
    expect(body?.port).toBe(2587);
    expect(body).not.toHaveProperty("password");
  });

  it("refuses an account on an unencrypted connection before sending anything", async () => {
    const api = fakeServer();
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(
      within(page).getByRole("button", { name: "메일 서버 등록" }),
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: /STARTTLS/ }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: "암호화 없음" }));
    expect(
      within(dialog).getByText(/암호화 없이 보내면 메일 내용이/),
    ).toBeTruthy();
    // The account fields are gone, and the port followed the choice.
    expect(dialog.querySelector("#mail-username")).toBeNull();
    expect((dialog.querySelector("#mail-port") as HTMLInputElement).value).toBe(
      "25",
    );
  });

  it("sends a test and shows the connection as available once the server confirms", async () => {
    const api = fakeServer({
      version: 1,
      configured: true,
      host: "mail.corp.example",
      port: 587,
      security: "STARTTLS",
      fromAddress: "noreply@corp.example",
    });
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(
      await within(page).findByRole("button", { name: "시험 발송" }),
    );
    const dialog = await screen.findByRole("dialog");
    const send = within(dialog).getByRole("button", {
      name: "보내기",
    }) as HTMLButtonElement;
    expect(send.disabled).toBe(true);
    type(dialog, "#mail-test-to", "admin@corp.example");
    typePassword(dialog);
    fireEvent.click(send);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.calls.find((c) => c.url.endsWith("/test"))?.body).toEqual({
      version: 1,
      to: "admin@corp.example",
    });
    expect((await screen.findByTestId("mail-status")).textContent).toBe(
      "사용 가능",
    );
  });

  it("keeps the dialog open and says why a test failed", async () => {
    const api = fakeServer(
      {
        version: 1,
        configured: true,
        host: "mail.corp.example",
        port: 587,
        security: "STARTTLS",
        fromAddress: "a@corp.example",
      },
      "tls_failed",
    );
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(
      await within(page).findByRole("button", { name: "시험 발송" }),
    );
    const dialog = await screen.findByRole("dialog");
    type(dialog, "#mail-test-to", "admin@corp.example");
    typePassword(dialog);
    fireEvent.click(within(dialog).getByRole("button", { name: "보내기" }));
    expect(await within(dialog).findByRole("alert")).toBeTruthy();
    expect(within(dialog).getByRole("alert").textContent).toMatch(
      /암호화 연결을 만들지 못했습니다/,
    );
    expect(screen.getByTestId("mail-status").textContent).toBe(
      "등록됨, 시험 발송 전",
    );
  });

  it("deletes only with a reason and the password", async () => {
    const api = fakeServer({
      version: 3,
      configured: true,
      host: "mail.corp.example",
      port: 587,
      security: "STARTTLS",
      fromAddress: "noreply@corp.example",
    });
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    const page = await openIntegrations();
    fireEvent.click(
      await within(page).findByRole("button", { name: "메일 연결 삭제" }),
    );
    const dialog = await screen.findByRole("dialog");
    const remove = within(dialog).getByRole("button", {
      name: "삭제",
    }) as HTMLButtonElement;
    expect(remove.disabled).toBe(true);
    type(dialog, "#action-reason-input", "사용 중지");
    typePassword(dialog);
    fireEvent.click(remove);
    await waitFor(() =>
      expect(api.calls.find((c) => c.method === "DELETE")).toBeTruthy(),
    );
    expect(api.calls.find((c) => c.method === "DELETE")?.body).toEqual({
      version: 3,
      reason: "사용 중지",
    });
    await waitFor(() =>
      expect(screen.getByTestId("mail-status").textContent).toBe(
        "등록되지 않음",
      ),
    );
  });
  it("TEST-MAILQ-008 shows what the send queue holds and did, and the last failure in words", async () => {
    const api = fakeServer({
      version: 3,
      configured: true,
      available: true,
      hasPassword: false,
      host: "mail.corp.example",
      port: 25,
      security: "NONE",
      fromAddress: "noreply@corp.example",
      testedAt: "2026-12-18T01:00:00Z",
      outbox: { queued: 2, sentLast24Hours: 7, failedLast24Hours: 1, lastFailure: "rejected" },
    });
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await openIntegrations();
    const row = await screen.findByTestId("mail-outbox");
    expect(row.textContent).toBe("대기 2건 · 최근 24시간 성공 7건 · 실패 1건");
    expect(screen.getByTestId("mail-outbox-failure").textContent).toBe("받는 주소가 거절됨");
  });
});
