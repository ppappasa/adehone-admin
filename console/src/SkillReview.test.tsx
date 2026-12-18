import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type AdminSkillDetailResponse,
  type AdminSkillReviewItemDto,
  type AdminSkillVersionDto,
  type ApiAdminRole,
  type ApprovalHistoryDetailResponse,
  type ApprovalHistoryItemDto,
} from "./lib/api-client";
import { diffAgainstApproved } from "./lib/skill-diff";
import { json, skillQueue } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function adminWith(...roles: ApiAdminRole[]): AdminMeResponse {
  return { id: "usr_admin", loginId: "console.admin", name: "Console Admin", roles, delegations: [], csrfToken: "t" };
}


const HOSTILE = `<img src=x onerror=alert(1)> 설명`;

function version(
  id: string,
  status: AdminSkillVersionDto["status"],
  files: Record<string, string>,
  lock = 1
): AdminSkillVersionDto {
  return {
    id,
    status,
    isContribution: false,
    version: lock,
    bundleDigest: "d",
    archiveSha256: "a",
    compressedBytes: 10,
    description: "Guard bundle",
    releaseNotes: status === "PENDING" ? HOSTILE : undefined,
    createdAt: "2026-12-02T00:00:00Z",
    skills: [
      {
        name: "guard",
        description: "Guard skill",
        files: Object.entries(files).map(([path, sha256]) => ({
          path,
          size: 5,
          executable: path.endsWith(".sh"),
          classification: "text",
          sha256,
        })),
      },
    ],
  };
}

const PENDING = version(
  "ver_new",
  "PENDING",
  { "SKILL.md": "same", "scripts/run.sh": "v3", "scripts/extra.sh": "x" },
  7
);
// A blocked version is newer than the active one and must not be the baseline.
const BLOCKED = version("ver_blocked", "BLOCKED", { "SKILL.md": "same", "scripts/extra.sh": "x" });
const ACTIVE = version("ver_active", "ACTIVE", {
  "SKILL.md": "same",
  "scripts/run.sh": "v1",
  "old.txt": "o",
});

function detail(ownerStatus: "ACTIVE" | "REVOKED" = "ACTIVE", target = PENDING) {
  return {
    skill: {
      id: "pkg_1",
      name: "corp.guard",
      ownerId: "usr_alice",
      ownerLoginId: "alice.dev",
      ownerName: "Alice",
      ownerStatus,
      status: "ACTIVE",
      version: 3,
      versionCount: 3,
      pendingVersionCount: 1,
      approvedVersionCount: 2,
      blockedVersionCount: 1,
      contributionPolicy: "owner_only",
      stats: { downloadCount: 0, installerCount: 0, recentInstallerCount: 0 },
      createdAt: "2026-12-01T00:00:00Z",
    },
    versions: [target, BLOCKED, ACTIVE],
  } satisfies AdminSkillDetailResponse;
}

