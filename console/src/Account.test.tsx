import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import {
  AVATAR_CATEGORIES,
  AVATAR_IDS,
  Avatar,
  INITIAL_COLOR_COUNT,
  avatarInitial,
  categoryAvatarIds,
  initialColorNumber,
} from "./components/Avatar";
import { activityDetailRows } from "./lib/activity-details";
import {
  AdminApiClient,
  type AdminActivityItemDto,
  type AdminMeResponse,
  type ApiAdminRole,
} from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

function signedIn(
  roles: ApiAdminRole[],
  delegations: AdminMeResponse["delegations"] = [],
): AdminMeResponse {
  return {
    id: "usr_admin",
    loginId: "console.admin",
    name: "Console Admin",
    roles,
    delegations,
    csrfToken: "t",
  };
}

interface Call {
  method: string;
  url: string;
  body?: Record<string, unknown>;
}

const ACCOUNT = {
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  department: "Platform Team",
  email: "console.admin@corp.example.com",
  phone: "+82 10-1234-5678",
  avatar: "initial",
  groups: [] as { id: string; name: string }[],
  emailVerification: { verified: false, available: false },
};

function entry(
  n: number,
  extra: Partial<AdminActivityItemDto> = {},
): AdminActivityItemDto {
  return {
    id: `aud_${String(n).padStart(2, "0")}`,
    createdAt: `2026-12-1${n % 10}T09:00:00Z`,
    action: "user.approve",
    targetType: "user",
    targetId: `usr_${n}`,
    targetLabel: `applicant.${n}`,
    result: "SUCCESS",
    details: [],
    ...extra,
  };
}

/** A server holding `activity` (newest first) that hands it out ten at a time. */
function fakeServer(
  options: {
    /** What `/auth/me` answers, which the console takes over the one it started with. */
    me?: AdminMeResponse;
    account?: typeof ACCOUNT;
    activity?: AdminActivityItemDto[];
    refuseAvatar?: boolean;
    /** Answers the profile edit with this refusal. */
    refuseEdit?: [number, string, string, unknown?];
    /** Seconds left of the lock on the password checks when the account is read. */
    lockedSeconds?: number;
    /** Refuses the sign-out request. */
    refuseLogout?: boolean;
    failActivityPage?: number;
  } = {},
) {
  const calls: Call[] = [];
  const activity = options.activity ?? [];
  // Once the server ended the session, nothing is signed in any more.
  let signedOut = false;
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    const method = init?.method ?? "GET";
    const body = init?.body ? JSON.parse(String(init.body)) : undefined;
    calls.push({ method, url, body });
    if (url === "/admin/api/auth/logout" && method === "POST") {
      if (options.refuseLogout)
        return json({ code: "internal_error", message: "boom" }, 500);
      signedOut = true;
      return new Response(null, { status: 204 });
    }
    if (signedOut && url.startsWith("/admin/api/")) {
      return json({ code: "unauthorized", message: "Sign in" }, 401);
    }
    if (url === "/admin/api/auth/me")
      return json(options.me ?? signedIn(["SYSTEM_ADMIN"]));
    if (url === "/admin/api/auth/account" && method === "GET") {
      return json({
        ...(options.account ?? ACCOUNT),
        ...(options.lockedSeconds ? { passwordCheckLockedSeconds: options.lockedSeconds } : {}),
      });
    }
    if (url === "/admin/api/auth/account" && method === "PATCH") {
      if (options.refuseEdit) {
        const [status, code, message, details] = options.refuseEdit;
        return json({ code, message, details }, status);
      }
      const { currentPassword: _drop, ...changes } = body ?? {};
      void _drop;
      return json({ ...(options.account ?? ACCOUNT), ...changes });
    }
    if (url === "/admin/api/auth/avatar" && method === "PUT") {
      if (options.refuseAvatar) {
        return json(
          {
            code: "validation_error",
            message: "avatar must be one of the listed",
          },
          400,
        );
      }
      return json({ avatar: body?.avatar });
    }
    if (url.startsWith("/admin/api/auth/activity")) {
      const cursor = new URL(url, "http://x").searchParams.get("cursor");
      const start = cursor ? Number(cursor) : 0;
      if (
        options.failActivityPage !== undefined &&
        start === options.failActivityPage * 10
      ) {
        return json({ code: "internal_error", message: "boom" }, 500);
      }
      const items = activity.slice(start, start + 10);
      const next = start + 10 < activity.length ? String(start + 10) : null;
      return json({ items, nextCursor: next });
    }
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({
        pendingUsers: 0,
        pendingSkills: 0,
        pendingSkillDeletions: 0,
      });
    }
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return {
    client,
    calls,
    puts: () => calls.filter((c) => c.method === "PUT"),
    patches: () => calls.filter((c) => c.method === "PATCH"),
    logouts: () => calls.filter((c) => c.url === "/admin/api/auth/logout"),
  };
}

async function openAccount(
  me: AdminMeResponse,
  api: ReturnType<typeof fakeServer>,
) {
  render(<App client={api.client} initialAdmin={me} />);
  fireEvent.click(screen.getByRole("button", { name: "설정" }));
  fireEvent.click(
    within(
      await screen.findByRole("navigation", { name: "설정 메뉴" }),
    ).getByRole("button", {
      name: "계정",
    }),
  );
  await screen.findByRole("heading", { name: "계정", level: 1 });
  await screen.findByText(ACCOUNT.email);
}

