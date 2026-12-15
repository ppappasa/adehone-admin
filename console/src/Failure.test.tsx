import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { describeFailure, explainFailure } from "./lib/admin-errors";
import { AdminApiClient, ApiClientError, type AdminMeResponse } from "./lib/api-client";
import { json, signupsAsUserQueue } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  window.sessionStorage.clear();
  vi.unstubAllGlobals();
});

const refused = (code: string, status = 409) => new ApiClientError(status, { code, message: "x" });

describe("Failure wording", () => {
  it("gives the reason and what to do on separate lines", () => {
    expect(describeFailure(refused("version_conflict"), "T").details).toEqual([
      "다른 곳에서 먼저 변경되어 처리하지 않았습니다.",
      "다시 불러온 내용을 확인해 주세요.",
    ]);
    expect(describeFailure(refused("forbidden", 403), "T").details).toEqual([
      "이 작업을 수행할 관리자 권한이 없습니다.",
      "필요한 권한이 있는지 시스템 관리자에게 확인해 주세요.",
    ]);
    expect(describeFailure(refused("forbidden", 403), "T", "en").details).toEqual([
      "Insufficient administrator role for this action.",
      "Ask a system administrator whether you have the required role.",
    ]);
  });

  it("never exceeds three detail lines and always has at least one", () => {
    const codes = ["unknown_code", "http_error", "too_many_attempts", "owner_not_active"];
    for (const code of codes) {
      for (const lang of ["ko", "en"] as const) {
        const { details } = describeFailure(refused(code, 500), "T", lang, "note");
        expect(details.length).toBe(3);
        expect(details.at(-1)).toBe("note");
      }
    }
    expect(explainFailure("T", "하나. 둘. 셋. 넷.").details).toEqual(["하나.", "둘.", "셋."]);
  });

  it("does not claim what happened when the server did not answer", () => {
    expect(describeFailure(new TypeError("network"), "T").details).toEqual([
      "서버의 응답을 확인하지 못했습니다.",
      "네트워크 연결을 확인하고 새로고침해 현재 상태를 확인해 주세요.",
    ]);
  });
});

const ADMIN: AdminMeResponse = {
  id: "usr_admin",
  loginId: "sysadmin",
  name: "System Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
};


const person = (id: string, loginId: string, status: "ACTIVE" | "PENDING") => ({
  id,
  loginId,
  name: loginId,
  department: "Engineering",
  status,
  version: 1,
  locked: false,
  skillAccess: true,
  roles: [],
  createdAt: "2026-12-01T00:00:00Z",
});

const lines = (alert: HTMLElement) => [...alert.querySelectorAll("p")].map((p) => p.textContent);

describe("Failure banner", () => {
  const PENDING = [person("usr_a", "alice.kim", "PENDING"), person("usr_b", "bob.lee", "PENDING")];

  function open(options: {
    approve?: (url: string) => Response;
    bulk?: unknown;
    failReload?: boolean;
  }) {
    let decided = false;
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      if (init?.method === "POST") {
        decided = true;
        if (url.includes("bulk-approve")) return json(options.bulk);
        return options.approve?.(url) ?? new Response(null, { status: 200 });
      }
      if (url.includes("/approvals/summary")) return json({ pendingUsers: 2 });
      const detail = PENDING.find((u) => url === `/admin/api/users/${u.id}`);
      if (detail) return json({ ...detail, purpose: "", activeSessions: [] });
      if (url.startsWith("/admin/api/users?") && decided && options.failReload) {
        return json({ code: "internal_error", message: "x" }, 500);
      }
      if (url.startsWith("/admin/api/users?")) return json({ items: PENDING });
      return json({ items: [] });
    });
    return render(<App client={new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchImpl)) })} initialAdmin={ADMIN} />);
  }

  /** Opens the signup's detail and approves it there; the list has no per-row decision. */
  async function approveFromDetail(loginId: string) {
    fireEvent.click(await screen.findByText(loginId, { selector: "td.font-mono" }));
    await waitFor(() =>
      expect(within(screen.getByTestId("inspector-header")).getAllByText(loginId).length).toBeGreaterThan(0)
    );
    fireEvent.click(screen.getByRole("button", { name: "승인 확정" }));
  }

  it("heads the sheet with a title and details, stays until closed, and shows the newest", async () => {
    const { container } = open({
      approve: (url) =>
        url.includes("usr_a")
          ? json({ code: "version_conflict", message: "x" }, 409)
          : json({ code: "forbidden", message: "x" }, 403),
    });
    await approveFromDetail("alice.kim");
    const alert = await screen.findByRole("alert");
    expect(container.querySelector("main")!.firstElementChild!.contains(alert)).toBe(true);
    expect(lines(alert)).toEqual([
      "alice.kim 가입 신청을 승인하지 못했습니다.",
      "다른 곳에서 먼저 변경되어 처리하지 않았습니다.",
      "다시 불러온 내용을 확인해 주세요.",
    ]);

    // Choosing another row or screen does not take it away.
    fireEvent.click(screen.getByText("bob.lee", { selector: "td.font-mono" }));
    fireEvent.click(screen.getByRole("button", { name: "감사 로그" }));
    fireEvent.click(screen.getByRole("button", { name: /^사용자 결재/ }));
    expect(screen.getByRole("alert")).toBeTruthy();

    await approveFromDetail("bob.lee");
    await waitFor(() =>
      expect(lines(screen.getByRole("alert"))[0]).toBe("bob.lee 가입 신청을 승인하지 못했습니다.")
    );
    expect(screen.getAllByRole("alert")).toHaveLength(1);

    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: "알림 닫기" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says the change was applied when only the reload afterwards failed", async () => {
    open({ failReload: true });
    await approveFromDetail("alice.kim");
    expect(lines(await screen.findByRole("alert"))).toEqual([
      "처리한 뒤 화면을 다시 불러오지 못했습니다.",
      "요청한 변경은 서버에 적용되었습니다.",
      "서버 내부 오류가 발생했습니다.",
      "잠시 후 다시 시도해 주세요.",
    ]);
    expect(screen.queryByText(/승인하지 못했습니다/)).toBeNull();
  });

  it("counts and names who was refused in a bulk approval", async () => {
    open({
      bulk: {
        results: [
          { userId: "usr_a", ok: true },
          { userId: "usr_b", ok: false, errorCode: "version_conflict" },
        ],
      },
    });
    fireEvent.click(await screen.findByRole("checkbox", { name: "alice.kim 선택" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "bob.lee 선택" }));
    fireEvent.click(screen.getByRole("button", { name: "선택 승인 (2)" }));
    expect(lines(await screen.findByRole("alert"))).toEqual([
      "가입 신청 2건 중 1건을 승인하지 못했습니다.",
      "다른 곳에서 먼저 변경되어 처리하지 않았습니다.",
      "다시 불러온 내용을 확인해 주세요.",
      "대상: bob.lee",
    ]);
  });
});

