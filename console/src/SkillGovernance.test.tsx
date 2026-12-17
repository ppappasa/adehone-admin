import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type AdminSkillDetailResponse,
  type AdminSkillSummaryDto,
} from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
});

const skillAdmin: AdminMeResponse = {
  id: "usr_skill_admin",
  loginId: "skilladmin",
  name: "Skill Admin",
  roles: ["SKILL_ADMIN"],
  delegations: [],
  csrfToken: "csrf-token-abc",
};

const summary: AdminSkillSummaryDto = {
  id: "pkg_1",
  name: "corp.guard",
  ownerId: "usr_alice",
  ownerLoginId: "alice.dev",
  ownerName: "Alice",
  ownerStatus: "ACTIVE",
  status: "ACTIVE",
  version: 3,
  versionCount: 1,
  pendingVersionCount: 0,
  approvedVersionCount: 1,
  blockedVersionCount: 0,
  contributionPolicy: "owner_only",
  stats: { downloadCount: 0, installerCount: 0, recentInstallerCount: 0 },
  createdAt: "2026-12-01T00:00:00Z",
};

const detail: AdminSkillDetailResponse = {
  skill: summary,
  versions: [
    {
      id: "ver_1",
      status: "ACTIVE",
      isContribution: false,
      version: 5,
      bundleDigest: "d",
      archiveSha256: "a",
      compressedBytes: 10,
      description: "Guard bundle",
      createdAt: "2026-12-01T00:00:00Z",
      skills: [
        {
          name: "corp-review",
          description: "Review helper",
          files: [
            {
              path: "scripts/check.sh",
              size: 20,
              executable: true,
              classification: "text",
              sha256: "f1",
            },
          ],
        },
      ],
    },
  ],
};

const SCRIPT = `<img src=x onerror=alert(1)><script>alert("xss")</script>`;

const SKILL_FLOW = {
  targetType: "skill",
  targetId: "pkg_1",
  targetDeleted: false,
  name: "corp.guard",
  version: 5,
  skill: { status: "ACTIVE", ownerLoginId: "owner.kim", versions: [{ versionId: "ver_1", status: "ACTIVE" }] },
  entries: [
    { id: "srh_1", action: "REQUESTED", versionId: "ver_1", actorLoginId: "owner.kim", createdAt: "2026-12-01T08:00:00Z" },
    { id: "srh_2", action: "APPROVED", versionId: "ver_1", actorLoginId: "skill.admin", createdAt: "2026-12-02T08:00:00Z" },
  ],
};


interface Call {
  method: string;
  url: string;
  body?: unknown;
}

function setup(
  onBlock: () => Promise<Response> = async () => json(detail),
  shown: AdminSkillDetailResponse = detail,
  listed: AdminSkillSummaryDto = summary
) {
  const calls: Call[] = [];
  const fetchMock = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
    if (url.includes("/files?")) {
      return json({
        skillName: "corp-review",
        path: "scripts/check.sh",
        size: 20,
        executable: true,
        classification: "text",
        sha256: "abc",
        content: SCRIPT,
      });
    }
    if (url.endsWith("/block")) return onBlock();
    if (url === "/admin/api/approvals/history/skill/pkg_1") return json(SKILL_FLOW);
    if (url === "/admin/api/skills/summary") {
      return json({ total: 57, approved: 41, versions: 133, blockedVersions: 2, deleted: 3, disabled: 16 });
    }
    if (url.startsWith("/admin/api/skills/pkg_1")) return json(shown);
    if (url.startsWith("/admin/api/skills")) return json({ items: [listed] });
    if (url.startsWith("/admin/api/approvals/summary")) return json({ pendingSkills: 0 });
    if (url.startsWith("/admin/api/approvals/skill-queue")) return json({ items: [] });
    if (url.startsWith("/admin/api/approvals/skills")) return json({ items: [] });
    return json({ code: "forbidden", message: "Insufficient admin role" }, 403);
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchMock) });
  client.setCsrfToken(skillAdmin.csrfToken);
  render(<App client={client} initialAdmin={skillAdmin} />);
  fireEvent.click(screen.getByRole("button", { name: "스킬" }));
  return { calls };
}

