import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Pager, REFRESH_SPIN_MS, useCursorPager, type CursorPager } from "./Pager";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const rows = (n: number) => Array.from({ length: n }, (_, i) => i);

describe("useCursorPager", () => {
  it("keeps each page's cursor to step back, and counts the rows shown", () => {
    const { result } = renderHook(() => useCursorPager());
    expect(result.current.cursorFor(0)).toBeUndefined();

    act(() => {
      result.current.loaded(0, { items: rows(50), nextCursor: "c1", total: 120 });
    });
    expect(result.current).toMatchObject({ page: 0, from: 1, to: 50, hasPrev: false, hasNext: true });
    expect(result.current.cursorFor(1)).toBe("c1");

    act(() => {
      result.current.loaded(1, { items: rows(50), nextCursor: "c2", total: 120 });
    });
    act(() => {
      result.current.loaded(2, { items: rows(20), total: 120 });
    });
    expect(result.current).toMatchObject({ page: 2, from: 101, to: 120, hasNext: false, total: 120 });

    // Going back reloads with the cursor kept for that page and forgets the pages after it.
    expect(result.current.cursorFor(1)).toBe("c1");
    act(() => {
      result.current.loaded(1, { items: rows(50), nextCursor: "c2b", total: 120 });
    });
    expect(result.current).toMatchObject({ page: 1, from: 51, to: 100, hasPrev: true });
    expect(result.current.cursorFor(2)).toBe("c2b");
  });

  it("tells the caller to step back when a later page has emptied", () => {
    const { result } = renderHook(() => useCursorPager());
    act(() => {
      result.current.loaded(0, { items: rows(50), nextCursor: "c1", total: 51 });
    });
    let kept = true;
    act(() => {
      kept = result.current.loaded(1, { items: [], total: 50 });
    });
    expect(kept).toBe(false);
    // An empty first page is simply an empty list.
    act(() => {
      kept = result.current.loaded(0, { items: [], total: 0 });
    });
    expect(kept).toBe(true);
    expect(result.current).toMatchObject({ from: 0, to: 0, total: 0, hasNext: false });
  });

  it("walks forward to a page not reached yet, and keeps the way for later", async () => {
    const { result } = renderHook(() => useCursorPager());
    const fetched: (string | undefined)[] = [];
    const fetchPage = async (cursor: string | undefined) => {
      fetched.push(cursor);
      const n = cursor ? Number(cursor.slice(1)) : 0;
      return { items: rows(50), nextCursor: `c${n + 1}`, total: 400 };
    };
    let cursor: string | undefined;
    await act(async () => {
      cursor = await result.current.cursorUpTo(3, fetchPage);
    });
    // Pages 1–3 are fetched once each to learn where page 4 starts.
    expect(fetched).toEqual([undefined, "c1", "c2"]);
    expect(cursor).toBe("c3");
    act(() => {
      result.current.loaded(3, { items: rows(50), nextCursor: "c4", total: 400 });
    });
    expect(result.current).toMatchObject({ page: 3, from: 151, to: 200, pageCount: 8 });

    // Going back and forth with unchanged rows walks no more.
    fetched.length = 0;
    act(() => {
      result.current.loaded(1, { items: rows(50), nextCursor: "c2", total: 400 });
    });
    await act(async () => {
      cursor = await result.current.cursorUpTo(3, fetchPage);
    });
    expect(fetched).toEqual([]);
    expect(cursor).toBe("c3");

    // New filters end the first page elsewhere, so the old cursors are dropped.
    act(() => {
      result.current.loaded(0, { items: rows(50), nextCursor: "x1", total: 60 });
    });
    expect(result.current.cursorFor(1)).toBe("x1");
    expect(result.current.cursorFor(2)).toBeUndefined();
  });
});

describe("Pager refresh", () => {
  const pager = {
    page: 0,
    total: 0,
    pageCount: 0,
    hasPrev: false,
    hasNext: false,
  } as CursorPager;

  it("spins until the reload ends, at least a while, and ignores presses meanwhile", async () => {
    vi.useFakeTimers();
    let finish!: () => void;
    const onRefresh = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)));
    render(<Pager pager={pager} onPage={() => {}} onRefresh={onRefresh} />);
    const button = screen.getByRole("button", { name: "새로고침" });
    const icon = () => button.querySelector("svg")!.getAttribute("class") ?? "";

    expect(button.getAttribute("aria-busy")).toBe("false");
    fireEvent.click(button);
    expect(button.getAttribute("aria-busy")).toBe("true");
    expect(icon()).toContain("animate-spin");

    // A slow reload keeps it spinning past the least time, and a second press loads nothing.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(REFRESH_SPIN_MS * 2);
    });
    fireEvent.click(button);
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(icon()).toContain("animate-spin");

    await act(async () => {
      finish();
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(button.getAttribute("aria-busy")).toBe("false");
    expect(icon()).not.toContain("animate-spin");

    // A quick reload still spins for the least time.
    onRefresh.mockImplementation(() => Promise.resolve());
    fireEvent.click(button);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(REFRESH_SPIN_MS - 100);
    });
    expect(icon()).toContain("animate-spin");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(icon()).not.toContain("animate-spin");
    expect(onRefresh).toHaveBeenCalledTimes(2);
  });

  it("stops spinning when the reload fails", async () => {
    vi.useFakeTimers();
    const onRefresh = vi.fn(() => Promise.reject(new Error("offline")));
    render(<Pager pager={pager} onPage={() => {}} onRefresh={onRefresh} />);
    const button = screen.getByRole("button", { name: "새로고침" });
    fireEvent.click(button);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(REFRESH_SPIN_MS);
    });
    expect(button.getAttribute("aria-busy")).toBe("false");
  });
});
