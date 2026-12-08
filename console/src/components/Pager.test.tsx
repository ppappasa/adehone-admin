import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { useCursorPager } from "./Pager";

afterEach(() => cleanup());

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
