import { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronUp } from "lucide-react";
import type {
  AdminApiClient,
  ApiApprovalTargetType,
  ApprovalHistoryDetailResponse,
  ApprovalProfileChange,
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
 * A user's or skill's decision flow inside its detail panel. Only the latest decision shows until
 * expanded; the full flow, with changes to the account's own details among it (ADR-0034), then
 * scrolls inside a bounded box. A detail change never takes the place of the latest decision.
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
  const [changes, setChanges] = useState<ApprovalProfileChange[]>([]);
  const [failed, setFailed] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const seq = useRef(0);

  // Another target starts collapsed.
  useEffect(() => {
    setExpanded(false);
    setEntries(null);
    setChanges([]);
  }, [targetType, targetId]);

  useEffect(() => {
    const current = ++seq.current;
    setFailed(false);
    api
      .getApprovalHistoryDetail(targetType, targetId)
      .then((res) => {
        if (current === seq.current) {
          setEntries(res.entries);
          setChanges(res.profileChanges ?? []);
        }
      })
      .catch((e: unknown) => {
        if (current !== seq.current) return;
        setEntries(null);
        setFailed(true);
        onError(describeFailure(e, t.history.detailLoadFailed, lang));
      });
    // onError and the messages follow the language; a reload is only needed for the target.
  }, [api, targetType, targetId, reloadKey]);

  const decisions = entries ?? [];
  const total = decisions.length + changes.length;
  // Folded: the latest decision, or the latest change when there is no decision left.
  const shown = expanded || decisions.length === 0 ? decisions : decisions.slice(-1);
  const shownChanges = expanded ? changes : decisions.length === 0 ? changes.slice(-1) : [];
  const earlier = decisions.length > 0 ? decisions.length > 1 : changes.length > 1;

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
            className={expanded ? "scroll-on-hover max-h-[320px] overflow-y-auto pr-1" : undefined}
          >
            <DecisionTimeline
              entries={shown}
              profileChanges={shownChanges}
              targetType={targetType}
              lang={lang}
              continuesAbove={!expanded && earlier}
              showApplications={false}
            />
          </div>
        )}
      </div>
    </section>
  );
}
