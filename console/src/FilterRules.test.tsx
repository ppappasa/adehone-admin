import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AdminApiClient,
  type AdminMeResponse,
  type ApiAdminRole,
  type SecretScanRuleDto,
} from "./lib/api-client";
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

function rule(patch: Partial<SecretScanRuleDto>): SecretScanRuleDto {
  return {
    id: "aws_access_key_id",
    name: "AWS 액세스 키 ID",
    kind: "BUILTIN",
    pattern: "\\b(?:AKIA|ASIA)[0-9A-Z]{16}\\b",
    matchType: "REGEX",
    caseInsensitive: false,
    description: "AKIA 또는 ASIA로 시작하는 20자 키 ID",
    action: "REJECT",
    allow: [],
    createdAt: "2026-12-10T00:00:00Z",
    updatedAt: "2026-12-10T00:00:00Z",
    version: 1,
    ...patch,
  };
}

const RULES = [
  rule({}),
  rule({
    id: "custom_a",
    name: "사내 도메인",
    kind: "CUSTOM",
    pattern: "intra.corp.example",
    matchType: "TEXT",
    caseInsensitive: true,
    description: "",
    action: "WARN",
  }),
  rule({
    id: "github_token",
    name: "GitHub 토큰",
    pattern: "\\bgh[pous]_[A-Za-z0-9]{36,}",
    description: "ghp_·gho_·ghu_·ghs_·github_pat_ 토큰",
    action: "OFF",
    version: 3,
  }),
];

interface Call {
  method: string;
  url: string;
  body: unknown;
}

function fakeApi(options: { test?: unknown; rules?: SecretScanRuleDto[] } = {}) {
  const calls: Call[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    calls.push({
      method,
      url,
      body: init?.body ? JSON.parse(String(init.body)) : undefined,
    });
    if (url.includes("/approvals/summary")) return json({ pendingUsers: 0 });
    if (url.includes("/auth/reauth")) return new Response(null, { status: 204 });
    if (url === "/admin/api/secret-scan/rules" && method === "GET") {
      return json({ rulesVersion: 4, maxRules: 100, items: options.rules ?? RULES });
    }
    if (url === "/admin/api/secret-scan/test") {
      return json(options.test ?? { matches: [], truncated: false });
    }
    if (url.startsWith("/admin/api/secret-scan/rules")) {
      if (method === "DELETE") return new Response(null, { status: 204 });
      return json(RULES[0], method === "POST" ? 201 : 200);
    }
    return json({ items: [] });
  });
  const writes = () =>
    calls.filter((c) => c.url.startsWith("/admin/api/secret-scan/rules") && c.method !== "GET");
  return { calls, writes, client: new AdminApiClient({ fetchImpl: withSession(fetchImpl) }) };
}

async function openFilterRules(roles: ApiAdminRole[], api = fakeApi()) {
  render(<App client={api.client} initialAdmin={signedIn(roles)} />);
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
  fireEvent.click(within(menu).getByRole("button", { name: "필터 규칙" }));
  await screen.findByTestId("filter-rule-aws_access_key_id");
  return api;
}

const row = (id: string) => screen.getByTestId(`filter-rule-${id}`);

function confirmModal(reason: string) {
  const dialog = screen.getByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("사유 (필수)"), {
    target: { value: reason },
  });
  fireEvent.change(within(dialog).getByLabelText("관리자 비밀번호 재확인 (필수)"), {
    target: { value: "pw-1234" },
  });
  return dialog;
}

