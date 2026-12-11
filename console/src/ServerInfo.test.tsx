import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse, type ApiAdminRole } from "./lib/api-client";
import { json } from "./testing/json";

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

function fakeServer(options: { refuseStatus?: boolean } = {}) {
  const urls: string[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input) => {
    const url = String(input);
    urls.push(url);
    if (url === "/admin/api/system/status") {
      if (options.refuseStatus) {
        return json({ code: "service_unavailable", message: "unavailable" }, 503);
      }
      return json({
        serverVersion: "0.9.1",
        masterKeyKid: "mk_2026_12",
        dbEngine: "sqlite-wal",
        uptimeSeconds: 3600,
      });
    }
    if (url === "/admin/api/auth/session") return json({ idleMinutes: 30, remainingSeconds: 1800 });
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 0, pendingSkills: 0, pendingSkillDeletions: 0 });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl });
  client.setCsrfToken("t");
  return { client, urls };
}

function openServerInfo() {
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
  fireEvent.click(within(nav).getByRole("button", { name: "서버 정보" }));
}

describe("Server information (issue #64)", () => {
  it("is no longer shown at the top of the rail", async () => {
    const api = fakeServer();
    render(<App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />);
    await screen.findByRole("navigation", { name: "관리 메뉴" });

    for (const text of ["사내 서버 정상", "마스터 키", "저장소", "mk_2026_12", "v0.9.1"]) {
      expect(screen.queryByText(text)).toBeNull();
    }
    expect(document.querySelector("aside")?.innerHTML).not.toContain("monolith");
    // Nothing asks for it until the settings page is opened.
    expect(api.urls).not.toContain("/admin/api/system/status");
  });

  it.each([["SYSTEM_ADMIN"], ["AUDITOR"]] as const)(
    "shows the version, master key and storage in the settings for %s",
    async (role) => {
      const api = fakeServer();
      render(<App client={api.client} initialAdmin={signedIn([role])} />);
      openServerInfo();

      expect(await screen.findByRole("heading", { name: "서버 정보" })).toBeTruthy();
      const info = await screen.findByTestId("server-info");
      const rows = within(info)
        .getAllByRole("definition")
        .map((dd) => dd.textContent);
      expect(rows).toEqual(["v0.9.1", "mk_2026_12", "sqlite-wal"]);
      expect(within(info).getByText("버전")).toBeTruthy();
      expect(within(info).getByText("마스터 키")).toBeTruthy();
      expect(within(info).getByText("저장소")).toBeTruthy();
    }
  );

  it("is not offered to roles the server does not let read it", () => {
    for (const role of ["USER_ADMIN", "SKILL_ADMIN"] as const) {
      const api = fakeServer();
      render(<App client={api.client} initialAdmin={signedIn([role])} />);
      fireEvent.click(screen.getByRole("button", { name: "설정" }));
      const nav = screen.getByRole("navigation", { name: "설정 메뉴" });
      expect(within(nav).queryByRole("button", { name: "서버 정보" })).toBeNull();
      cleanup();
    }
  });

  it("reports a failure to load and shows no made-up values", async () => {
    const api = fakeServer({ refuseStatus: true });
    render(<App client={api.client} initialAdmin={signedIn(["AUDITOR"])} />);
    openServerInfo();

    expect(await screen.findByText("서버 정보를 불러오지 못했습니다.")).toBeTruthy();
    expect(screen.queryByTestId("server-info")).toBeNull();
    expect(screen.queryByText("sqlite-wal")).toBeNull();
  });
});
