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

  it("names the device steps and keeps them out of red", () => {
    const at = "2026-12-09T01:00:00Z";
    render(
      <DecisionTimeline
        targetType="user"
        entries={[
          { id: "d1", action: "DEVICE_REGISTERED", createdAt: at },
          { id: "d2", action: "DEVICE_RELEASED", createdAt: at },
          { id: "d3", action: "DEVICE_RESET_DIRECT", reason: "PC 분실", createdAt: at },
          { id: "d4", action: "DEVICE_RESET_WITHDRAWN", createdAt: at },
        ]}
      />,
    );
    const words = screen
      .getAllByRole("listitem")
      .map((li) => li.querySelector("span.font-semibold") as HTMLElement);
    expect(words.map((w) => w.textContent)).toEqual([
      "기기 등록",
      "기기 해제",
      "기기 초기화(관리자 직접)",
      "기기 초기화 요청 철회(등록된 기기)",
    ]);
    expect(words.some((w) => w.className.includes("text-[var(--status-danger)]"))).toBe(false);
    expect(screen.getByText(/PC 분실/)).toBeTruthy();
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
  it("puts detail changes among the steps by time, with names of fields and who changed them", () => {
    render(
      <DecisionTimeline
        targetType="user"
        entries={[
          { id: "a1", action: "REQUESTED", createdAt: "2026-12-09T01:00:00Z" },
          {
            id: "a2",
            action: "APPROVED",
            actorLoginId: "root",
            actorName: "Root Admin",
            createdAt: "2026-12-09T02:00:00Z",
          },
        ]}
        profileChanges={[
          {
            id: "aud_1",
            createdAt: "2026-12-09T03:00:00Z",
            fields: ["email", "phone"],
            actorLoginId: "root",
            actorName: "Root Admin",
          },
          {
            id: "aud_2",
            createdAt: "2026-12-11T09:00:00Z",
            fields: ["name", "department"],
            actorLoginId: "alice.dev",
            actorName: "Alice",
          },
        ]}
      />,
    );
    const rows = screen.getAllByRole("listitem");
    expect(rows).toHaveLength(4);
    const title = (li: HTMLElement) =>
      (li.querySelector("span.font-semibold") as HTMLElement).textContent;
    expect(rows.map(title)).toEqual(["가입 신청", "승인", "정보 변경", "정보 변경"]);
    // Only the names of what changed, in the console's words, and who did it.
    expect(rows[2].textContent).toContain("바뀐 항목 이메일, 전화번호");
    expect(rows[2].textContent).toContain("Root Admin(root)");
    expect(rows[3].textContent).toContain("바뀐 항목 이름, 부서");
    expect(rows[3].textContent).toContain("Alice(alice.dev)");
    // A change is not a negative result, so it is never red.
    expect(rows[2].innerHTML).not.toContain("status-danger");
    // One line and one dot per row, joined by lines except after the last.
    expect(screen.getAllByTestId("timeline-dot")).toHaveLength(4);
  });

  it("words a detail change in English", () => {
    render(
      <DecisionTimeline
        lang="en"
        targetType="user"
        entries={[]}
        profileChanges={[
          {
            id: "aud_1",
            createdAt: "2026-12-09T03:00:00Z",
            fields: ["phone"],
            actorLoginId: "alice.dev",
          },
        ]}
      />,
    );
    expect(screen.getByText("Details changed")).toBeTruthy();
    expect(
      screen.getByText((_, el) => el?.tagName === "P" && el.textContent === "Changed Phone"),
    ).toBeTruthy();
  });
});