const SECRET = "Temp-9f3k-Secret!";

describe("Temporary password dialog", () => {
  async function reset(response: () => Promise<Response>) {
    const alice = person("usr_alice", "alice.kim", "ACTIVE");
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.includes("/password-reset")) return response();
      if (url === "/admin/api/users/usr_alice") {
        return json({ ...alice, purpose: "", activeSessions: [] });
      }
      if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
      if (url.startsWith("/admin/api/users")) {
        return json({ items: url.includes("PENDING") ? [] : [alice] });
      }
      return json({ items: [] });
    });
    render(<App client={new AdminApiClient({ fetchImpl: withSession(signupsAsUserQueue(fetchImpl)) })} initialAdmin={ADMIN} />);
    fireEvent.click(screen.getByRole("button", { name: "사용자" }));
    fireEvent.click(await screen.findByText("alice.kim", { selector: "td span" }));
    fireEvent.click(await screen.findByRole("button", { name: "비밀번호 초기화" }));
  }

  const issued = () =>
    Promise.resolve(json({ temporaryPassword: SECRET, expiresAt: "2026-12-05T00:00:00Z" }));

  it("reveals the password in a dialog that stays until closed and stores nothing", async () => {
    const writeText = vi.fn(async () => {});
    vi.stubGlobal("navigator", { clipboard: { writeText } });
    await reset(issued);
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("alice.kim 계정의 비밀번호를 초기화하고");
    expect(within(dialog).getByText(SECRET)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(JSON.stringify({ ...window.localStorage, ...window.sessionStorage })).not.toContain(SECRET);

    const copy = within(dialog).getByRole("button", { name: "복사" });
    expect(document.activeElement).toBe(copy);
    expect(within(dialog).queryByText("복사했습니다.")).toBeNull();
    fireEvent.click(copy);
    expect(await within(dialog).findByText("복사했습니다.")).toBeTruthy();
    expect(writeText).toHaveBeenCalledWith(SECRET);

    fireEvent.click(within(dialog).getByRole("button", { name: "닫기" }));
    expect(screen.queryByText(SECRET)).toBeNull();
  });

  it("says so when the browser cannot copy", async () => {
    vi.stubGlobal("navigator", {});
    await reset(issued);
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "복사" }));
    expect(await within(dialog).findByText(/복사하지 못했습니다/)).toBeTruthy();
    expect(within(dialog).queryByText("복사했습니다.")).toBeNull();
  });

  it("names the account when the reset is refused", async () => {
    await reset(async () => json({ code: "forbidden", message: "x" }, 403));
    expect(lines(await screen.findByRole("alert"))[0]).toBe(
      "alice.kim 계정의 비밀번호를 초기화하지 못했습니다."
    );
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
