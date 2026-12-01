import { useCallback, useEffect, useRef, useState } from "react";
import { Eye, RefreshCw, Search, X } from "lucide-react";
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
import { ShareTable } from "./ShareTable";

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

const CARD =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)]";
const OUTLINE_BUTTON =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] px-2.5 py-1 text-xs disabled:opacity-40";
const DANGER_BUTTON =
  "rounded-[var(--radius-md)] border border-[var(--status-destructive)] px-2.5 py-1 text-xs text-[var(--status-destructive)] disabled:opacity-40";
const BADGE = "rounded border border-[var(--border-default)] px-1.5 py-0.5 text-[10px]";
const DANGER_BADGE =
  "rounded border border-[var(--status-destructive)] px-1.5 py-0.5 text-[10px] text-[var(--status-destructive)]";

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

  return (
    <section className="grid items-start gap-6 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
      <div>
        <div className="mb-4 flex items-center justify-between">
          <h1 className="text-base font-semibold">스킬</h1>
          <button
            type="button"
            onClick={() => {
              void loadList();
              if (detail) void loadDetail(detail.skill.id);
            }}
            className="flex items-center gap-1 rounded-[var(--radius-md)] px-3 py-1.5 text-xs text-[var(--text-muted)] hover:bg-[var(--surface-subtle)]"
          >
            <RefreshCw className="h-3.5 w-3.5" aria-hidden="true" />
            <span>새로고침</span>
          </button>
        </div>

        <div className="mb-3 flex flex-wrap items-center gap-2">
          <div className="relative flex-1">
            <Search
              className="pointer-events-none absolute left-2.5 top-2.5 h-4 w-4 text-[var(--text-muted)]"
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
              className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] py-2 pl-8 pr-3 text-sm"
            />
          </div>
          <select
            aria-label="스킬 상태 필터"
            value={status}
            onChange={(e) => setStatus(e.target.value)}
            className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] px-3 py-2 text-sm"
          >
            <option value="">전체</option>
            <option value="ACTIVE">사용 중</option>
            <option value="DELETED">삭제됨</option>
          </select>
          <button
            type="button"
            onClick={() => setFilters({ q: search.trim(), status })}
            className="rounded-[var(--radius-md)] bg-[var(--accent-primary)] px-3 py-2 text-xs font-medium text-[var(--accent-primary-fg)]"
          >
            조회
          </button>
        </div>

        <div className={`overflow-x-auto ${CARD}`}>
          <table className="w-full text-left text-sm">
            <thead className="border-b border-[var(--border-default)] bg-[var(--surface-subtle)] text-xs text-[var(--text-muted)]">
              <tr>
                <th className="px-3 py-2.5">이름</th>
                <th className="px-3 py-2.5">소유자</th>
                <th className="px-3 py-2.5">버전</th>
              </tr>
            </thead>
            <tbody>
              {skills.length === 0 && (
                <tr>
                  <td colSpan={3} className="px-3 py-8 text-center text-xs text-[var(--text-muted)]">
                    표시할 스킬이 없습니다.
                  </td>
                </tr>
              )}
              {skills.map((s) => (
                <tr
                  key={s.id}
                  className={`border-b border-[var(--border-default)] last:border-0 ${
                    detail?.skill.id === s.id ? "bg-[var(--surface-subtle)]" : ""
                  }`}
                >
                  <td className="px-3 py-2.5">
                    <button
                      type="button"
                      onClick={() => selectSkill(s.id)}
                      className="break-all text-left font-mono text-xs hover:underline"
                    >
                      {s.name}
                    </button>
                    {s.status === "DELETED" && <span className={`ml-2 ${BADGE}`}>삭제됨</span>}
                  </td>
                  <td className="px-3 py-2.5 font-mono text-xs">{s.ownerLoginId}</td>
                  <td className="px-3 py-2.5 text-xs">
                    {s.versionCount}
                    {s.blockedVersionCount > 0 && (
                      <span className={`ml-2 ${DANGER_BADGE}`}>차단 {s.blockedVersionCount}</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {nextCursor && (
          <div className="mt-3 flex justify-center">
            <button type="button" onClick={() => void loadList(nextCursor)} className={OUTLINE_BUTTON}>
              더 보기
            </button>
          </div>
        )}
      </div>

      <div className="min-w-0 space-y-4">
        {!detail ? (
          <p className={`${CARD} p-4 text-xs text-[var(--text-muted)]`}>
            목록에서 스킬을 선택하면 버전, 파일, 공유 링크가 표시됩니다.
          </p>
        ) : (
          <>
            <div className={`${CARD} p-4`}>
              <h2 className="break-all font-mono text-sm font-semibold">{detail.skill.name}</h2>
              <p className="mt-1 break-all text-xs text-[var(--text-muted)]">
                {detail.skill.id} · 소유자 {detail.skill.ownerName || "-"} (
                {detail.skill.ownerLoginId})
              </p>
              {detail.skill.ownerStatus !== "ACTIVE" && (
                <p className="mt-2 text-xs text-[var(--status-destructive)]">
                  소유자가 활성 상태가 아닙니다 ({detail.skill.ownerStatus}). 소유자를 변경하거나 버전을
                  차단하세요.
                </p>
              )}
              {live && (
                <div className="mt-3 flex flex-wrap items-center gap-2">
                  <input
                    type="text"
                    aria-label="새 소유자 아이디"
                    placeholder="새 소유자 아이디"
                    value={ownerInput}
                    onChange={(e) => setOwnerInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && !isImeComposing(e)) requestOwnerChange();
                    }}
                    className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-canvas)] px-2.5 py-1 text-xs"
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
                    className={`ml-auto ${DANGER_BUTTON}`}
                  >
                    스킬 삭제
                  </button>
                </div>
              )}
              {!live && (
                <p className="mt-2 text-xs text-[var(--text-muted)]">
                  {detail.skill.deletedAt}에 삭제된 스킬입니다. 파일 열람과 변경을 할 수 없습니다.
                </p>
              )}
            </div>

            {detail.versions.map((v) => (
              <article key={v.id} aria-label={`버전 ${v.id}`} className={`${CARD} p-4`}>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="break-all font-mono text-xs font-medium">{v.id}</h3>
                      <span className={v.status === "BLOCKED" ? DANGER_BADGE : BADGE}>
                        {v.status === "BLOCKED" ? "차단" : "배포 중"}
                      </span>
                    </div>
                    <p className="text-[11px] text-[var(--text-muted)]">{v.createdAt}</p>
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
                  <p className="mt-2 whitespace-pre-wrap text-xs text-[var(--status-destructive)]">
                    차단 사유: {v.blockReason}
                  </p>
                )}
                <p className="mt-2 whitespace-pre-wrap text-xs">{v.description}</p>
                {v.releaseNotes && (
                  <p className="mt-1 whitespace-pre-wrap text-xs text-[var(--text-muted)]">
                    {v.releaseNotes}
                  </p>
                )}

                {v.skills.map((bundled) => (
                  <div key={bundled.name} className="mt-3 border-t border-[var(--border-default)] pt-2">
                    <h4 className="font-mono text-xs font-medium">{bundled.name}</h4>
                    <p className="whitespace-pre-wrap text-[11px] text-[var(--text-muted)]">
                      {bundled.description}
                    </p>
                    <ul className="mt-1 divide-y divide-[var(--border-default)]">
                      {bundled.files.map((f) => (
                        <li key={f.path} className="flex items-center gap-2 py-1 text-xs">
                          <span className="min-w-0 flex-1 break-all font-mono">{f.path}</span>
                          {f.executable && <span className={DANGER_BADGE}>실행 파일</span>}
                          {f.classification === "binary" && <span className={BADGE}>바이너리</span>}
                          <span className="text-[11px] text-[var(--text-muted)]">{f.size} B</span>
                          {live && (
                            <button
                              type="button"
                              onClick={() => void openFile(v.id, bundled.name, f.path)}
                              aria-label={`${bundled.name}/${f.path} 열람`}
                              className="flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px] hover:bg-[var(--surface-subtle)]"
                            >
                              <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                              <span>열람</span>
                            </button>
                          )}
                        </li>
                      ))}
                    </ul>
                  </div>
                ))}

                {file?.versionId === v.id && (
                  <div className="mt-3 rounded-[var(--radius-md)] border border-[var(--border-default)]">
                    <div className="flex items-start justify-between gap-2 border-b border-[var(--border-default)] bg-[var(--surface-subtle)] px-3 py-2">
                      <div className="min-w-0">
                        <p className="break-all font-mono text-xs font-medium">
                          {file.data.skillName}/{file.data.path}
                        </p>
                        <p className="break-all text-[11px] text-[var(--text-muted)]">
                          sha256 {file.data.sha256} · 이 열람은 감사 로그에 기록되었습니다.
                        </p>
                      </div>
                      <button
                        type="button"
                        onClick={closeFile}
                        aria-label="파일 닫기"
                        className="rounded p-1 text-[var(--text-muted)]"
                      >
                        <X className="h-4 w-4" />
                      </button>
                    </div>
                    {typeof file.data.content === "string" ? (
                      <pre data-testid="skill-file-content" className="max-h-96 overflow-auto p-3 text-xs">
                        {file.data.content}
                      </pre>
                    ) : (
                      <p className="p-3 text-xs text-[var(--text-muted)]">
                        바이너리 파일은 내용을 표시하지 않습니다.
                      </p>
                    )}
                  </div>
                )}
              </article>
            ))}

            <div>
              <h3 className="mb-2 text-xs font-medium">이 스킬의 공유 링크</h3>
              <ShareTable
                shares={detail.shares}
                disabled={busy}
                onRevoke={(share) => choose({ kind: "revokeShare", skill: detail.skill, share })}
              />
            </div>
          </>
        )}
      </div>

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
