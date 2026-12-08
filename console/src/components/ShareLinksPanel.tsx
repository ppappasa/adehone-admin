import { useCallback, useEffect, useRef, useState } from "react";
import { Lock } from "lucide-react";
import type {
  AdminApiClient,
  AdminSkillShareCountsResponse,
  AdminSkillShareDto,
} from "../lib/api-client";
import { describeFailure, errorMessage, isConflict, type Failure } from "../lib/admin-errors";
import { localDayBoundary, periodRange, type Period } from "../lib/datetime";
import { countLabel, getMessages, shareStateLabel, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { FilterMenu } from "./FilterMenu";
import { Pager, useCursorPager } from "./Pager";
import { PeriodFilter } from "./PeriodFilter";
import { ListToolbar, ToolbarSearch } from "./ToolbarSearch";
import { ResizableSplit } from "./ResizableSplit";
import { ShareTable } from "./ShareTable";
import { ShareStateInline } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface ShareLinksPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

type ShareStateFilter = "" | "active" | "expired" | "revoked";
const STATE_FILTERS: ShareStateFilter[] = ["", "active", "expired", "revoked"];
const ALL_TIME: Period = { kind: "all" };

export function ShareLinksPanel({
  api,
  lang = "ko",
  onError,
}: ShareLinksPanelProps) {
  const [shares, setShares] = useState<AdminSkillShareDto[]>([]);
  const pager = useCursorPager();
  const [search, setSearch] = useState("");
  const [filters, setFilters] = useState<{ state: ShareStateFilter; q: string; period: Period }>({
    state: "",
    q: "",
    period: ALL_TIME,
  });
  const [counts, setCounts] = useState<AdminSkillShareCountsResponse | null>(null);
  const [selectedShare, setSelectedShare] = useState<AdminSkillShareDto | null>(null);
  const [target, setTarget] = useState<AdminSkillShareDto | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const requestSeq = useRef(0);
  const t = getMessages(lang);

  /** Loads page `index`; a page emptied by changes steps back to the one before. */
  const load = useCallback(
    async function loadPage(index = 0): Promise<void> {
      const seq = ++requestSeq.current;
      try {
        // The summary counts every link, whatever the list's page.
        const { from, to } = periodRange(filters.period);
        const fetchPage = (cursor: string | undefined) =>
          api.listSkillShares({
            state: filters.state || undefined,
            q: filters.q || undefined,
            from: localDayBoundary(from, "start"),
            to: localDayBoundary(to, "end"),
            cursor,
          });
        const cursor = await pager.cursorUpTo(index, fetchPage);
        const [res, summary] = await Promise.all([fetchPage(cursor), api.getSkillShareSummary()]);
        if (seq !== requestSeq.current) return;
        setCounts(summary);
        if (!pager.loaded(index, res)) return loadPage(index - 1);
        setShares(res.items);
        setSelectedShare((sel) => (sel ? res.items.find((item) => item.id === sel.id) ?? null : null));
      } catch (e) {
        if (seq === requestSeq.current) onError(describeFailure(e, t.shares.loadFailed, lang));
      }
    },
    [api, filters, lang, onError, pager.cursorUpTo, pager.loaded, t.shares.loadFailed]
  );

  useEffect(() => {
    void load();
  }, [load]);

  async function handleRevoke(reason: string) {
    if (!target) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.revokeSkillShare(target.id, target.version, reason);
      setTarget(null);
      await load(pager.page);
    } catch (e) {
      if (isConflict(e)) {
        setTarget(null);
        onError(describeFailure(e, t.shares.revokeFailed(target.skillName), lang));
        await load(pager.page);
      } else {
        setModalError(errorMessage(e, t.shares.revokeFailed(target.skillName), lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const counted = (value: number | undefined, unitEn: string) =>
    counts && value !== undefined ? countLabel(value, "건", unitEn, lang) : "-";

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
      </div>

      {/* Counts over every link, whatever page the list below shows. */}
      <div
        data-testid="share-summary"
        className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]"
      >
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryTotal}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {counted(counts?.total, "links")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryActive}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-ok)]">
            {counted(counts?.active, "active")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryExpired}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-warn)]">
            {counted(counts?.expired, "expired")}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.shares.telemetryRevoked}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-danger)]">
            {counted(counts?.revoked, "revoked")}
          </div>
        </div>
      </div>

      <ListToolbar>
        <FilterMenu
          label={t.shares.stateFilterLabel}
          menuLabel={t.shares.stateFilterAria}
          value={filters.state}
          options={STATE_FILTERS.map((state) => ({
            value: state,
            label: state
              ? shareStateLabel(state.toUpperCase() as AdminSkillShareDto["state"], lang)
              : t.shares.stateAll,
            content: state ? (
              <ShareStateInline state={state.toUpperCase() as AdminSkillShareDto["state"]} lang={lang} />
            ) : undefined,
          }))}
          onChange={(state) => setFilters((f) => ({ ...f, state }))}
        />
        <PeriodFilter
          label={t.shares.periodLabel}
          menuLabel={t.shares.periodAria}
          value={filters.period}
          initial={ALL_TIME}
          onChange={(period) => setFilters((f) => ({ ...f, period }))}
          lang={lang}
        />
        <ToolbarSearch
          value={search}
          onChange={setSearch}
          onSubmit={(q) => setFilters((f) => ({ ...f, q }))}
          placeholder={t.shares.searchPlaceholder}
          ariaLabel={t.shares.searchAria}
          lang={lang}
        />
      </ListToolbar>

      <ResizableSplit
        storageKey="console:inspector-width"
        ariaLabel={t.shares.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="ledger-pane min-h-0 min-w-0">
            <div className="ledger-scroll">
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
            </div>
            <Pager
              pager={pager}
              onPage={(index) => void load(index)}
              onRefresh={() => void load(pager.page)}
              lang={lang}
            />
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
