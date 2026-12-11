import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronUp } from "lucide-react";
import type {
  AdminApiClient,
  ApiApprovalTargetType,
  ApprovalHistoryDetailResponse,
} from "../lib/api-client";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { DecisionTimeline } from "./DecisionTimeline";

interface DecisionFlowProps {
  api: AdminApiClient;
  targetType: ApiApprovalTargetType;
  targetId: string;
  /** Changes whenever the target changes, so a decision made here shows up in its flow. */
  reloadKey: string | number;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

/**
 * A user's or skill's decision flow inside its detail panel. Only the latest step shows until
 * expanded; the full flow then scrolls inside a bounded box.
 */
export function DecisionFlow({
  api,
  targetType,
  targetId,
  reloadKey,
  lang = "ko",
  onError,
}: DecisionFlowProps) {
  const t = getMessages(lang);
  const [entries, setEntries] = useState<ApprovalHistoryDetailResponse["entries"] | null>(null);
  const [failed, setFailed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const seq = useRef(0);

  // Another target starts collapsed.
  useEffect(() => {
    setExpanded(false);
    setEntries(null);
  }, [targetType, targetId]);

  useEffect(() => {
    const current = ++seq.current;
    setFailed(false);
    api
      .getApprovalHistoryDetail(targetType, targetId)
      .then((res) => {
        if (current === seq.current) setEntries(res.entries);
      })
      .catch((e: unknown) => {
        if (current !== seq.current) return;
        setEntries(null);
        setFailed(true);
        onError(describeFailure(e, t.history.detailLoadFailed, lang));
      });
    // onError and the messages follow the language; a reload is only needed for the target.
  }, [api, targetType, targetId, reloadKey]);

  const total = entries?.length ?? 0;
  const shown = entries && !expanded ? entries.slice(-1) : (entries ?? []);

  return (
    <section aria-label={t.history.timelineTitle} className="border-t border-[var(--border-default)] pt-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-[11.5px] font-semibold text-[var(--text-muted)]">
          {t.history.timelineTitle}
        </h3>
        {total > 1 && (
          <button
            type="button"
            aria-expanded={expanded}
            onClick={() => setExpanded((v) => !v)}
            className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] px-1.5 py-0.5 text-[11.5px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
          >
            {expanded ? (
              <ChevronUp className="h-3.5 w-3.5" aria-hidden="true" />
            ) : (
              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            <span>{expanded ? t.history.flowCollapse : t.history.flowShowAll(total)}</span>
          </button>
        )}
      </div>
      <div className="mt-2">
        {failed ? (
          <p className="text-[12px] text-[var(--text-muted)]">{t.history.detailLoadFailed}</p>
        ) : entries === null ? (
          <p className="text-[12px] text-[var(--text-muted)]">{t.common.processing}</p>
        ) : total === 0 ? (
          <p className="text-[12px] text-[var(--text-muted)]">{t.history.flowEmpty}</p>
        ) : (
          <div
            data-testid="decision-flow-scroll"
            className={expanded ? "max-h-[320px] overflow-y-auto pr-1" : undefined}
          >
            <DecisionTimeline
              entries={shown}
              targetType={targetType}
              lang={lang}
              continuesAbove={!expanded && total > 1}
              showApplications={false}
            />
          </div>
        )}
      </div>
    </section>
  );
}
