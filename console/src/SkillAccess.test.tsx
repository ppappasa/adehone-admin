import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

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


interface Row {
  id: string;
  loginId: string;
  status: "ACTIVE" | "REVOKED";
  skillAccess: boolean;
  skillAccessReason: string | null;
  version: number;
}

const listItem = (r: Row) => ({
  id: r.id,
  loginId: r.loginId,
  name: r.loginId,
  department: "Engineering",
  status: r.status,
  version: r.version,
  locked: false,
  skillAccess: r.skillAccess,
  roles: [],
  createdAt: "2026-12-01T00:00:00Z",
});

function open(failWith?: Response) {
  const rows: Row[] = [
    { id: "usr_a", loginId: "alice.kim", status: "ACTIVE", skillAccess: true, skillAccessReason: null, version: 4 },
    { id: "usr_b", loginId: "bob.lee", status: "ACTIVE", skillAccess: false, skillAccessReason: "스킬 반출 의심", version: 7 },
    { id: "usr_c", loginId: "carol.park", status: "REVOKED", skillAccess: true, skillAccessReason: null, version: 2 },
  ];
  const writes: { url: string; body: Record<string, unknown> }[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    if (init?.method && init.method !== "GET") {
      writes.push({ url, body: JSON.parse(String(init.body ?? "{}")) });
      if (failWith) return failWith;
      const contactOf = rows.find((r) => url === `/admin/api/users/${r.id}/contact`);
      if (contactOf) {
        return json({ email: `${contactOf.loginId}@corp.example.com`, phone: "+82 10-1234-5678" });
      }
      const match = /\/users\/(usr_\w+)\/skill-access$/.exec(url);
      const row = rows.find((r) => r.id === match?.[1]);
      if (row) {
        const body = JSON.parse(String(init.body)) as { allowed: boolean; reason?: string };
        row.skillAccess = body.allowed;
        row.skillAccessReason = body.allowed ? null : (body.reason ?? null);
        row.version += 1;
      }
      return new Response(null, { status: 200 });
    }
    const user = rows.find((r) => url === `/admin/api/users/${r.id}`);
    if (user) {
      return json({
        ...listItem(user),
        purpose: "사내 도구 개발",
        activeSessions: [],
        skillAccessReason: user.skillAccessReason,
        skillAccessChangedAt: user.skillAccess ? null : "2026-12-07T01:00:00Z",
        // Alice agreed with the text kept, Bob before copies were kept, Carol never signed up.
        termsVersion: user.id === "usr_c" ? null : "2026-12-v1",
        termsText: user.id === "usr_a" ? "<b>사내 정책</b> 준수\n두 번째 줄" : null,
        termsAgreedAt: user.id === "usr_c" ? null : "2026-12-01T00:00:00Z",
        // Masked by the server (ADR-0026); Carol was made before contact details were collected.
        emailMasked: user.id === "usr_c" ? null : `${user.loginId[0]}***@corp.example.com`,
        phoneMasked: user.id === "usr_c" ? null : "+** **-****-5678",
      });
    }
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
    if (url.startsWith("/admin/api/users")) {
      return json({ items: url.includes("PENDING") ? [] : rows.map(listItem) });
    }
    return json({ items: [] });
  });
  render(<App client={new AdminApiClient({ fetchImpl: withSession(fetchImpl) })} initialAdmin={ADMIN} />);
  fireEvent.click(screen.getByRole("button", { name: "사용자" }));
  const choose = async (loginId: string) => {
    fireEvent.click(await screen.findByText(loginId, { selector: "td span" }));
    await screen.findByRole("heading", { name: loginId, level: 2 });
  };
  return { writes, choose };
}

const state = () => screen.getByTestId("skill-access-state").textContent;

describe("User list status", () => {
  it("is shown once, in the status column, not again before the login ID", async () => {
    open();
    const row = (await screen.findByText("alice.kim", { selector: "td span" })).closest("tr")!;
    expect(row.cells[0]?.querySelector("svg")).toBeNull();
    expect(row.cells[2]?.querySelector("svg")).toBeTruthy();
    expect(row.cells[2]?.textContent).toBe("사용 승인");
    // A skill block is other information and keeps its badge next to the ID.
    const bob = (await screen.findByText("bob.lee", { selector: "td span" })).closest("tr")!;
    expect(within(bob.cells[0]!).getByTestId("skill-blocked-badge")).toBeTruthy();
  });
});

