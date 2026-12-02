import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";

afterEach(() => {
  cleanup();
});

const mockAdmin: AdminMeResponse = {
  id: "usr_admin",
  loginId: "sysadmin",
  name: "System Admin",
  roles: ["SYSTEM_ADMIN"],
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

  it("never shows premature completion copy before server confirms approval", async () => {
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
              departmentId: "dep_1",
              status: "PENDING",
              version: 1,
              locked: false,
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

    resolveApprove!();
    await waitFor(() => {
      expect(screen.getByText(/alice\.kim 사용자를 승인했습니다/)).toBeTruthy();
    });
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
      expect(shell.style.getPropertyValue("--active-rail-width")).toBe("var(--rail-width)");
      expect(screen.getByRole("button", { name: "사이드바 접기" })).toBeTruthy();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