describe("Settings > Filter rules", () => {
  it("shows block or warn beside an on/off switch per rule, with the description under the name", async () => {
    const api = await openFilterRules(["SYSTEM_ADMIN"]);
    expect(screen.getByRole("heading", { name: "필터 규칙", level: 1 })).toBeTruthy();
    // The page goes straight to the rules, with no introduction above them.
    expect(screen.queryByText(/현재 규칙 버전/)).toBeNull();
    expect(screen.queryByText(/스킬 버전을 확정할 때/)).toBeNull();

    const aws = row("aws_access_key_id");
    expect(within(aws).getByText("AKIA 또는 ASIA로 시작하는 20자 키 ID")).toBeTruthy();
    // A built-in rule offers the allow-list and test only; there is no clone.
    expect(within(aws).getByRole("button", { name: "예외 편집" })).toBeTruthy();
    expect(within(aws).queryByRole("button", { name: "복제" })).toBeNull();
    const radios = within(
      within(aws).getByRole("radiogroup", { name: "AWS 액세스 키 ID 동작" })
    ).getAllByRole("radio");
    expect(radios.map((r) => r.textContent)).toEqual(["차단", "경고"]);
    expect(radios.map((r) => r.getAttribute("aria-checked"))).toEqual(["true", "false"]);
    expect(radios.every((r) => !(r as HTMLButtonElement).disabled)).toBe(true);
    // Lower than before (16 px line + 2 px padding each side), closer to the switch beside it.
    expect(radios[0].className).toContain("py-0.5");
    expect(radios[0].className).toContain("leading-4");
    const toggle = within(aws).getByRole("switch", {
      name: "AWS 액세스 키 ID 검사",
    });
    expect(toggle.getAttribute("aria-checked")).toBe("true");

    // Switching off lowers protection: the confirmation warns before anything is sent.
    fireEvent.click(toggle);
    const dialog = confirmModal("오탐이 많음");
    expect(within(dialog).getByRole("note").textContent).toContain("보안 수준이 낮아집니다");
    expect(api.writes()).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "적용" }));

    await waitFor(() => expect(api.writes()).toHaveLength(1));
    const reauthAt = api.calls.findIndex((c) => c.url === "/admin/api/auth/reauth");
    const patchAt = api.calls.findIndex((c) => c.method === "PATCH");
    expect(reauthAt).toBeGreaterThan(-1);
    expect(reauthAt).toBeLessThan(patchAt);
    expect(api.calls[patchAt]).toMatchObject({
      url: "/admin/api/secret-scan/rules/aws_access_key_id",
      body: { version: 1, reason: "오탐이 많음", action: "OFF" },
    });
  });

  it("disables block and warn while a rule is off, and switching it on blocks again", async () => {
    const api = await openFilterRules(["SYSTEM_ADMIN"]);
    const github = row("github_token");
    const toggle = within(github).getByRole("switch", {
      name: "GitHub 토큰 검사",
    });
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    const radios = within(github).getAllByRole("radio");
    expect(radios.every((r) => (r as HTMLButtonElement).disabled)).toBe(true);
    // It shows what switching on will use: block for a built-in rule.
    expect(radios.map((r) => r.getAttribute("aria-checked"))).toEqual(["true", "false"]);

    fireEvent.click(toggle);
    const dialog = confirmModal("다시 검사");
    expect(within(dialog).queryByRole("note")).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: "적용" }));
    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0].body).toMatchObject({
      version: 3,
      action: "REJECT",
    });
  });

  it("explains block, warn and the switch in a card opened by pressing ? 필터 동작", async () => {
    await openFilterRules(["SYSTEM_ADMIN"]);
    const known = screen.getByRole("region", { name: "기본 규칙" });
    // The built-in list is titled 기본 규칙, the custom list 사용자 규칙.
    expect(within(known).getByRole("heading", { name: "기본 규칙" })).toBeTruthy();
    const button = within(known).getByRole("button", { name: "필터 동작" });
    // One, above the built-in rules; none beside the custom rules title or on the rules.
    expect(screen.getAllByRole("button", { name: "필터 동작" })).toHaveLength(1);
    const custom = screen.getByRole("region", { name: "사용자 규칙" });
    expect(within(custom).getByRole("heading", { name: "사용자 규칙" })).toBeTruthy();
    const add = within(custom).getByRole("button", { name: "규칙 추가" });
    expect(add.textContent).toBe("추가");
    expect(button.querySelector("svg")).toBeTruthy();

    // Resting the pointer on it does nothing; pressing it opens the card.
    fireEvent.mouseEnter(button);
    expect(button.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    const card = screen.getByRole("region", { name: "필터 동작" });
    expect(button.getAttribute("aria-controls")).toBe(card.id);
    expect(card.textContent).toContain("차단 · 걸리면 자동 반려합니다");
    expect(card.textContent).toContain("경고 · 요청은 받아 승인 대기로 두고");
    expect(card.textContent).toContain("토글 끔 · 이 규칙으로 검사하지 않습니다");

    // Pressing again, Escape, or a click elsewhere closes it.
    fireEvent.click(button);
    expect(screen.queryByRole("region", { name: "필터 동작" })).toBeNull();
    fireEvent.click(button);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("region", { name: "필터 동작" })).toBeNull();
    expect(document.activeElement).toBe(button);
    fireEvent.click(button);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByRole("region", { name: "필터 동작" })).toBeNull();
  });

  it("draws the card on top of the page below the button, or above it when there is no room", async () => {
    await openFilterRules(["SYSTEM_ADMIN"]);
    const button = within(screen.getByRole("region", { name: "기본 규칙" })).getByRole("button", {
      name: "필터 동작",
    });
    const rect = (top: number, left: number, width: number, height: number) =>
      ({ top, left, width, height, bottom: top + height, right: left + width }) as DOMRect;
    const original = HTMLElement.prototype.getBoundingClientRect;
    let buttonTop = 100;
    HTMLElement.prototype.getBoundingClientRect = function (this: HTMLElement) {
      if (this === button) return rect(buttonTop, 600, 80, 24);
      if (this.id && this.id === button.getAttribute("aria-controls")) return rect(0, 0, 300, 120);
      return original.call(this);
    };
    try {
      fireEvent.click(button);
      let card = screen.getByRole("region", { name: "필터 동작" });
      // Outside the scrolling settings pane, so nothing cuts it.
      expect(card.parentElement).toBe(document.body);
      await waitFor(() => expect(card.style.top).toBe("130px")); // bottom 124 + 6
      expect(card.style.left).toBe("380px"); // right edge 680 - 300
      fireEvent.click(button);

      buttonTop = window.innerHeight - 40; // no room below for 120 px
      fireEvent.click(button);
      card = screen.getByRole("region", { name: "필터 동작" });
      await waitFor(() => expect(card.style.top).toBe(`${buttonTop - 6 - 120}px`));
    } finally {
      HTMLElement.prototype.getBoundingClientRect = original;
    }
  });

  it("raising protection asks for a reason without the lowering warning", async () => {
    await openFilterRules(["SYSTEM_ADMIN"]);
    const radios = within(row("custom_a")).getAllByRole("radio");
    fireEvent.click(radios[0]);
    expect(within(screen.getByRole("dialog")).queryByRole("note")).toBeNull();
  });

  it("adds a custom rule as text, ignoring case, warning by default", async () => {
    const api = await openFilterRules(["SYSTEM_ADMIN"]);
    fireEvent.click(screen.getByRole("button", { name: "규칙 추가" }));
    const editor = screen.getByRole("region", { name: "규칙 추가" });
    expect(within(editor).getByText(/흔한 단어\(password= 등\)는 경고를 권합니다/)).toBeTruthy();
    fireEvent.change(within(editor).getByLabelText("이름"), {
      target: { value: "비밀번호 대입" },
    });
    fireEvent.change(within(editor).getByLabelText("패턴"), {
      target: { value: "password=" },
    });
    fireEvent.click(within(editor).getByRole("button", { name: "저장" }));
    fireEvent.click(within(confirmModal("사내 규칙")).getByRole("button", { name: "적용" }));

    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0]).toMatchObject({
      method: "POST",
      body: {
        name: "비밀번호 대입",
        pattern: "password=",
        matchType: "TEXT",
        caseInsensitive: true,
        action: "WARN",
        reason: "사내 규칙",
      },
    });
  });

  it("fills the password regex example", async () => {
    await openFilterRules(["SYSTEM_ADMIN"]);
    fireEvent.click(screen.getByRole("button", { name: "규칙 추가" }));
    const editor = screen.getByRole("region", { name: "규칙 추가" });
    fireEvent.click(within(editor).getByRole("button", { name: "정규식 예시" }));
    expect(within(editor).getByRole("button", { name: "입력 방식: 정규식" })).toBeTruthy();
    expect((within(editor).getByLabelText("패턴") as HTMLInputElement).value).toContain("password");
  });

  it("edits a rule's exceptions without a test, which stays in the rule editor", async () => {
    const api = await openFilterRules(["SYSTEM_ADMIN"]);
    const aws = row("aws_access_key_id");
    fireEvent.click(within(aws).getByRole("button", { name: "예외 편집" }));
    expect(within(aws).getByText("예외 목록")).toBeTruthy();
    // An empty list says nothing; the add button is enough.
    expect(within(aws).queryByText("예외가 없습니다.")).toBeNull();
    expect(within(aws).queryByPlaceholderText("문서의 예시 키")).toBeNull();
    expect(within(aws).queryByLabelText("샘플 텍스트")).toBeNull();
    expect(within(aws).queryByRole("button", { name: "시험" })).toBeNull();

    fireEvent.click(within(aws).getByRole("button", { name: "추가" }));
    fireEvent.change(within(aws).getByPlaceholderText("문서의 예시 키"), {
      target: { value: "AKIAEXAMPLEEXAMPLE00" },
    });
    // One line: the kind in the same menu button as the console language, the value taking the
    // rest, and a trash icon to delete it.
    const kind = within(aws).getByRole("button", { name: "예외 종류: 값" });
    expect(kind.getAttribute("aria-haspopup")).toBe("menu");
    fireEvent.click(kind);
    fireEvent.click(within(aws).getByRole("menuitemradio", { name: "경로" }));
    expect(within(aws).getByPlaceholderText("skills/*/docs/**")).toBeTruthy();
    fireEvent.click(within(aws).getByRole("button", { name: "예외 종류: 경로" }));
    fireEvent.click(within(aws).getByRole("menuitemradio", { name: "값" }));
    const value = within(aws).getByPlaceholderText("문서의 예시 키");
    expect(value.className).toContain("flex-1");
    // The help says what each kind does, without a separate warning line.
    expect(within(aws).getByText(/다음 검사부터 이 규칙이 그것을 건너뜁니다/)).toBeTruthy();
    expect(within(aws).queryByText(/진짜 키나 토큰은 넣지 마세요/)).toBeNull();
    const remove = within(aws).getByRole("button", { name: "예외 삭제" });
    expect(remove.textContent).toBe("");
    expect(remove.querySelector("svg")).toBeTruthy();
    fireEvent.click(within(aws).getByRole("button", { name: "저장" }));
    const dialog = confirmModal("문서 예시");
    expect(within(dialog).getByRole("heading", { name: "예외 변경" })).toBeTruthy();
    expect(within(dialog).getByText("AWS 액세스 키 ID 규칙의 예외를 1개로 바꿉니다.")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "적용" }));
    await waitFor(() => expect(api.writes()).toHaveLength(1));
    expect(api.writes()[0].body).toMatchObject({
      allow: [{ kind: "VALUE", value: "AKIAEXAMPLEEXAMPLE00" }],
    });
  });

  it("tests a pattern in the rule editor and marks each match in the sample it kept locally", async () => {
    const api = fakeApi({
      test: {
        matches: [{ line: 2, start: 4, end: 11, allowed: false }],
        truncated: false,
      },
    });
    await openFilterRules(["SYSTEM_ADMIN"], api);
    fireEvent.click(screen.getByRole("button", { name: "규칙 추가" }));
    const editor = screen.getByRole("region", { name: "규칙 추가" });
    fireEvent.change(within(editor).getByLabelText("패턴"), { target: { value: "KEY-[0-9]+" } });
    fireEvent.change(within(editor).getByLabelText("샘플 텍스트"), {
      target: { value: "first\nkey KEY-123 end" },
    });
    fireEvent.click(within(editor).getByRole("button", { name: "시험" }));
    const mark = await within(editor).findByText("KEY-123");
    expect(mark.tagName).toBe("MARK");
    expect(within(editor).getByText("1곳이 맞습니다.")).toBeTruthy();
    const sent = api.calls.find((c) => c.url === "/admin/api/secret-scan/test");
    expect(sent?.body).toMatchObject({
      pattern: "KEY-[0-9]+",
      matchType: "TEXT",
      caseInsensitive: true,
      sample: "first\nkey KEY-123 end",
    });
  });

  it("shows only the title and the add button when there are no custom rules", async () => {
    await openFilterRules(["SYSTEM_ADMIN"], fakeApi({ rules: [RULES[0]] }));
    const custom = screen.getByRole("region", { name: "사용자 규칙" });
    expect(within(custom).getByRole("heading", { name: "사용자 규칙" })).toBeTruthy();
    expect(within(custom).getByRole("button", { name: "규칙 추가" })).toBeTruthy();
    expect(within(custom).queryByText("추가한 규칙이 없습니다.")).toBeNull();
    expect(within(custom).queryByRole("list")).toBeNull();
  });

  it("lets a skill administrator view rules and exceptions, not change them", async () => {
    await openFilterRules(["SKILL_ADMIN"]);
    const menu = screen.getByRole("navigation", { name: "설정 메뉴" });
    expect(
      within(menu)
        .getAllByRole("button")
        .map((b) => b.textContent)
    ).toEqual(["콘솔 표시", "로그인 세션", "비밀번호 변경", "필터 규칙"]);
    // No note says so; the disabled controls show it.
    expect(screen.queryByText(/조회만 할 수 있습니다/)).toBeNull();
    for (const radio of within(row("aws_access_key_id")).getAllByRole("radio")) {
      expect((radio as HTMLButtonElement).disabled).toBe(true);
    }
    expect(
      (within(row("aws_access_key_id")).getByRole("switch") as HTMLButtonElement).disabled
    ).toBe(true);
    expect(screen.queryByRole("button", { name: "규칙 추가" })).toBeNull();
    expect(within(row("custom_a")).queryByRole("button", { name: "삭제" })).toBeNull();
    expect(
      within(row("aws_access_key_id")).queryByRole("button", { name: "예외 편집" })
    ).toBeNull();
    fireEvent.click(within(row("aws_access_key_id")).getByRole("button", { name: "예외 보기" }));
    expect(within(row("aws_access_key_id")).getByText("예외 목록")).toBeTruthy();
    expect(
      within(row("aws_access_key_id")).queryByRole("button", { name: "저장" })
    ).toBeNull();
    expect(within(row("aws_access_key_id")).queryByRole("button", { name: "시험" })).toBeNull();
  });
});