async function openSkill() {
  fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
  await screen.findByRole("button", { name: "버전 차단" });
}

function confirmBlock() {
  fireEvent.click(screen.getByRole("button", { name: "버전 차단" }));
  const dialog = screen.getByRole("dialog");
  const confirm = within(dialog).getByRole("button", { name: "차단 확정" }) as HTMLButtonElement;
  expect(confirm.disabled).toBe(true);
  fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), {
    target: { value: "악성 스크립트" },
  });
  fireEvent.click(confirm);
}

/** The text of each metric item in a header summary pill. */
function pillItems(testId: string) {
  return Array.from(screen.getByTestId(testId).children).map((el) =>
    el.textContent?.replace(/^·/, "").trim()
  );
}

describe("Skill summary", () => {
  it("count everything on the server, not the page the list shows", async () => {
    const { calls } = setup();
    await screen.findByRole("button", { name: "corp.guard" });
    await waitFor(() =>
      expect(pillItems("skill-summary")).toEqual([
        "총 60개",
        "활성화 41",
        "비활성화 16",
        "폐기 3",
      ])
    );
    const blockedBanner = await screen.findByTestId("skill-blocked-banner");
    expect(within(blockedBanner).getByText("차단된 버전 2건")).toBeTruthy();
    expect(calls.some((c) => c.url === "/admin/api/skills/summary")).toBe(true);
  });

  it("lists only skills that have had an approved version (ADR-0039)", async () => {
    const { calls } = setup();
    await screen.findByRole("button", { name: "corp.guard" });
    const listCalls = calls.filter((c) => c.url.startsWith("/admin/api/skills?"));
    expect(listCalls.length).toBeGreaterThan(0);
    for (const c of listCalls) expect(c.url).toContain("managed=true");
  });
});