describe("Account page", () => {
  it("shows the profile on the left and the activity on the right", async () => {
    const me = signedIn(["SYSTEM_ADMIN", "AUDITOR"], ["user"]);
    const api = fakeServer({ me, activity: [entry(1)] });
    await openAccount(me, api);

    const page = screen.getByTestId("account-page");
    // Two columns with no rule between them: the only rules are inside the profile.
    expect(page.className).toContain("grid-cols-2");
    expect(page.querySelectorAll(":scope > hr")).toHaveLength(0);
    // The settings body is wider than for the one-column pages.
    expect(screen.getByTestId("settings-body").className).toContain(
      "max-w-[1040px]",
    );

    // The subtitle is in one language only: no English next to the Korean heading.
    const profile = within(screen.getByRole("region", { name: "프로필" }));
    expect(screen.queryByText("Profile")).toBeNull();
    expect(profile.getByText("Console Admin")).toBeTruthy();
    // Email and phone are the account holder's own, shown in full.
    expect(profile.getByText("console.admin@corp.example.com")).toBeTruthy();
    expect(profile.getByText("+82 10-1234-5678")).toBeTruthy();
    expect(profile.getByText("부서")).toBeTruthy();
    expect(profile.getByText("Platform Team")).toBeTruthy();
    expect(profile.getByRole("button", { name: "비밀번호 변경" })).toBeTruthy();
    expect(profile.getByRole("button", { name: "아바타 변경" })).toBeTruthy();
    // The avatar is its own edit button: no separate button and no help line beside it.
    const avatarButton = profile.getByRole("button", { name: "아바타 변경" });
    expect(avatarButton.getAttribute("data-testid")).toBe("avatar-edit");
    // Its only text is the initial drawn in the avatar; the name is its label.
    expect(avatarButton.textContent).toBe("C");
    expect(avatarButton.querySelector('[data-testid="avatar"]')).not.toBeNull();
    expect(screen.queryByText("기본은 아이디 첫 글자입니다.")).toBeNull();
    // The pencil lies over it, shown only while pointed at or focused, quickly and without motion
    // when the system asks for less.
    const overlay = avatarButton.querySelector(
      '[data-testid="avatar-edit-overlay"]',
    )!;
    expect(overlay.className).toContain("opacity-0");
    expect(overlay.className).toContain("group-hover:opacity-100");
    expect(overlay.className).toContain("group-focus-visible:opacity-100");
    expect(overlay.className).toContain("duration-100");
    expect(overlay.className).toContain("motion-reduce:transition-none");
    expect(overlay.querySelector("svg")).not.toBeNull();
    // Nothing is editable until the pencil is pressed.
    expect(profile.getByRole("button", { name: "프로필 편집" })).toBeTruthy();
    expect(profile.queryByRole("textbox")).toBeNull();

    // Granted permissions: roles and deputy appointments.
    const permissions = within(screen.getByTestId("account-permissions"));
    expect(
      permissions.getAllByRole("listitem").map((li) => li.textContent),
    ).toEqual(["시스템 관리자", "감사자", "사용자 승인 대리자"]);
    // No groups exist yet.
    expect(profile.getByText("속한 그룹이 없습니다.")).toBeTruthy();

    const activity = within(screen.getByRole("region", { name: "활동 목록" }));
    expect(screen.queryByText("Activity Stream")).toBeNull();
    expect(await activity.findByText("사용자 승인")).toBeTruthy();
    expect(activity.getByText("applicant.1")).toBeTruthy();
    expect(activity.queryByRole("button", { name: "더보기" })).toBeNull();
    // No dot in front of an entry: the first thing in a row is its words.
    for (const li of within(
      screen.getByTestId("account-activity"),
    ).getAllByRole("listitem")) {
      expect(li.querySelector(":scope > span[aria-hidden]")).toBeNull();
      expect(li.querySelector("svg")).toBeNull();
    }
  });

  it("shows a missing email or phone as not registered, and an empty activity list", async () => {
    const me = signedIn([], ["skill"]);
    const api = fakeServer({
      me,
      account: {
        ...ACCOUNT,
        email: undefined,
        phone: undefined,
        department: undefined,
      } as unknown as typeof ACCOUNT,
    });
    render(<App client={api.client} initialAdmin={me} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "설정 메뉴" }),
      ).getByRole("button", {
        name: "계정",
      }),
    );
    expect((await screen.findAllByText("등록되지 않음")).length).toBe(3);
    expect(
      await screen.findByText("아직 기록된 활동이 없습니다."),
    ).toBeTruthy();
    expect(await screen.findByText("스킬 승인 대리자")).toBeTruthy();
  });

  it("loads ten activities, then ten more each time Show more is pressed, with a rule under each", async () => {
    const all = Array.from({ length: 23 }, (_, i) =>
      entry(i + 1, { action: "skill.version_approve" }),
    );
    const api = fakeServer({ activity: all });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);

    const list = () =>
      within(screen.getByTestId("account-activity")).getAllByRole("listitem");
    await waitFor(() => expect(list()).toHaveLength(10));
    // A rule under every entry.
    for (const li of list()) {
      expect(li.className).toContain("border-b");
      // The faintest rule; the stronger one under each day's heading frames the days instead.
      expect(li.className).toContain("border-[var(--border-faint)]");
      expect(li.className).not.toContain("border-[var(--border-default)]");
    }
    expect(list()[0].textContent).toContain("스킬 버전 승인");

    // The button spans the width of the list.
    const more = screen.getByRole("button", { name: "더보기" });
    expect(more.className).toContain("w-full");
    expect(
      screen.getByRole("region", { name: "활동 목록" }).contains(more),
    ).toBe(true);
    expect(screen.getByTestId("account-activity").contains(more)).toBe(false);
    fireEvent.click(more);
    await waitFor(() => expect(list()).toHaveLength(20));
    fireEvent.click(screen.getByRole("button", { name: "더보기" }));
    await waitFor(() => expect(list()).toHaveLength(23));
    // The last page ends the list.
    expect(screen.queryByRole("button", { name: "더보기" })).toBeNull();
    expect(
      api.calls
        .filter((c) => c.url.startsWith("/admin/api/auth/activity"))
        .map((c) => c.url),
    ).toEqual([
      "/admin/api/auth/activity",
      "/admin/api/auth/activity?cursor=10",
      "/admin/api/auth/activity?cursor=20",
    ]);
  });

  it("marks a refused action, hides the account's own name as a target, and renders untrusted text as text", async () => {
    const api = fakeServer({
      activity: [
        entry(1, { action: "user.reject", result: "DENIED" }),
        entry(2, {
          action: "admin.login",
          targetId: "usr_admin",
          targetLabel: "console.admin",
        }),
        entry(3, { action: "skill.publish_x", targetLabel: "<b>bold</b>" }),
      ],
    });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    const list = await screen.findByTestId("account-activity");
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(3),
    );
    const [refused, login, unknown] = within(list).getAllByRole("listitem");
    expect(refused.textContent).toContain("사용자 반려");
    expect(refused.textContent).toContain("실패");
    expect(login.textContent).toContain("관리자 로그인");
    expect(login.textContent).not.toContain("console.admin");
    // An action the console has no words for still shows, under a general name; the label is text.
    expect(unknown.textContent).toContain("기타 작업");
    expect(unknown.textContent).toContain("<b>bold</b>");
    expect(unknown.querySelector("b")).toBeNull();
  });

  it("shows each entry's details at once, under the title, in lighter and smaller type", async () => {
    const detail = (key: string, value: string) => ({ key, value });
    const api = fakeServer({
      activity: [
        entry(1, {
          action: "admin.account.update",
          targetLabel: null,
          details: [detail("changed", "email,phone,department")],
        }),
        entry(2, {
          action: "admin.avatar.update",
          targetLabel: null,
          details: [detail("from", "initial"), detail("to", "face-04")],
        }),
        entry(3, {
          action: "admin.idle_timeout.update",
          targetLabel: null,
          details: [detail("from", "30"), detail("to", "60")],
        }),
        entry(4, {
          action: "admin.password_change",
          targetLabel: null,
          details: [
            detail("endedConsoleSessions", "1"),
            detail("endedAppSessions", "2"),
          ],
        }),
        entry(5, {
          action: "user.revoke",
          details: [detail("reason", "Left <i>the</i> project")],
        }),
        entry(6, { action: "admin.login", targetLabel: null }),
        entry(7, {
          action: "user.update",
          details: [detail("changed", "name,bogus"), detail("secret", "no")],
        }),
      ],
    });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    const list = await screen.findByTestId("account-activity");
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(7),
    );
    const items = within(list).getAllByRole("listitem");
    const text = (i: number) => items[i].textContent;

    expect(text(0)).toContain("바뀐 항목이메일, 전화번호, 부서");
    expect(text(1)).toContain("변경기본 → 얼굴 4");
    expect(text(2)).toContain("변경30분 → 1시간");
    expect(text(3)).toContain("종료된 세션콘솔 1개, 앱 2개");
    expect(text(4)).toContain("사유Left <i>the</i> project");
    // A reason is text, never markup.
    expect(items[4].querySelector("i")).toBeNull();
    // No details, no box; an unknown field or key is left out, not shown raw.
    expect(within(items[5]).queryByTestId("activity-details")).toBeNull();
    expect(text(6)).toContain("바뀐 항목이름");
    expect(text(6)).not.toContain("bogus");
    expect(text(6)).not.toContain("secret");

    // Shown from the start: nothing to press, nothing that folds.
    // (Only the day headings fold; no entry has a toggle of its own.)
    expect(list.querySelectorAll("li button, li [aria-expanded]")).toHaveLength(
      0,
    );

    // Title lighter and smaller than before; labels and times lighter still.
    const title = items[0].querySelector("div.font-medium")!;
    expect(title.className).toContain("text-[12.5px]");
    expect(title.className).toContain("text-[var(--text-soft)]");
    expect(title.className).not.toContain("font-semibold");
    expect(title.className).not.toContain("text-[var(--text-primary)]");
    expect(items[0].querySelector("dt")!.className).toContain(
      "text-[var(--text-muted)]",
    );
    expect(items[0].querySelector("dd")!.className).toContain(
      "text-[var(--text-soft)]",
    );
    // The time sits beside the title, lighter and smaller than it.
    const time = items[0].querySelector("time")!;
    expect(title.contains(time)).toBe(true);
    expect(time.className).toContain("text-[var(--text-muted)]");
    expect(time.className).toContain("text-[11.5px]");
    expect(time.className).toContain("font-normal");
  });

  it("words the details in English when the console is", async () => {
    const me = signedIn(["AUDITOR"]);
    const api = fakeServer({
      me,
      activity: [
        entry(1, {
          action: "admin.avatar.update",
          targetLabel: null,
          details: [
            { key: "from", value: "face-02" },
            { key: "to", value: "initial" },
          ],
        }),
        entry(2, {
          action: "user.revoke",
          details: [{ key: "reason", value: "Left the project" }],
        }),
      ],
    });
    window.localStorage.setItem("console:language", "en");
    render(<App client={api.client} initialAdmin={me} />);
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "Settings menu" }),
      ).getByRole("button", {
        name: "Account",
      }),
    );
    const list = await screen.findByTestId("account-activity");
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(2),
    );
    expect(list.textContent).toContain("ChangeFace 2 → Default");
    expect(list.textContent).toContain("ReasonLeft the project");
  });

  it("tells the failure when the next page cannot be loaded, and keeps what is shown", async () => {
    const all = Array.from({ length: 15 }, (_, i) => entry(i + 1));
    const api = fakeServer({ activity: all, failActivityPage: 1 });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    const list = () =>
      within(screen.getByTestId("account-activity")).getAllByRole("listitem");
    await waitFor(() => expect(list()).toHaveLength(10));
    fireEvent.click(screen.getByRole("button", { name: "더보기" }));
    expect(
      await screen.findByText("다음 활동을 불러오지 못했습니다."),
    ).toBeTruthy();
    expect(list()).toHaveLength(10);
    expect(screen.getByRole("button", { name: "더보기" })).toBeTruthy();
  });

  it("changes the avatar from the list, and only after the server confirmed", async () => {
    const api = fakeServer();
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    expect(screen.getAllByTestId("avatar")[0].getAttribute("data-avatar")).toBe(
      "initial",
    );

    fireEvent.click(screen.getByRole("button", { name: "아바타 변경" }));
    const dialog = within(screen.getByRole("dialog"));
    const tabs = dialog.getAllByRole("tab");
    expect(tabs.map((t) => t.textContent)).toEqual(["인물", "동물", "조형", "레트로"]);
    expect(tabs[0].getAttribute("aria-selected")).toBe("true");
    const options = dialog.getAllByRole("radio");
    // The default plus twenty-three presets in the active category; saving before change is disabled.
    expect(options).toHaveLength(24);
    expect(options[0].getAttribute("aria-checked")).toBe("true");
    expect(
      (dialog.getByRole("button", { name: "저장" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);

    // Switching tabs keeps 24 options (initial + 23 presets) and picks across categories.
    fireEvent.click(dialog.getByRole("tab", { name: "동물" }));
    expect(dialog.getAllByRole("radio")).toHaveLength(24);
    expect(dialog.getAllByRole("radio")[0].getAttribute("aria-checked")).toBe("true");
    fireEvent.click(dialog.getByRole("radio", { name: "동물 4" }));
    expect(
      dialog
        .getByRole("radio", { name: "동물 4" })
        .getAttribute("aria-checked"),
    ).toBe("true");
    // Back to 인물 and pick 얼굴 3; nothing is sent until saving.
    fireEvent.click(dialog.getByRole("tab", { name: "인물" }));
    fireEvent.click(dialog.getByRole("radio", { name: "얼굴 3" }));
    expect(
      dialog
        .getByRole("radio", { name: "얼굴 3" })
        .getAttribute("aria-checked"),
    ).toBe("true");
    expect(dialog.getAllByRole("radio")[0].getAttribute("aria-checked")).toBe("false");
    // Nothing is sent, and the page behind keeps the old one, until saving.
    expect(api.puts()).toEqual([]);
    expect(screen.getAllByTestId("avatar")[0].getAttribute("data-avatar")).toBe(
      "initial",
    );

    fireEvent.click(dialog.getByRole("button", { name: "저장" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.puts()).toEqual([
      {
        method: "PUT",
        url: "/admin/api/auth/avatar",
        body: { avatar: "face-03" },
      },
    ]);
    expect(screen.getAllByTestId("avatar")[0].getAttribute("data-avatar")).toBe(
      "face-03",
    );
    // What was just done shows on top: the first page is loaded again.
    await waitFor(() =>
      expect(
        api.calls.filter((c) => c.url === "/admin/api/auth/activity"),
      ).toHaveLength(2),
    );
  });

  it("opens on the category of the current avatar and saves a preset from another category", async () => {
    const api = fakeServer({ account: { ...ACCOUNT, avatar: "pixel-12" } });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);

    fireEvent.click(screen.getByRole("button", { name: "아바타 변경" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByRole("tab", { name: "레트로" }).getAttribute("aria-selected")).toBe("true");
    expect(dialog.getByRole("radio", { name: "레트로 12" }).getAttribute("aria-checked")).toBe("true");

    fireEvent.click(dialog.getByRole("tab", { name: "조형" }));
    fireEvent.click(dialog.getByRole("radio", { name: "조형 7" }));
    fireEvent.click(dialog.getByRole("button", { name: "저장" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.puts()).toEqual([
      {
        method: "PUT",
        url: "/admin/api/auth/avatar",
        body: { avatar: "geo-07" },
      },
    ]);
    expect(screen.getAllByTestId("avatar")[0].getAttribute("data-avatar")).toBe("geo-07");
  });

  it("keeps the dialog and the old avatar when the server refuses, and cancel sends nothing", async () => {
    const api = fakeServer({ refuseAvatar: true });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);

    fireEvent.click(screen.getByRole("button", { name: "아바타 변경" }));
    fireEvent.click(screen.getByRole("radio", { name: "얼굴 1" }));
    fireEvent.click(screen.getByRole("button", { name: "저장" }));
    expect(await screen.findByText("아바타를 바꾸지 못했습니다.")).toBeTruthy();
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getAllByTestId("avatar")[0].getAttribute("data-avatar")).toBe(
      "initial",
    );

    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "취소" }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(api.puts()).toHaveLength(1);
  });

  it("edits the profile in a dialog, with the current password last, and sends only what changed", async () => {
    const api = fakeServer({ activity: [entry(1)] });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);

    // The pencil sits at the right end of the profile title row.
    const heading = screen.getByRole("heading", { name: "프로필", level: 2 });
    const pencil = screen.getByRole("button", { name: "프로필 편집" });
    expect(heading.parentElement!.contains(pencil)).toBe(true);
    // Inside the wrapper that carries the tip of a locked state, which is the last thing in the row.
    expect(heading.parentElement!.lastElementChild).toBe(pencil.parentElement);
    // Nothing is edited on the page itself: the details open in a dialog.
    fireEvent.click(pencil);
    const dialog = within(screen.getByRole("dialog", { name: "프로필 편집" }));
    expect(screen.queryByTestId("profile-edit-form")).toBeNull();

    const field = (name: string) =>
      dialog.getByLabelText(name) as HTMLInputElement;
    const save = dialog.getByRole("button", {
      name: "저장",
    }) as HTMLButtonElement;
    expect(field("이름").value).toBe("Console Admin");
    expect(field("이메일").value).toBe(ACCOUNT.email);
    expect(field("전화번호").value).toBe(ACCOUNT.phone);
    expect(field("부서").value).toBe("Platform Team");
    // The current password comes last, empty and read-only until focused.
    const inputs = [...screen.getByRole("dialog").querySelectorAll("input")];
    expect(inputs.map((i) => i.id)).toEqual([
      "profile-name",
      "profile-email",
      "profile-phone",
      "profile-department",
      "profile-password",
    ]);
    const password = field("현재 비밀번호");
    expect(password.type).toBe("password");
    expect(password.readOnly).toBe(true);
    expect(password.getAttribute("autocomplete")).toBe("off");
    expect(save.disabled).toBe(true);

    fireEvent.change(field("이름"), { target: { value: " New Name " } });
    // A change without the password, and the password without a change, both stay shut.
    expect(save.disabled).toBe(true);
    fireEvent.focus(password);
    expect(password.readOnly).toBe(false);
    fireEvent.change(password, { target: { value: "Old-Harbor-Lantern-1" } });
    expect(save.disabled).toBe(false);
    // The server refuses a blank name, email or phone; a blank department clears it.
    fireEvent.change(field("이메일"), { target: { value: "  " } });
    expect(save.disabled).toBe(true);
    fireEvent.change(field("이메일"), { target: { value: ACCOUNT.email } });
    fireEvent.change(field("부서"), { target: { value: "" } });
    expect(save.disabled).toBe(false);

    expect(api.patches()).toEqual([]);
    fireEvent.click(save);
    // Confirmed: the dialog is dismissed and the page shows what the server answered.
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.patches()).toEqual([
      {
        method: "PATCH",
        url: "/admin/api/auth/account",
        body: {
          currentPassword: "Old-Harbor-Lantern-1",
          name: "New Name",
          department: "",
        },
      },
    ]);
    expect(screen.getByText("New Name")).toBeTruthy();
    expect(screen.queryByText("Platform Team")).toBeNull();
    expect(screen.getByRole("button", { name: "프로필 편집" })).toBeTruthy();
    expect(screen.queryByText("Old-Harbor-Lantern-1")).toBeNull();
    // The change belongs on top of the activity list: its first page is loaded again.
    await waitFor(() =>
      expect(
        api.calls.filter((c) => c.url === "/admin/api/auth/activity"),
      ).toHaveLength(2),
    );
  });

  it("writes the lock in the dialog with 5/5, the time left and that the sign-in stays", async () => {
    const api = fakeServer({
      refuseEdit: [
        429,
        "too_many_attempts",
        "Too many attempts; please retry later",
        { retryAfterSeconds: 900, failedAttempts: 5, maxAttempts: 5 },
      ],
    });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    fireEvent.click(screen.getByRole("button", { name: "프로필 편집" }));
    fireEvent.change(screen.getByLabelText("전화번호"), {
      target: { value: "+82 10-0000-0000" },
    });
    const password = screen.getByLabelText("현재 비밀번호");
    fireEvent.focus(password);
    fireEvent.change(password, { target: { value: "Whatever-Pass-1" } });
    fireEvent.keyDown(password, { key: "Enter" });

    const dialog = screen.getByRole("dialog");
    const message = await within(dialog).findByRole("alert");
    expect(message.textContent).toBe(
      "현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다 (5/5). 15분 뒤에 다시 시도해 주세요. 로그인은 유지되며 다른 화면은 그대로 쓸 수 있습니다.",
    );
    expect(message.className).toContain("text-[var(--status-danger)]");
    expect(screen.queryByText("계정 정보를 바꾸지 못했습니다.")).toBeNull();
    // Nothing is lost: the dialog stays open with what was typed, and the session is not ended.
    expect((screen.getByLabelText("전화번호") as HTMLInputElement).value).toBe(
      "+82 10-0000-0000",
    );
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
  });

  it("switches the profile and password buttons off while the checks are locked, and says why on hover", async () => {
    const api = fakeServer({ lockedSeconds: 720 });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    const pencil = await screen.findByRole("button", { name: "프로필 편집" });
    const password = screen.getByRole("button", { name: "비밀번호 변경" });
    for (const button of [pencil, password]) {
      // Not `disabled`, so the pointer and the keyboard still reach it for the tip.
      expect(button.getAttribute("aria-disabled")).toBe("true");
      expect((button as HTMLButtonElement).disabled).toBe(false);
      expect(button.className).toContain("opacity-40");
    }
    expect(pencil.getAttribute("title")).toBeNull();

    // Pressing does nothing: no dialog opens.
    fireEvent.click(pencil);
    fireEvent.click(password);
    expect(screen.queryByRole("dialog")).toBeNull();

    // Hovering says why and for how long; leaving takes it away.
    fireEvent.mouseEnter(password.parentElement!);
    expect((await screen.findByRole("tooltip")).textContent).toBe(
      "현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다. 12분 뒤에 다시 시도할 수 있습니다.",
    );
    expect(password.getAttribute("aria-describedby")).toBe(screen.getByRole("tooltip").id);
    // A speech bubble in its own tip colors (turned light on the dark theme by the tokens), with
    // a tail that points at the control.
    const bubble = screen.getByRole("tooltip");
    expect(bubble.className).toContain("bg-[var(--tooltip-bg)]");
    expect(bubble.className).toContain("text-[var(--tooltip-fg)]");
    expect(within(bubble).getByTestId("hover-tip-tail").className).toContain("rotate-45");
    fireEvent.mouseLeave(password.parentElement!);
    expect(screen.queryByRole("tooltip")).toBeNull();

    // The keyboard gets the same tip, and Escape closes it.
    fireEvent.focus(pencil);
    expect(await screen.findByRole("tooltip")).toBeTruthy();
    fireEvent.keyDown(pencil, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("draws its dialogs on the page's top layer, so the dimming covers the settings menu too", async () => {
    const api = fakeServer({});
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    fireEvent.click(await screen.findByRole("button", { name: "프로필 편집" }));
    // A direct child of the body: not inside the settings page, whose entry animation would make
    // it the frame of a fixed overlay and leave the menu beside it undimmed and clickable.
    const profile = screen.getByRole("dialog", { name: "프로필 편집" });
    expect(profile.parentElement).toBe(document.body);
    expect(profile.className).toContain("fixed inset-0");
    fireEvent.click(within(profile).getByRole("button", { name: "취소" }));
    fireEvent.click(screen.getByRole("button", { name: "비밀번호 변경" }));
    expect(screen.getByRole("dialog").parentElement).toBe(document.body);
  });

  it("has the buttons on and no tip when nothing is locked", async () => {
    const api = fakeServer({});
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    const pencil = await screen.findByRole("button", { name: "프로필 편집" });
    expect(pencil.getAttribute("aria-disabled")).toBeNull();
    expect(pencil.getAttribute("title")).toBe("프로필 편집");
    fireEvent.mouseEnter(pencil.parentElement!);
    expect(screen.queryByRole("tooltip")).toBeNull();
    fireEvent.click(pencil);
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("switches both buttons off at once when a try inside the dialog reaches the lock, and back on when it ends", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const api = fakeServer({
        refuseEdit: [
          429,
          "too_many_attempts",
          "Too many attempts; please retry later",
          { retryAfterSeconds: 900, failedAttempts: 5, maxAttempts: 5 },
        ],
      });
      await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
      fireEvent.click(await screen.findByRole("button", { name: "프로필 편집" }));
      fireEvent.change(screen.getByLabelText("전화번호"), {
        target: { value: "+82 10-0000-0000" },
      });
      const field = screen.getByLabelText("현재 비밀번호");
      fireEvent.focus(field);
      fireEvent.change(field, { target: { value: "Wrong-Current-Pass-1" } });
      fireEvent.keyDown(field, { key: "Enter" });
      const dialog = screen.getByRole("dialog");
      await within(dialog).findByRole("alert");

      // Saving is off while locked, even with everything filled in.
      expect(
        (within(dialog).getByRole("button", { name: "저장" }) as HTMLButtonElement).disabled,
      ).toBe(true);
      // The dialog cannot be closed while a request runs; cancel works once that has settled.
      await waitFor(() => {
        const open = screen.queryByRole("dialog");
        if (open) fireEvent.click(within(open).getByRole("button", { name: "취소" }));
        expect(screen.queryByRole("dialog")).toBeNull();
      });
      expect(
        screen.getByRole("button", { name: "프로필 편집" }).getAttribute("aria-disabled"),
      ).toBe("true");
      expect(
        screen.getByRole("button", { name: "비밀번호 변경" }).getAttribute("aria-disabled"),
      ).toBe("true");

      // The lock ends on its own, without reloading the page.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(901_000);
      });
      expect(
        screen.getByRole("button", { name: "프로필 편집" }).getAttribute("aria-disabled"),
      ).toBeNull();
      expect(
        screen.getByRole("button", { name: "비밀번호 변경" }).getAttribute("aria-disabled"),
      ).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps the dialog and what was typed when the current password is wrong, and cancel drops it", async () => {
    const api = fakeServer({
      refuseEdit: [
        401,
        "invalid_credentials",
        "Current password is incorrect",
        { failedAttempts: 2, maxAttempts: 5 },
      ],
    });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    fireEvent.click(screen.getByRole("button", { name: "프로필 편집" }));
    fireEvent.change(screen.getByLabelText("전화번호"), {
      target: { value: "+82 10-0000-0000" },
    });
    const password = screen.getByLabelText("현재 비밀번호");
    fireEvent.focus(password);
    fireEvent.change(password, { target: { value: "Wrong-Current-Pass-1" } });
    fireEvent.keyDown(password, { key: "Enter" });

    // In red under the fields of the dialog, with which try it was, not in the top notice.
    const message = await within(screen.getByRole("dialog")).findByRole("alert");
    expect(message.textContent).toBe("현재 비밀번호가 올바르지 않습니다. 다시 입력해 주세요. (2/5)");
    expect(message.className).toContain("text-[var(--status-danger)]");
    expect(screen.queryByText("계정 정보를 바꾸지 못했습니다.")).toBeNull();
    expect((screen.getByLabelText("전화번호") as HTMLInputElement).value).toBe(
      "+82 10-0000-0000",
    );
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(api.patches()).toHaveLength(1);

    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "취소" }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    // The page behind still holds the old value, and a new dialog starts from it.
    expect(screen.getByText(ACCOUNT.phone)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "프로필 편집" }));
    expect((screen.getByLabelText("전화번호") as HTMLInputElement).value).toBe(
      ACCOUNT.phone,
    );
    expect(
      (screen.getByLabelText("현재 비밀번호") as HTMLInputElement).value,
    ).toBe("");
    // The X and Escape close it too, sending nothing more.
    fireEvent.click(
      within(screen.getByRole("dialog")).getByRole("button", { name: "닫기" }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "프로필 편집" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(api.patches()).toHaveLength(1);
  });

  it("explains a value the server refuses, and lets an account without contact details add them", async () => {
    const api = fakeServer({
      account: {
        ...ACCOUNT,
        email: undefined,
        phone: undefined,
        department: undefined,
      } as unknown as typeof ACCOUNT,
      refuseEdit: [400, "validation_error", "Invalid email address"],
    });
    render(
      <App client={api.client} initialAdmin={signedIn(["SYSTEM_ADMIN"])} />,
    );
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "설정 메뉴" }),
      ).getByRole("button", {
        name: "계정",
      }),
    );
    fireEvent.click(await screen.findByRole("button", { name: "프로필 편집" }));
    // Empty to begin with; the email and phone must both be given, the department need not be.
    expect((screen.getByLabelText("이메일") as HTMLInputElement).value).toBe(
      "",
    );
    expect((screen.getByLabelText("부서") as HTMLInputElement).value).toBe("");
    fireEvent.change(screen.getByLabelText("이메일"), {
      target: { value: "bad" },
    });
    const password = screen.getByLabelText("현재 비밀번호");
    fireEvent.focus(password);
    fireEvent.change(password, { target: { value: "Old-Harbor-Lantern-1" } });
    expect(
      (screen.getByRole("button", { name: "저장" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    fireEvent.change(screen.getByLabelText("전화번호"), {
      target: { value: "+82 10-1111-2222" },
    });
    fireEvent.click(screen.getByRole("button", { name: "저장" }));
    expect(
      await screen.findByText("계정 정보를 바꾸지 못했습니다."),
    ).toBeTruthy();
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(api.patches()[0].body).toEqual({
      currentPassword: "Old-Harbor-Lantern-1",
      email: "bad",
      phone: "+82 10-1111-2222",
    });
  });

  it("is in English when the console is", async () => {
    const me = signedIn(["AUDITOR"]);
    const api = fakeServer({ me });
    window.localStorage.setItem("console:language", "en");
    render(<App client={api.client} initialAdmin={me} />);
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "Settings menu" }),
      ).getByRole("button", {
        name: "Account",
      }),
    );
    expect(
      await screen.findByText("console.admin@corp.example.com"),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Change password" }),
    ).toBeTruthy();
    expect(screen.getByText("You do not belong to any group.")).toBeTruthy();
    // English headings and no Korean beside them, in the heading and on the Show more button.
    expect(screen.getByRole("region", { name: "Profile" })).toBeTruthy();
    expect(
      screen.getByRole("region", { name: "Activity Stream" }),
    ).toBeTruthy();
    expect(screen.queryByText("프로필")).toBeNull();
    expect(screen.queryByText("활동 목록")).toBeNull();
  });

  it("signs out from the bottom of the profile, for every console account", async () => {
    for (const me of [signedIn(["SYSTEM_ADMIN"]), signedIn([], ["skill"])]) {
      const api = fakeServer({ me });
      await openAccount(me, api);
      // After the groups, under a rule, as the last thing in the profile column.
      const profile = screen.getByRole("region", { name: "프로필" });
      const button = within(profile).getByRole("button", { name: "로그아웃" });
      expect(profile.lastElementChild).toBe(button);
      expect(button.previousElementSibling!.tagName).toBe("HR");
      expect(
        screen
          .getByText("속한 그룹이 없습니다.")
          .compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING,
      ).toBeTruthy();
      expect(api.logouts()).toEqual([]);

      // No confirmation first: the session ends and the console returns to its sign-in screen.
      fireEvent.click(button);
      expect(
        await screen.findByRole("button", { name: "로그인" }),
      ).toBeTruthy();
      expect(api.logouts()).toHaveLength(1);
      expect(screen.queryByTestId("account-page")).toBeNull();
      cleanup();
    }
  });

  it("says so and stays signed in when the server does not end the session", async () => {
    const api = fakeServer({ refuseLogout: true });
    await openAccount(signedIn(["SYSTEM_ADMIN"]), api);
    fireEvent.click(screen.getByRole("button", { name: "로그아웃" }));
    expect(await screen.findByText("로그아웃하지 못했습니다.")).toBeTruthy();
    // Still the account page, and the button is back for another try.
    expect(screen.getByTestId("account-page")).toBeTruthy();
    await waitFor(() =>
      expect(
        (screen.getByRole("button", { name: "로그아웃" }) as HTMLButtonElement)
          .disabled,
      ).toBe(false),
    );
    expect(screen.queryByRole("button", { name: "로그인" })).toBeNull();
  });
});

