import { useCallback, useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  Eye,
  OctagonAlert,
  RefreshCw,
  Search,
  Terminal,
  X,
} from "lucide-react";
import type {
  AdminApiClient,
  AdminSkillDetailResponse,
  AdminSkillFileContentResponse,
  AdminSkillShareDto,
  AdminSkillSummaryDto,
  AdminSkillVersionDto,
} from "../lib/api-client";
import { conflictMessage, errorMessage, isConflict } from "../lib/admin-errors";
import { formatDateTime } from "../lib/datetime";
import {
  countLabel,
  getMessages,
  userStatusLabel,
  type ConsoleLanguage,
  type ConsoleMessages,
} from "../lib/i18n";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ResizableSplit } from "./ResizableSplit";
import { ShareTable } from "./ShareTable";
import { SkillBundleIcon } from "./StatusIndicator";
import { Timestamp } from "./Timestamp";

export interface SkillsPanelProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onNotice: (message: string | null) => void;
  onError: (message: string | null) => void;
}

// Each action keeps the row version the admin was looking at when they chose it.
type SkillAction =
  | { kind: "block" | "unblock"; skill: AdminSkillSummaryDto; target: AdminSkillVersionDto }
  | { kind: "owner"; skill: AdminSkillSummaryDto; ownerLoginId: string }
  | { kind: "delete"; skill: AdminSkillSummaryDto }
  | { kind: "revokeShare"; skill: AdminSkillSummaryDto; share: AdminSkillShareDto };

const OUTLINE_BUTTON =
  "rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] disabled:opacity-40";
const DANGER_BUTTON =
  "rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-1 text-[12px] font-semibold text-[var(--status-danger)] disabled:opacity-40";
const MUTED_CHIP =
  "inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-1.5 py-0.5 text-[11px] text-[var(--text-secondary)]";
const WARN_CHIP =
  "inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--status-warn)]";
const DANGER_CHIP =
  "inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--status-danger)]";
const OK_CHIP =
  "inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--status-ok)] bg-[var(--status-ok-soft)] px-1.5 py-0.5 text-[11px] font-medium text-[var(--status-ok)]";

function modalCopy(action: SkillAction, t: ConsoleMessages) {
  const name = action.skill.name;
  switch (action.kind) {
    case "block":
      return {
        title: t.skills.modalBlockTitle,
        description: t.skills.modalBlockDesc(name, action.target.id),
        confirmLabel: t.skills.modalBlockConfirm,
      };
    case "unblock":
      return {
        title: t.skills.modalUnblockTitle,
        description: t.skills.modalUnblockDesc(name, action.target.id),
        confirmLabel: t.skills.modalUnblockConfirm,
      };
    case "owner":
      return {
        title: t.skills.modalOwnerTitle,
        description: t.skills.modalOwnerDesc(
          name,
          action.skill.ownerLoginId,
          action.ownerLoginId
        ),
        confirmLabel: t.skills.modalOwnerConfirm,
      };
    case "delete":
      return {
        title: t.skills.modalDeleteTitle,
        description: t.skills.modalDeleteDesc(name),
        confirmLabel: t.skills.modalDeleteConfirm,
      };
    case "revokeShare":
      return {
        title: t.skills.modalRevokeShareTitle,
        description: t.skills.modalRevokeShareDesc(name, action.share.id),
        confirmLabel: t.skills.modalRevokeShareConfirm,
      };
  }
}

