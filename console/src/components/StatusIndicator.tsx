import {
  Ban,
  CheckCircle2,
  Clock,
  KeyRound,
  Lock,
  OctagonAlert,
  Terminal,
} from "lucide-react";
import type { ApiSkillShareState, ApiUserStatus } from "../lib/api-client";

const ICON_CLASS = "h-3.5 w-3.5 shrink-0";

export function UserStatusIcon({
  status,
  locked,
}: {
  status: ApiUserStatus | string;
  locked?: boolean;
}) {
  if (locked) {
    return (
      <Lock
        className={`${ICON_CLASS} text-[var(--status-danger)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  switch (status) {
    case "ACTIVE":
      return (
        <CheckCircle2
          className={`${ICON_CLASS} text-[var(--status-ok)]`}
          strokeWidth={2.1}
          aria-hidden="true"
        />
      );
    case "PENDING":
      return (
        <Clock
          className={`${ICON_CLASS} text-[var(--status-warn)]`}
          strokeWidth={2.1}
          aria-hidden="true"
        />
      );
    case "REVOKED":
    case "REJECTED":
      return (
        <Ban
          className={`${ICON_CLASS} text-[var(--status-danger)]`}
          strokeWidth={2.1}
          aria-hidden="true"
        />
      );
    default:
      return (
        <Ban
          className={`${ICON_CLASS} text-[var(--text-muted)]`}
          strokeWidth={2.1}
          aria-hidden="true"
        />
      );
  }
}

export function userStatusMeta(status: ApiUserStatus | string, locked?: boolean) {
  if (locked) {
    return { label: "일시 잠금", toneClass: "text-[var(--status-danger)]" };
  }
  switch (status) {
    case "ACTIVE":
      return { label: "사용 승인", toneClass: "text-[var(--status-ok)]" };
    case "PENDING":
      return { label: "승인 대기", toneClass: "text-[var(--status-warn)]" };
    case "REVOKED":
      return { label: "승인 철회", toneClass: "text-[var(--status-danger)]" };
    case "REJECTED":
      return { label: "반려됨", toneClass: "text-[var(--status-danger)]" };
    default:
      return { label: status, toneClass: "text-[var(--text-muted)]" };
  }
}

export function UserStatusInline({
  status,
  locked,
}: {
  status: ApiUserStatus | string;
  locked?: boolean;
}) {
  const meta = userStatusMeta(status, locked);
  return (
    <span className={`inline-flex items-center gap-1.5 font-medium ${meta.toneClass}`}>
      <UserStatusIcon status={status} locked={locked} />
      <span>{meta.label}</span>
    </span>
  );
}

export function SkillBundleIcon({
  status,
  blockedVersionCount,
}: {
  status: string;
  blockedVersionCount: number;
}) {
  if (status === "DELETED") {
    return (
      <Ban
        className={`${ICON_CLASS} text-[var(--text-muted)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (blockedVersionCount > 0) {
    return (
      <OctagonAlert
        className={`${ICON_CLASS} text-[var(--status-danger)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  return (
    <Lock
      className={`${ICON_CLASS} text-[var(--status-info)]`}
      strokeWidth={2.1}
      aria-hidden="true"
    />
  );
}

export function ShareStateInline({ state }: { state: ApiSkillShareState }) {
  switch (state) {
    case "ACTIVE":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-ok)]">
          <CheckCircle2 className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>사용 가능</span>
        </span>
      );
    case "EXPIRED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-warn)]">
          <Clock className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>만료</span>
        </span>
      );
    case "REVOKED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-danger)]">
          <Ban className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>폐기됨</span>
        </span>
      );
    case "SKILL_DELETED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--text-muted)]">
          <OctagonAlert className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>스킬 삭제됨</span>
        </span>
      );
  }
}

export function AuditActionIcon({ action }: { action: string }) {
  const normalized = action.toLowerCase();
  if (normalized.includes("key") || normalized.includes("lease") || normalized.includes("password")) {
    return (
      <KeyRound
        className={`${ICON_CLASS} text-[var(--status-info)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (normalized.includes("block")) {
    return (
      <OctagonAlert
        className={`${ICON_CLASS} text-[var(--status-danger)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (
    normalized.includes("revoke") ||
    normalized.includes("reject") ||
    normalized.includes("delete")
  ) {
    return (
      <Ban
        className={`${ICON_CLASS} text-[var(--status-danger)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (normalized.includes("file") || normalized.includes("script") || normalized.includes("view")) {
    return (
      <Terminal
        className={`${ICON_CLASS} text-[var(--status-warn)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (
    normalized.includes("approve") ||
    normalized.includes("reinstate") ||
    normalized.includes("login")
  ) {
    return (
      <CheckCircle2
        className={`${ICON_CLASS} text-[var(--status-ok)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  return (
    <Clock
      className={`${ICON_CLASS} text-[var(--text-muted)]`}
      strokeWidth={2.1}
      aria-hidden="true"
    />
  );
}
