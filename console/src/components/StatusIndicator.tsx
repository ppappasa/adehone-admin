import {
  Ban,
  CheckCircle2,
  Clock,
  Download,
  KeyRound,
  Lock,
  OctagonAlert,
  RotateCcw,
  Terminal,
  Trash2,
  Undo2,
} from "lucide-react";
import type {
  ApiApprovalAction,
  ApiApprovalTargetType,
  ApiSkillShareState,
  ApiSkillVersionStatus,
  ApiUserStatus,
} from "../lib/api-client";
import {
  approvalActionLabel,
  shareStateLabel,
  skillVersionStatusLabel,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";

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

export function userStatusMeta(
  status: ApiUserStatus | string,
  locked?: boolean,
  lang: ConsoleLanguage = "ko"
) {
  const label = userStatusLabel(status, locked, lang);
  if (locked) {
    return { label, toneClass: "text-[var(--status-danger)]" };
  }
  switch (status) {
    case "ACTIVE":
      return { label, toneClass: "text-[var(--status-ok)]" };
    case "PENDING":
      return { label, toneClass: "text-[var(--status-warn)]" };
    case "REVOKED":
    case "REJECTED":
      return { label, toneClass: "text-[var(--status-danger)]" };
    default:
      return { label, toneClass: "text-[var(--text-muted)]" };
  }
}

export function UserStatusInline({
  status,
  locked,
  lang = "ko",
}: {
  status: ApiUserStatus | string;
  locked?: boolean;
  lang?: ConsoleLanguage;
}) {
  const meta = userStatusMeta(status, locked, lang);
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

export function ShareStateInline({
  state,
  lang = "ko",
}: {
  state: ApiSkillShareState;
  lang?: ConsoleLanguage;
}) {
  const label = shareStateLabel(state, lang);
  switch (state) {
    case "ACTIVE":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-ok)]">
          <CheckCircle2 className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>{label}</span>
        </span>
      );
    case "EXPIRED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-warn)]">
          <Clock className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>{label}</span>
        </span>
      );
    case "REVOKED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--status-danger)]">
          <Ban className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>{label}</span>
        </span>
      );
    case "SKILL_DELETED":
      return (
        <span className="inline-flex items-center gap-1.5 font-medium text-[var(--text-muted)]">
          <OctagonAlert className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
          <span>{label}</span>
        </span>
      );
  }
}

export function AuditActionIcon({ action }: { action: string }) {
  const normalized = action.toLowerCase();
  if (normalized.includes("download")) {
    return (
      <Download
        className={`${ICON_CLASS} text-[var(--status-info)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
  if (normalized.includes("key") || normalized.includes("password")) {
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

const OK_TONE = { tone: "text-[var(--status-ok)]", dot: "bg-[var(--status-ok)]" };
const WARN_TONE = { tone: "text-[var(--status-warn)]", dot: "bg-[var(--status-warn)]" };
const DANGER_TONE = { tone: "text-[var(--status-danger)]", dot: "bg-[var(--status-danger)]" };
const MUTED_TONE = { tone: "text-[var(--text-muted)]", dot: "bg-[var(--text-muted)]" };

const APPROVAL_ACTION_STYLE: Record<
  ApiApprovalAction,
  { Icon: typeof Ban; tone: string; dot: string }
> = {
  REQUESTED: { Icon: Clock, ...WARN_TONE },
  RESUBMITTED: { Icon: Clock, ...WARN_TONE },
  APPROVED: { Icon: CheckCircle2, ...OK_TONE },
  REINSTATED: { Icon: RotateCcw, ...OK_TONE },
  REJECTED: { Icon: Ban, ...DANGER_TONE },
  REVOKED: { Icon: Ban, ...DANGER_TONE },
  DELETED: { Icon: Trash2, ...MUTED_TONE },
  BLOCKED: { Icon: OctagonAlert, ...DANGER_TONE },
  UNBLOCKED: { Icon: RotateCcw, ...OK_TONE },
  WITHDRAWN: { Icon: Undo2, ...MUTED_TONE },
  OWNER_DELETED: { Icon: Trash2, ...MUTED_TONE },
  AUTO_REJECTED: { Icon: Ban, ...DANGER_TONE },
  DELETE_REQUESTED: { Icon: Clock, ...WARN_TONE },
  DELETE_REQUEST_REJECTED: { Icon: Ban, ...DANGER_TONE },
  DELETE_REQUEST_WITHDRAWN: { Icon: Undo2, ...MUTED_TONE },
  SKILL_ACCESS_REVOKED: { Icon: OctagonAlert, ...DANGER_TONE },
  SKILL_ACCESS_GRANTED: { Icon: RotateCcw, ...OK_TONE },
};

const SKILL_VERSION_STYLE: Record<ApiSkillVersionStatus, { Icon: typeof Ban; tone: string }> = {
  PENDING: { Icon: Clock, tone: WARN_TONE.tone },
  ACTIVE: { Icon: CheckCircle2, tone: OK_TONE.tone },
  REJECTED: { Icon: Ban, tone: DANGER_TONE.tone },
  WITHDRAWN: { Icon: Undo2, tone: MUTED_TONE.tone },
  BLOCKED: { Icon: OctagonAlert, tone: DANGER_TONE.tone },
};

export function SkillVersionStatusInline({
  status,
  lang = "ko",
}: {
  status: ApiSkillVersionStatus;
  lang?: ConsoleLanguage;
}) {
  const { Icon, tone } = SKILL_VERSION_STYLE[status];
  return (
    <span className={`inline-flex items-center gap-1.5 whitespace-nowrap font-medium ${tone}`}>
      <Icon className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
      <span>{skillVersionStatusLabel(status, lang)}</span>
    </span>
  );
}

/** Text and fill classes of a decision, for views that mark it without the inline icon. */
export function approvalActionTone(action: ApiApprovalAction) {
  const { tone, dot } = APPROVAL_ACTION_STYLE[action];
  return { tone, dot };
}

export function ApprovalActionInline({
  action,
  targetType,
  lang = "ko",
}: {
  action: ApiApprovalAction;
  targetType?: ApiApprovalTargetType;
  lang?: ConsoleLanguage;
}) {
  const { Icon, tone } = APPROVAL_ACTION_STYLE[action];
  return (
    <span
      className={`inline-flex items-center gap-1.5 whitespace-nowrap align-middle font-medium ${tone}`}
    >
      <Icon className={ICON_CLASS} strokeWidth={2.1} aria-hidden="true" />
      <span>{approvalActionLabel(action, lang, targetType)}</span>
    </span>
  );
}
