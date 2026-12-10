import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { InspectorPane } from "./InspectorPane";

describe("InspectorPane", () => {
  afterEach(() => {
    cleanup();
  });

  it("pins the heading to the top and the buttons to the bottom, scrolling only the body", () => {
    render(
      <InspectorPane header={<h2>name</h2>} footer={<button type="button">approve</button>}>
        <p>facts</p>
      </InspectorPane>
    );

    const pane = screen.getByRole("complementary");
    const header = screen.getByTestId("inspector-header");
    const body = screen.getByTestId("inspector-body");
    const footer = screen.getByTestId("inspector-footer");

    // Heading, body and buttons stack in that order inside one column that does not scroll.
    expect([...pane.children]).toEqual([header, body, footer]);
    expect(pane.className).toContain("flex-col");
    expect(pane.className).not.toMatch(/overflow-(auto|scroll)/);
    // Only the body scrolls; the heading and the buttons keep their height.
    expect(body.className).toContain("overflow-auto");
    expect(body.className).toContain("flex-1");
    expect(body.className).toContain("min-h-0");
    for (const pinned of [header, footer]) {
      expect(pinned.className).toContain("shrink-0");
      expect(pinned.className).not.toMatch(/overflow-(auto|scroll)/);
    }
    // The heading keeps room for the close button laid over its right corner.
    expect(header.className).toContain("pr-12");

    expect(header.textContent).toBe("name");
    expect(body.textContent).toBe("facts");
    expect(footer.textContent).toBe("approve");
  });

  it("draws no heading or button area when the detail has none", () => {
    render(
      <InspectorPane>
        <p>loading</p>
      </InspectorPane>
    );
    expect(screen.queryByTestId("inspector-header")).toBeNull();
    expect(screen.queryByTestId("inspector-footer")).toBeNull();
    expect(screen.getByTestId("inspector-body").textContent).toBe("loading");
  });
});
