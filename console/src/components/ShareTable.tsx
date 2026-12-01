import type { AdminSkillShareDto, ApiSkillShareState } from "../lib/api-client";

const STATE_LABELS: Record<ApiSkillShareState, string> = {
  ACTIVE: "사용 가능",
  EXPIRED: "만료",
  REVOKED: "폐기됨",
  SKILL_DELETED: "스킬 삭제됨",
};

export interface ShareTableProps {
  shares: AdminSkillShareDto[];
  showSkillName?: boolean;
  disabled?: boolean;
  onRevoke: (share: AdminSkillShareDto) => void;
}

export function ShareTable({ shares, showSkillName, disabled, onRevoke }: ShareTableProps) {
  const columns = showSkillName ? 7 : 6;
  return (
    <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]">
      <table className="w-full text-left text-xs">
        <thead className="whitespace-nowrap border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[var(--text-muted)]">
          <tr>
            {showSkillName && <th className="px-3 py-2">스킬</th>}
            <th className="px-3 py-2">링크 ID</th>
            <th className="px-3 py-2">고정 버전</th>
            <th className="px-3 py-2">생성자</th>
            <th className="px-3 py-2">만료 시각</th>
            <th className="px-3 py-2">상태</th>
            <th className="px-3 py-2 text-right">처리</th>
          </tr>
        </thead>
        <tbody>
          {shares.length === 0 && (
            <tr>
              <td colSpan={columns} className="px-3 py-6 text-center text-[var(--text-muted)]">
                공유 링크가 없습니다.
              </td>
            </tr>
          )}
          {shares.map((share) => (
            <tr key={share.id} className="border-b border-[var(--border-default)] last:border-0">
              {showSkillName && <td className="px-3 py-2 font-mono">{share.skillName}</td>}
              <td className="break-all px-3 py-2 font-mono">{share.id}</td>
              <td className="break-all px-3 py-2 font-mono">{share.pinnedVersionId ?? "최신"}</td>
              <td className="px-3 py-2 font-mono">{share.createdByLoginId}</td>
              <td className="px-3 py-2 text-[var(--text-muted)]">{share.expiresAt ?? "없음"}</td>
              <td className="whitespace-nowrap px-3 py-2">{STATE_LABELS[share.state]}</td>
              <td className="px-3 py-2 text-right">
                {share.state === "ACTIVE" && (
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={() => onRevoke(share)}
                    aria-label={`${share.id} 링크 폐기`}
                    className="whitespace-nowrap rounded-[var(--radius-md)] border border-[var(--status-destructive)] px-2 py-1 text-[var(--status-destructive)] disabled:opacity-40"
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
