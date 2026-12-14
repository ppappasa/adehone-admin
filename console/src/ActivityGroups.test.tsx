import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { groupActivityByDay } from "./lib/activity-groups";
import {
  AdminApiClient,
  type AdminActivityItemDto,
  type AdminMeResponse,
} from "./lib/api-client";
import { localToday } from "./lib/datetime";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
});

const item = (
  id: string,
  createdAt: string,
  extra: Partial<AdminActivityItemDto> = {},
) =>
  ({
    id,
    createdAt,
    action: "admin.login",
    targetType: "user",
    targetId: null,
    targetLabel: null,
    result: "SUCCESS",
    details: [],
    ...extra,
  }) as AdminActivityItemDto;

/** A server timestamp for a local wall-clock moment, so the test holds in any time zone. */
function at(y: number, m: number, d: number, hh: number, mm: number): string {
  return new Date(y, m - 1, d, hh, mm, 0)
    .toISOString()
    .replace(/\.\d{3}Z$/, "Z");
}

describe("groupActivityByDay", () => {
  // Monday 2026-12-14, early afternoon, local time.
  const now = new Date(2026, 11, 14, 13, 0, 0);

  it("names today and yesterday, dates the other days with their weekday, newest first", () => {
    const groups = groupActivityByDay(
      [
        item("a", at(2026, 12, 14, 9, 5)),
        item("b", at(2026, 12, 14, 8, 0)),
        item("c", at(2026, 12, 13, 23, 59)),
        item("d", at(2026, 12, 11, 10, 3)),
        item("e", at(2025, 12, 31, 10, 3)),
      ],
      "ko",
      now,
    );
    expect(
      groups.map((g) => [g.title, g.subtitle, g.items.map((i) => i.id)]),
    ).toEqual([
      ["오늘", "2026-12-14 (월)", ["a", "b"]],
      ["어제", "2026-12-13 (일)", ["c"]],
      ["2026-12-11 (금)", null, ["d"]],
      ["2025-12-31 (수)", null, ["e"]],
    ]);
  });

  it("is worded in English, and keeps a day together across later pages", () => {
    const first = [
      item("a", at(2026, 12, 14, 9, 5)),
      item("b", at(2026, 12, 13, 22, 0)),
    ];
    const more = [
      item("c", at(2026, 12, 13, 8, 0)),
      item("d", at(2026, 12, 12, 8, 0)),
    ];
    const groups = groupActivityByDay([...first, ...more], "en", now);
    expect(groups.map((g) => [g.title, g.subtitle])).toEqual([
      ["Today", "2026-12-14 (Mon)"],
      ["Yesterday", "2026-12-13 (Sun)"],
      ["2026-12-12 (Sat)", null],
    ]);
    // Page two's first entry joined yesterday instead of opening a second heading.
    expect(groups[1].items.map((i) => i.id)).toEqual(["b", "c"]);
  });

  it("puts an entry whose time cannot be read under a plain dash, not under a day", () => {
    const groups = groupActivityByDay([item("x", "not a time")], "ko", now);
    expect(groups).toHaveLength(1);
    expect(groups[0].title).toBe("-");
    expect(groups[0].day).toBe("");
  });
});

