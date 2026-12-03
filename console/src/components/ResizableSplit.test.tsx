import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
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
});
