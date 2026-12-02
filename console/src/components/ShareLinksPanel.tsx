import { useCallback, useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import type { AdminApiClient, AdminSkillShareDto } from "../lib/api-client";
import { CONFLICT_MESSAGE, errorMessage, isConflict } from "../lib/admin-errors";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ShareTable } from "./ShareTable";

export interface ShareLinksPanelProps {
  api: AdminApiClient;
  onNotice: (message: string | null) => void;
  onError: (message: string | null) => void;
}

export function ShareLinksPanel({ api, onNotice, onError }: ShareLinksPanelProps) {
  const [shares, setShares] = useState<AdminSkillShareDto[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [target, setTarget] = useState<AdminSkillShareDto | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const requestSeq = useRef(0);

  const load = useCallback(
    async (cursor?: string) => {
      const seq = ++requestSeq.current;
      try {
        const res = await api.listSkillShares({ cursor });
        if (seq !== requestSeq.current) return;
        setShares((prev) => (cursor ? [...prev, ...res.items] : res.items));
        setNextCursor(res.nextCursor ?? null);
      } catch (e) {
        if (seq === requestSeq.current) onError(errorMessage(e, "공유 링크 조회에 실패했습니다."));
      }
    },
    [api, onError]
  );

  useEffect(() => {
    void load();
  }, [load]);

  async function handleRevoke(reason: string) {
    if (!target) return;
    setBusy(true);
    setModalError(null);
    onNotice(null);
    onError(null);
    try {
      await api.revokeSkillShare(target.id, target.version, reason);
      setTarget(null);
      onNotice(`${target.skillName} 공유 링크를 폐기했습니다.`);
      await load();
    } catch (e) {
      if (isConflict(e)) {
        setTarget(null);
        onError(CONFLICT_MESSAGE);
        await load();
      } else {
        setModalError(errorMessage(e, "공유 링크 폐기에 실패했습니다."));
      }
    } finally {
      setBusy(false);
    }
  }

  const activeCount = shares.filter((s) => s.state === "ACTIVE").length;
  const expiredCount = shares.filter((s) => s.state === "EXPIRED").length;
  const revokedCount = shares.filter((s) => s.state === "REVOKED").length;

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            공유 링크
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            승인된 사내 사용자에게 발급된 스킬 공유 링크를 조회하고 필요 시 즉시 폐기합니다.
          </p>
        </div>
        <button
          type="button"
          onClick={() => void load()}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>새로고침</span>
        </button>
      </div>

      <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">전체 링크</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {shares.length}건
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">사용 가능</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-ok)]">
            {activeCount}건
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">만료</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
            {expiredCount}건
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">폐기됨</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-danger)]">
            {revokedCount}건
          </div>
        </div>
      </div>

      <div className="flex-1 overflow-auto p-6">
        <ShareTable
          shares={shares}
          showSkillName
          disabled={busy}
          onRevoke={(share) => {
            setModalError(null);
            setTarget(share);
          }}
        />

        {nextCursor && (
          <div className="mt-4 flex justify-center">
            <button
              type="button"
              onClick={() => void load(nextCursor)}
              className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
            >
              더 보기
            </button>
          </div>
        )}
      </div>

      {target && (
        <ActionConfirmModal
          title="공유 링크 폐기"
          description={`${target.skillName}의 링크 ${target.id}를 폐기합니다. 폐기한 링크는 되살릴 수 없습니다.`}
          confirmLabel="폐기 확정"
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          onCancel={() => setTarget(null)}
          onConfirm={({ reason }) => handleRevoke(reason)}
        />
      )}
    </section>
  );
}
