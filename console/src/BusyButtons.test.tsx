import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ActionConfirmModal } from "./components/ActionConfirmModal";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const ADMIN: AdminMeResponse = {
  id: "usr_admin",
  loginId: "sysadmin",
  name: "System Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
};

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

const person = (id: string, loginId: string, status: "ACTIVE" | "REVOKED") => ({
  id,
  loginId,
  name: loginId,
  departmentId: "dep_1",
  status,
  version: 1,
  locked: false,
  skillAccess: true,
  roles: [],
  createdAt: "2026-12-01T00:00:00Z",
});

const USERS = [person("usr_a", "alice.kim", "REVOKED"), person("usr_b", "bob.lee", "ACTIVE")];
const ONE_CLICK = ["재승인", "비밀번호 초기화", "세션 강제 종료", "잠금 해제"];

function open() {
  let release: (r: Response) => void = () => {};
  let changed = false;
  const writes: string[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    if (init?.method && init.method !== "GET") {
      writes.push(`${init.method} ${url}`);
      const response = await new Promise<Response>((r) => (release = r));
      changed = true;
      return response;
    }
    const user = USERS.find((u) => url === `/admin/api/users/${u.id}`);
    if (user) {
      return json({
        ...user,
        purpose: "",
        devices: [],
        lockedUntil: "2099-01-01T00:00:00Z",
        activeSessions: changed ? [] : [{ id: "ses_1", deviceId: "dev_1", expiresAt: "9999999999" }],
      });
    }
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
    if (url.startsWith("/admin/api/users")) {
      return json({ items: url.includes("PENDING") ? [] : USERS });
    }
    return json({ items: [] });
  });
  render(<App client={new AdminApiClient({ fetchImpl })} initialAdmin={ADMIN} />);
  fireEvent.click(screen.getByRole("button", { name: "사용자" }));
  const choose = async (loginId: string) => {
    fireEvent.click(await screen.findByText(loginId, { selector: "td span" }));
    await screen.findByRole("heading", { name: loginId, level: 2 });
  };
  return { writes, choose, answer: (r: Response) => release(r) };
}

const button = (label: string) =>
  screen.getByRole("button", { name: new RegExp(`^${label}(\\s*,|$)`) }) as HTMLButtonElement;
const sessions = () => screen.getByText("활성 세션").nextElementSibling?.textContent;

describe("One-click actions on a user", () => {
  it("locks all four while one runs and marks only that one with a circle", async () => {
    const { writes, choose, answer } = open();
    await choose("alice.kim");

    fireEvent.click(button("재승인"));
    fireEvent.click(button("재승인"));
    expect(ONE_CLICK.map((label) => button(label).disabled)).toEqual([true, true, true, true]);
    expect(ONE_CLICK.map((label) => button(label).getAttribute("aria-busy"))).toEqual([
      "true",
      null,
      null,
      null,
    ]);
    expect(button("재승인").textContent).toBe("재승인, 처리 중...");
    expect(screen.getAllByTestId("busy-circle")).toHaveLength(1);
    expect(writes).toEqual(["POST /admin/api/users/usr_a/reinstate"]);

    answer(new Response(null, { status: 200 }));
    await waitFor(() => expect(button("재승인").disabled).toBe(false));
    expect(screen.queryByTestId("busy-circle")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("reloads the detail after sessions are ended, so the count shows it", async () => {
    const { choose, answer } = open();
    await choose("bob.lee");
    expect(sessions()).toBe("1건");

    fireEvent.click(button("세션 강제 종료"));
    expect(sessions()).toBe("1건");
    answer(new Response(null, { status: 204 }));
    await waitFor(() => expect(sessions()).toBe("0건"));
  });

  it("reloads the detail after a password reset", async () => {
    const { choose, answer } = open();
    await choose("bob.lee");
    fireEvent.click(button("비밀번호 초기화"));
    answer(json({ temporaryPassword: "Temp-1234!", expiresAt: "2026-12-05T00:00:00Z" }));
    expect(await screen.findByRole("dialog")).toBeTruthy();
    await waitFor(() => expect(sessions()).toBe("0건"));
  });

  it("does not jump back to a user left behind when the answer arrives late", async () => {
    const { choose, answer } = open();
    await choose("bob.lee");
    fireEvent.click(button("세션 강제 종료"));
    await choose("alice.kim");
    // Still locked, but the circle belongs to the other user's button.
    expect(button("세션 강제 종료").disabled).toBe(true);
    expect(screen.queryByTestId("busy-circle")).toBeNull();

    answer(new Response(null, { status: 204 }));
    await waitFor(() => expect(button("세션 강제 종료").disabled).toBe(false));
    expect(screen.getByRole("heading", { name: "alice.kim", level: 2 })).toBeTruthy();
  });
});

describe("Confirmation dialog while submitting", () => {
  it("keeps the confirm label and adds a circle", () => {
    render(
      <ActionConfirmModal
        title="t"
        description="d"
        confirmLabel="삭제 확정"
        submitting
        onCancel={() => {}}
        onConfirm={() => {}}
      />
    );
    const confirm = screen.getByRole("button", { name: /^삭제 확정/ }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    expect(confirm.getAttribute("aria-busy")).toBe("true");
    expect(within(confirm).getByTestId("busy-circle")).toBeTruthy();
    expect(confirm.textContent).toBe("삭제 확정, 처리 중...");
  });
});