describe("Activity list by day", () => {
  const me: AdminMeResponse = {
    id: "usr_admin",
    loginId: "console.admin",
    name: "Console Admin",
    roles: ["SYSTEM_ADMIN"],
    delegations: [],
    csrfToken: "t",
  };

  it("groups under day headings with the time beside each title, and keeps a day together after Show more", async () => {
    const now = new Date();
    const day = (back: number, hh: number, mm: number) => {
      const d = new Date(
        now.getFullYear(),
        now.getMonth(),
        now.getDate() - back,
      );
      return at(d.getFullYear(), d.getMonth() + 1, d.getDate(), hh, mm);
    };
    // Eleven from yesterday, so the first page ends inside the day and the second continues it.
    const activity = [
      item("t1", day(0, 0, 1), {
        action: "admin.account.update",
        details: [{ key: "changed", value: "phone" }],
      }),
      ...Array.from({ length: 11 }, (_, i) =>
        item(`y${i}`, day(1, 23 - i, 30)),
      ),
      item("o1", day(5, 10, 3)),
    ];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url === "/admin/api/auth/me") return json(me);
      if (url === "/admin/api/auth/account") {
        return json({
          id: "usr_admin",
          loginId: "console.admin",
          name: "C",
          avatar: "initial",
          groups: [],
        });
      }
      if (url.startsWith("/admin/api/auth/activity")) {
        const cursor = new URL(url, "http://x").searchParams.get("cursor");
        const start = cursor ? Number(cursor) : 0;
        const next = start + 10 < activity.length ? String(start + 10) : null;
        return json({
          items: activity.slice(start, start + 10),
          nextCursor: next,
        });
      }
      return json({ items: [] });
    });
    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    client.setCsrfToken("t");
    render(<App client={client} initialAdmin={me} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "설정 메뉴" }),
      ).getByRole("button", { name: "계정" }),
    );
    const list = await screen.findByTestId("account-activity");
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(10),
    );

    // Today first, then yesterday; each with a strong rule under its heading.
    const headings = () => within(list).getAllByRole("heading", { level: 3 });
    expect(headings().map((h) => h.textContent)).toEqual([
      `오늘${localToday(now)} (${["일", "월", "화", "수", "목", "금", "토"][now.getDay()]})`,
      expect.stringMatching(/^어제\d{4}-\d{2}-\d{2} \(.\)$/),
    ]);
    for (const h of headings()) {
      expect(h.className).toContain("border-b");
      expect(h.className).toContain("border-[var(--border-default)]");
    }

    // The time is the entry's time of day, beside the title and not in a column of its own.
    const first = within(list).getAllByRole("listitem")[0];
    expect(first.querySelector("time")!.textContent).toBe("00:01");
    expect(first.querySelector("time")!.closest("div")!.textContent).toContain(
      "계정 정보 변경",
    );
    expect(first.querySelector("time")!.getAttribute("title")).toMatch(
      /:\d{2} \(UTC[+-]\d{2}:\d{2}\)$/,
    );
    expect(first.textContent).not.toMatch(/\d{4}-\d{2}-\d{2} \d{2}:\d{2}/);

    // The last entry of a day has no rule of its own: the next heading's rule follows it.
    for (const section of within(list).getAllByRole("region")) {
      const rows = within(section).getAllByRole("listitem");
      expect(rows[rows.length - 1].className).toContain("last:border-b-0");
    }

    fireEvent.click(screen.getByRole("button", { name: "더보기" }));
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(13),
    );
    // Yesterday kept its one heading and grew; the older day got its own.
    expect(headings()).toHaveLength(3);
    const yesterday = within(list).getByRole("region", { name: "어제" });
    expect(within(yesterday).getAllByRole("listitem")).toHaveLength(11);
  });

  it("folds and unfolds a day from its heading, starting open, with the entries indented under it", async () => {
    const now = new Date();
    const day = (back: number, hh: number) => {
      const d = new Date(
        now.getFullYear(),
        now.getMonth(),
        now.getDate() - back,
      );
      return at(d.getFullYear(), d.getMonth() + 1, d.getDate(), hh, 5);
    };
    const activity = [
      item("t1", day(0, 0)),
      item("y1", day(1, 22)),
      item("y2", day(1, 21)),
      ...Array.from({ length: 9 }, (_, i) => item(`o${i}`, day(4, 20 - i))),
    ];
    const fetchImpl = vi.fn<typeof fetch>(async (input) => {
      const url = String(input);
      if (url === "/admin/api/auth/me") return json(me);
      if (url === "/admin/api/auth/account") {
        return json({
          id: "usr_admin",
          loginId: "console.admin",
          name: "C",
          avatar: "initial",
          groups: [],
        });
      }
      if (url.startsWith("/admin/api/auth/activity")) {
        const cursor = new URL(url, "http://x").searchParams.get("cursor");
        const start = cursor ? Number(cursor) : 0;
        const next = start + 10 < activity.length ? String(start + 10) : null;
        return json({
          items: activity.slice(start, start + 10),
          nextCursor: next,
        });
      }
      return json({ items: [] });
    });
    const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
    client.setCsrfToken("t");
    render(<App client={client} initialAdmin={me} />);
    fireEvent.click(screen.getByRole("button", { name: "설정" }));
    fireEvent.click(
      within(
        await screen.findByRole("navigation", { name: "설정 메뉴" }),
      ).getByRole("button", { name: "계정" }),
    );
    const list = await screen.findByTestId("account-activity");
    await waitFor(() =>
      expect(within(list).getAllByRole("listitem")).toHaveLength(10),
    );

    const toggle = (name: RegExp) => within(list).getByRole("button", { name });
    const today = toggle(/^오늘/);
    const yesterday = toggle(/^어제/);
    // Every day starts open: an arrow pointing down, its entries shown.
    expect(today.getAttribute("aria-expanded")).toBe("true");
    expect(yesterday.getAttribute("aria-expanded")).toBe("true");
    expect(today.querySelector("svg.lucide-chevron-down")).not.toBeNull();
    // The arrow is the last thing in the heading row, after the title and the date.
    expect(today.lastElementChild!.tagName.toLowerCase()).toBe("svg");

    // The entries are a step in from the heading, which stays at the left edge.
    const yesterdayList = document.getElementById(
      yesterday.getAttribute("aria-controls")!,
    )!;
    expect(yesterdayList.className).toContain("ml-4");
    expect(yesterday.className).not.toContain("ml-");
    expect(within(yesterdayList).getAllByRole("listitem")).toHaveLength(2);

    // Folding hides that day's entries only, turns the arrow to the right and shows no count.
    fireEvent.click(yesterday);
    expect(yesterday.getAttribute("aria-expanded")).toBe("false");
    expect(yesterday.querySelector("svg.lucide-chevron-right")).not.toBeNull();
    expect(
      document.getElementById(yesterday.getAttribute("aria-controls")!),
    ).toBeNull();
    expect(within(list).getAllByRole("listitem")).toHaveLength(8);
    expect(yesterday.textContent).not.toMatch(/\d+\s*건|\(\d+\)/);
    // The heading and its rule stay, so the folded day can be opened again.
    expect(yesterday.closest("h3")!.className).toContain(
      "border-[var(--border-default)]",
    );
    expect(today.getAttribute("aria-expanded")).toBe("true");

    // A folded day stays folded when Show more adds a page, and a new day arrives open.
    fireEvent.click(screen.getByRole("button", { name: "더보기" }));
    await waitFor(() =>
      expect(within(list).getAllByRole("heading", { level: 3 })).toHaveLength(
        3,
      ),
    );
    expect(yesterday.getAttribute("aria-expanded")).toBe("false");
    const older = within(list).getAllByRole("button", { name: /^\d{4}-/ })[0];
    expect(older.getAttribute("aria-expanded")).toBe("true");

    fireEvent.click(yesterday);
    expect(yesterday.getAttribute("aria-expanded")).toBe("true");
    expect(
      within(
        document.getElementById(yesterday.getAttribute("aria-controls")!)!,
      ).getAllByRole("listitem"),
    ).toHaveLength(2);
  });
});
