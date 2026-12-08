import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type AdminSkillDetailResponse,
  type AdminSkillSummaryDto,
} from "./lib/api-client";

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
  createdAt: "2026-12-01T00:00:00Z",
};

const detail: AdminSkillDetailResponse = {
  skill: summary,
  versions: [
    {
      id: "ver_1",
      status: "ACTIVE",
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
  shares: [],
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

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

interface Call {
  method: string;
  url: string;
  body?: unknown;
}

function setup(onBlock: () => Promise<Response> = async () => json(detail)) {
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
    if (url.startsWith("/admin/api/skills/pkg_1")) return json(detail);
    if (url.startsWith("/admin/api/skills")) return json({ items: [summary] });
    if (url.startsWith("/admin/api/approvals/summary")) return json({ pendingSkills: 0 });
    if (url.startsWith("/admin/api/approvals/skills")) return json({ items: [] });
    return json({ code: "forbidden", message: "Insufficient admin role" }, 403);
  });
  const client = new AdminApiClient({ fetchImpl: fetchMock });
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

describe("Stage 3 console skill governance", () => {
  it("shows a SkillAdmin only skill menus and calls only skill endpoints", async () => {
    const { calls } = setup();
    await screen.findByRole("button", { name: "corp.guard" });
    const nav = screen.getByRole("navigation", { name: "관리 메뉴" });
    expect(within(nav).getAllByRole("button").map((b) => b.textContent)).toEqual([
      "스킬 승인",
      "스킬",
      "공유 링크",
      "처리 이력",
    ]);
    expect(calls.every((c) => /^\/admin\/api\/(skills|approvals\/(skills|summary))/.test(c.url))).toBe(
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
    const ownerCell = await screen.findByText("alice.dev");
    fireEvent.click(ownerCell);
    await screen.findByRole("button", { name: "버전 차단" });
  });

  it("renders share links with row selection inspector and revokes on confirm", async () => {
    const share = {
      id: "shr_01",
      skillId: "pkg_1",
      skillName: "corp.guard",
      pinnedVersionId: "ver_1",
      createdBy: "usr_alice",
      createdByLoginId: "alice.dev",
      createdAt: "2026-12-01T00:00:00Z",
      expiresAt: null,
      revokedAt: null,
      state: "ACTIVE",
      version: 2,
    };
    const fetchMock = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url.startsWith("/admin/api/skill-shares")) return json({ items: [share] });
      if (url.startsWith("/admin/api/skills")) return json({ items: [summary] });
      if (url.startsWith("/admin/api/approvals/")) return json({ items: [] });
      return json({ code: "forbidden", message: "Forbidden" }, 403);
    });
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken(skillAdmin.csrfToken);
    render(<App client={client} initialAdmin={skillAdmin} />);

    fireEvent.click(screen.getByRole("button", { name: "공유 링크" }));
    const linkCell = await screen.findByText("shr_01");
    expect(screen.getByText(/공유 링크 행을 선택하면/)).toBeTruthy();

    fireEvent.click(linkCell);
    expect(await screen.findByRole("button", { name: "공유 링크 폐기" })).toBeTruthy();
  });
});