const REQUEST: AdminSkillReviewItemDto = {
  skillId: "pkg_1",
  skillName: "corp.guard",
  versionId: "ver_new",
  version: 7,
  ownerId: "usr_alice",
  ownerLoginId: "alice.dev",
  ownerName: "Alice",
  ownerStatus: "ACTIVE",
  isContribution: false,
  baseOutdated: false,
  requestKind: "NEW_VERSION",
  hasScripts: true,
  scanWarningCount: 0,
  requestedAt: "2026-12-02T00:00:00Z",
};

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(
  options: {
    detail?: AdminSkillDetailResponse;
    decision?: () => Promise<Response>;
    request?: AdminSkillReviewItemDto;
  } = {}
) {
  const calls: Call[] = [];
  let decided = false;
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.includes("/approvals/summary")) return json({ pendingSkills: decided ? 0 : 4 });
    if (url.startsWith("/admin/api/approvals/skill-queue")) {
      return json(skillQueue(decided ? [] : [options.request ?? REQUEST]));
    }
    if (url.startsWith("/admin/api/approvals/skills")) return json({ items: decided ? [] : [options.request ?? REQUEST] });
    if (url.includes("/files?")) {
      return json({
        skillName: "guard",
        path: "scripts/run.sh",
        size: 5,
        executable: true,
        classification: "text",
        sha256: "v3",
        content: HOSTILE,
      });
    }
    if (method === "POST") {
      const response = await (options.decision?.() ?? Promise.resolve(json(detail())));
      if (response.ok) decided = true;
      return response;
    }
    if (url === "/admin/api/skills/pkg_1") return json(options.detail ?? detail());
    return json({ items: [] });
  });
  return { calls, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

async function openRequest(api = fakeApi()) {
  const view = render(<App client={api.client} initialAdmin={adminWith("SKILL_ADMIN")} />);
  fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
  return { ...api, ...view };
}

const approveButton = () =>
  screen.findByRole("button", { name: "승인 확정" }) as Promise<HTMLButtonElement>;

describe("Skill approval screen", () => {
  it("compares with the newest active version, never a blocked one", () => {
    const diff = diffAgainstApproved(detail().versions, PENDING);
    expect(diff.baseline?.id).toBe("ver_active");
    expect(diff.counts).toEqual({ added: 1, changed: 1, removed: 1 });
    expect(diff.changeOf("guard", "SKILL.md")).toBe("same");
    expect(diff.changeOf("guard", "scripts/run.sh")).toBe("changed");
    expect(diff.changeOf("guard", "scripts/extra.sh")).toBe("added");
    expect(diff.removed).toEqual([{ skillName: "guard", path: "old.txt" }]);

    const first = diffAgainstApproved([PENDING], PENDING);
    expect(first.baseline).toBeUndefined();
    expect(first.counts).toEqual({ added: 3, changed: 0, removed: 0 });
  });

  it("draws the request kind as pills in the list and the detail header: a change needs a look, a contribution is only information", async () => {
    await openRequest(fakeApi({ request: CONTRIBUTION }));
    await approveButton();
    const row = screen.getByRole("button", { name: "corp.guard" }).closest("tr")!;
    const kind = within(row).getByText("변경");
    expect(kind.className).toContain("--pill-warn-");
    expect(kind.className).toContain("rounded-full");
    // The list carries no contribution chip; the detail says it in the header and in a note.
    expect(within(row).queryByText("소유자가 아닌 사용자의 버전")).toBeNull();
    const header = within(screen.getByTestId("inspector-header"));
    expect(header.getByText("변경").className).toContain("--pill-warn-");
    expect(header.getByText("소유자가 아닌 사용자의 버전").className).toContain("--pill-muted-");
    expect(header.queryByText("승인 대기")).toBeNull();
    expect(screen.getByTestId("contribution-note").textContent).toContain("소유자 Alice (alice.dev)");
    expect(screen.getByTestId("contribution-note").textContent).toContain("소유자의 별도 승인 없이 관리자가 결정합니다");
    // The old 요청 구분 row is gone: the kind is in the header.
    expect(screen.queryByText("요청 구분")).toBeNull();
  });

  it("lists 선택, 스킬, 게시자, 구분, 요청 시각, 검토 결과, with the publisher as name (ID) and the review as plain pills", async () => {
    await openRequest(fakeApi({ request: CONTRIBUTION }));
    const name = screen.getByRole("button", { name: "corp.guard" });
    const row = name.closest("tr")!;
    const table = row.closest("table")!;
    expect([...table.querySelectorAll("thead th")].map((th) => th.textContent)).toEqual([
      "선택",
      "스킬명",
      "게시자",
      "구분",
      "요청 시각",
      "검토 결과",
    ]);
    // No icon before the skill name; the publisher reads `이름 (아이디)`.
    expect(name.closest("td")!.querySelector("svg")).toBeNull();
    const cells = [...row.querySelectorAll("td")];
    expect(cells[2]!.textContent).toBe("Bob (bob.dev)");
    // The review column holds the scripts and warnings as plain outlined pills (the reference chip).
    const scripts = within(cells[5] as HTMLElement).getByText("스크립트 포함");
    expect(scripts.closest("span[class*='rounded-full']")?.className).toContain("--pill-outline-");
    // The row keeps one height: the pills never wrap, a long skill name ends in "…" (full name as
    // the tooltip) instead of being cut, and the kind column is a share of the width, not fixed.
    expect(cells[5]!.querySelector("[class*='flex-wrap']")).toBeNull();
    expect(scripts.closest("span[class*='rounded-full']")?.className).toContain("ledger-badge");
    expect(name.className).toContain("truncate");
    expect(name.getAttribute("title")).toBe("corp.guard");
    expect(table.querySelectorAll("thead th")[3]!.className).toMatch(/w-\[\d+%\]/);
  });

  it("shows a dash in the review column when a request has no scripts and no warnings", async () => {
    await openRequest(fakeApi({ request: { ...REQUEST, hasScripts: false, scanWarningCount: 0 } }));
    const row = screen.getByRole("button", { name: "corp.guard" }).closest("tr")!;
    expect([...row.querySelectorAll("td")][5]!.textContent).toBe("-");
  });

  it("shows the count, the changes, the scope, and content as inert text on demand", async () => {
    const { container, calls } = await openRequest();
    await approveButton();
    expect(screen.getByTestId("pending-badge").textContent).toBe("4");
    expect(screen.getByText("비교 기준 ver_active")).toBeTruthy();
    expect(screen.getByText("추가 1, 변경 1, 삭제 1")).toBeTruthy();
    expect(screen.getByText("guard/old.txt")).toBeTruthy();
    expect((screen.getByRole("radio") as HTMLInputElement).checked).toBe(true);
    expect(screen.getByText("없음 (모든 승인 사용자에게 공유)")).toBeTruthy();
    expect(screen.getByText(HOSTILE)).toBeTruthy();

    expect(calls.some((c) => c.url.includes("/files?"))).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "guard/scripts/run.sh 열람" }));
    const viewer = await screen.findByTestId("skill-file-content");
    expect(viewer.textContent).toBe(HOSTILE);
    expect(container.querySelector("img")).toBeNull();
    expect(calls.at(-1)?.url).toContain("/versions/ver_new/files?");
  });

  it("pins the status and name above the scrolling detail and the decision below it", async () => {
    await openRequest();
    const approve = await approveButton();
    const header = screen.getByTestId("inspector-header");
    const body = screen.getByTestId("inspector-body");
    const footer = screen.getByTestId("inspector-footer");
    expect(within(header).getByRole("heading", { name: "corp.guard" })).toBeTruthy();
    expect(within(header).getByText("변경")).toBeTruthy();
    expect(footer.contains(approve)).toBe(true);
    expect(within(footer).getByRole("button", { name: "반려 사유 입력" })).toBeTruthy();
    // The facts, the changes and the scope scroll between them.
    expect(within(body).getByText("공유 범위")).toBeTruthy();
    expect(within(body).queryByRole("button", { name: "승인 확정" })).toBeNull();
    expect(within(body).queryByRole("heading", { name: "corp.guard" })).toBeNull();
  });

  it("approves the version the administrator saw and moves on only after the server", async () => {
    let resolve: (r: Response) => void = () => {};
    const { calls } = await openRequest(
      fakeApi({ decision: () => new Promise<Response>((r) => (resolve = r)) })
    );
    fireEvent.click(await approveButton());

    // The label stays; a circle marks the button that is waiting.
    const busy = screen.getByRole("button", { name: /^승인 확정/ }) as HTMLButtonElement;
    expect(busy.disabled).toBe(true);
    expect(busy.getAttribute("aria-busy")).toBe("true");
    expect(within(busy).getByTestId("busy-circle")).toBeTruthy();
    const post = calls.find((c) => c.method === "POST");
    expect(post?.url).toBe("/admin/api/skills/pkg_1/versions/ver_new/approve");
    expect(post?.body).toEqual({ version: 7, scope: "org" });

    resolve(json(detail()));
    expect(await screen.findByText("대기 중인 공유 요청이 없습니다.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    await waitFor(() => expect(screen.queryByTestId("pending-badge")).toBeNull());
  });

  it("requires a reason to reject", async () => {
    const { calls } = await openRequest();
    await approveButton();
    fireEvent.click(screen.getByRole("button", { name: "반려 사유 입력" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("사유는 게시자에게 보입니다");
    const confirm = within(dialog).getByRole("button", { name: "반려 확정" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), {
      target: { value: "설명 부족" },
    });
    fireEvent.click(confirm);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(calls.find((c) => c.method === "POST")?.body).toEqual({ version: 7, reason: "설명 부족" });
  });

  it("reloads without claiming success when someone else acted first", async () => {
    const { calls } = await openRequest(
      fakeApi({ decision: async () => json({ code: "version_conflict", message: "x" }, 409) })
    );
    const lists = () => calls.filter((c) => c.url.startsWith("/admin/api/approvals/skill-queue")).length;
    const approve = await approveButton();
    const before = lists();
    fireEvent.click(approve);

    expect(await screen.findByText(/다른 곳에서 먼저 변경되어/)).toBeTruthy();
    expect(screen.getByText("corp.guard 공유 요청을 승인하지 못했습니다.")).toBeTruthy();
    await waitFor(() => expect(lists()).toBe(before + 1));
    expect(screen.queryByRole("button", { name: "승인 확정" })).toBeNull();
  });

  it("says why an inactive publisher cannot be approved while rejection stays possible", async () => {
    await openRequest(fakeApi({ detail: detail("REVOKED") }));
    expect((await approveButton()).disabled).toBe(true);
    expect(screen.getByText(/게시자가 활성 상태가 아니어서 승인할 수 없습니다/)).toBeTruthy();
    expect(
      (screen.getByRole("button", { name: "반려 사유 입력" }) as HTMLButtonElement).disabled
    ).toBe(false);
  });

  const CONTRIBUTION: AdminSkillReviewItemDto = {
    ...REQUEST,
    publisherId: "usr_bob",
    publisherLoginId: "bob.dev",
    publisherName: "Bob",
    publisherStatus: "ACTIVE",
    isContribution: true,
    baseVersionId: "ver_old",
    baseVersionNumber: 1,
    latestVersionId: "ver_active",
    latestVersionNumber: 3,
    baseOutdated: true,
  };

  it("shows a contribution: its publisher, the owner, the base and a warning when it is outdated", async () => {
    await openRequest(fakeApi({ request: CONTRIBUTION }));
    expect((await screen.findAllByText("소유자가 아닌 사용자의 버전")).length).toBeGreaterThan(0);
    const body = within(await screen.findByTestId("inspector-body"));
    expect(body.getByText("(bob.dev)")).toBeTruthy();
    expect(body.getAllByText("(alice.dev)").length).toBeGreaterThan(0);
    expect(screen.getByText("v1")).toBeTruthy();
    expect(screen.getByRole("note").textContent).toContain("기준 버전(v1)이 최신 승인 버전(v3)과 다릅니다");
  });

  it("decides on the publisher's status, not the owner's, and warns about nothing for a current base", async () => {
    await openRequest(
      fakeApi({ request: { ...CONTRIBUTION, publisherStatus: "REVOKED", baseOutdated: false } })
    );
    expect((await approveButton()).disabled).toBe(true);
    expect(screen.getByText(/게시자가 활성 상태가 아니어서 승인할 수 없습니다/)).toBeTruthy();
    expect(screen.queryByRole("note")).toBeNull();
  });

  it("shows warnings of warn rules in the queue and the detail, and still offers the decision", async () => {
    const warned = {
      ...PENDING,
      scanWarnings: {
        rulesVersion: 3,
        totalFindings: 3,
        findings: [
          { path: "skills/guard/scripts/run.sh", line: 4, ruleId: "custom_pw", ruleName: "비밀번호 대입" },
          { path: "skills/guard/SKILL.md", line: 9, ruleId: "custom_pw", ruleName: "비밀번호 대입" },
        ],
      },
    };
    await openRequest(
      fakeApi({ request: { ...REQUEST, scanWarningCount: 3 }, detail: detail("ACTIVE", warned) })
    );
    expect(screen.getByText("경고 3건")).toBeTruthy();
    expect((await approveButton()).disabled).toBe(false);
    const note = screen.getByRole("note", { name: "비밀 정보로 보일 수 있는 내용 3건" });
    expect(note.textContent).toContain("skills/guard/scripts/run.sh:4");
    expect(note.textContent).toContain("skills/guard/SKILL.md:9");
    expect(note.textContent).toContain("외 1건");
  });

  it("does not offer a decision on a request that is no longer pending", async () => {
    await openRequest(fakeApi({ detail: detail("ACTIVE", { ...PENDING, status: "WITHDRAWN" }) }));
    expect(await screen.findByText(/이미 처리되었거나 취소된 요청입니다/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "승인 확정" })).toBeNull();
  });
});

const DECISION: ApprovalHistoryItemDto = {
  id: "srh_1",
  targetType: "skill",
  targetId: "pkg_1",
  targetDeleted: false,
  targetName: "corp.guard",
  versionId: "ver_rejected",
  publisherLoginId: "alice.dev",
  action: "REJECTED",
  actorLoginId: "console.admin",
  reason: "설명 부족",
  createdAt: "2026-12-02T09:00:00Z",
};

function flow(...statuses: AdminSkillVersionDto["status"][]): ApprovalHistoryDetailResponse {
  return {
    targetType: "skill",
    targetId: "pkg_1",
    targetDeleted: false,
    name: "corp.guard",
    version: 5,
    skill: {
      status: "ACTIVE",
      ownerLoginId: "alice.dev",
      department: "Engineering",
      versions: statuses.map((status, i) => ({
        versionId: i === 0 ? "ver_rejected" : `ver_${i}`,
        status,
      })),
    },
    entries: [
      {
        id: "srh_0",
        action: "REQUESTED",
        versionId: "ver_rejected",
        actorLoginId: "alice.dev",
        createdAt: "2026-12-02T08:00:00Z",
      },
      {
        id: "srh_1",
        action: "REJECTED",
        versionId: "ver_rejected",
        actorLoginId: "console.admin",
        reason: "설명 부족",
        createdAt: "2026-12-02T09:00:00Z",
      },
    ],
  };
}

describe("Skill bulk approval", () => {
  const SECOND: AdminSkillReviewItemDto = {
    ...REQUEST,
    skillId: "pkg_2",
    skillName: "corp.second",
    versionId: "ver_second",
    version: 3,
    requestKind: "NEW_SKILL",
  };

  function bulkApi(answer: () => Promise<Response>) {
    const calls: Call[] = [];
    let remaining = [REQUEST, SECOND];
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      if (url.includes("/approvals/summary")) return json({ pendingSkills: remaining.length });
      if (url.startsWith("/admin/api/approvals/skill-queue")) return json(skillQueue(remaining));
      if (url.startsWith("/admin/api/approvals/skills")) return json({ items: remaining });
      if (method === "POST" && url === "/admin/api/skills/bulk-approve") {
        const response = await answer();
        if (response.ok) {
          const body = (await response.clone().json()) as {
            results: { versionId: string; ok: boolean }[];
          };
          const approved = new Set(body.results.filter((r) => r.ok).map((r) => r.versionId));
          remaining = remaining.filter((item) => !approved.has(item.versionId));
        }
        return response;
      }
      return json({ items: [] });
    });
    return { calls, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
  }

  const bulkButton = () => screen.getByRole("button", { name: /^선택 승인/ }) as HTMLButtonElement;

  it("approves the ticked requests together from the header, like signups", async () => {
    let resolve: (r: Response) => void = () => {};
    const { calls, client } = bulkApi(() => new Promise<Response>((r) => (resolve = r)));
    render(<App client={client} initialAdmin={adminWith("SKILL_ADMIN")} />);
    const tick = (await screen.findByRole("checkbox", { name: "corp.guard 선택" })) as HTMLInputElement;

    expect(screen.getByRole("columnheader", { name: "선택" })).toBeTruthy();
    expect(bulkButton().textContent).toBe("선택 승인 (0)");
    expect(bulkButton().disabled).toBe(true);
    fireEvent.click(tick);
    fireEvent.click(screen.getByRole("checkbox", { name: "corp.second 선택" }));
    expect(bulkButton().textContent).toBe("선택 승인 (2)");
    // Ticking a row does not open its detail.
    expect(calls.some((c) => c.url === "/admin/api/skills/pkg_1")).toBe(false);

    fireEvent.click(bulkButton());
    const busy = bulkButton();
    expect(busy.disabled).toBe(true);
    expect(busy.getAttribute("aria-busy")).toBe("true");
    expect(calls.find((c) => c.method === "POST")?.body).toEqual({
      items: [
        { skillId: "pkg_1", versionId: "ver_new", version: 7 },
        { skillId: "pkg_2", versionId: "ver_second", version: 3 },
      ],
    });
    // Nothing leaves the list before the server answers.
    expect(screen.getByRole("button", { name: "corp.guard" })).toBeTruthy();

    resolve(
      json({
        results: [
          { skillId: "pkg_1", versionId: "ver_new", ok: true },
          { skillId: "pkg_2", versionId: "ver_second", ok: true },
        ],
      })
    );
    expect(await screen.findByText("대기 중인 공유 요청이 없습니다.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(bulkButton().textContent).toBe("선택 승인 (0)");
  });

  it("names the refused requests and why, and keeps them waiting", async () => {
    const { client } = bulkApi(async () =>
      json({
        results: [
          { skillId: "pkg_1", versionId: "ver_new", ok: true },
          { skillId: "pkg_2", versionId: "ver_second", ok: false, errorCode: "owner_not_active" },
        ],
      })
    );
    render(<App client={client} initialAdmin={adminWith("SKILL_ADMIN")} />);
    fireEvent.click(await screen.findByRole("checkbox", { name: "corp.guard 선택" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "corp.second 선택" }));
    fireEvent.click(bulkButton());

    expect(await screen.findByText("공유 요청 2건 중 1건을 승인하지 못했습니다.")).toBeTruthy();
    expect(screen.getByText(/게시자가 활성 상태가 아니어서 승인할 수 없습니다/)).toBeTruthy();
    expect(screen.getByText("대상: corp.second")).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("button", { name: "corp.guard" })).toBeNull());
    // The refused request stays, still ticked for another try.
    expect(
      (screen.getByRole("checkbox", { name: "corp.second 선택" }) as HTMLInputElement).checked
    ).toBe(true);
    expect(bulkButton().textContent).toBe("선택 승인 (1)");
  });
});

describe("Skill decision history", () => {
  async function openHistory(roles: ApiAdminRole[], target = flow("REJECTED")) {
    const calls: Call[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      calls.push({ method: init?.method ?? "GET", url, body: undefined });
      if (url.includes("/approvals/history/skill/")) return json(target);
      if (url.includes("/approvals/history")) return json({ items: [DECISION] });
      if (url === "/admin/api/skills/pkg_1") return json(detail());
      if (url.includes("/approvals/summary")) return json({});
      return json({ items: [] });
    });
    render(<App client={new AdminApiClient({ fetchImpl: withSession(fetchImpl) })} initialAdmin={adminWith(...roles)} />);
    fireEvent.click(screen.getByRole("button", { name: "처리 이력" }));
    await screen.findByText("corp.guard");
    return { calls };
  }

  /** The values a history filter (`처리`, `대상`) offers; leaves its menu closed. */
  const choices = (filter: string) => {
    const button = screen.getByRole("button", { name: new RegExp(`^${filter}:`) });
    fireEvent.click(button);
    const values = within(screen.getByRole("menu"))
      .getAllByRole("menuitemradio")
      .map((b) => b.textContent);
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    return values;
  };
  const pick = (filter: string, value: string) => {
    fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${filter}:`) }));
    fireEvent.click(within(screen.getByRole("menu")).getByRole("menuitemradio", { name: value }));
  };

  it("filters by target and offers only the decisions that target can have", async () => {
    const { calls } = await openHistory(["SYSTEM_ADMIN"]);
    expect(choices("대상")).toEqual(["전체", "사용자", "스킬", "그룹"]);
    expect(choices("처리")).toContain("차단 해제");

    pick("처리", "차단");
    pick("대상", "사용자");
    expect(screen.getByRole("button", { name: /^처리:/ }).textContent).toBe("처리:전체");
    expect(choices("처리")).toEqual([
      "전체",
      "승인",
      "반려",
      "비활성화",
      "활성화",
      "삭제",
      "폐기 신청 반려",
      "스킬 사용 차단",
      "스킬 사용 허용",
      "자동 비활성화",
      "활성화 요청 반려",
      "기기 초기화",
      "기기 초기화 요청 반려",
      "임시 비밀번호 발급",
      "비밀번호 찾기 요청 반려",
      "아이디 전달",
      "아이디 찾기 요청 반려",
    ]);
    // A block filter cannot survive switching to users.
    await waitFor(() => {
      const query = new URL(calls.at(-1)!.url, "http://console").searchParams;
      expect(query.get("targetType")).toBe("user");
      expect(query.has("action")).toBe(false);
    });
  });

  it("shows the publisher, version and flow, and links skill managers to the skill", async () => {
    await openHistory(["SKILL_ADMIN"]);
    expect(screen.queryByRole("button", { name: /^대상:/ })).toBeNull();
    // The ledger names the skill only; the publisher is in the detail.
    const row = screen.getByText("corp.guard").closest("tr")!;
    expect(Array.from(row.cells).map((c) => c.textContent)).toEqual([
      "스킬",
      "반려",
      "corp.guard",
      expect.stringMatching(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/),
    ]);
    fireEvent.click(screen.getByText("corp.guard"));

    expect(await screen.findByRole("heading", { name: "corp.guard" })).toBeTruthy();
    const decision = screen.getByRole("region", { name: "선택한 처리" });
    expect(decision.textContent).toContain("반려");
    expect(decision.textContent).toContain("설명 부족");
    expect(screen.getByText("Engineering")).toBeTruthy();
    expect(screen.getAllByText("alice.dev").length).toBeGreaterThan(0);
    // The flow moved to the skill detail; skill decisions have no signup submission.
    expect(screen.queryByText("처리 흐름")).toBeNull();
    expect(screen.queryByTestId("signup-application")).toBeNull();
    // Only system administrators delete history.
    expect(screen.queryByRole("button", { name: "처리 이력 삭제" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "스킬 상세로 이동" }));
    expect(await screen.findByRole("heading", { name: "스킬" })).toBeTruthy();
    expect(await screen.findByRole("article", { name: "버전 ver_new" })).toBeTruthy();
    const flow = await screen.findByRole("region", { name: "처리 흐름" });
    await waitFor(() => expect(within(flow).getAllByRole("listitem")).toHaveLength(1));
    fireEvent.click(within(flow).getByRole("button", { name: "전체 보기 (2건)" }));
    const steps = within(flow).getAllByRole("listitem");
    expect(steps[0]?.textContent).toContain("게시 요청");
    expect(steps[1]?.textContent).toContain("ver_rejected");
  });

  it("lets auditors read without links, and states what deletion removes", async () => {
    await openHistory(["AUDITOR"]);
    fireEvent.click(screen.getByText("corp.guard"));
    await screen.findByRole("heading", { name: "corp.guard" });
    expect(screen.queryByRole("button", { name: "스킬 상세로 이동" })).toBeNull();
    // Without the skill screen, the flow stays here.
    expect(within(screen.getByRole("list")).getAllByRole("listitem")[0]?.textContent).toContain(
      "게시 요청"
    );
    expect(screen.queryByRole("button", { name: "처리 이력 삭제" })).toBeNull();
    cleanup();

    await openHistory(["SYSTEM_ADMIN"]);
    fireEvent.click(screen.getByText("corp.guard"));
    fireEvent.click(await screen.findByRole("button", { name: "처리 이력 삭제" }));
    expect(screen.getByRole("dialog").textContent).toContain(
      "승인된 버전이 없어 스킬, 버전 데이터, 처리 이력을 모두 삭제합니다"
    );
    cleanup();

    await openHistory(["SYSTEM_ADMIN"], flow("REJECTED", "ACTIVE"));
    fireEvent.click(screen.getByText("corp.guard"));
    fireEvent.click(await screen.findByRole("button", { name: "처리 이력 삭제" }));
    expect(screen.getByRole("dialog").textContent).toContain("승인되었거나 차단된 버전은 유지됩니다");
    cleanup();

    await openHistory(["SYSTEM_ADMIN"], flow("REJECTED", "PENDING"));
    fireEvent.click(screen.getByText("corp.guard"));
    const blocked = (await screen.findByRole("button", {
      name: "처리 이력 삭제",
    })) as HTMLButtonElement;
    expect(blocked.disabled).toBe(true);
  });
});
