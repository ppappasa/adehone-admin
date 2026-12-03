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
import { CONFLICT_MESSAGE, errorMessage, isConflict } from "../lib/admin-errors";
import { isImeComposing } from "../lib/ime";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ResizableSplit } from "./ResizableSplit";
import { ShareTable } from "./ShareTable";
import { SkillBundleIcon } from "./StatusIndicator";

export interface SkillsPanelProps {
  api: AdminApiClient;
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

function modalCopy(action: SkillAction) {
  const name = action.skill.name;
  switch (action.kind) {
    case "block":
      return {
        title: "버전 차단",
        description: `${name} ${action.target.id}의 신규 다운로드와 키 발급을 즉시 차단합니다. 이미 복사된 평문은 회수되지 않습니다.`,
        confirmLabel: "차단 확정",
      };
    case "unblock":
      return {
        title: "버전 차단 해제",
        description: `${name} ${action.target.id}를 다시 내려받을 수 있게 합니다.`,
        confirmLabel: "해제 확정",
      };
    case "owner":
      return {
        title: "스킬 소유자 변경",
        description: `${name}의 소유자를 ${action.skill.ownerLoginId}에서 ${action.ownerLoginId}(으)로 변경합니다.`,
        confirmLabel: "변경 확정",
      };
    case "delete":
      return {
        title: "스킬 삭제",
        description: `${name}을(를) 삭제하고 모든 공유 링크를 폐기합니다. 복구할 수 없습니다.`,
        confirmLabel: "삭제 확정",
      };
    case "revokeShare":
      return {
        title: "공유 링크 폐기",
        description: `${name}의 링크 ${action.share.id}를 폐기합니다. 폐기한 링크는 되살릴 수 없습니다.`,
        confirmLabel: "폐기 확정",
      };
  }
}

export function SkillsPanel({ api, onNotice, onError }: SkillsPanelProps) {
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
        if (seq === listSeq.current) onError(errorMessage(e, "스킬 목록 조회에 실패했습니다."));
      }
    },
    [api, filters, onError]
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
      onError(errorMessage(e, "스킬 상세 조회에 실패했습니다."));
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
      if (seq === fileSeq.current) onError(errorMessage(e, "파일을 열람하지 못했습니다."));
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
        return blocked ? `${name} 버전을 차단했습니다.` : `${name} 버전 차단을 해제했습니다.`;
      }
      case "owner":
        setDetail(await api.changeSkillOwner(id, current.skill.version, current.ownerLoginId));
        setOwnerInput("");
        return `${name} 소유자를 변경했습니다.`;
      case "delete":
        await api.reauth(reauthPassword);
        await api.deleteSkill(id, current.skill.version, reason);
        closeFile();
        detailSeq.current += 1;
        setDetail(null);
        return `${name} 스킬을 삭제했습니다.`;
      case "revokeShare":
        await api.revokeSkillShare(current.share.id, current.share.version, reason);
        await loadDetail(id);
        return `${name} 공유 링크를 폐기했습니다.`;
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
        onError(CONFLICT_MESSAGE);
        await Promise.all([loadList(), loadDetail(action.skill.id)]);
      } else {
        setModalError(errorMessage(e, "요청 처리에 실패했습니다."));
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
            스킬
          </h1>
          <p className="mt-1 max-w-[68ch] text-[12.5px] text-[var(--text-secondary)]">
            암호화 보관된 사내 스킬 번들을 감사 열람하고, 위험 버전을 차단하거나 소유자를 변경합니다.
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
          <span>새로고침</span>
        </button>
      </div>

      <div className="grid grid-cols-4 divide-x divide-[var(--border-default)] border-b border-[var(--border-default)] bg-[var(--surface-subtle)]">
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">조회된 스킬</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {skills.length}개
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">암호화 배포 중</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--status-info)]">
            {activeSkillsCount}개
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">누적 버전</div>
          <div className="tabular-nums mt-0.5 text-[15px] font-bold text-[var(--text-primary)]">
            {totalVersionCount}건
          </div>
        </div>
        <div className="px-5 py-2.5">
          <div className="text-[11.5px] text-[var(--text-muted)]">차단된 버전</div>
          <div
            className={`tabular-nums mt-0.5 text-[15px] font-bold ${
              blockedVersionTotal > 0 ? "text-[var(--status-danger)]" : "text-[var(--text-primary)]"
            }`}
          >
            {blockedVersionTotal}건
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
              aria-label="스킬 이름 검색"
              placeholder="스킬 이름 검색"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !isImeComposing(e)) setFilters({ q: search.trim(), status });
              }}
              className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-3 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
            />
          </div>
          <select
            aria-label="스킬 상태 필터"
            value={status}
            onChange={(e) => setStatus(e.target.value)}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12.5px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
          >
            <option value="">전체</option>
            <option value="ACTIVE">사용 중</option>
            <option value="DELETED">삭제됨</option>
          </select>
          <button
            type="button"
            onClick={() => setFilters({ q: search.trim(), status })}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
          >
            조회
          </button>
        </div>
      </div>

      <ResizableSplit
        storageKey="console:skills-inspector-width"
        defaultWidth={480}
        minWidth={340}
        maxWidth={780}
        maxRatio={0.62}
        ariaLabel="스킬 상세 패널 너비 조절"
        left={
          <div className="min-w-0 overflow-auto">
          <table className="w-full border-collapse text-left text-[12.5px]">
            <thead className="sticky top-0 z-10 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-[11.5px] font-semibold text-[var(--text-muted)]">
              <tr className="h-[38px]">
                <th className="px-4 py-2">이름</th>
                <th className="px-4 py-2">소유자</th>
                <th className="px-4 py-2 text-right">버전</th>
              </tr>
            </thead>
            <tbody>
              {skills.length === 0 && (
                <tr className="border-b border-[var(--border-soft)]">
                  <td
                    colSpan={3}
                    className="px-4 py-10 text-center text-[12.5px] text-[var(--text-muted)]"
                  >
                    표시할 스킬이 없습니다.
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
                        {s.status === "DELETED" && <span className={MUTED_CHIP}>삭제됨</span>}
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
                            <span>차단 {s.blockedVersionCount}</span>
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
                더 보기
              </button>
            </div>
          )}
        </div>
        }
        right={
        <aside className="min-h-0 min-w-0 flex-1 overflow-auto border-l border-[var(--border-default)] bg-[var(--surface-subtle)] p-5">
          {!detail ? (
            <div className="rounded-[var(--radius-md)] border border-dashed border-[var(--border-default)] bg-[var(--surface-sheet)] p-5 text-[12.5px] text-[var(--text-muted)]">
              목록에서 스킬을 선택하면 버전, 파일, 공유 링크와 평문 감사 뷰어가 표시됩니다.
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

                <dl className="mt-3 grid grid-cols-[72px_minmax(0,1fr)] gap-y-1.5 text-[12px]">
                  <dt className="text-[var(--text-muted)]">패키지 ID</dt>
                  <dd className="break-all font-mono text-[var(--text-secondary)]">
                    {detail.skill.id}
                  </dd>
                  <dt className="text-[var(--text-muted)]">소유자</dt>
                  <dd className="break-all text-[var(--text-primary)]">
                    {detail.skill.ownerName || "-"}{" "}
                    <span className="font-mono text-[var(--text-muted)]">
                      ({detail.skill.ownerLoginId})
                    </span>
                  </dd>
                </dl>

                {detail.skill.ownerStatus !== "ACTIVE" && (
                  <p className="mt-3 rounded-[var(--radius-sm)] border border-[var(--status-danger)] bg-[var(--status-danger-soft)] px-2.5 py-2 text-[12px] text-[var(--status-danger)]">
                    소유자가 활성 상태가 아닙니다 ({detail.skill.ownerStatus}). 소유자를 변경하거나
                    버전을 차단하세요.
                  </p>
                )}

                {live && (
                  <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-[var(--border-soft)] pt-3">
                    <input
                      type="text"
                      aria-label="새 소유자 아이디"
                      placeholder="새 소유자 아이디"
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
                      소유자 변경
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => choose({ kind: "delete", skill: detail.skill })}
                      className={DANGER_BUTTON}
                    >
                      스킬 삭제
                    </button>
                  </div>
                )}

                {!live && (
                  <p className="mt-3 text-[12px] text-[var(--text-muted)]">
                    {detail.skill.deletedAt}에 삭제된 스킬입니다. 파일 열람과 변경을 할 수 없습니다.
                  </p>
                )}
              </div>

              {detail.versions.map((v) => (
                <article
                  key={v.id}
                  aria-label={`버전 ${v.id}`}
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
                          <span>{v.status === "BLOCKED" ? "차단" : "배포 중"}</span>
                        </span>
                      </div>
                      <p className="tabular-nums mt-0.5 text-[11.5px] text-[var(--text-muted)]">
                        {v.createdAt}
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
                        {v.status === "BLOCKED" ? "차단 해제" : "버전 차단"}
                      </button>
                    )}
                  </div>

                  {v.blockReason && (
                    <p className="mt-2.5 rounded-[var(--radius-sm)] bg-[var(--status-danger-soft)] px-2.5 py-1.5 whitespace-pre-wrap text-[12px] text-[var(--status-danger)]">
                      차단 사유: {v.blockReason}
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
                                <span>실행 파일</span>
                              </span>
                            )}
                            {f.classification === "binary" && (
                              <span className={MUTED_CHIP}>바이너리</span>
                            )}
                            <span className="tabular-nums text-[11px] text-[var(--text-muted)]">
                              {f.size} B
                            </span>
                            {live && (
                              <button
                                type="button"
                                onClick={() => void openFile(v.id, bundled.name, f.path)}
                                aria-label={`${bundled.name}/${f.path} 열람`}
                                className="inline-flex items-center gap-1 rounded-[var(--radius-sm)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-0.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
                              >
                                <Eye className="h-3 w-3" aria-hidden="true" />
                                <span>열람</span>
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
                            <span className="break-all font-mono">sha256 {file.data.sha256}</span>
                            <span>이 열람은 감사 로그에 기록되었습니다.</span>
                          </div>
                        </div>
                        <button
                          type="button"
                          onClick={closeFile}
                          aria-label="파일 닫기"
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
                          바이너리 파일은 내용을 표시하지 않습니다.
                        </p>
                      )}
                    </div>
                  )}
                </article>
              ))}

              <div>
                <h3 className="mb-2 text-[12px] font-semibold text-[var(--text-primary)]">
                  이 스킬의 공유 링크
                </h3>
                <ShareTable
                  shares={detail.shares}
                  variant="card"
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
          {...modalCopy(action)}
          destructive={action.kind !== "unblock" && action.kind !== "owner"}
          requireReason={action.kind !== "unblock" && action.kind !== "owner"}
          requireReauth={action.kind === "delete"}
          submitting={busy}
          errorMessage={modalError}
          onCancel={() => setAction(null)}
          onConfirm={handleConfirm}
        />
      )}
    </section>
  );
}
