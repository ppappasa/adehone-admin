import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AccountSettings } from "./components/AccountSettings";
import { AdminApiClient, type AccountEmailVerificationDto } from "./lib/api-client";
import { json } from "./testing/json";

afterEach(cleanup);

const text = (el: HTMLElement) => el.textContent ?? "";
const disabled = (el: HTMLElement) => el.hasAttribute("disabled");

const BASE_ACCOUNT = {
  id: "usr_alice",
  loginId: "alice.dev",
  name: "Alice Dev",
  department: "Platform",
  email: "alice@corp.example.com",
  phone: "+82 10-1234-5678",
  avatar: "initial",
  groups: [] as { id: string; name: string }[],
};

interface Call {
  method: string;
  url: string;
  body?: Record<string, unknown>;
}

/** A server whose one account moves through the states the real one reports. */
function fakeServer(
  start: AccountEmailVerificationDto,
  options: { refuseRequest?: [number, string]; wrongTries?: number; code?: string } = {},
) {
  let verification = start;
  let wrong = 0;
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url === "/admin/api/auth/account" && method === "GET") {
      return json({ ...BASE_ACCOUNT, emailVerification: verification });
    }
    if (url === "/admin/api/auth/account/email-verification" && method === "POST") {
      if (options.refuseRequest) {
        const [status, code] = options.refuseRequest;
        return json({ code, message: "refused" }, status);
      }
      verification = {
        ...verification,
        pending: {
          delivery: "QUEUED",
          expiresAt: "2026-12-18T10:10:00Z",
          resendAfterSeconds: 60,
        },
      };
      return json({ expiresAt: "2026-12-18T10:10:00Z", resendAfterSeconds: 60 }, 202);
    }
    if (url === "/admin/api/auth/account/email-verification/confirm" && method === "POST") {
      if (body?.code !== (options.code ?? "123456")) {
        wrong += 1;
        const left = 5 - wrong;
        return json(
          {
            code: "verification_code_invalid",
            message: "wrong",
            details: left > 0 ? { remainingAttempts: left } : undefined,
          },
          400,
        );
      }
      verification = { verified: true, available: true };
      return json({ ...BASE_ACCOUNT, emailVerification: verification });
    }
    if (url.startsWith("/admin/api/auth/activity")) return json({ items: [], nextCursor: null });
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl });
  client.setCsrfToken("t");
  return {
    client,
    calls,
    /** The server's mail pass ran: the code was accepted by the mail server. */
    markSent: () => {
      if (verification.pending) {
        verification = { ...verification, pending: { ...verification.pending, delivery: "SENT" } };
      }
    },
    markFailed: () => {
      if (verification.pending) {
        verification = {
          ...verification,
          pending: { ...verification.pending, delivery: "FAILED" },
        };
      }
    },
  };
}

function renderAccount(server: ReturnType<typeof fakeServer>, onError = vi.fn()) {
  render(
    <AccountSettings
      api={server.client}
      admin={{ roles: [], delegations: [], leaderGroups: [] }}
      onError={onError}
      onSignedOut={() => undefined}
    />,
  );
  return onError;
}

