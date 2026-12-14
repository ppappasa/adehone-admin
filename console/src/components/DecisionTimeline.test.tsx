import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { DecisionTimeline, type DecisionTimelineProps } from "./DecisionTimeline";

afterEach(() => cleanup());

const entries: DecisionTimelineProps["entries"] = [
  {
    id: "srh_1",
    action: "REQUESTED",
    actorId: "usr_alice",
    actorLoginId: "alice.dev",
    createdAt: "2026-12-09T01:00:00Z",
    versionId: "ver_1",
  },
  {
    id: "srh_2",
    action: "AUTO_REJECTED",
    createdAt: "2026-12-09T01:00:00Z",
    versionId: "ver_1",
    reason: "비밀 정보로 보이는 내용이 발견되어 자동 반려되었습니다: AWS 액세스 키 ID (skills/a/run.sh:3).",
  },
];

describe("DecisionTimeline", () => {
  it("writes a step in the plain text color, and only a negative one in red", () => {
    const at = "2026-12-09T01:00:00Z";
    render(
      <DecisionTimeline
        targetType="user"
        entries={[
          { id: "a1", action: "REQUESTED", createdAt: at },
          { id: "a2", action: "APPROVED", createdAt: at },
          { id: "a3", action: "REVOKED", createdAt: at },
          { id: "a4", action: "REINSTATED", createdAt: at },
          { id: "a5", action: "REJECTED", createdAt: at },
          { id: "a6", action: "SKILL_ACCESS_REVOKED", createdAt: at },
          { id: "a7", action: "SKILL_ACCESS_GRANTED", createdAt: at },
        ]}
      />,
    );
    const words = screen
      .getAllByRole("listitem")
      .map((li) => li.querySelector("span.font-semibold") as HTMLElement);
    const red = (el: HTMLElement) => el.className.includes("text-[var(--status-danger)]");
    expect(words.map(red)).toEqual([false, false, true, false, true, true, false]);
    for (const el of words.filter((w) => !red(w))) {
      expect(el.className).toContain("text-[var(--text-primary)]");
      expect(el.className).not.toContain("status-ok");
      expect(el.className).not.toContain("status-warn");
    }
  });

  it("names who decided as name(loginId) without a label", () => {
    render(
      <DecisionTimeline
        targetType="user"
        entries={[
          {
            id: "ush_1",
            action: "REQUESTED",
            actorLoginId: "jane.doe",
            actorName: "제인",
            createdAt: "2026-12-09T01:00:00Z",
          },
          {
            id: "ush_2",
            action: "REJECTED",
            actorLoginId: "sysadmin",
            actorName: "System Admin",
            createdAt: "2026-12-09T02:00:00Z",
          },
          { id: "ush_3", action: "APPROVED", actorLoginId: "old.admin", createdAt: "2026-12-09T03:00:00Z" },
          { id: "ush_4", action: "REVOKED", createdAt: "2026-12-09T04:00:00Z" },
        ]}
      />
    );
    const actors = screen.getAllByTestId("timeline-actor").map((a) => a.textContent);
    expect(actors).toEqual(["제인(jane.doe)", "System Admin(sysadmin)", "old.admin", "삭제된 사용자"]);
    expect(screen.queryByText(/처리자/)).toBeNull();
    // The name reads as text, the login ID in the ID font.
    const [, admin] = screen.getAllByTestId("timeline-actor");
    expect(admin!.querySelector(".font-mono")?.textContent).toBe("(sysadmin)");
  });

  it("draws the stub of the line above only when earlier steps are folded away", () => {
    const { container, rerender } = render(<DecisionTimeline entries={entries.slice(-1)} />);
    expect(screen.queryByTestId("timeline-continues")).toBeNull();
    rerender(<DecisionTimeline entries={entries.slice(-1)} continuesAbove />);
    const stub = screen.getByTestId("timeline-continues");
    expect(stub.getAttribute("aria-hidden")).toBe("true");
    // It sits on the first step, in the same column as the dot and the full line.
    expect(stub.closest("li")).toBe(container.querySelector("li"));
    expect(stub.className).toContain("left-1.5");
    rerender(<DecisionTimeline entries={entries} continuesAbove />);
    expect(screen.getAllByTestId("timeline-continues")).toHaveLength(1);
  });

  it("names the system as the actor of an automatic rejection, never a deleted account", () => {
    render(<DecisionTimeline entries={entries} targetType="skill" />);
    expect(screen.getByText("자동 반려")).toBeTruthy();
    expect(screen.getByText("시스템")).toBeTruthy();
    expect(screen.getByText("alice.dev")).toBeTruthy();
    expect(screen.queryByText("삭제된 사용자")).toBeNull();
    expect(screen.getByText(/AWS 액세스 키 ID/)).toBeTruthy();
  });

  it("writes the English labels too", () => {
    render(<DecisionTimeline entries={entries} targetType="skill" lang="en" />);
    expect(screen.getByText("Auto-rejected")).toBeTruthy();
    expect(screen.getByText("System")).toBeTruthy();
  });
});
