import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type AdminSkillDeletionRequestDto,
  type ApiAdminRole,
} from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const HOSTILE = `<img src=x onerror=alert(1)> 정리`;

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, delegations: [], csrfToken: "t" };
}

const REQUEST: AdminSkillDeletionRequestDto = {
  id: "sdr_1",
  skillId: "pkg_1",
  skillName: "corp.guard",
  version: 3,
  ownerId: "usr_alice",
  ownerLoginId: "alice.dev",
  ownerName: "Alice",
  ownerStatus: "ACTIVE",
  requestedByLoginId: "alice.dev",
  reason: HOSTILE,
  latestVersionNumber: 2,
  stats: { downloadCount: 9, installerCount: 4, recentInstallerCount: 2 },
  hasPendingVersion: true,
  requestedAt: "2026-12-02T00:00:00Z",
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(
  options: { summary?: object; decision?: (url: string) => Response | Promise<Response> } = {}
) {
  const calls: Call[] = [];
  let decided = false;
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.includes("/approvals/summary")) {
      return json(options.summary ?? { pendingSkills: 1, pendingSkillDeletions: decided ? 0 : 2 });
    }
    if (url.startsWith("/admin/api/approvals/skill-deletions")) {
      return json({ items: decided ? [] : [REQUEST], total: decided ? 0 : 1 });
    }
    if (url.startsWith("/admin/api/approvals/skills")) return json({ items: [], total: 0 });
    if (url === "/admin/api/auth/reauth") return new Response(null, { status: 204 });
    if (method === "POST") {
      const response = await (options.decision?.(url) ?? new Response(null, { status: 204 }));
      if (response.ok) decided = true;
      return response;
    }
    return json({ items: [] });
  });
  return { calls, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

function pick(label: string, value: string) {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${label}:`) }));
  fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitemradio", { name: value }));
}

async function openDeletion(api = fakeApi(), roles: ApiAdminRole[] = ["SKILL_ADMIN"]) {
  const view = render(<App client={api.client} initialAdmin={adminWith(...roles)} />);
  await waitFor(() => expect(screen.getByTestId("pending-badge")).toBeTruthy());
  pick("구분", "폐기");
  return { ...api, ...view };
}

describe("Skill deletion requests in the approval screen", () => {
  it("counts versions and deletion requests in one badge, and shows the request as inert text", async () => {
    const { container, calls } = await openDeletion();
    expect(screen.getByTestId("pending-badge").textContent).toBe("3");
    fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));

    expect(calls.some((c) => c.url.startsWith("/admin/api/approvals/skill-deletions"))).toBe(true);
    expect(screen.getAllByText(HOSTILE).length).toBeGreaterThan(0);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("내려받은 사용자 4명, 내려받은 횟수 9회")).toBeTruthy();
    expect(screen.getByText(/검토 대기 중인 버전이 있습니다/)).toBeTruthy();
  });

  it("asks for the password before approving, then reloads only after the server confirms", async () => {
    let resolve: (r: Response) => void = () => {};
    const { calls } = await openDeletion(
      fakeApi({ decision: () => new Promise<Response>((r) => (resolve = r)) })
    );
    fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
    fireEvent.click(await screen.findByRole("button", { name: "폐기 승인" }));
    const dialog = screen.getByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "폐기 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText(/비밀번호/), { target: { value: "pw-1234" } });
    fireEvent.click(confirm);

    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/approve"))).toBe(true));
    expect(calls.find((c) => c.url === "/admin/api/auth/reauth")?.body).toEqual({ password: "pw-1234" });
    const post = calls.find((c) => c.url.endsWith("/approve"));
    expect(post?.url).toBe("/admin/api/skills/pkg_1/deletion-requests/sdr_1/approve");
    expect(post?.body).toEqual({ version: 3 });
    // Nothing is claimed before the server answers.
    expect(screen.queryByText("대기 중인 폐기 요청이 없습니다.")).toBeNull();

    resolve(new Response(null, { status: 204 }));
    expect(await screen.findByText("대기 중인 폐기 요청이 없습니다.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("requires a reason to reject", async () => {
    const { calls } = await openDeletion();
    fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
    fireEvent.click(await screen.findByRole("button", { name: "반려 사유 입력" }));
    const dialog = screen.getByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "반려 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "아직 사용 중" } });
    fireEvent.click(confirm);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const post = calls.find((c) => c.url.endsWith("/reject"));
    expect(post?.url).toBe("/admin/api/skills/pkg_1/deletion-requests/sdr_1/reject");
    expect(post?.body).toEqual({ version: 3, reason: "아직 사용 중" });
  });

  it("reloads and explains when the request was already decided", async () => {
    const { calls } = await openDeletion(
      fakeApi({ decision: () => json({ code: "deletion_request_closed", message: "x" }, 409) })
    );
    fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
    fireEvent.click(await screen.findByRole("button", { name: "반려 사유 입력" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), { target: { value: "사유" } });
    const before = calls.filter((c) => c.url.startsWith("/admin/api/approvals/skill-deletions")).length;
    fireEvent.click(within(dialog).getByRole("button", { name: "반려 확정" }));

    expect(await screen.findByText(/이미 처리되었거나 취소된 요청/)).toBeTruthy();
    await waitFor(() =>
      expect(calls.filter((c) => c.url.startsWith("/admin/api/approvals/skill-deletions")).length).toBeGreaterThan(before)
    );
  });

  it("offers no deletion filter to a deputy, who cannot decide deletions", async () => {
    const api = fakeApi({ summary: { pendingSkills: 2 } });
    render(
      <App
        client={api.client}
        initialAdmin={{ ...adminWith(), delegations: ["skill"] }}
      />
    );
    await waitFor(() => expect(screen.getByTestId("pending-badge").textContent).toBe("2"));
    fireEvent.click(screen.getByRole("button", { name: /^구분:/ }));
    const menu = screen.getByRole("menu");
    expect(within(menu).queryByRole("menuitemradio", { name: "폐기" })).toBeNull();
    expect(within(menu).getByRole("menuitemradio", { name: "신규" })).toBeTruthy();
  });
});