describe("Stage 3 console skill governance", () => {
  it("shows what the secret scan found by rule, file and line, and the shown text holds no value", async () => {
    const rejected: AdminSkillDetailResponse = {
      ...detail,
      versions: [
        {
          ...detail.versions[0]!,
          id: "ver_auto",
          status: "REJECTED",
          rejectSource: "SYSTEM",
          rejectionReason: "자동 반려 요약",
          autoRejection: {
            code: "secret_detected",
            rulesVersion: 3,
            totalFindings: 52,
            findings: [
              {
                path: "skills/corp-review/scripts/check.sh",
                line: 3,
                ruleId: "aws_access_key_id",
                ruleName: "AWS 액세스 키 ID",
              },
            ],
          },
        },
      ],
    };
    setup(undefined, rejected);
    fireEvent.click(await screen.findByRole("button", { name: "corp.guard" }));
    expect(
      await screen.findByText(/비밀 정보 검사에서 자동 반려됨 \(규칙 v3, 52건\)/)
    ).toBeTruthy();
    expect(screen.getByText(/AWS 액세스 키 ID/)).toBeTruthy();
    expect(screen.getByText("skills/corp-review/scripts/check.sh:3")).toBeTruthy();
    expect(screen.getByText("외 51건")).toBeTruthy();
  });

  it("shows a SkillAdmin only skill menus and calls only skill endpoints", async () => {
    const { calls } = setup();
    await screen.findByRole("button", { name: "corp.guard" });
    const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "스킬 결재",
      "스킬",
      "그룹",
      "처리 이력",
    ]);
    expect(calls.every((c) => /^\/admin\/api\/(skills|approvals\/(skills|skill-queue|summary))/.test(c.url))).toBe(
      true
    );
  });

  it("requests plaintext only on demand and renders it as inert text", async () => {
    const { calls } = setup();
    await openSkill();
    expect(calls.some((c) => c.url.includes("/files?"))).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "corp-review/scripts/check.sh 열람" }));
    const viewer = await screen.findByTestId("skill-file-content");
    expect(viewer.textContent).toBe(SCRIPT);
    expect(viewer.querySelector("img, script")).toBeNull();
    expect(calls.at(-1)?.url).toBe(
      "/admin/api/skills/pkg_1/versions/ver_1/files?skill=corp-review&path=scripts%2Fcheck.sh"
    );

    fireEvent.click(screen.getByRole("button", { name: "파일 닫기" }));
    expect(screen.queryByTestId("skill-file-content")).toBeNull();
  });

  it("sends the row version and reason, and closes only after the server confirms", async () => {
    let resolve: (r: Response) => void = () => {};
    const { calls } = setup(() => new Promise<Response>((r) => (resolve = r)));
    await openSkill();
    confirmBlock();

    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(calls.find((c) => c.url.endsWith("/block"))?.body).toEqual({
      version: 5,
      reason: "악성 스크립트",
    });

    resolve(json(detail));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("shows the skill's latest decision in its detail and expands the whole flow", async () => {
    const { calls } = setup();
    await openSkill();
    const flow = await screen.findByRole("region", { name: "처리 흐름" });
    await waitFor(() => expect(within(flow).getAllByRole("listitem")).toHaveLength(1));
    expect(within(flow).getByRole("listitem").textContent).toContain("ver_1");
    expect(calls.some((c) => c.url === "/admin/api/approvals/history/skill/pkg_1")).toBe(true);

    fireEvent.click(within(flow).getByRole("button", { name: "전체 보기 (2건)" }));
    expect(within(flow).getAllByRole("listitem")).toHaveLength(2);
    expect(within(flow).getByTestId("decision-flow-scroll").className).toContain("max-h-[320px]");
  });

  it("closes the dialog and reloads when the server reports a version conflict", async () => {
    const { calls } = setup(async () => json({ code: "version_conflict", message: "x" }, 409));
    await openSkill();
    const detailLoads = () => calls.filter((c) => c.url === "/admin/api/skills/pkg_1").length;
    const before = detailLoads();
    confirmBlock();

    await screen.findByText(/다른 곳에서 먼저 변경되어/);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("corp.guard ver_1 버전을 차단하지 못했습니다.")).toBeTruthy();
    await waitFor(() => expect(detailLoads()).toBe(before + 1));
  });

  it("ignores Enter while Korean IME composition is in progress", async () => {
    setup();
    await openSkill();
    const input = screen.getByLabelText("새 소유자 아이디");
    fireEvent.change(input, { target: { value: "bob.dev" } });

    fireEvent.keyDown(input, { key: "Enter", isComposing: true });
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("opens skill detail when clicking anywhere on the row", async () => {
    setup();
    const ownerCell = await screen.findByText("(alice.dev)");
    fireEvent.click(ownerCell);
    await screen.findByRole("button", { name: "버전 차단" });
  });

  it("lists 스킬명, 소유자 as name (ID) and 버전 with its blocked and pending pills, no icon before the name", async () => {
    setup(undefined, undefined, { ...summary, versionCount: 3, blockedVersionCount: 1, pendingVersionCount: 2 });
    const name = await screen.findByRole("button", { name: "corp.guard" });
    const row = name.closest("tr")!;
    expect([...row.closest("table")!.querySelectorAll("thead th")].map((th) => th.textContent)).toEqual([
      "스킬명",
      "소유자",
      "버전",
    ]);
    // No icon before the skill name; the owner reads `이름 (아이디)`.
    expect(row.querySelector("td")!.querySelector("svg")).toBeNull();
    const cells = [...row.querySelectorAll("td")];
    expect(cells[1]!.textContent).toBe("Alice (alice.dev)");
    // The pending changes sit beside the version count as an outlined pill (like the review result) with a tooltip, on one line.
    const versions = within(cells[2] as HTMLElement);
    const pending = versions.getByText("변경 대기 2건").closest("span[class*='rounded-full']")!;
    expect(pending.className).toContain("--pill-outline-");
    expect(pending.className).toContain("ledger-badge");
    expect(pending.getAttribute("title")).toContain("지금 쓰는 버전은 그대로입니다");
    expect(versions.getByText("차단 1").closest("span[class*='rounded-full']")!.className).toContain("--pill-outline-");
    expect(cells[0]!.textContent).not.toContain("변경 대기");
  });

  it("shows no pending pill when no change waits for approval", async () => {
    setup();
    const row = (await screen.findByRole("button", { name: "corp.guard" })).closest("tr")!;
    expect(within(row).queryByText(/변경 대기/)).toBeNull();
  });
});
