import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { SignupApi } from "./signup/api";
import { SignupPage } from "./signup/SignupPage";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  vi.restoreAllMocks();
});

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

function userOf(overrides: Partial<AdminMeResponse> = {}): AdminMeResponse {
  return {
    id: "usr_me",
    loginId: "me.user",
    name: "Me User",
    roles: [],
    delegations: [],
    leaderGroups: [],
    memberGroupCount: 0,
    csrfToken: "csrf-token",
    ...overrides,
  };
}

function menuLabels() {
  const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
  return within(nav)
    .getAllByRole("button")
    .map((b) => b.getAttribute("title")?.split(",")[0]);
}

describe("Groups & Scoped Approvals UI (#96)", () => {
  it("lands a regular active user on Groups and lets them submit a group creation request", async () => {
    const calls: { method: string; url: string; body?: unknown }[] = [];
    let requests: unknown[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });

      if (url === "/admin/api/auth/me") return json(userOf());
      if (url.startsWith("/admin/api/groups/requests") && method === "POST") {
        const created = {
          id: "greq_1",
          kind: "CREATE",
          requestedName: body.name,
          requestedDescription: body.description ?? null,
          requesterId: "usr_me",
          requesterLoginId: "me.user",
          requesterName: "Me User",
          requesterStatus: "ACTIVE",
          requestLeader: Boolean(body.requestLeader),
          reason: body.reason,
          status: "PENDING",
          version: 1,
          createdAt: "2026-12-16T01:00:00Z",
        };
        requests = [created];
        return json(created, 201);
      }
      if (url === "/admin/api/groups/summary") {
        return json({
          total: 0,
          active: 0,
          inactive: 0,
          leaderAssigned: 0,
          leaderUnassigned: 0,
          deletionPending: 0,
        });
      }
      if (url.startsWith("/admin/api/groups/requests")) {
        return json({ items: requests, total: requests.length });
      }
      if (url.startsWith("/admin/api/groups")) {
        return json({ items: [], total: 0 });
      }
      return json({ items: [], total: 0 });
    });

    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={userOf()} />);

    expect(menuLabels()).toEqual(["그룹"]);
    expect(screen.getByRole("heading", { name: "그룹" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "그룹 생성" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "그룹 생성 요청" }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("그룹명"), { target: { value: "AI 플랫폼팀" } });
    fireEvent.change(within(dialog).getByLabelText("요청 사유 (필수)"), {
      target: { value: "사내 AI 스킬 공유를 위한 그룹입니다." },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "요청 제출" }));

    await waitFor(() =>
      expect(calls.some((c) => c.method === "POST" && c.url === "/admin/api/groups/requests")).toBe(
        true
      )
    );
    const sent = calls.find((c) => c.method === "POST" && c.url === "/admin/api/groups/requests");
    expect(sent?.body).toMatchObject({
      name: "AI 플랫폼팀",
      reason: "사내 AI 스킬 공유를 위한 그룹입니다.",
      requestLeader: true,
    });
    expect(await screen.findByText("AI 플랫폼팀")).toBeTruthy();
  });

  it("lets a global admin search initial leader on create, inspect group, assign leader, and remove member with trash icon", async () => {
    const calls: { method: string; url: string; body?: unknown }[] = [];
    let groupState = {
      id: "grp_1",
      name: "프론트엔드팀",
      description: "웹 콘솔 개발",
      leader: null as { id: string; loginId: string; name: string } | null,
      memberCount: 1,
      skillCount: 0,
      isLeader: false,
      isMember: false,
      hasPendingDeletionRequest: false,
      status: "ACTIVE",
      version: 1,
      createdAt: "2026-12-16T00:00:00Z",
      updatedAt: "2026-12-16T00:00:00Z",
    };
    let members = [
      {
        userId: "usr_dev",
        loginId: "dev.park",
        name: "박개발",
        isLeader: false,
        addedAt: "2026-12-16T00:01:00Z",
      },
    ];

    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });

      if (url === "/admin/api/auth/me") return json(userOf({ roles: ["SYSTEM_ADMIN"] }));
      if (url.includes("/approvals/summary")) {
        return json({ pendingUsers: 0, pendingUserDeletions: 0, pendingGroupRequests: 0 });
      }
      if (url.startsWith("/admin/api/users?status=ACTIVE")) {
        return json({
          items: [
            {
              id: "usr_lead",
              loginId: "lead.kim",
              name: "김리더",
              status: "ACTIVE",
              version: 1,
              locked: false,
              skillAccess: true,
              roles: [],
              createdAt: "2026-12-16T00:00:00Z",
            },
          ],
          total: 1,
        });
      }
      if (url.startsWith("/admin/api/groups/grp_1/member-candidates")) {
        return json({
          items: [
            { id: "usr_lead", loginId: "lead.kim", name: "김리더" },
            { id: "usr_dev", loginId: "dev.park", name: "박개발" },
          ],
        });
      }
      if (url === "/admin/api/groups" && method === "POST") {
        groupState = {
          ...groupState,
          id: "grp_new",
          name: body.name,
          leader: body.leaderUserId ? { id: "usr_lead", loginId: "lead.kim", name: "김리더" } : null,
        };
        return json({ group: groupState, members: [], skills: [] }, 201);
      }
      if (url === "/admin/api/groups/grp_1/leader" && method === "PUT") {
        groupState = {
          ...groupState,
          leader: { id: "usr_lead", loginId: "lead.kim", name: "김리더" },
          memberCount: 2,
          version: 2,
        };
        members = [
          {
            userId: "usr_lead",
            loginId: "lead.kim",
            name: "김리더",
            isLeader: true,
            addedAt: "2026-12-16T00:05:00Z",
          },
          ...members,
        ];
        return json({ group: groupState, members, skills: [] });
      }
      if (url === "/admin/api/groups/grp_1/members/usr_dev" && method === "DELETE") {
        members = members.filter((m) => m.userId !== "usr_dev");
        groupState = { ...groupState, memberCount: members.length, version: 3 };
        return json({ group: groupState, members, skills: [] });
      }
      if (url === "/admin/api/approvals/history/group/grp_1") {
        return json({
          targetType: "group",
          targetId: "grp_1",
          targetDeleted: false,
          name: "프론트엔드팀",
          version: groupState.version,
          group: { deleted: false, leaderLoginId: groupState.leader?.loginId ?? null },
          entries: [
            {
              id: "aud_create_1",
              action: "CREATED",
              actorLoginId: "me.user",
              actorName: "Me User",
              createdAt: "2026-12-16T00:00:00Z",
            },
          ],
          profileChanges: groupState.leader
            ? [
                {
                  id: "aud_leader_1",
                  createdAt: "2026-12-16T00:05:00Z",
                  fields: ["groupLeader"],
                  actorLoginId: "me.user",
                  actorName: "Me User",
                },
              ]
            : [],
        });
      }
      if (url === "/admin/api/groups/summary") {
        return json({
          total: 1,
          active: 1,
          inactive: 0,
          leaderAssigned: groupState.leader ? 1 : 0,
          leaderUnassigned: groupState.leader ? 0 : 1,
          deletionPending: 0,
        });
      }
      if (url === "/admin/api/groups/grp_1") {
        return json({ group: groupState, members, skills: [] });
      }
      if (url.startsWith("/admin/api/groups")) {
        return json({ items: [groupState], total: 1 });
      }
      return json({ items: [], total: 0 });
    });

    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={userOf({ roles: ["SYSTEM_ADMIN"] })} />);

    fireEvent.click(screen.getByRole("button", { name: "그룹" }));

    // Header KPI pill shows total/active/inactive, conditional banner shows unassigned leader count, and list uses `view=all`.
    const summaryPill = await screen.findByTestId("group-summary");
    expect(summaryPill.textContent).toContain("1개");
    expect(within(summaryPill).getByText("활성화")).toBeTruthy();
    expect(within(summaryPill).getByText("비활성화")).toBeTruthy();
    const banner = await screen.findByTestId("group-unassigned-banner");
    expect(within(banner).getByText("리더 미지정 1개")).toBeTruthy();
    expect(banner.className).toContain("border-y");
    expect(calls.some((c) => c.method === "GET" && c.url === "/admin/api/groups?view=all")).toBe(
      true
    );

    // Filter by unassigned leader sends `leader=unassigned`, then reset back to all.
    fireEvent.click(screen.getByRole("button", { name: "리더: 전체" }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: "리더 미지정" }));
    await waitFor(() =>
      expect(
        calls.some(
          (c) => c.method === "GET" && c.url === "/admin/api/groups?view=all&leader=unassigned"
        )
      ).toBe(true)
    );
    fireEvent.click(screen.getByRole("button", { name: "리더: 리더 미지정" }));
    fireEvent.click(await screen.findByRole("menuitemradio", { name: "전체" }));

    // 1. Create group modal searches initial leader via ACTIVE users endpoint.
    fireEvent.click(screen.getByRole("button", { name: "그룹 생성" }));
    const dialog = await screen.findByRole("dialog");
    const initLeaderInput = within(dialog).getByRole("combobox", { name: "그룹 리더 (선택)" });
    fireEvent.focus(initLeaderInput);
    expect(await within(dialog).findByRole("option", { name: /김리더/ })).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "취소" }));

    // 2. Inspect existing group, verify member row has trash icon & NO "리더 지정" row button.
    fireEvent.click(await screen.findByText("프론트엔드팀"));
    const header = await screen.findByTestId("inspector-header");
    expect(within(header).getByText("리더 미지정")).toBeTruthy();
    expect(
      screen.getByText("리더 미지정 상태에서는 이 그룹의 가입·스킬 결재를 관리자가 대신 처리합니다.")
    ).toBeTruthy();

    const memberRow = (await screen.findByText("박개발")).closest("li")!;
    expect(within(memberRow).queryByRole("button", { name: "리더 지정" })).toBeNull();
    const trashBtn = within(memberRow).getByRole("button", { name: "박개발 (dev.park) 제외" });

    // 3. Assign leader using /admin/api/groups/grp_1/member-candidates.
    fireEvent.click(screen.getByRole("button", { name: "리더 지정" }));
    const combo = screen.getByRole("combobox", { name: "리더로 지정할 사용자 검색" });
    fireEvent.focus(combo);
    fireEvent.mouseDown(await screen.findByRole("option", { name: /김리더/ }));
    fireEvent.click(screen.getByRole("button", { name: "저장" }));

    await waitFor(() =>
      expect(calls.some((c) => c.method === "PUT" && c.url === "/admin/api/groups/grp_1/leader")).toBe(
        true
      )
    );
    expect(await within(screen.getByTestId("inspector-header")).findByText("리더 지정됨")).toBeTruthy();
    expect(
      screen.queryByText(
        "리더 미지정 상태에서는 이 그룹의 가입·스킬 결재를 관리자가 대신 처리합니다."
      )
    ).toBeNull();
    await waitFor(() =>
      expect(screen.queryByTestId("group-unassigned-banner")).toBeNull()
    );

    // Group DecisionFlow shows direct creation and expands to show leader assignment.
    const flow = await screen.findByRole("region", { name: "처리 흐름" });
    expect(await within(flow).findByText("그룹 생성")).toBeTruthy();
    fireEvent.click(await within(flow).findByRole("button", { name: "전체 보기 (2건)" }));
    expect(await within(flow).findByText(/그룹 리더/)).toBeTruthy();

    // 4. Remove member via trash icon button.
    fireEvent.click(trashBtn);
    await waitFor(() =>
      expect(
        calls.some(
          (c) => c.method === "DELETE" && c.url === "/admin/api/groups/grp_1/members/usr_dev"
        )
      ).toBe(true)
    );
  });

  it("navigates to Users detail when clicking a member and to Skills detail when clicking a deployed skill", async () => {
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url === "/admin/api/auth/me") return json(userOf({ roles: ["SYSTEM_ADMIN"] }));
      if (url.includes("/approvals/summary")) {
        return json({ pendingUsers: 0, pendingUserDeletions: 0, pendingGroupRequests: 0 });
      }
      if (url === "/admin/api/approvals/history/group/grp_1") {
        return json({
          targetType: "group",
          targetId: "grp_1",
          targetDeleted: false,
          name: "프론트엔드팀",
          version: 1,
          group: { deleted: false, leaderLoginId: "lead.kim" },
          entries: [],
          profileChanges: [],
        });
      }
      if (url === "/admin/api/groups/summary") {
        return json({
          total: 1,
          active: 1,
          inactive: 0,
          leaderAssigned: 1,
          leaderUnassigned: 0,
          deletionPending: 0,
        });
      }
      if (url === "/admin/api/groups/grp_1") {
        return json({
          group: {
            id: "grp_1",
            name: "프론트엔드팀",
            description: "UI 팀",
            leader: { id: "usr_lead", loginId: "lead.kim", name: "김리더" },
            memberCount: 1,
            skillCount: 1,
            isLeader: false,
            isMember: false,
            hasPendingDeletionRequest: false,
            status: "ACTIVE",
            version: 1,
            createdAt: "2026-12-16T00:00:00Z",
            updatedAt: "2026-12-16T00:00:00Z",
          },
          members: [
            {
              userId: "usr_lead",
              loginId: "lead.kim",
              name: "김리더",
              isLeader: true,
              addedAt: "2026-12-16T00:00:00Z",
            },
          ],
          skills: [
            {
              id: "pkg_ui",
              name: "dummy.fe-ui-kit",
              latestVersionNumber: 1,
              ownerLoginId: "lead.kim",
              visibility: "groups",
            },
          ],
        });
      }
      if (url.startsWith("/admin/api/groups")) {
        return json({
          items: [
            {
              id: "grp_1",
              name: "프론트엔드팀",
              description: "UI 팀",
              leader: { id: "usr_lead", loginId: "lead.kim", name: "김리더" },
              memberCount: 1,
              skillCount: 1,
              isLeader: false,
              isMember: false,
              hasPendingDeletionRequest: false,
              status: "ACTIVE",
              version: 1,
              createdAt: "2026-12-16T00:00:00Z",
              updatedAt: "2026-12-16T00:00:00Z",
            },
          ],
          total: 1,
        });
      }
      if (url === "/admin/api/users/usr_lead") {
        return json({
          id: "usr_lead",
          loginId: "lead.kim",
          name: "김리더",
          department: "프론트엔드개발팀",
          status: "ACTIVE",
          version: 1,
          locked: false,
          skillAccess: true,
          roles: [],
          mustChangePassword: false,
          failedCount: 0,
          purpose: "프론트엔드팀 운영",
          activeSessions: [],
          statusHistory: [],
          groups: [{ id: "grp_1", name: "프론트엔드팀", isLeader: true }],
        });
      }
      if (url === "/admin/api/users/summary") {
        return json({ total: 1, active: 1, revoked: 0, locked: 0 });
      }
      if (url === "/admin/api/skills/pkg_ui") {
        return json({
          skill: {
            id: "pkg_ui",
            name: "dummy.fe-ui-kit",
            ownerId: "usr_lead",
            ownerLoginId: "lead.kim",
            ownerName: "김리더",
            ownerStatus: "ACTIVE",
            status: "ACTIVE",
            contributionPolicy: "owner_only",
            visibility: "groups",
            allowedGroups: [{ id: "grp_1", name: "프론트엔드팀" }],
            version: 1,
            versionCount: 1,
            approvedVersionCount: 1,
            blockedVersionCount: 0,
            pendingVersionCount: 0,
            stats: { downloadCount: 0, installerCount: 0, recentInstallerCount: 0 },
            createdAt: "2026-12-16T00:00:00Z",
          },
          versions: [],
        });
      }
      if (url === "/admin/api/skills/summary") {
        return json({ total: 1, approved: 1, versions: 1, blockedVersions: 0 });
      }
      return json({ items: [], total: 0 });
    });

    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={userOf({ roles: ["SYSTEM_ADMIN"] })} />);

    // Open Groups -> select 프론트엔드팀 -> click member name -> navigates to Users with detail open.
    fireEvent.click(screen.getByRole("button", { name: "그룹" }));
    fireEvent.click(await screen.findByText("프론트엔드팀"));
    fireEvent.click(await screen.findByRole("button", { name: /김리더/ }));
    expect(await screen.findByRole("heading", { name: "사용자" })).toBeTruthy();
    expect(
      await within(screen.getByTestId("inspector-header")).findByText("김리더")
    ).toBeTruthy();

    // Go back to Groups -> select 프론트엔드팀 -> click deployed skill -> navigates to Skills with detail open.
    fireEvent.click(screen.getByRole("button", { name: "그룹" }));
    fireEvent.click(await screen.findByText("프론트엔드팀"));
    fireEvent.click(await screen.findByRole("button", { name: "dummy.fe-ui-kit" }));
    expect(await screen.findByRole("heading", { name: "스킬" })).toBeTruthy();
    expect(
      await within(screen.getByTestId("inspector-header")).findByText("dummy.fe-ui-kit")
    ).toBeTruthy();
  });

  it("shows merged group create/delete requests in 계정·그룹 결재 and approves creation", async () => {
    const calls: { method: string; url: string; body?: unknown }[] = [];
    const req = {
      id: "greq_create_1",
      kind: "CREATE",
      requestedName: "보안팀",
      requestedDescription: "보안 감사",
      requesterId: "usr_req",
      requesterLoginId: "req.kim",
      requesterName: "김요청",
      requesterStatus: "ACTIVE",
      requestLeader: true,
      reason: "보안 스킬 배포용",
      status: "PENDING",
      version: 1,
      createdAt: "2026-12-16T02:00:00Z",
    };
    let pending = true;

    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });

      if (url === "/admin/api/auth/me") return json(userOf({ roles: ["SYSTEM_ADMIN"] }));
      if (url.includes("/approvals/summary")) {
        return json({
          pendingUsers: 0,
          pendingUserDeletions: 0,
          pendingGroupRequests: pending ? 1 : 0,
        });
      }
      if (url.startsWith("/admin/api/approvals/user-queue")) {
        return json({
          items: pending
            ? [{ kind: "GROUP_CREATE", requestedAt: req.createdAt, groupRequest: req }]
            : [],
          total: pending ? 1 : 0,
        });
      }
      if (url === "/admin/api/groups/requests/greq_create_1/approve" && method === "POST") {
        pending = false;
        return json({ ...req, status: "APPROVED" });
      }
      return json({ items: [], total: 0 });
    });

    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={userOf({ roles: ["USER_ADMIN"] })} />);

    expect(
      await screen.findByRole("button", { name: "계정·그룹 결재, 대기 1건" })
    ).toBeTruthy();
    fireEvent.click(await screen.findByText("보안팀"));
    expect(await screen.findByText("요청자 본인을 초대 리더로 지정 희망")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "생성 승인" }));
    await waitFor(() =>
      expect(
        calls.some(
          (c) => c.method === "POST" && c.url === "/admin/api/groups/requests/greq_create_1/approve"
        )
      ).toBe(true)
    );
    const approveCall = calls.find(
      (c) => c.url === "/admin/api/groups/requests/greq_create_1/approve"
    );
    expect(approveCall?.body).toEqual({ version: 1, leaderUserId: "usr_req" });
  });

  it("scopes SkillsPanel for group leaders (scope toggle only, no delete/owner/block) and preserves groupId on skill review approval", async () => {
    const calls: { method: string; url: string; body?: unknown }[] = [];
    const skillDetail = {
      skill: {
        id: "pkg_1",
        name: "fe.lint",
        ownerId: "usr_owner",
        ownerLoginId: "owner.dev",
        ownerName: "Owner",
        ownerStatus: "ACTIVE",
        status: "ACTIVE",
        contributionPolicy: "owner_only",
        visibility: "groups",
        allowedGroups: [{ id: "grp_fe", name: "프론트엔드팀" }],
        version: 3,
        versionCount: 1,
        approvedVersionCount: 1,
        blockedVersionCount: 0,
        pendingVersionCount: 1,
        stats: { downloadCount: 2, installerCount: 1, recentInstallerCount: 1 },
        createdAt: "2026-12-16T00:00:00Z",
      },
      versions: [
        {
          id: "ver_1",
          versionNumber: 1,
          status: "ACTIVE",
          targetScope: "groups",
          groupReviews: [
            {
              groupId: "grp_fe",
              groupName: "프론트엔드팀",
              status: "PENDING",
              version: 4,
              canDecide: true,
            },
          ],
          description: "lint helper",
          skills: [],
          bundleDigest: "abc",
          archiveSha256: "def",
          compressedBytes: 10,
          isContribution: false,
          version: 1,
          createdAt: "2026-12-16T00:00:00Z",
        },
      ],
    };

    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });

      if (url === "/admin/api/auth/me") return json(userOf({ roles: ["SYSTEM_ADMIN"] }));
      if (url.includes("/approvals/summary")) {
        return json({ pendingUsers: 0, pendingSkills: 1 });
      }
      if (url.startsWith("/admin/api/approvals/skill-queue")) {
        return json({
          items: [
            {
              kind: "VERSION",
              requestedAt: "2026-12-16T00:00:00Z",
              versionRequest: {
                skillId: "pkg_1",
                skillName: "fe.lint",
                versionId: "ver_1",
                version: 1,
                groupId: "grp_fe",
                groupName: "프론트엔드팀",
                groupReviewVersion: 4,
                targetScope: "groups",
                targetGroups: [{ id: "grp_fe", name: "프론트엔드팀" }],
                ownerId: "usr_owner",
                ownerLoginId: "owner.dev",
                ownerName: "Owner",
                ownerStatus: "ACTIVE",
                requestKind: "NEW_SKILL",
                hasScripts: false,
                isContribution: false,
                baseOutdated: false,
                scanWarningCount: 0,
                requestedAt: "2026-12-16T00:00:00Z",
              },
            },
          ],
          total: 1,
        });
      }
      if (url === "/admin/api/skills/pkg_1") return json(skillDetail);
      if (url === "/admin/api/skills/pkg_1/versions/ver_1/approve" && method === "POST") {
        return json(skillDetail);
      }
      if (url === "/admin/api/skills/pkg_1/scope" && method === "PATCH") {
        return json({
          ...skillDetail,
          skill: { ...skillDetail.skill, allowedGroups: [], version: 4 },
        });
      }
      if (url === "/admin/api/skills/summary") {
        return json({ total: 1, approved: 1, versions: 1, blockedVersions: 0 });
      }
      if (url.startsWith("/admin/api/skills?")) {
        return json({ items: [skillDetail.skill], total: 1 });
      }
      return json({ items: [], total: 0 });
    });

    const leader = userOf({
      leaderGroups: [{ id: "grp_fe", name: "프론트엔드팀", isLeader: true }],
      memberGroupCount: 1,
    });
    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={leader} />);

    // Leader sees scoped menus, never Users or Audit Logs.
    expect(menuLabels()).toEqual(["계정·그룹 결재", "스킬 결재", "스킬", "그룹", "처리 이력"]);

    // Skill review approval sends groupId and groupReviewVersion.
    fireEvent.click(screen.getByRole("button", { name: /^스킬 결재/ }));
    fireEvent.click(await screen.findByRole("button", { name: "fe.lint" }));
    expect(await screen.findByText("결재 대상 그룹")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "승인 확정" }));
    await waitFor(() =>
      expect(
        calls.some((c) => c.url === "/admin/api/skills/pkg_1/versions/ver_1/approve")
      ).toBe(true)
    );
    expect(
      calls.find((c) => c.url === "/admin/api/skills/pkg_1/versions/ver_1/approve")?.body
    ).toEqual({ version: 4, groupId: "grp_fe" });

    // On Skills tab, leader only sees scope toggle for their group (no delete/owner/block).
    fireEvent.click(screen.getByRole("button", { name: "스킬" }));
    fireEvent.click(await screen.findByRole("button", { name: "fe.lint" }));
    expect(await screen.findByRole("button", { name: "프론트엔드팀 배포 제외" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "스킬 삭제" })).toBeNull();
    expect(screen.queryByRole("button", { name: "소유자 변경" })).toBeNull();
    expect(screen.queryByRole("button", { name: "버전 차단" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "프론트엔드팀 배포 제외" }));
    await waitFor(() =>
      expect(calls.some((c) => c.method === "PATCH" && c.url === "/admin/api/skills/pkg_1/scope")).toBe(
        true
      )
    );
    expect(
      calls.find((c) => c.method === "PATCH" && c.url === "/admin/api/skills/pkg_1/scope")?.body
    ).toEqual({ version: 3, removeGroupId: "grp_fe" });
  });

  it("offers optional group selection (with unassigned default) on SignupPage", async () => {
    let sentBody: unknown = null;
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      if (url === "/v1/synapse-lab/signup-settings") {
        return json({
          signupEnabled: true,
          termsVersion: "2026-12-v1",
          termsText: "이용약관",
          groups: [
            { id: "grp_fe", name: "프론트엔드팀" },
            { id: "grp_be", name: "백엔드팀" },
          ],
        });
      }
      if (url === "/v1/synapse-lab/signups") {
        sentBody = JSON.parse(String(init?.body));
        return json({ status: "PENDING" }, 201);
      }
      return json({}, 404);
    });

    window.localStorage.setItem("signup:language", "ko");
    window.history.replaceState(null, "", "/signup");
    render(<SignupPage api={new SignupApi(fetchImpl)} />);

    const groupSelect = (await screen.findByLabelText("소속 그룹 (선택)")) as HTMLSelectElement;
    expect(groupSelect.value).toBe("");
    expect([...groupSelect.options].map((o) => o.textContent)).toEqual([
      "미지정",
      "프론트엔드팀",
      "백엔드팀",
    ]);

    fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "new.member" } });
    fireEvent.change(screen.getByLabelText("비밀번호"), { target: { value: "StrongPass!2026" } });
    fireEvent.change(screen.getByLabelText("비밀번호 확인"), { target: { value: "StrongPass!2026" } });
    fireEvent.change(screen.getByLabelText("이름"), { target: { value: "신규회원" } });
    fireEvent.change(groupSelect, { target: { value: "grp_fe" } });
    fireEvent.change(screen.getByLabelText("사용 목적"), {
      target: { value: "프론트엔드팀 스킬 활용 및 협업" },
    });
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));

    await screen.findByText("신청이 접수되었습니다");
    expect(sentBody).toMatchObject({
      loginId: "new.member",
      groupId: "grp_fe",
    });
  });

  it("shows group DecisionFlow to the group's leader and hides it from non-leader members", async () => {
    const calls: string[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      calls.push(url);
      if (url.includes("/approvals/summary")) {
        return json({ pendingUsers: 0, pendingSkills: 0 });
      }
      if (url === "/admin/api/groups/summary") {
        return json({
          total: 2,
          active: 2,
          inactive: 0,
          leaderAssigned: 2,
          leaderUnassigned: 0,
          deletionPending: 0,
        });
      }
      if (url === "/admin/api/groups/grp_led") {
        return json({
          group: {
            id: "grp_led",
            name: "리드그룹",
            description: null,
            leader: { id: "usr_me", loginId: "me.user", name: "Me User" },
            memberCount: 1,
            skillCount: 0,
            isLeader: true,
            isMember: true,
            hasPendingDeletionRequest: false,
            status: "ACTIVE",
            version: 1,
            createdAt: "2026-12-16T00:00:00Z",
            updatedAt: "2026-12-16T00:00:00Z",
          },
          members: [],
          skills: [],
        });
      }
      if (url === "/admin/api/groups/grp_member") {
        return json({
          group: {
            id: "grp_member",
            name: "참여그룹",
            description: null,
            leader: { id: "usr_other", loginId: "other.lead", name: "타리더" },
            memberCount: 2,
            skillCount: 0,
            isLeader: false,
            isMember: true,
            hasPendingDeletionRequest: false,
            status: "ACTIVE",
            version: 1,
            createdAt: "2026-12-16T00:00:00Z",
            updatedAt: "2026-12-16T00:00:00Z",
          },
          members: [],
          skills: [],
        });
      }
      if (url === "/admin/api/approvals/history/group/grp_led") {
        return json({
          targetType: "group",
          targetId: "grp_led",
          targetDeleted: false,
          name: "리드그룹",
          version: 1,
          group: { deleted: false, leaderLoginId: "me.user" },
          entries: [
            {
              id: "g_flow_1",
              action: "CREATED",
              actorLoginId: "sysadmin",
              actorName: "Admin",
              createdAt: "2026-12-16T00:00:00Z",
            },
          ],
          profileChanges: [],
        });
      }
      if (url.startsWith("/admin/api/groups")) {
        return json({
          items: [
            {
              id: "grp_led",
              name: "리드그룹",
              description: null,
              leader: { id: "usr_me", loginId: "me.user", name: "Me User" },
              memberCount: 1,
              skillCount: 0,
              isLeader: true,
              isMember: true,
              hasPendingDeletionRequest: false,
              status: "ACTIVE",
              version: 1,
              createdAt: "2026-12-16T00:00:00Z",
              updatedAt: "2026-12-16T00:00:00Z",
            },
            {
              id: "grp_member",
              name: "참여그룹",
              description: null,
              leader: { id: "usr_other", loginId: "other.lead", name: "타리더" },
              memberCount: 2,
              skillCount: 0,
              isLeader: false,
              isMember: true,
              hasPendingDeletionRequest: false,
              status: "ACTIVE",
              version: 1,
              createdAt: "2026-12-16T00:00:00Z",
              updatedAt: "2026-12-16T00:00:00Z",
            },
          ],
          total: 2,
        });
      }
      return json({ items: [], total: 0 });
    });

    const leader = userOf({
      leaderGroups: [{ id: "grp_led", name: "리드그룹", isLeader: true }],
      memberGroupCount: 2,
    });
    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    render(<App client={client} initialAdmin={leader} />);

    fireEvent.click(screen.getByRole("button", { name: "그룹" }));

    fireEvent.click(await screen.findByText("리드그룹"));
    expect(await screen.findByText("처리 흐름")).toBeTruthy();
    expect(await screen.findByText("그룹 생성")).toBeTruthy();

    fireEvent.click(await screen.findByText("참여그룹"));
    expect(await screen.findByText("타리더")).toBeTruthy();
    expect(screen.queryByText("처리 흐름")).toBeNull();
    expect(calls.includes("/admin/api/approvals/history/group/grp_member")).toBe(false);
  });
});
