import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type ApiAdminRole,
  type TermsVersionDto,
} from "./lib/api-client";
import { localToday } from "./lib/datetime";
import { isValidTermsText, isValidTermsVersion, suggestedVersionName } from "./lib/terms";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function signedIn(roles: ApiAdminRole[]): AdminMeResponse {
  return {
    id: "usr_me",
    loginId: "me.user",
    name: "Me",
    roles,
    delegations: [],
    csrfToken: "t",
  };
}

function terms(patch: Partial<TermsVersionDto> & { id: string; version: string }): TermsVersionDto {
  return {
    text: `${patch.version} 본문`,
    seq: null,
    status: "UNPUBLISHED",
    createdAt: "2026-12-10T00:00:00Z",
    createdByLoginId: "me.user",
    createdByName: "나",
    updatedAt: "2026-12-10T00:00:00Z",
    publishedAt: null,
    retiredAt: null,
    revision: 1,
    ...patch,
  };
}

const initial = (): TermsVersionDto[] => [
  terms({
    id: "t3",
    version: "2027-01-v3",
    text: "<b>사내</b> 정책 준수\n둘째 줄",
    seq: 3,
    status: "PUBLISHED",
    createdAt: "2026-12-12T00:00:00Z",
    publishedAt: "2026-12-14T00:00:00Z",
    revision: 4,
  }),
  terms({ id: "t5", version: "2027-02-v5", createdAt: "2026-12-14T00:00:00Z", revision: 2 }),
  terms({ id: "t4", version: "2027-02-v4", createdAt: "2026-12-13T00:00:00Z", revision: 3 }),
  terms({
    id: "t2",
    version: "2026-12-v2",
    seq: 2,
    status: "RETIRED",
    createdAt: "2026-12-05T00:00:00Z",
    publishedAt: "2026-12-10T00:00:00Z",
    retiredAt: "2026-12-14T00:00:00Z",
  }),
  terms({
    id: "t1",
    version: "2026-12-v1",
    seq: 1,
    status: "RETIRED",
    createdByLoginId: null,
    createdByName: null,
    createdAt: "2026-12-01T00:00:00Z",
    publishedAt: "2026-12-01T00:00:00Z",
    retiredAt: "2026-12-10T00:00:00Z",
  }),
];

interface Call {
  method: string;
  url: string;
  body: Record<string, unknown> | undefined;
}

