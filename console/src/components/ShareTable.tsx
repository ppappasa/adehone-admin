import { Lock } from "lucide-react";
import type { AdminSkillShareDto } from "../lib/api-client";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ShareStateInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface ShareTableProps {
  shares: AdminSkillShareDto[];
  showSkillName?: boolean;
  disabled?: boolean;
  variant?: "ledger" | "card";
  selectedShareId?: string | null;
  lang?: ConsoleLanguage;
  onSelect?: (share: AdminSkillShareDto) => void;
  onRevoke: (share: AdminSkillShareDto) => void;
}

export function ShareTable({
  shares,
  showSkillName,
  disabled,
  variant = "ledger",
  selectedShareId,
  lang = "ko",
  onSelect,
  onRevoke,
}: ShareTableProps) {
  const columns = showSkillName ? 7 : 6;
  const isCard = variant === "card";
  const cellX = isCard ? "px-3.5" : "px-4";
  const t = getMessages(lang);

  const table = (
    <table className="w-full border-collapse text-left text-[12.5px]">
      <thead
        className={`whitespace-nowrap border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)] ${
          isCard ? "" : "sticky top-0 z-10"
        }`}
      >
        <tr className="h-[38px]">
          {showSkillName && <th className={`${cellX} py-2`}>{t.shares.colSkill}</th>}
          <th className={`${cellX} py-2`}>{t.shares.colLinkId}</th>
          <th className={`${cellX} py-2`}>{t.shares.colPinnedVersion}</th>
          <th className={`${cellX} py-2`}>{t.shares.colCreator}</th>
          <th className={`${cellX} py-2`}>{t.shares.colExpiresAt}</th>
          <th className={`${cellX} py-2`}>{t.shares.colStatus}</th>
          <th className={`${cellX} py-2 text-right`}>{t.shares.colAction}</th>
        </tr>
      </thead>
      <tbody>
        {shares.length === 0 && (
          <tr className={isCard ? "" : "border-b border-[var(--border-soft)]"}>
            <td
              colSpan={columns}
              className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
            >
              {t.shares.empty}
            </td>
          </tr>
        )}
        {shares.map((share) => {
          const selected = selectedShareId === share.id;
          return (
            <tr
              key={share.id}
              onClick={onSelect ? () => onSelect(share) : undefined}
              className={`h-[44px] border-b border-[var(--border-soft)] ${
                isCard ? "last:border-0" : ""
              } ${onSelect ? "cursor-pointer" : ""} ${
                selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
              }`}
            >
              {showSkillName && (
                <td className={`${cellX} py-2.5 font-mono text-[12px] text-[var(--text-primary)]`}>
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
              <td
                className={`break-all ${cellX} py-2.5 font-mono text-[12px] text-[var(--text-primary)]`}
              >
                {share.id}
              </td>
              <td
                className={`break-all ${cellX} py-2.5 font-mono text-[12px] text-[var(--text-secondary)]`}
              >
                {share.pinnedVersionId ?? t.common.latest}
              </td>
              <td
                className={`${cellX} py-2.5 font-mono text-[12px] text-[var(--text-secondary)]`}
              >
                {share.createdByLoginId}
              </td>
              <td className={`tabular-nums ${cellX} py-2.5 text-[12px] text-[var(--text-muted)]`}>
                <Timestamp value={share.expiresAt} fallback={t.common.none} />
              </td>
              <td className={`whitespace-nowrap ${cellX} py-2.5 text-[12px]`}>
                <ShareStateInline state={share.state} lang={lang} />
              </td>
              <td
                className={`${cellX} py-1.5 text-right`}
                onClick={onSelect ? (e) => e.stopPropagation() : undefined}
              >
                {share.state === "ACTIVE" && (
                  <button
                    type="button"
                    disabled={disabled}
                    onClick={(e) => {
                      e.stopPropagation();
                      onRevoke(share);
                    }}
                    aria-label={t.shares.revokeAria(share.id)}
                    className="whitespace-nowrap rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1 text-[11.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                  >
                    {t.shares.revoke}
                  </button>
                )}
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

  if (isCard) {
    return (
      <div className="overflow-x-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
        {table}
      </div>
    );
  }

  return table;
}
