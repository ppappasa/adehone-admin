import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ResizableSplit } from "./ResizableSplit";

describe("ResizableSplit", () => {
  afterEach(() => {
    cleanup();
  });

  beforeEach(() => {
    window.localStorage.clear();
  });

  it("renders with defaultWidth and clamps stored width within bounds", () => {
    const { unmount } = render(
      <ResizableSplit
        open
        onClose={() => {}}
        closeLabel="상세 닫기"
        storageKey="test:split-a"
        defaultWidth={330}
        minWidth={280}
        maxWidth={540}
        left={<div>left</div>}
        right={<div>right</div>}
      />
    );

    const separator = screen.getByRole("separator");
    expect(separator.getAttribute("aria-valuenow")).toBe("330");
    unmount();

    window.localStorage.setItem("test:split-b", "9999");
    render(
      <ResizableSplit
        open
        onClose={() => {}}
        closeLabel="상세 닫기"
        storageKey="test:split-b"
        defaultWidth={330}
        minWidth={280}
        maxWidth={540}
        left={<div>left</div>}
        right={<div>right</div>}
      />
    );
    expect(screen.getByRole("separator").getAttribute("aria-valuenow")).toBe("540");
  });

  it("adjusts width via keyboard arrows, resets on Home or double-click, and persists", () => {
    render(
      <ResizableSplit
        open
        onClose={() => {}}
        closeLabel="상세 닫기"
        storageKey="test:split-kbd"
        defaultWidth={330}
        minWidth={280}
        maxWidth={540}
        left={<div>left</div>}
        right={<div>right</div>}
      />
    );

    const separator = screen.getByRole("separator");
    fireEvent.keyDown(separator, { key: "ArrowLeft" });
    expect(separator.getAttribute("aria-valuenow")).toBe("346");
    expect(window.localStorage.getItem("test:split-kbd")).toBe("346");

    fireEvent.keyDown(separator, { key: "ArrowRight", shiftKey: true });
    expect(separator.getAttribute("aria-valuenow")).toBe("314");

    fireEvent.keyDown(separator, { key: "Home" });
    expect(separator.getAttribute("aria-valuenow")).toBe("330");

    fireEvent.keyDown(separator, { key: "ArrowLeft", shiftKey: true });
    expect(separator.getAttribute("aria-valuenow")).toBe("362");

    fireEvent.doubleClick(separator);
    expect(separator.getAttribute("aria-valuenow")).toBe("330");
    expect(window.localStorage.getItem("test:split-kbd")).toBe("330");
  });

  it("uses identical subtle neutral border styling and thickness on hover and active drag", () => {
    render(
      <ResizableSplit
        open
        onClose={() => {}}
        closeLabel="상세 닫기"
        storageKey="test:split-style"
        left={<div>left</div>}
        right={<div>right</div>}
      />
    );

    const separator = screen.getByRole("separator");
    const indicator = separator.firstElementChild as HTMLElement;
    expect(indicator.className).not.toContain("--accent-primary");
    expect(indicator.className).toContain("w-[2px]");
    expect(indicator.className).toContain("group-hover:bg-[var(--border-strong)]");
    expect(indicator.className).toContain("group-focus-visible:bg-[var(--border-strong)]");

    fireEvent.pointerDown(separator, { button: 0, clientX: 500, pointerId: 1 });
    expect(indicator.className).toContain("w-[2px]");
    expect(indicator.className).toContain("bg-[var(--border-strong)]");
  });

  it("shows the list alone until a row is chosen, and closes the detail from its X", () => {
    const onClose = vi.fn();
    const props = {
      storageKey: "test:split-open",
      onClose,
      closeLabel: "상세 닫기",
      left: <div>left</div>,
      right: <div>right</div>,
    };
    const { rerender, container } = render(<ResizableSplit {...props} open={false} />);
    const split = container.firstElementChild as HTMLElement;
    // Nothing is chosen: the list takes the whole width, with no detail, handle or close button.
    expect(split.style.gridTemplateColumns).toBe("minmax(0, 1fr)");
    expect(screen.queryByText("right")).toBeNull();
    expect(screen.queryByRole("separator")).toBeNull();
    expect(screen.queryByRole("button", { name: "상세 닫기" })).toBeNull();

    rerender(<ResizableSplit {...props} open />);
    // The detail slides in from the right beside the list.
    expect(split.style.gridTemplateColumns).toBe("minmax(0, 1fr) 330px");
    expect(screen.getByText("right")).toBeTruthy();
    expect(screen.getByTestId("inspector").className).toContain("inspector-enter");

    fireEvent.click(screen.getByRole("button", { name: "상세 닫기" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