/** A small server of terms that follows the contract: seq on publishing, one in force, one-way. */
function fakeApi(options: { refuse?: (call: Call) => Response | Promise<Response> | null } = {}) {
  let items = initial();
  let created = 0;
  const calls: Call[] = [];
  const ordered = () => {
    const rank = (t: TermsVersionDto) =>
      t.status === "PUBLISHED" ? 0 : t.status === "UNPUBLISHED" ? 1 : 2;
    return [...items].sort(
      (a, b) =>
        rank(a) - rank(b) ||
        (a.status === "UNPUBLISHED" ? b.createdAt.localeCompare(a.createdAt) : (b.seq ?? 0) - (a.seq ?? 0))
    );
  };
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : undefined;
    const call = { method, url, body };
    if (url.startsWith("/admin/api/terms")) calls.push(call);
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
    if (!url.startsWith("/admin/api/terms")) return json({ items: [] });
    const refused = options.refuse?.(call);
    if (refused) return refused;

    const id = url.split("/")[4];
    const target = items.find((t) => t.id === id);
    if (method === "GET") return json({ items: ordered() });
    if (method === "POST" && !id) {
      created += 1;
      const fresh = terms({
        id: `new${created}`,
        version: String(body?.version),
        text: String(body?.text),
        createdAt: `2026-12-15T00:00:0${created}Z`,
      });
      items = [...items, fresh];
      return json(fresh, 201);
    }
    if (!target) return json({ code: "not_found", message: "x" }, 404);
    if (method === "PATCH") {
      Object.assign(target, {
        version: String(body?.version),
        text: String(body?.text),
        revision: target.revision + 1,
      });
      return json(target);
    }
    if (method === "POST") {
      const live = items.find((t) => t.status === "PUBLISHED");
      if (live) Object.assign(live, { status: "RETIRED", retiredAt: "2026-12-15T00:00:00Z" });
      Object.assign(target, {
        status: "PUBLISHED",
        publishedAt: "2026-12-15T00:00:00Z",
        seq: Math.max(0, ...items.map((t) => t.seq ?? 0)) + 1,
        revision: target.revision + 1,
      });
      return json(target);
    }
    items = items.filter((t) => t !== target);
    return new Response(null, { status: 204 });
  });
  const writes = () => calls.filter((c) => c.method !== "GET");
  return { calls, writes, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

async function openTerms(roles: ApiAdminRole[] = ["SYSTEM_ADMIN"], api = fakeApi()) {
  render(<App client={api.client} initialAdmin={signedIn(roles)} />);
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
  fireEvent.click(within(menu).getByRole("button", { name: "약관 관리" }));
  await screen.findByTestId("terms-t3");
  return api;
}

const row = (id: string) => screen.getByTestId(`terms-${id}`);
const toggle = (id: string) =>
  within(row(id)).getAllByRole("button", { expanded: false })[0] as HTMLElement;

describe("Console terms management", () => {
  it("is in the settings menu of system administrators only", () => {
    for (const roles of [["USER_ADMIN"], ["SKILL_ADMIN"], ["AUDITOR"]] as ApiAdminRole[][]) {
      render(<App client={fakeApi().client} initialAdmin={signedIn(roles)} />);
      fireEvent.click(screen.getByRole("button", { name: "설정" }));
      const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
      expect(within(menu).queryByRole("button", { name: "약관 관리" })).toBeNull();
      cleanup();
    }
  });

  it("lists the terms in force, unpublished and retired in their own sections", async () => {
    await openTerms();
    const sections = ["배포 중", "배포 전", "배포 이력"].map((name) =>
      screen.getByRole("region", { name })
    );
    const versions = (section: HTMLElement) =>
      within(section)
        .queryAllByRole("button", { expanded: false })
        .map((b) => b.textContent ?? "");
    expect(versions(sections[0]!)).toHaveLength(1);
    expect(within(sections[0]!).getByTestId("terms-seq").textContent).toBe("3");
    expect(versions(sections[0]!)[0]).toContain("2027-01-v3");
    // Unpublished terms have no number, newest first.
    const unpublished = versions(sections[1]!);
    expect(unpublished[0]).toContain("2027-02-v5");
    expect(unpublished[1]).toContain("2027-02-v4");
    expect(within(sections[1]!).queryByTestId("terms-seq")).toBeNull();
    // Retired terms, highest number first.
    const retired = versions(sections[2]!);
    expect(retired[0]).toContain("2026-12-v2");
    expect(retired[1]).toContain("2026-12-v1");
    expect(within(sections[2]!).getAllByTestId("terms-seq").map((b) => b.textContent)).toEqual(["2", "1"]);
    // The sections say the status, so the rows carry no status label of their own.
    expect(screen.queryByText("배포 종료")).toBeNull();
    expect(screen.getByText("배포 순번은 배포할 때 정해집니다")).toBeTruthy();
  });

  it("puts the version, its number and the author on one line and the dates below", async () => {
    await openTerms();
    const lines = (id: string) => {
      const toggleButton = within(row(id)).getAllByRole("button")[0] as HTMLElement;
      const [first, second] = toggleButton.querySelectorAll(":scope > span:last-of-type > span");
      return { first: first as HTMLElement, second: second as HTMLElement };
    };
    // In force: name, number badge, author; then when it was written and since when it is in force.
    const live = lines("t3");
    expect(live.first.firstElementChild?.textContent).toBe("2027-01-v3");
    expect(within(live.first).getByLabelText("배포 순번 3").textContent).toBe("3");
    // The author reads as name(loginId); terms the server made have neither.
    expect(live.first.textContent).toContain("나(me.user)");
    expect(live.second.textContent).toMatch(/^작성 .+ · 배포 .+부터$/);
    // Unpublished: no number badge at all, and only the written time below.
    const draft = lines("t4");
    expect(draft.first.querySelector('[aria-label^="배포 순번"]')).toBeNull();
    expect(draft.second.textContent).toMatch(/^작성 /);
    expect(draft.second.textContent).not.toContain("배포");
    // The number is green while in force, and a neutral grey badge once retired.
    const liveBadge = within(row("t3")).getByTestId("terms-seq");
    expect(liveBadge.className).toContain("text-[var(--status-ok)]");
    expect(liveBadge.querySelector("span")).toBeNull();
    const retiredBadge = within(row("t2")).getByTestId("terms-seq");
    // Retired: a light grey fill and outline with grey text, as the console's neutral badge.
    expect(retiredBadge.className).toContain("bg-[var(--surface-rail)]");
    expect(retiredBadge.className).toContain("border-[var(--border-strong)]");
    expect(retiredBadge.className).toContain("text-[var(--text-secondary)]");
    expect(retiredBadge.className).not.toContain("status-ok");
    // Neither carries a dot: only the number, so both badges are the same size.
    expect(retiredBadge.querySelector("span")).toBeNull();
    expect(retiredBadge.className).not.toContain("gap-");
    expect(liveBadge.className).not.toContain("gap-");
    // Retired: the period it was in force.
    expect(lines("t2").second.textContent).toMatch(/^작성 .+ · 배포 .+ ~ .+$/);
    expect(lines("t1").first.textContent).toContain("서버");
    expect(lines("t1").first.textContent).not.toContain("(");
    // The delete icon sits beside the two lines, centred on them.
    const rowLine = within(row("t3")).getByRole("button", { name: "2027-01-v3 삭제" }).closest("div");
    expect(rowLine?.className).toContain("items-center");
  });

  it("opens and closes from anywhere on the header, the chevron at its right end", async () => {
    await openTerms();
    const header = (id: string) => within(row(id)).getAllByRole("button")[0]!.parentElement!;
    // The chevron comes after the delete icon, at the right end, and belongs to the header's hover area.
    const children = [...header("t4").children];
    const trash = children.findIndex((c) => c.querySelector('button[aria-label$="삭제"]'));
    const chevron = children.findIndex((c) => c.getAttribute("data-testid") === "terms-chevron");
    expect(chevron).toBe(children.length - 1);
    expect(trash).toBeGreaterThanOrEqual(0);
    expect(chevron).toBeGreaterThan(trash);
    expect(header("t4").className).toContain("hover:bg-[var(--surface-hover)]");

    expect(within(row("t4")).queryByTestId("terms-text")).toBeNull();
    // Closed: only the hover tints the row; the chevron carries no background of its own.
    const mark = () => within(row("t4")).getByTestId("terms-chevron");
    expect(mark().className).not.toContain("bg-[var(--accent-soft)]");
    expect(header("t4").className).not.toMatch(/(^| )bg-/);
    fireEvent.click(header("t4").lastElementChild!);
    expect(within(row("t4")).getByTestId("terms-text")).toBeTruthy();
    // Open: the chevron takes the active colour, which the hover colour is not.
    expect(mark().className).toContain("bg-[var(--accent-soft)]");
    expect(mark().className).toContain("text-[var(--accent-primary)]");
    expect(header("t4").className).not.toMatch(/(^| )bg-/);
    // Clicking the header's own text closes it again, the button toggling once and not twice.
    fireEvent.click(within(row("t4")).getAllByRole("button")[0]!);
    expect(within(row("t4")).queryByTestId("terms-text")).toBeNull();

    // The delete icon opens its dialog without opening the row.
    fireEvent.click(within(row("t4")).getByRole("button", { name: "2027-02-v4 삭제" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(within(row("t4")).queryByTestId("terms-text")).toBeNull();
  });

  it("opens a row to its text as plain text, with actions only for unpublished terms", async () => {
    await openTerms();
    fireEvent.click(toggle("t3"));
    const live = within(row("t3")).getByTestId("terms-text");
    // The text is shown as written, never as markup.
    expect(live.textContent).toBe("<b>사내</b> 정책 준수\n둘째 줄");
    expect(live.querySelector("b")).toBeNull();
    // The opened row has the row's own background and no dashed border, and names the text under a
    // subtitle.
    const opened = live.parentElement!;
    expect(opened.className).not.toMatch(/border-dashed|surface-subtle|border-t/);
    // The text is ruled above and below for legibility, with no side borders, corners or fill, and
    // starts where the subtitle does.
    expect(live.className).toContain("border-y");
    expect(live.className).toContain("border-[var(--border-soft)]");
    expect(live.className).not.toMatch(/(^| )(border|border-x|border-l|border-r|rounded\S*|bg-\S+|px-\S+)( |$)/);
    expect(within(opened).getByRole("heading", { name: "약관 내용" })).toBeTruthy();
    expect(opened.firstElementChild?.tagName).toBe("H4");
    expect(within(row("t3")).queryByRole("button", { name: "편집" })).toBeNull();
    expect(within(row("t3")).queryByRole("button", { name: "배포" })).toBeNull();
    expect(within(row("t3")).getByText(/수정하거나 삭제할 수 없습니다/)).toBeTruthy();

    fireEvent.click(toggle("t2"));
    expect(within(row("t2")).queryByRole("button", { name: "편집" })).toBeNull();
    expect(within(row("t2")).queryByRole("button", { name: "배포" })).toBeNull();
    expect(within(row("t2")).getByText(/다시 배포할 수 없습니다/)).toBeTruthy();

    fireEvent.click(toggle("t4"));
    expect(within(row("t4")).getByRole("button", { name: "편집" })).toBeTruthy();
    expect(within(row("t4")).queryByText(/배포하기 전까지는/)).toBeNull();
    expect(within(row("t4")).getByRole("button", { name: "배포" })).toBeTruthy();
  });

  it("cannot delete the terms in force", async () => {
    await openTerms();
    expect(
      (within(row("t3")).getByRole("button", { name: "2027-01-v3 삭제" }) as HTMLButtonElement)
        .disabled
    ).toBe(true);
    expect(row("t3").querySelector('[title="배포 중인 약관은 삭제할 수 없습니다"]')).not.toBeNull();
    expect(
      (within(row("t4")).getByRole("button", { name: "2027-02-v4 삭제" }) as HTMLButtonElement)
        .disabled
    ).toBe(false);
  });

  it("adds terms with a suggested name, and shows them only after the server confirms", async () => {
    let answer: (response: Response) => void = () => {};
    const api = fakeApi({
      refuse: (call) =>
        call.method === "POST"
          ? (new Promise<Response>((r) => (answer = r)) as unknown as Response)
          : null,
    });
    await openTerms(["SYSTEM_ADMIN"], api);
    fireEvent.click(screen.getByRole("button", { name: "약관 추가" }));
    const dialog = screen.getByRole("dialog");
    // The name is dated today; the latest terms are still named for reference.
    const suggested = `${localToday()}-v1`;
    expect(within(dialog).getByText("가장 최근에 작성한 약관 2027-02-v5")).toBeTruthy();
    const version = within(dialog).getByLabelText("버전") as HTMLInputElement;
    expect(version.value).toBe(suggested);
    const save = within(dialog).getByRole("button", { name: "저장" }) as HTMLButtonElement;
    const saveAndPublish = within(dialog).getByRole("button", {
      name: "저장 후 배포",
    }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    expect(saveAndPublish.disabled).toBe(true);

    fireEvent.change(within(dialog).getByLabelText("약관 내용"), {
      target: { value: "  새 약관 본문  " },
    });
    expect(save.disabled).toBe(false);
    fireEvent.click(save);
    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0]).toMatchObject({
      method: "POST",
      url: "/admin/api/terms",
      body: { version: suggested, text: "새 약관 본문" },
    });
    // Still open while the server has not answered.
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.queryByText(suggested)).toBeNull();

    await act(async () =>
      answer(
        json(
          terms({ id: "new1", version: suggested, text: "새 약관 본문", createdAt: "2026-12-15T00:00:01Z" }),
          201
        )
      )
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("keeps the dialog open with the reason when the version name is taken", async () => {
    const api = fakeApi({
      refuse: (call) =>
        call.method === "POST"
          ? json({ code: "terms_version_exists", message: "x" }, 409)
          : null,
    });
    await openTerms(["SYSTEM_ADMIN"], api);
    fireEvent.click(screen.getByRole("button", { name: "약관 추가" }));
    const dialog = screen.getByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("약관 내용"), { target: { value: "본문" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "저장" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert.textContent).toContain("이미 있는 버전 이름입니다");
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("edits unpublished terms on the revision it saw, then publishes with a confirmation", async () => {
    const api = await openTerms();
    fireEvent.click(toggle("t4"));
    fireEvent.click(within(row("t4")).getByRole("button", { name: "편집" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("heading", { name: "약관 편집 · 2027-02-v4" })).toBeTruthy();
    expect((within(dialog).getByLabelText("버전") as HTMLInputElement).value).toBe("2027-02-v4");
    fireEvent.change(within(dialog).getByLabelText("약관 내용"), { target: { value: "고친 본문" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "저장 후 배포" }));

    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0]).toMatchObject({
      method: "PATCH",
      url: "/admin/api/terms/t4",
      body: { version: "2027-02-v4", text: "고친 본문", revision: 3 },
    });
    // The confirmation names the number it will get, who it retires, and what stays unpublished.
    const confirm = await screen.findByRole("dialog", { name: "2027-02-v4을(를) 배포할까요?" });
    expect(confirm.textContent).toContain("배포 순번 4번");
    expect(confirm.textContent).toContain("2027-01-v3");
    expect(confirm.textContent).toContain("다시 받습니다");
    expect(confirm.textContent).toContain("배포 전인 2027-02-v5은(는) 그대로 배포 전으로 남습니다.");
    expect(api.writes()).toHaveLength(1);

    fireEvent.click(within(confirm).getByRole("button", { name: "배포" }));
    await waitFor(() => expect(api.writes()).toHaveLength(2));
    // It publishes the revision the edit returned.
    expect(api.writes()[1]).toMatchObject({
      method: "POST",
      url: "/admin/api/terms/t4/publish",
      body: { revision: 4 },
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const live = screen.getByRole("region", { name: "배포 중" });
    await waitFor(() => expect(within(live).getByTestId("terms-seq").textContent).toBe("4"));
    expect(within(live).getByText("2027-02-v4")).toBeTruthy();
  });

  it("deletes with a reason and the revision it saw", async () => {
    const api = await openTerms();
    fireEvent.click(within(row("t1")).getByRole("button", { name: "2026-12-v1 삭제" }));
    const dialog = screen.getByRole("dialog");
    expect(dialog.textContent).toContain("배포 순번 1번은 다시 쓰지 않습니다");
    const confirm = within(dialog).getByRole("button", { name: "삭제" }) as HTMLButtonElement;
    expect(confirm.disabled).toBe(true);
    fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), {
      target: { value: "오래된 약관 정리" },
    });
    fireEvent.click(confirm);
    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0]).toMatchObject({
      method: "DELETE",
      url: "/admin/api/terms/t1",
      body: { revision: 1, reason: "오래된 약관 정리" },
    });
    await waitFor(() => expect(screen.queryByTestId("terms-t1")).toBeNull());
  });

  it("says so, closes the dialog and reloads when another administrator changed the terms first", async () => {
    const api = fakeApi({
      refuse: (call) =>
        call.url.endsWith("/publish")
          ? json({ code: "terms_changed", message: "x" }, 409)
          : null,
    });
    await openTerms(["SYSTEM_ADMIN"], api);
    fireEvent.click(toggle("t5"));
    fireEvent.click(within(row("t5")).getByRole("button", { name: "배포" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "배포" }));
    const alert = await screen.findByRole("alert");
    expect([...alert.querySelectorAll("p")].map((p) => p.textContent)).toEqual([
      "약관을 배포하지 못했습니다.",
      "다른 관리자가 이 약관을 먼저 바꿨습니다.",
      "목록을 새로 불러왔으니 바뀐 내용을 확인해 주세요.",
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
    // The list was loaded again.
    expect(api.calls.filter((c) => c.method === "GET").length).toBeGreaterThanOrEqual(2);
  });
});

describe("Terms helpers", () => {
  it("suggests a name dated today, numbered within the day", () => {
    const today = "2026-12-17";
    expect(suggestedVersionName([], today)).toBe("2026-12-17-v1");
    expect(suggestedVersionName(["2026-12-v1", "2026-12-16-v4", "terms"], today)).toBe(
      "2026-12-17-v1"
    );
    expect(suggestedVersionName(["2026-12-17-v1", "2026-12-17-V9"], today)).toBe("2026-12-17-v10");
    expect(suggestedVersionName(["2026-12-17-v2-draft"], today)).toBe("2026-12-17-v1");
  });

  it("checks names and texts as the server does", () => {
    expect(isValidTermsVersion("  v1  ")).toBe(true);
    expect(isValidTermsVersion("   ")).toBe(false);
    expect(isValidTermsVersion("a".repeat(41))).toBe(false);
    expect(isValidTermsVersion("two\nlines")).toBe(false);
    expect(isValidTermsText("본문\n둘째 줄")).toBe(true);
    expect(isValidTermsText("  ")).toBe(false);
    expect(isValidTermsText("t".repeat(10_001))).toBe(false);
  });
});
