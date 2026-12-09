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
