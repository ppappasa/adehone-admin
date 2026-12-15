import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AdminApiClient, ApprovalHistoryDetailResponse } from "../lib/api-client";
import { DecisionFlow } from "./DecisionFlow";

afterEach(() => cleanup());

function detail(
  overrides: Partial<ApprovalHistoryDetailResponse> = {},
): ApprovalHistoryDetailResponse {
  return {
    targetType: "user",
    targetId: "usr_1",
    targetDeleted: false,
    version: 3,
    entries: [
      { id: "h1", action: "REQUESTED", createdAt: "2026-12-09T01:00:00Z" },
      {
        id: "h2",
        action: "APPROVED",
        actorLoginId: "root",
        actorName: "Root Admin",
        createdAt: "2026-12-09T02:00:00Z",
      },
    ],
    profileChanges: [
      {
        id: "aud_1",
        createdAt: "2026-12-11T09:00:00Z",
        fields: ["phone"],
        actorLoginId: "alice.dev",
        actorName: "Alice",
      },
    ],
    ...overrides,
  } as ApprovalHistoryDetailResponse;
}

function api(response: ApprovalHistoryDetailResponse) {
  return {
    getApprovalHistoryDetail: vi.fn().mockResolvedValue(response),
  } as unknown as AdminApiClient;
}

function show(response: ApprovalHistoryDetailResponse) {
  render(
    <DecisionFlow
      api={api(response)}
      targetType="user"
      targetId="usr_1"
      reloadKey={1}
      onError={() => {}}
    />,
  );
}

describe("DecisionFlow", () => {
  it("keeps the latest decision on top while folded, even after a detail change", async () => {
    show(detail());
    await screen.findByText("승인");
    // Folded: the approval is the current step, not the later change of details.
    expect(screen.queryByText("정보 변경")).toBeNull();
    expect(screen.getAllByRole("listitem")).toHaveLength(1);
    // Every step counts, the change included.
    fireEvent.click(screen.getByRole("button", { name: /전체 보기 \(3건\)/ }));
    await waitFor(() => expect(screen.getAllByRole("listitem")).toHaveLength(3));
    expect(screen.getByText("정보 변경")).toBeTruthy();
    expect(
      screen.getByText((_, el) => el?.tagName === "P" && el.textContent === "바뀐 항목 전화번호"),
    ).toBeTruthy();
  });

  it("shows the latest change when no decision is left", async () => {
    show(detail({ entries: [] }));
    await screen.findByText("정보 변경");
    expect(screen.getAllByRole("listitem")).toHaveLength(1);
  });

  it("does not offer to expand a flow with one step and no changes", async () => {
    show(
      detail({
        entries: [{ id: "h1", action: "REQUESTED", createdAt: "2026-12-09T01:00:00Z" }],
        profileChanges: undefined,
      }),
    );
    await screen.findByText("가입 신청");
    expect(screen.queryByRole("button", { name: /전체 보기/ })).toBeNull();
  });
});