export function SkillsPanel({
  api,
  lang = "ko",
  onNotice,
  onError,
}: SkillsPanelProps) {
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("ACTIVE");
  const [filters, setFilters] = useState({ q: "", status: "ACTIVE" });
  const [skills, setSkills] = useState<AdminSkillSummaryDto[]>([]);
  const [nextCursor, setNextCursor] = useState<string | null>(null);
  const [detail, setDetail] = useState<AdminSkillDetailResponse | null>(null);
  const [file, setFile] = useState<{ versionId: string; data: AdminSkillFileContentResponse } | null>(
    null
  );
  const [ownerInput, setOwnerInput] = useState("");
  const [action, setAction] = useState<SkillAction | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Late responses for a previous selection must not overwrite the current one.
  const listSeq = useRef(0);
  const detailSeq = useRef(0);
  const fileSeq = useRef(0);
  const t = getMessages(lang);

  const loadList = useCallback(
    async (cursor?: string) => {
      const seq = ++listSeq.current;
      try {
        const res = await api.listSkills({
          q: filters.q || undefined,
          status: filters.status || undefined,
          cursor,
        });
        if (seq !== listSeq.current) return;
        setSkills((prev) => (cursor ? [...prev, ...res.items] : res.items));
        setNextCursor(res.nextCursor ?? null);
      } catch (e) {
        if (seq === listSeq.current) onError(errorMessage(e, t.skills.listLoadFailed, lang));
      }
    },
    [api, filters, lang, onError, t.skills.listLoadFailed]
  );

  useEffect(() => {
    void loadList();
  }, [loadList]);

  function closeFile() {
    fileSeq.current += 1;
    setFile(null);
  }

  async function loadDetail(skillId: string) {
    const seq = ++detailSeq.current;
    try {
      const res = await api.getSkillDetail(skillId);
      if (seq === detailSeq.current) setDetail(res);
    } catch (e) {
      if (seq !== detailSeq.current) return;
      setDetail(null);
      onError(errorMessage(e, t.skills.detailLoadFailed, lang));
    }
  }

  function selectSkill(skillId: string) {
    onError(null);
    onNotice(null);
    closeFile();
    setDetail(null);
    setOwnerInput("");
    void loadDetail(skillId);
  }

  async function openFile(versionId: string, skillName: string, path: string) {
    if (!detail) return;
    const seq = ++fileSeq.current;
    setFile(null);
    onError(null);
    try {
      const data = await api.viewSkillFile(detail.skill.id, versionId, skillName, path);
      if (seq === fileSeq.current) setFile({ versionId, data });
    } catch (e) {
      if (seq === fileSeq.current) onError(errorMessage(e, t.skills.fileLoadFailed, lang));
    }
  }

  function choose(next: SkillAction) {
    setModalError(null);
    setAction(next);
  }

  function requestOwnerChange() {
    const ownerLoginId = ownerInput.trim();
    if (!detail || !ownerLoginId || busy) return;
    choose({ kind: "owner", skill: detail.skill, ownerLoginId });
  }

  /** Runs the mutation and returns the notice to show once the server has confirmed it. */
  async function perform(current: SkillAction, reason: string, reauthPassword: string) {
    const { id, name } = current.skill;
    switch (current.kind) {
      case "block":
      case "unblock": {
        const blocked = current.kind === "block";
        setDetail(
          await api.setSkillVersionBlocked(
            id,
            current.target.id,
            blocked,
            current.target.version,
            reason
          )
        );
        return blocked ? t.skills.blockSuccess(name) : t.skills.unblockSuccess(name);
      }
      case "owner":
        setDetail(await api.changeSkillOwner(id, current.skill.version, current.ownerLoginId));
        setOwnerInput("");
        return t.skills.ownerSuccess(name);
      case "delete":
        await api.reauth(reauthPassword);
        await api.deleteSkill(id, current.skill.version, reason);
        closeFile();
        detailSeq.current += 1;
        setDetail(null);
        return t.skills.deleteSuccess(name);
      case "revokeShare":
        await api.revokeSkillShare(current.share.id, current.share.version, reason);
        await loadDetail(id);
        return t.skills.revokeShareSuccess(name);
    }
  }

  async function handleConfirm(payload: { reason: string; reauthPassword: string }) {
    if (!action) return;
    setBusy(true);
    setModalError(null);
    onNotice(null);
    onError(null);
    try {
      const message = await perform(action, payload.reason, payload.reauthPassword);
      setAction(null);
      onNotice(message);
      await loadList();
    } catch (e) {
      if (isConflict(e)) {
        setAction(null);
        onError(conflictMessage(lang));
        await Promise.all([loadList(), loadDetail(action.skill.id)]);
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const live = detail?.skill.status === "ACTIVE";
  const activeSkillsCount = skills.filter((s) => s.status === "ACTIVE").length;
  const totalVersionCount = skills.reduce((sum, s) => sum + s.versionCount, 0);
  const blockedVersionTotal = skills.reduce((sum, s) => sum + s.blockedVersionCount, 0);

  return (
    <section className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-start justify-between gap-4 border-b border-[var(--border-default)] px-6 py-4">
        <div>
          <h1 className="text-[19px] font-bold leading-tight tracking-[-0.025em] text-[var(--text-primary)]">
            {t.skills.title}
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            {t.skills.subtitle}
          </p>
        </div>
        <button
          type="button"
          onClick={() => {
            void loadList();
            if (detail) void loadDetail(detail.skill.id);
          }}
          className="inline-flex items-center gap-1.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
        >
          <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
          <span>{t.common.refresh}</span>
        </button>
      </div>

      <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryTotal}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {countLabel(skills.length, "개", "skills", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryActive}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-info)]">
            {countLabel(activeSkillsCount, "개", "active", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryVersions}</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {countLabel(totalVersionCount, "건", "versions", lang)}
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">{t.skills.telemetryBlocked}</div>
          <div
            className={`tabular-nums mt-0.5 text-[15px] font-bold ${
              blockedVersionTotal > 0 ? "text-[var(--status-danger)]" : "text-[var(--text-primary)]"
            }`}
          >
            {countLabel(blockedVersionTotal, "건", "blocked", lang)}
          </div>
        </div>
      </div>

      <div className="flex items-center justify-between gap-3 border-b border-[var(--border-default)] px-6 py-3">
        <div className="flex flex-1 items-center gap-2">
          <div className="relative w-full max-w-[340px]">
            <Search
              className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
              aria-hidden="true"
            />
            <input
              type="search"
              aria-label={t.skills.searchAria}
              placeholder={t.skills.searchPlaceholder}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isImeComposing(e)) setFilters({ q: search.trim(), status });
              }}
              className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
            />
          </div>
          <select
            aria-label={t.skills.statusFilterAria}
            value={status}
            onChange={(e) => setStatus(e.target.value)}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12.5px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
          >
            <option value="">{t.skills.filterAll}</option>
            <option value="ACTIVE">{t.skills.filterActive}</option>
            <option value="DELETED">{t.skills.filterDeleted}</option>
          </select>
          <button
            type="button"
            onClick={() => setFilters({ q: search.trim(), status })}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
          >
            {t.common.query}
          </button>
        </div>
      </div>

      <ResizableSplit
        storageKey="console:skills-inspector-width"
        defaultWidth={480}
        minWidth={340}
        maxWidth={780}
        maxRatio={0.62}
        ariaLabel={t.skills.inspectorResizeLabel}
        resizeTitle={t.common.dragToResizeTitle}
        left={
          <div className="min-h-0 min-w-0 overflow-auto">
            <table className="w-full border-collapse text-left text-[12.5px]">
              <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
                <tr className="h-[38px]">
                  <th className="px-4 py-2">{t.skills.colName}</th>
                  <th className="px-4 py-2">{t.skills.colOwner}</th>
                  <th className="px-4 py-2 text-right">{t.skills.colVersion}</th>
                </tr>
              </thead>
              <tbody>
                {skills.length === 0 && (
                  <tr className="border-b border-[var(--border-soft)]">
                    <td
                      colSpan={3}
                      className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                    >
                      {t.skills.empty}
                    </td>
                  </tr>
                )}
                {skills.map((s) => {
                  const selected = detail?.skill.id === s.id;
                  return (
                    <tr
                      key={s.id}
                      onClick={() => selectSkill(s.id)}
                      className={`h-[44px] cursor-pointer border-b border-[var(--border-soft)] ${
                        selected ? "ledger-row-selected" : "hover:bg-[var(--surface-hover)]"
                      }`}
                    >
                      <td className="px-4 py-2.5">
                        <div className="flex items-center gap-2">
                          <SkillBundleIcon
                            status={s.status}
                            blockedVersionCount={s.blockedVersionCount}
                          />
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              selectSkill(s.id);
                            }}
                            className="cursor-pointer break-all text-left font-mono text-[12.5px] font-medium text-[var(--text-primary)]"
                          >
                            {s.name}
                          </button>
                          {s.status === "DELETED" && (
                            <span className={MUTED_CHIP}>{t.skills.deletedBadge}</span>
                          )}
                        </div>
                      </td>
                      <td className="px-4 py-2.5 font-mono text-[12px] text-[var(--text-secondary)]">
                        {s.ownerLoginId}
                      </td>
                      <td className="tabular-nums px-4 py-2.5 text-right text-[12px] text-[var(--text-primary)]">
                        <span className="inline-flex items-center justify-end gap-2">
                          <span>{s.versionCount}</span>
                          {s.blockedVersionCount > 0 && (
                            <span className={DANGER_CHIP}>
                              <OctagonAlert className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                              <span>{t.skills.blockedBadge(s.blockedVersionCount)}</span>
                            </span>
                          )}
                        </span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>

            {nextCursor && (
              <div className="p-3 text-center">
                <button
                  type="button"
                  onClick={() => void loadList(nextCursor)}
                  className={OUTLINE_BUTTON}
                >
                  {t.common.loadMore}
                </button>
              </div>
            )}
          </div>
        }
        right={
          <aside className="min-h-0 min-w-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
            {!detail ? (
              <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-5 text-[12.5px] text-[var(--text-muted)]">
                {t.skills.inspectorEmpty}
              </div>
            ) : (
              <div className="space-y-4">
                <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4">
                  <div className="flex items-center gap-2">
                    <SkillBundleIcon
                      status={detail.skill.status}
                      blockedVersionCount={detail.skill.blockedVersionCount}
                    />
                    <h2 className="break-all font-mono text-[15px] font-bold tracking-[-0.015em] text-[var(--text-primary)]">
                      {detail.skill.name}
                    </h2>
                  </div>

                  <dl className="mt-3 grid grid-cols-[80px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
                    <dt className="text-[var(--text-muted)]">{t.skills.packageIdLabel}</dt>
                    <dd className="break-all font-mono text-[var(--text-secondary)]">
                      {detail.skill.id}
                    </dd>
                    <dt className="text-[var(--text-muted)]">{t.skills.ownerLabel}</dt>
                    <dd className="break-all text-[var(--text-primary)]">
                      {detail.skill.ownerName || "-"}{" "}
                      <span className="font-mono text-[var(--text-muted)]">
                        ({detail.skill.ownerLoginId})
                      </span>
                    </dd>
                  </dl>

                  {detail.skill.ownerStatus !== "ACTIVE" && (
                    <p className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
                      {t.skills.ownerInactiveWarning(
                        userStatusLabel(detail.skill.ownerStatus, false, lang)
                      )}
                    </p>
                  )}

                  {live && (
                    <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-[var(--border-soft)] pt-3">
                      <input
                        type="text"
                        aria-label={t.skills.newOwnerAria}
                        placeholder={t.skills.newOwnerPlaceholder}
                        value={ownerInput}
                        onChange={(e) => setOwnerInput(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" && !isImeComposing(e)) requestOwnerChange();
                        }}
                        className="min-w-[140px] flex-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
                      />
                      <button
                        type="button"
                        disabled={!ownerInput.trim() || busy}
                        onClick={requestOwnerChange}
                        className={OUTLINE_BUTTON}
                      >
                        {t.skills.changeOwner}
                      </button>
                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => choose({ kind: "delete", skill: detail.skill })}
                        className={DANGER_BUTTON}
                      >
                        {t.skills.deleteSkill}
                      </button>
                    </div>
                  )}

                  {!live && (
                    <p className="mt-3 text-[12px] text-[var(--text-muted)]">
                      {t.skills.deletedSkillNotice(formatDateTime(detail.skill.deletedAt, ""))}
                    </p>
                  )}
                </div>

                {detail.versions.map((v) => (
                  <article
                    key={v.id}
                    aria-label={t.skills.versionAria(v.id)}
                    className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4"
                  >
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <h3 className="break-all font-mono text-[12.5px] font-semibold text-[var(--text-primary)]">
                            {v.id}
                          </h3>
                          <span className={v.status === "BLOCKED" ? DANGER_CHIP : OK_CHIP}>
                            {v.status === "BLOCKED" ? (
                              <OctagonAlert className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                            ) : (
                              <CheckCircle2 className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                            )}
                            <span>
                              {v.status === "BLOCKED"
                                ? t.skills.versionBlocked
                                : t.skills.versionActive}
                            </span>
                          </span>
                        </div>
                        <p className="tabular-nums mt-0.5 text-[11.5px] text-[var(--text-muted)]">
                          <Timestamp value={v.createdAt} />
                        </p>
                      </div>
                      {live && (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() =>
                            choose({
                              kind: v.status === "BLOCKED" ? "unblock" : "block",
                              skill: detail.skill,
                              target: v,
                            })
                          }
                          className={v.status === "BLOCKED" ? OUTLINE_BUTTON : DANGER_BUTTON}
                        >
                          {v.status === "BLOCKED"
                            ? t.skills.unblockVersion
                            : t.skills.blockVersion}
                        </button>
                      )}
                    </div>

                    {v.blockReason && (
                      <p className="mt-2.5 rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 whitespace-pre-wrap text-[12px] text-[var(--status-danger)]">
                        {t.skills.blockReasonPrefix(v.blockReason)}
                      </p>
                    )}

                    <p className="mt-2 whitespace-pre-wrap text-[12.5px] text-[var(--text-primary)]">
                      {v.description}
                    </p>
                    {v.releaseNotes && (
                      <p className="mt-1 whitespace-pre-wrap text-[12px] text-[var(--text-secondary)]">
                        {v.releaseNotes}
                      </p>
                    )}

                    {v.skills.map((bundled) => (
                      <div
                        key={bundled.name}
                        className="mt-3 border-t border-[var(--border-soft)] pt-2.5"
                      >
                        <h4 className="font-mono text-[12px] font-semibold text-[var(--text-primary)]">
                          {bundled.name}
                        </h4>
                        <p className="mt-0.5 whitespace-pre-wrap text-[11.5px] text-[var(--text-muted)]">
                          {bundled.description}
                        </p>
                        <ul className="mt-2 divide-y divide-[var(--border-soft)] rounded-[var(--radius-sm)] border border-[var(--border-soft)] bg-[var(--surface-subtle)] px-2.5">
                          {bundled.files.map((f) => (
                            <li key={f.path} className="flex items-center gap-2 py-1.5 text-[12px]">
                              <span className="min-w-0 flex-1 break-all font-mono text-[var(--text-primary)]">
                                {f.path}
                              </span>
                              {f.executable && (
                                <span className={WARN_CHIP}>
                                  <Terminal className="h-3 w-3" strokeWidth={2.1} aria-hidden="true" />
                                  <span>{t.skills.executableBadge}</span>
                                </span>
                              )}
                              {f.classification === "binary" && (
                                <span className={MUTED_CHIP}>{t.skills.binaryBadge}</span>
                              )}
                              <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
                                {f.size} B
                              </span>
                              {live && (
                                <button
                                  type="button"
                                  onClick={() => void openFile(v.id, bundled.name, f.path)}
                                  aria-label={t.skills.viewFileAria(bundled.name, f.path)}
                                  className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                                >
                                  <Eye className="h-3 w-3" aria-hidden="true" />
                                  <span>{t.skills.viewFile}</span>
                                </button>
                              )}
                            </li>
                          ))}
                        </ul>
                      </div>
                    ))}

                    {file?.versionId === v.id && (
                      <div className="mt-3 overflow-hidden rounded-[var(--radius-md)] border border-[var(--monolith-border)] bg-[var(--monolith-bg)] text-[var(--monolith-text)]">
                        <div className="flex items-start justify-between gap-2 border-b border-[var(--monolith-border)] px-3 py-2">
                          <div className="min-w-0">
                            <div className="flex items-center gap-1.5 font-mono text-[12px] font-semibold">
                              <Terminal
                                className="h-3.5 w-3.5 shrink-0 text-[var(--status-warn)]"
                                strokeWidth={2.1}
                                aria-hidden="true"
                              />
                              <span className="break-all">
                                {file.data.skillName}/{file.data.path}
                              </span>
                            </div>
                            <div className="mt-0.5 flex flex-wrap gap-x-3 text-[11px] text-[var(--monolith-muted)]">
                              <span className="break-all font-mono">SHA-256 {file.data.sha256}</span>
                              <span>{t.skills.fileViewAuditNotice}</span>
                            </div>
                          </div>
                          <button
                            type="button"
                            onClick={closeFile}
                            aria-label={t.skills.closeFileAria}
                            className="rounded-[var(--radius-sm)] p-1 text-[var(--monolith-muted)] hover:text-[var(--monolith-text)]"
                          >
                            <X className="h-4 w-4" aria-hidden="true" />
                          </button>
                        </div>
                        {typeof file.data.content === "string" ? (
                          <pre
                            data-testid="skill-file-content"
                            className="max-h-96 overflow-auto p-3 font-mono text-[12px] leading-relaxed text-[var(--monolith-text)]"
                          >
                            {file.data.content}
                          </pre>
                        ) : (
                          <p className="p-3 text-[12px] text-[var(--monolith-muted)]">
                            {t.skills.binaryHidden}
                          </p>
                        )}
                      </div>
                    )}
                  </article>
                ))}

                <div>
                  <h3 className="mb-2 text-[12px] font-semibold text-[var(--text-primary)]">
                    {t.skills.skillSharesHeading}
                  </h3>
                  <ShareTable
                    shares={detail.shares}
                    variant="card"
                    lang={lang}
                    disabled={busy}
                    onRevoke={(share) => choose({ kind: "revokeShare", skill: detail.skill, share })}
                  />
                </div>
              </div>
            )}
          </aside>
        }
      />

      {action && (
        <ActionConfirmModal
          {...modalCopy(action, t)}
          destructive={action.kind !== "unblock" && action.kind !== "owner"}
          requireReason={action.kind !== "unblock" && action.kind !== "owner"}
          requireReauth={action.kind === "delete"}
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setAction(null)}
          onConfirm={handleConfirm}
        />
      )}
    </section>
  );
}