describe("Avatar", () => {
  it("draws the first character of the login ID in capitals, larger than a third of the circle", () => {
    expect(avatarInitial("console.admin")).toBe("C");
    expect(avatarInitial("  jane")).toBe("J");
    expect(avatarInitial("정훈")).toBe("정");
    expect(avatarInitial("")).toBe("?");

    render(<Avatar avatar="initial" loginId="console.admin" size={72} />);
    const text = document.querySelector("svg text")!;
    expect(text.textContent).toBe("C");
    // The letter is about 58% of the 40-unit drawing (it was about a third).
    expect(Number(text.getAttribute("font-size"))).toBeGreaterThanOrEqual(22);
    // Medium weight (it was bold, issue #87) on white.
    expect(text.getAttribute("font-weight")).toBe("500");
    expect(text.getAttribute("fill")).toBe("var(--avatar-initial-fg)");
  });

  it("gives the initial one of 30 colors by login ID: the same every time, spread over the palette", () => {
    const color = (loginId: string) =>
      (
        render(<Avatar avatar="initial" loginId={loginId} size={32} />)
          .container.querySelector<HTMLElement>("[data-avatar]")!
      ).style.background;

    const first = color("console.admin");
    expect(first).toBe(`var(--avatar-initial-${initialColorNumber("console.admin")})`);
    // Same ID, same color; spaces around it and the other normalization form do not matter.
    expect(initialColorNumber("console.admin")).toBe(initialColorNumber("  console.admin "));
    expect(initialColorNumber("정훈".normalize("NFD"))).toBe(initialColorNumber("정훈"));

    const seen = new Set<number>();
    for (let i = 0; i < 300; i++) {
      const n = initialColorNumber(`user${i}`);
      expect(n).toBeGreaterThanOrEqual(1);
      expect(n).toBeLessThanOrEqual(INITIAL_COLOR_COUNT);
      seen.add(n);
    }
    // 300 accounts reach nearly every one of the 30 colors.
    expect(seen.size).toBeGreaterThanOrEqual(27);

    // A face keeps its own pastel background, not the initial's color.
    const face = render(<Avatar avatar="face-14" loginId="console.admin" size={32} />);
    expect(
      face.container.querySelector<HTMLElement>("[data-avatar]")!.style.background,
    ).toBe("var(--avatar-bg-14)");
  });

  it("lists the default and twenty-three presets in each of the four categories, all using tokens only", () => {
    expect(AVATAR_CATEGORIES).toEqual(["human", "critter", "geo", "pixel"]);
    expect(AVATAR_IDS).toHaveLength(93);
    expect(AVATAR_IDS[0]).toBe("initial");
    expect(AVATAR_IDS.at(-1)).toBe("pixel-23");
    for (const cat of AVATAR_CATEGORIES) {
      const catIds = categoryAvatarIds(cat);
      expect(catIds).toHaveLength(24);
      expect(catIds[0]).toBe("initial");
    }
    for (const id of AVATAR_IDS.slice(1)) {
      const { container, unmount } = render(<Avatar avatar={id} loginId="a" size={32} />);
      const root = container.querySelector<HTMLElement>("[data-avatar]")!;
      expect(root.getAttribute("data-avatar")).toBe(id);
      expect(root.style.background).toMatch(/^var\(--avatar-/);
      expect(container.querySelector("text")).toBeNull();
      const colors = [...container.querySelectorAll("[fill],[stroke]")].flatMap(
        (el) => [el.getAttribute("fill"), el.getAttribute("stroke")],
      );
      for (const color of colors.filter((c) => c && c !== "none")) {
        expect(color).toMatch(/^var\(--avatar-/);
      }
      unmount();
    }
  });

  it("draws a preset for a listed ID, initial for unlisted IDs, and formats category changes", () => {
    const { container, rerender } = render(
      <Avatar avatar="face-05" loginId="a" size={32} />,
    );
    expect(container.querySelector("text")).toBeNull();
    expect(
      container.querySelector("[data-avatar]")!.getAttribute("data-avatar"),
    ).toBe("face-05");
    for (const bad of ["face-00", "face-24", "critter-24", "geo-00", "pixel-99", "../x", "", "FACE-01"]) {
      rerender(<Avatar avatar={bad} loginId="zed" size={32} />);
      expect(
        container.querySelector("[data-avatar]")!.getAttribute("data-avatar"),
      ).toBe("initial");
      expect(container.querySelector("text")!.textContent).toBe("Z");
    }

    const koRows = activityDetailRows(
      {
        action: "admin.avatar.update",
        details: [
          { key: "from", value: "critter-04" },
          { key: "to", value: "pixel-12" },
        ],
      },
      "ko",
    );
    expect(koRows).toEqual([{ label: "변경", value: "동물 4 → 레트로 12" }]);
    const enRows = activityDetailRows(
      {
        action: "admin.avatar.update",
        details: [
          { key: "from", value: "geo-07" },
          { key: "to", value: "initial" },
        ],
      },
      "en",
    );
    expect(enRows).toEqual([{ label: "Change", value: "Geometric 7 → Default" }]);
  });
});
