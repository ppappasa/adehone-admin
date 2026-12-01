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

  return (
    <section>
      <div className="mb-4 flex items-center justify-between">
        <h1 className="text-base font-semibold">공유 링크</h1>
        <button
          type="button"
          onClick={() => void load()}
          className="flex items-center gap-1 rounded-[var(--radius-md)] px-3 py-1.5 text-xs text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>새로고침</span>
        </button>
      </div>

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
        <div className="mt-3 flex justify-center">
          <button
            type="button"
            onClick={() => void load(nextCursor)}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] px-3 py-1.5 text-xs"
          >
            더 보기
          </button>
        </div>
      )}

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
