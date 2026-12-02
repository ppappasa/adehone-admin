import { Lock } from "lucide-react";
import type { AdminSkillShareDto } from "../lib/api-client";
import { ShareStateInline } from "./StatusIndicator";

export interface ShareTableProps {
  shares: AdminSkillShareDto[];
  showSkillName?: boolean;
  disabled?: boolean;
  onRevoke: (share: AdminSkillShareDto) => void;
}

export function ShareTable({ shares, showSkillName, disabled, onRevoke }: ShareTableProps) {
  const columns = showSkillName ? 7 : 6;
  return (
    <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
      <table className="w-full border-collapse text-left text-[12.5px]">
        <thead className="whitespace-nowrap border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
          <tr>
            {showSkillName && <th className="px-3.5 py-2.5">스킬</th>}
            <th className="px-3.5 py-2.5">링크 ID</th>
            <th className="px-3.5 py-2.5">고정 버전</th>
            <th className="px-3.5 py-2.5">생성자</th>
            <th className="px-3.5 py-2.5">만료 시각</th>
            <th className="px-3.5 py-2.5">상태</th>
            <th className="px-3.5 py-2.5 text-right">처리</th>
          </tr>
        </thead>
        <tbody>
          {shares.length === 0 && (
            <tr>
              <td
                colSpan={columns}
                className="px-4 py-8 text-center text-[12.5px] text-[var(--text-muted)]"
              >
                공유 링크가 없습니다.
              </td>
            </tr>
          )}
          {shares.map((share) => (
            <tr
              key={share.id}
              className="border-b border-[var(--border-soft)] last:border-0 hover:bg-[var(--surface-hover)]"
            >
              {showSkillName && (
                <td className="px-3.5 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                  <span className="inline-flex items-center gap-1.5">
                    <Lock
                      className="h-3.5 w-3.5 shrink-0 text-[var(--status-info)]"
                      strokeWidth={2.1}
                      aria-hidden="true"
                    />
                    <span>{share.skillName}</span>
                  </span>
                </td>
              )}
              <td className="break-all px-3.5 py-2.5 font-mono text-[12px] text-[var(--text-primary)]">
                {share.id}
              </td>
              <td className="break-all px-3.5 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                {share.pinnedVersionId ?? "최신"}
              </td>
              <td className="px-3.5 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                {share.createdByLoginId}
              </td>
              <td className="tabular-nums px-3.5 py-2.5 text-[12px] text-[var(--text-muted)]">
                {share.expiresAt ?? "없음"}
              </td>
              <td className="whitespace-nowrap px-3.5 py-2.5 text-[12px]">
                <ShareStateInline state={share.state} />
              </td>
              <td className="px-3.5 py-2.5 text-right">
                {share.state === "ACTIVE" && (
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onRevoke(share)}
                    aria-label={`${share.id} 링크 폐기`}
                    className="whitespace-nowrap rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1 text-[11.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                  >
                    폐기
                  </button>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