describe("Skill access permission on a user", () => {
  it("marks only blocked users in the list and shows the state and reason in the detail", async () => {
    const { choose } = open();
    await screen.findByText("bob.lee", { selector: "td span" });
    const badges = screen.getAllByTestId("skill-blocked-badge");
    expect(badges).toHaveLength(1);
    expect(badges[0].textContent).toBe("스킬 차단");

    await choose("alice.kim");
    expect(state()).toBe("허용");
    expect(screen.queryByText("차단 사유")).toBeNull();

    await choose("bob.lee");
    expect(state()).toBe("차단됨");
    expect(screen.getByText("차단 사유").nextElementSibling?.textContent).toBe("스킬 반출 의심");
  });

  it("needs a reason to block, sends it with the lock value and reloads the state", async () => {
    const { writes, choose } = open();
    await choose("alice.kim");
    fireEvent.click(screen.getByRole("button", { name: "스킬 사용 차단" }));

    const dialog = await screen.findByRole("dialog");
    const confirm = within(dialog).getByRole("button", { name: "차단 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "  반출 의심  " } });
    expect(confirm.disabled).toBe(false);
    fireEvent.click(confirm);

    await waitFor(() => expect(state()).toBe("차단됨"));
    expect(writes).toEqual([
      {
        url: "/admin/api/users/usr_a/skill-access",
        body: { version: 4, allowed: false, reason: "반출 의심" },
      },
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("차단 사유").nextElementSibling?.textContent).toBe("반출 의심");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("allows again after a plain confirmation without asking for a reason", async () => {
    const { writes, choose } = open();
    await choose("bob.lee");
    fireEvent.click(screen.getByRole("button", { name: "스킬 사용 허용" }));

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).queryByRole("textbox")).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "허용 확정" }));

    await waitFor(() => expect(state()).toBe("허용"));
    expect(writes).toEqual([
      { url: "/admin/api/users/usr_b/skill-access", body: { version: 7, allowed: true } },
    ]);
  });

  it("keeps the dialog open and says why when the server refuses", async () => {
    const { writes, choose } = open(
      json({ code: "version_conflict", message: "User was modified concurrently" }, 409)
    );
    await choose("alice.kim");
    fireEvent.click(screen.getByRole("button", { name: "스킬 사용 차단" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByRole("textbox"), { target: { value: "사유" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "차단 확정" }));

    expect(await within(dialog).findByRole("alert")).toBeTruthy();
    expect(writes).toHaveLength(1);
    expect(state()).toBe("허용");
  });

  it("offers no switch for an account that is not active", async () => {
    const { choose } = open();
    await choose("carol.park");
    expect(screen.queryByRole("button", { name: "스킬 사용 차단" })).toBeNull();
    expect(screen.queryByRole("button", { name: "스킬 사용 허용" })).toBeNull();
  });
});

describe("Contact details on a user", () => {
  it("shows them masked under the department, reveals them through the audited endpoint, and hides them again on another selection", async () => {
    const { choose, writes } = open();
    await choose("alice.kim");
    const email = screen.getByTestId("user-email");
    expect(email.textContent).toBe("a***@corp.example.com");
    expect(email.previousElementSibling?.textContent).toBe("이메일");
    expect(email.previousElementSibling?.previousElementSibling?.textContent).toBe("Engineering");
    expect(screen.getByTestId("user-phone").textContent).toBe("+** **-****-5678");
    fireEvent.click(screen.getByRole("button", { name: "연락처 보기" }));
    await waitFor(() =>
      expect(screen.getByTestId("user-email").textContent).toBe("alice.kim@corp.example.com")
    );
    expect(screen.getByTestId("user-phone").textContent).toBe("+82 10-1234-5678");
    expect(writes.map((w) => w.url)).toEqual(["/admin/api/users/usr_a/contact"]);

    await choose("bob.lee");
    expect(screen.getByTestId("user-email").textContent).toBe("b***@corp.example.com");
    await choose("carol.park");
    expect(screen.getByTestId("user-email").textContent).toBe("-");
    expect(screen.getByTestId("user-phone").textContent).toBe("-");
    expect(screen.queryByRole("button", { name: "연락처 보기" })).toBeNull();
  });

  it("keeps the masked values and reports a refused reveal at the top", async () => {
    const { choose } = open(
      new Response(JSON.stringify({ code: "forbidden", message: "Insufficient admin role" }), {
        status: 403,
        headers: { "Content-Type": "application/json" },
      })
    );
    await choose("alice.kim");
    fireEvent.click(screen.getByRole("button", { name: "연락처 보기" }));
    expect(await screen.findByText("연락처를 불러오지 못했습니다")).toBeTruthy();
    expect(screen.getByTestId("user-email").textContent).toBe("a***@corp.example.com");
  });
});

describe("Terms agreement on a user", () => {
  it("shows the version with a view button that opens the agreed text below, as plain text", async () => {
    const { choose } = open();
    await choose("alice.kim");
    expect(screen.getByTestId("terms-version").textContent).toBe("2026-12-v1");
    // The purpose sits on the line under its title, without a box of its own.
    expect(screen.getByText("사용 목적")).toBeTruthy();
    const purpose = screen.getByTestId("user-purpose");
    expect(purpose.textContent).toBe("사내 도구 개발");
    expect(purpose.className).not.toMatch(/border|bg-|rounded|p-3/);
    // It sits beside its title in the detail list, just before the terms row, like the approval
    // screen; its title is set like the other labels, and the version like the other values.
    const list = purpose.closest("dl")!;
    expect(list).toBe(screen.getByTestId("terms-version").closest("dl"));
    expect(purpose.previousElementSibling?.textContent).toBe("사용 목적");
    expect(purpose.nextElementSibling?.textContent).toBe("약관 동의");
    expect(purpose.className).not.toContain("col-span");
    // One line between the list and the decision flow: the flow draws it, the list does not.
    expect(list.className).not.toMatch(/border-y|border-b/);
    expect(screen.getByRole("region", { name: "처리 흐름" }).className).toContain("border-t");
    expect(screen.getByText("사용 목적").className).not.toMatch(/font-semibold|text-\[11\.5px\]/);
    expect(screen.getByTestId("terms-version").className).not.toContain("font-mono");
    // The agreement time is not shown next to the version.
    expect(screen.getByTestId("terms-version").parentElement!.querySelector("time")).toBeNull();
    expect(screen.queryByTestId("terms-text")).toBeNull();

    const view = screen.getByRole("button", { name: "약관 2026-12-v1 열람" });
    expect(view.textContent).toBe("열람");
    expect(view.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(view);
    const panel = screen.getByTestId("terms-text");
    expect(view.getAttribute("aria-expanded")).toBe("true");
    expect(panel.textContent).toContain("<b>사내 정책</b> 준수\n두 번째 줄");
    expect(panel.querySelector("b")).toBeNull();
    // Light sheet background, unlike the dark skill file viewer.
    expect(panel.className).toContain("bg-[var(--surface-sheet)]");
    expect(panel.className).not.toContain("monolith");

    fireEvent.click(within(panel).getByRole("button", { name: "약관 닫기" }));
    expect(screen.queryByTestId("terms-text")).toBeNull();
    fireEvent.click(view);
    fireEvent.click(view);
    expect(screen.queryByTestId("terms-text")).toBeNull();

    // Another user's detail starts closed.
    fireEvent.click(view);
    await choose("bob.lee");
    expect(screen.queryByTestId("terms-text")).toBeNull();
  });

  it("says when the agreed text was not kept, and shows a dash without an agreement", async () => {
    const { choose } = open();
    await choose("bob.lee");
    fireEvent.click(screen.getByRole("button", { name: "약관 2026-12-v1 열람" }));
    expect(screen.getByTestId("terms-text").textContent).toContain("약관 본문을 보관하지 않아");

    await choose("carol.park");
    expect(screen.queryByTestId("terms-version")).toBeNull();
    expect(screen.queryByRole("button", { name: /^약관 .* 열람$/ })).toBeNull();
  });
});
