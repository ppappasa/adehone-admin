import { useCallback, useEffect, useRef, useState } from "react";
import { Lock, RefreshCw } from "lucide-react";
import type { AdminApiClient, AdminSkillShareDto } from "../lib/api-client";
import { conflictMessage, errorMessage, isConflict } from "../lib/admin-errors";
import { countLabel, getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ResizableSplit } from "./ResizableSplit";
import { ShareTable } from "./ShareTable";
import { ShareStateInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface ShareLinksPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onNotice: (message: string | null) => void;
  onError: (message: string | null) => void;
}

export function ShareLinksPanel({
  api,
  lang = "ko",
  onNotice,
  onError,
}: ShareLinksPanelProps) {
  const [shares, setShares] = useState<AdminSkillShareDto[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [selectedShare, setSelectedShare] = useState<AdminSkillShareDto | null>(null);
  const [target, setTarget] = useState<AdminSkillShareDto | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const requestSeq = useRef(0);
  const t = getMessages(lang);

  const load = useCallback(
    async (cursor?: string) => {
      const seq = ++requestSeq.current;
      try {
        const res = await api.listSkillShares({ cursor });
        if (seq !== requestSeq.current) return;
        setShares((prev) => {
          const merged = cursor ? [...prev, ...res.items] : res.items;
          setSelectedShare((sel) => (sel ? merged.find((item) => item.id === sel.id) ?? null : null));
          return merged;
        });
        setNextCursor(res.nextCursor ?? null);
      } catch (e) {
        if (seq === requestSeq.current) onError(errorMessage(e, t.shares.loadFailed, lang));
      }
    },
    [api, lang, onError, t.shares.loadFailed]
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
      onNotice(t.shares.revokeSuccess(target.skillName));
      await load();
    } catch (e) {
      if (isConflict(e)) {
        setTarget(null);
        onError(conflictMessage(lang));
        await load();
      } else {
        setModalError(errorMessage(e, t.shares.revokeFailed, lang));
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
            {t.shares.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.shares.subtitle}
          </p>
        </div>
        <button
          type="button"
          onClick={() => void load()}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>{t.common.refresh}</span>
        </button>
      </div>

      <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryTotal}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {countLabel(shares.length, "건", "links", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryActive}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-ok)]">
            {countLabel(activeCount, "건", "active", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryExpired}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
            {countLabel(expiredCount, "건", "expired", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryRevoked}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-danger)]">
            {countLabel(revokedCount, "건", "revoked", lang)}
          </div>
        </div>
      </div>

      <ResizableSplit
        storageKey="console:inspector-width"
        ariaLabel={t.shares.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="min-h-0 min-w-0 overflow-auto">
            <ShareTable
              shares={shares}
              showSkillName
              variant="ledger"
              lang={lang}
              disabled={busy}
              selectedShareId={selectedShare?.id}
              onSelect={setSelectedShare}
              onRevoke={(share) => {
                setSelectedShare(share);
                setModalError(null);
                setTarget(share);
              }}
            />

            {nextCursor && (
              <div className="p-3 text-center">
                <button
                  type="button"
                  onClick={() => void load(nextCursor)}
                  className="rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                >
                  {t.common.loadMore}
                </button>
              </div>
            )}
          </div>
        }
        right={
          <aside className="min-h-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
            {!selectedShare ? (
              <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-4 text-[12.5px] text-[var(--text-muted)]">
                {t.shares.inspectorEmpty}
              </div>
            ) : (
              <div className="space-y-4">
                <div>
                  <ShareStateInline state={selectedShare.state} lang={lang} />
                  <h2 className="mt-1.5 inline-flex items-center gap-1.5 break-all font-mono text-[15px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                    <Lock
                      className="h-3.5 w-3.5 shrink-0 text-[var(--status-info)]"
                      strokeWidth={2.1}
                      aria-hidden="true"
                    />
                    <span>{selectedShare.skillName}</span>
                  </h2>
                  <p className="mt-0.5 break-all font-mono text-[12px] text-[var(--text-muted)]">
                    {selectedShare.id}
                  </p>
                </div>

                <dl className="grid grid-cols-[88px_minmax(0,1fr)] gap-y-2 border-y border-[var(--border-default)] py-3 text-[12px]">
                  <dt className="text-[var(--text-muted)]">{t.shares.skillIdLabel}</dt>
                  <dd className="break-all font-mono text-[var(--text-secondary)]">
                    {selectedShare.skillId}
                  </dd>
                  <dt className="text-[var(--text-muted)]">{t.shares.pinnedVersionLabel}</dt>
                  <dd className="break-all font-mono text-[var(--text-primary)]">
                    {selectedShare.pinnedVersionId ?? t.common.latest}
                  </dd>
                  <dt className="text-[var(--text-muted)]">{t.shares.creatorLabel}</dt>
                  <dd className="font-mono text-[var(--text-secondary)]">
                    {selectedShare.createdByLoginId}
                  </dd>
                  <dt className="text-[var(--text-muted)]">{t.shares.createdAtLabel}</dt>
                  <dd className="tabular-nums text-[var(--text-primary)]">
                    <Timestamp value={selectedShare.createdAt} />
                  </dd>
                  <dt className="text-[var(--text-muted)]">{t.shares.expiresAtLabel}</dt>
                  <dd className="tabular-nums text-[var(--text-primary)]">
                    <Timestamp value={selectedShare.expiresAt} fallback={t.common.none} />
                  </dd>
                  {selectedShare.revokedAt && (
                    <>
                      <dt className="text-[var(--text-muted)]">{t.shares.revokedAtLabel}</dt>
                      <dd className="tabular-nums text-[var(--status-danger)]">
                        <Timestamp value={selectedShare.revokedAt} />
                      </dd>
                    </>
                  )}
                  <dt className="text-[var(--text-muted)]">{t.shares.versionLabel}</dt>
                  <dd className="tabular-nums font-mono text-[var(--text-secondary)]">
                    v{selectedShare.version}
                  </dd>
                </dl>

                {selectedShare.state === "ACTIVE" && (
                  <div className="pt-1">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => {
                        setModalError(null);
                        setTarget(selectedShare);
                      }}
                      className="w-full rounded-[var(--radius-md)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-3.5 py-2 text-[12.5px] font-semibold text-[var(--status-danger)] disabled:opacity-40"
                    >
                      {t.shares.revokeButton}
                    </button>
                  </div>
                )}
              </div>
            )}
          </aside>
        }
      />

      {target && (
        <ActionConfirmModal
          title={t.shares.modalTitle}
          description={t.shares.modalDesc(target.skillName, target.id)}
          confirmLabel={t.shares.modalConfirm}
          destructive
          requireReason
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setTarget(null)}
          onConfirm={({ reason }) => handleRevoke(reason)}
        />
      )}
    </section>
  );
}