describe("Email verification on the account page", () => {
  it("TEST-VERIFY-007 shows the state of the address and offers the button only when it can work", async () => {
    // Unverified, mail usable: the button is there.
    let server = fakeServer({ verified: false, available: true });
    renderAccount(server);
    expect(text(await screen.findByTestId("account-email"))).toBe("alice@corp.example.com");
    expect(text(screen.getByTestId("email-verification-state"))).toBe("인증 안 됨");
    expect(screen.getByRole("button", { name: "인증하기" })).toBeTruthy();
    cleanup();

    // Unverified, no usable mail connection: the state only.
    server = fakeServer({ verified: false, available: false });
    renderAccount(server);
    await screen.findByTestId("account-email");
    expect(text(screen.getByTestId("email-verification-state"))).toBe("인증 안 됨");
    expect(screen.queryByRole("button", { name: "인증하기" })).toBeNull();
    cleanup();

    // Verified: the mark, no button.
    server = fakeServer({ verified: true, available: true });
    renderAccount(server);
    await screen.findByTestId("account-email");
    expect(text(screen.getByTestId("email-verification-state"))).toBe("인증됨");
    expect(screen.queryByRole("button", { name: "인증하기" })).toBeNull();
  });

  it("TEST-VERIFY-008 asks for a code, tells only what the server says, and closes once it verified", async () => {
    const server = fakeServer({ verified: false, available: true });
    renderAccount(server);
    fireEvent.click(await screen.findByRole("button", { name: "인증하기" }));
    const dialog = await screen.findByRole("dialog", { name: "이메일 인증" });
    expect(text(dialog)).toContain("alice@corp.example.com");
    // No code box before a code was asked for.
    expect(within(dialog).queryByLabelText("인증 코드 (6자리)")).toBeNull();

    fireEvent.click(within(dialog).getByRole("button", { name: "코드 보내기" }));
    const status = await within(dialog).findByTestId("email-delivery");
    // The server only queued it: the page does not say it was sent.
    expect(status.getAttribute("data-delivery")).toBe("QUEUED");
    expect(text(status)).not.toContain("받았습니다");
    expect(within(dialog).getByTestId("email-resend-wait")).toBeTruthy();
    expect(disabled(within(dialog).getByRole("button", { name: "다시 보내기" }))).toBe(true);

    const code = within(dialog).getByLabelText("인증 코드 (6자리)") as HTMLInputElement;
    // Only digits are kept, six at most.
    fireEvent.change(code, { target: { value: "12a3456789" } });
    expect(code.value).toBe("123456");
    expect(disabled(within(dialog).getByRole("button", { name: "확인" }))).toBe(false);
    fireEvent.change(code, { target: { value: "12345" } });
    expect(disabled(within(dialog).getByRole("button", { name: "확인" }))).toBe(true);

    // A wrong code says how many tries are left and keeps the dialog open.
    fireEvent.change(code, { target: { value: "000000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "확인" }));
    expect(text(await within(dialog).findByRole("alert"))).toContain("남은 시도 4번");
    expect(code.value).toBe("");

    fireEvent.change(code, { target: { value: "123456" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "확인" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(text(screen.getByTestId("email-verification-state"))).toBe("인증됨");
    expect(screen.queryByRole("button", { name: "인증하기" })).toBeNull();
    const confirms = server.calls.filter((c) => c.url.endsWith("/confirm"));
    expect(confirms.map((c) => c.body?.code)).toEqual(["000000", "123456"]);
  });

  it("TEST-VERIFY-009 follows the delivery of the code and says when it could not be sent", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const server = fakeServer({ verified: false, available: true });
      renderAccount(server);
      fireEvent.click(await screen.findByRole("button", { name: "인증하기" }));
      const dialog = await screen.findByRole("dialog");
      fireEvent.click(within(dialog).getByRole("button", { name: "코드 보내기" }));
      await within(dialog).findByTestId("email-delivery");

      server.markSent();
      await vi.advanceTimersByTimeAsync(3100);
      await waitFor(() =>
        expect(within(dialog).getByTestId("email-delivery").getAttribute("data-delivery")).toBe(
          "SENT",
        ),
      );
      expect(text(within(dialog).getByTestId("email-delivery"))).toContain(
        "메일 서버가 코드를 받았습니다",
      );

      // The wait before another code counts down on the page.
      await vi.advanceTimersByTimeAsync(61_000);
      await waitFor(() =>
        expect(disabled(within(dialog).getByRole("button", { name: "다시 보내기" }))).toBe(false),
      );

      fireEvent.click(within(dialog).getByRole("button", { name: "다시 보내기" }));
      await waitFor(() =>
        expect(within(dialog).getByTestId("email-delivery").getAttribute("data-delivery")).toBe(
          "QUEUED",
        ),
      );
      // The mail pass could not send it: the page follows the server's word.
      server.markFailed();
      await vi.advanceTimersByTimeAsync(3100);
      await waitFor(() =>
        expect(within(dialog).getByTestId("email-delivery").getAttribute("data-delivery")).toBe(
          "FAILED",
        ),
      );
      // Nothing to type when the code could not be sent.
      expect(within(dialog).queryByLabelText("인증 코드 (6자리)")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("TEST-VERIFY-010 reports a refused request as a failure and sends nothing else", async () => {
    const server = fakeServer(
      { verified: false, available: true },
      { refuseRequest: [409, "mail_unavailable"] },
    );
    const onError = renderAccount(server);
    fireEvent.click(await screen.findByRole("button", { name: "인증하기" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "코드 보내기" }));
    await waitFor(() => expect(onError).toHaveBeenCalled());
    const failure = onError.mock.calls[0][0] as { title: string; details: string[] };
    expect(failure.title).toBe("인증 코드를 요청하지 못했습니다.");
    expect(failure.details.join(" ")).toContain("메일 연결");
    expect(within(dialog).queryByLabelText("인증 코드 (6자리)")).toBeNull();
    // Closing needs no request of its own beyond reading the account again.
    // The X and the footer button both close it.
    fireEvent.click(within(dialog).getAllByRole("button", { name: "닫기" })[1]);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(server.calls.some((c) => c.url.endsWith("/confirm"))).toBe(false);
  });
});
