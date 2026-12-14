import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { AdminApiClient, type AdminMeResponse } from "./lib/api-client";
import { json } from "./testing/json";
import { withSession } from "./testing/session";

// TEST-CONSOLE-RAIL-FOLD: the console rail folds to a strip and floats open on hover (issue #63).

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  vi.unstubAllGlobals();
});

const admin: AdminMeResponse = {
  id: "usr_admin",
  loginId: "console.admin",
  name: "Console Admin",
  roles: ["SYSTEM_ADMIN"],
  delegations: [],
  csrfToken: "t",
  avatar: "face-04",
};

function mount() {
  const fetchImpl = vi.fn<typeof fetch>(async (input) => {
    const url = String(input);
    if (url.startsWith("/admin/api/approvals/summary")) {
      return json({ pendingUsers: 5, pendingSkills: 0, pendingSkillDeletions: 0 });
    }
    if (url.startsWith("/admin/api/auth/activity")) return json({ items: [] });
    return json({ items: [] });
  });
  const client = new AdminApiClient({ fetchImpl: withSession(fetchImpl) });
  client.setCsrfToken("t");
  return render(<App client={client} initialAdmin={admin} />);
}

const rail = () => screen.getByTestId("rail");
const width = (view: ReturnType<typeof mount>) =>
  (view.container.querySelector(".console-shell") as HTMLElement).style.getPropertyValue(
    "--active-rail-width"
  );

function stubNarrow() {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: true,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  }));
}

describe("Console rail fold", () => {
  it("folds to a strip holding only the open button, and the page column shrinks to it", () => {
    const view = mount();
    expect(rail().getAttribute("data-rail")).toBe("full");
    expect(screen.getByTestId("rail-footer")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "사이드바 접기" }));

    expect(rail().getAttribute("data-rail")).toBe("strip");
    expect(width(view)).toBe("var(--rail-strip-width)");
    // Nothing but the way to open it: no menu, no footer, no resize handle.
    expect(screen.queryByRole("navigation", { name: "관리 메뉴" })).toBeNull();
    expect(screen.queryByTestId("rail-footer")).toBeNull();
    expect(screen.queryByRole("separator", { name: "사이드바 너비 조절" })).toBeNull();
    expect(within(rail()).getAllByRole("button")).toHaveLength(1);
    // The strip's button sits in a box as wide as the strip. A box as wide as the full rail would
    // centre it far past the strip's edge, where the aside clips it away.
    expect(screen.getByTestId("rail-content").style.width).toBe("");
    expect(window.localStorage.getItem("console:rail-folded")).toBe("1");
  });

  it("opens it for good with the strip's button, and remembers the choice", () => {
    window.localStorage.setItem("console:rail-folded", "1");
    const view = mount();
    expect(rail().getAttribute("data-rail")).toBe("strip");

    fireEvent.click(screen.getByRole("button", { name: "사이드바 펼치기" }));

    expect(rail().getAttribute("data-rail")).toBe("full");
    expect(width(view)).not.toBe("var(--rail-strip-width)");
    expect(screen.getByRole("navigation", { name: "관리 메뉴" })).toBeTruthy();
    expect(window.localStorage.getItem("console:rail-folded")).toBeNull();
  });

  it("floats the full rail over the page while the pointer is on the strip, and folds it back after", async () => {
    window.localStorage.setItem("console:rail-folded", "1");
    const view = mount();

    fireEvent.mouseEnter(rail());
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("floating"));
    // The page column keeps the strip's width: the page does not move.
    expect(width(view)).toBe("var(--rail-strip-width)");
    expect(screen.getByRole("navigation", { name: "관리 메뉴" })).toBeTruthy();
    expect(screen.getByTestId("rail-footer")).toBeTruthy();
    expect((await screen.findByTestId("pending-badge")).textContent).toBe("5");
    // The floating rail keeps its full width inside, so it does not reflow while it grows.
    expect(screen.getByTestId("rail-content").style.width).not.toBe("");
    // A floating rail is not resized from here.
    expect(screen.queryByRole("separator", { name: "사이드바 너비 조절" })).toBeNull();

    fireEvent.mouseLeave(rail());
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("strip"));
    // Floating never changed what was remembered.
    expect(window.localStorage.getItem("console:rail-folded")).toBe("1");
  });

  it("ignores a pointer that only passes over the strip", async () => {
    window.localStorage.setItem("console:rail-folded", "1");
    mount();
    fireEvent.mouseEnter(rail());
    fireEvent.mouseLeave(rail());
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(rail().getAttribute("data-rail")).toBe("strip");
  });

  it("floats open on keyboard focus and folds back on Escape", async () => {
    window.localStorage.setItem("console:rail-folded", "1");
    mount();

    fireEvent.focus(screen.getByRole("button", { name: "사이드바 펼치기" }));
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("floating"));

    fireEvent.keyDown(rail(), { key: "Escape" });
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("strip"));
  });

  it("keeps choosing a menu working inside the floating rail", async () => {
    window.localStorage.setItem("console:rail-folded", "1");
    mount();
    fireEvent.mouseEnter(rail());
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("floating"));

    fireEvent.click(screen.getByRole("button", { name: /^사용자$/ }));

    expect(await screen.findByRole("heading", { name: "사용자", level: 1 })).toBeTruthy();
    // The pointer is still on the rail, so it stays open until the pointer leaves.
    expect(rail().getAttribute("data-rail")).toBe("floating");
  });

  it("keeps the settings rail at full width and without a fold button, then returns to the fold", async () => {
    window.localStorage.setItem("console:rail-folded", "1");
    const view = mount();
    fireEvent.mouseEnter(rail());
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("floating"));

    fireEvent.click(screen.getByRole("button", { name: "설정" }));

    // The settings rail ignores the fold: full width, no fold button, no floating.
    expect(await screen.findByRole("button", { name: "콘솔로 돌아가기" })).toBeTruthy();
    expect(rail().getAttribute("data-rail")).toBe("full");
    expect(width(view)).not.toBe("var(--rail-strip-width)");
    expect(screen.queryByRole("button", { name: /사이드바 (접기|펼치기|열기)/ })).toBeNull();
    expect(screen.getByRole("separator", { name: "사이드바 너비 조절" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "콘솔로 돌아가기" }));
    // Back on the console the rail is the strip again, not left floating open.
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("strip"));
    expect(width(view)).toBe("var(--rail-strip-width)");
  });

  it("on a narrow window always folds, offers no fold button, and still floats open", async () => {
    stubNarrow();
    // A choice made on a wide window does not unfold a narrow one.
    const view = mount();
    expect(rail().getAttribute("data-rail")).toBe("strip");
    expect(screen.queryByRole("button", { name: "사이드바 펼치기" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "사이드바 열기" }));
    await waitFor(() => expect(rail().getAttribute("data-rail")).toBe("floating"));
    // The floating rail on a narrow window has no fold or unfold button either.
    expect(screen.queryByRole("button", { name: /사이드바 (접기|펼치기)/ })).toBeNull();
    expect(width(view)).toBe("var(--rail-strip-width)");
  });

  it("on a narrow window the settings rail still folds to icons, with no strip", async () => {
    stubNarrow();
    const view = mount();
    fireEvent.focus(screen.getByRole("button", { name: "사이드바 열기" }));
    fireEvent.click(await screen.findByRole("button", { name: "설정" }));

    expect(await screen.findByRole("button", { name: "콘솔로 돌아가기" })).toBeTruthy();
    expect(width(view)).toBe("var(--rail-collapsed-width)");
    expect(screen.queryByRole("button", { name: /사이드바/ })).toBeNull();
  });
});
