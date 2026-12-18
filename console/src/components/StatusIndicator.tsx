import {
  Ban,
  CheckCircle2,
  Clock,
  Download,
  KeyRound,
  Lock,
  OctagonAlert,
  RotateCcw,
  Smartphone,
  Terminal,
  Trash2,
  Undo2,
} from "lucide-react";
import type {
  ApiApprovalAction,
  ApiApprovalTargetType,
  ApiSkillVersionStatus,
  ApiUserStatus,
} from "../lib/api-client";
import {
  approvalActionLabel,
  skillVersionStatusLabel,
  userStatusLabel,
  type ConsoleLanguage,
} from "../lib/i18n";
import { CHIP_BY_TONE, type ChipTone } from "./chips";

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

function userStatusTone(status: ApiUserStatus | string, locked?: boolean): ChipTone {
  if (locked) return "danger";
  switch (status) {
    case "ACTIVE":
      return "ok";
    case "PENDING":
      return "warn";
    case "REVOKED":
    case "REJECTED":
      return "danger";
    default:
      return "neutral";
  }
}

export function UserStatusInline({
  status,
  locked,
  lang = "ko",
  pill = false,
}: {
  status: ApiUserStatus | string;
  locked?: boolean;
  lang?: ConsoleLanguage;
  /** Draw the status as a pill (detail panel headers) instead of coloured text. */
  pill?: boolean;
}) {
  const meta = userStatusMeta(status, locked, lang);
  if (pill) {
    return (
      <span className={CHIP_BY_TONE[userStatusTone(status, locked)]}>
        <span className="[&>svg]:h-3 [&>svg]:w-3 flex">
          <UserStatusIcon status={status} locked={locked} />
        </span>
        <span>{meta.label}</span>
      </span>
    );
  }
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
  if (status === "DISABLED") {
    return (
      <Ban
        className={`${ICON_CLASS} text-[var(--status-warn)]`}
        strokeWidth={2.1}
        aria-hidden="true"
      />
    );
  }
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
  CREATED: { Icon: CheckCircle2, ...OK_TONE },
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
  DISABLED: { Icon: Ban, ...DANGER_TONE },
  ENABLED: { Icon: RotateCcw, ...OK_TONE },
  AUTO_DEACTIVATED: { Icon: Ban, ...DANGER_TONE },
  REACTIVATION_REQUESTED: { Icon: Clock, ...WARN_TONE },
  REACTIVATION_REJECTED: { Icon: Ban, ...DANGER_TONE },
  DEVICE_RESET_REQUESTED: { Icon: Clock, ...WARN_TONE },
  DEVICE_RESET_APPROVED: { Icon: RotateCcw, ...OK_TONE },
  DEVICE_RESET_REJECTED: { Icon: Ban, ...DANGER_TONE },
  DEVICE_REGISTERED: { Icon: Smartphone, ...OK_TONE },
  DEVICE_RELEASED: { Icon: Smartphone, ...MUTED_TONE },
  DEVICE_RESET_DIRECT: { Icon: RotateCcw, ...OK_TONE },
  DEVICE_RESET_WITHDRAWN: { Icon: Undo2, ...MUTED_TONE },
  PASSWORD_RECOVERY_REQUESTED: { Icon: Clock, ...WARN_TONE },
  PASSWORD_RECOVERY_APPROVED: { Icon: RotateCcw, ...OK_TONE },
  PASSWORD_RECOVERY_REJECTED: { Icon: Ban, ...DANGER_TONE },
  LOGIN_ID_RECOVERY_REQUESTED: { Icon: Clock, ...WARN_TONE },
  LOGIN_ID_RECOVERY_APPROVED: { Icon: RotateCcw, ...OK_TONE },
  LOGIN_ID_RECOVERY_REJECTED: { Icon: Ban, ...DANGER_TONE },
};

const SKILL_VERSION_STYLE: Record<ApiSkillVersionStatus, { Icon: typeof Ban; tone: string }> = {
  PENDING: { Icon: Clock, tone: WARN_TONE.tone },
  ACTIVE: { Icon: CheckCircle2, tone: OK_TONE.tone },
  REJECTED: { Icon: Ban, tone: DANGER_TONE.tone },
  WITHDRAWN: { Icon: Undo2, tone: MUTED_TONE.tone },
  BLOCKED: { Icon: OctagonAlert, tone: DANGER_TONE.tone },
};

const SKILL_VERSION_PILL_TONE: Record<ApiSkillVersionStatus, ChipTone> = {
  PENDING: "warn",
  ACTIVE: "ok",
  REJECTED: "danger",
  WITHDRAWN: "neutral",
  BLOCKED: "danger",
};

export function SkillVersionStatusInline({
  status,
  lang = "ko",
  pill = false,
}: {
  status: ApiSkillVersionStatus;
  lang?: ConsoleLanguage;
  /** Draw the status as a pill (detail panel headers) instead of coloured text. */
  pill?: boolean;
}) {
  const { Icon, tone } = SKILL_VERSION_STYLE[status];
  if (pill) {
    return (
      <span className={CHIP_BY_TONE[SKILL_VERSION_PILL_TONE[status]]}>
        <Icon className="h-3 w-3 shrink-0" strokeWidth={2.1} aria-hidden="true" />
        <span>{skillVersionStatusLabel(status, lang)}</span>
      </span>
    );
  }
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

/**
 * Whether a decision is a negative one (a rejection, revocation or block). The flow timeline
 * colors only these; every other step keeps the plain text color.
 */
export function approvalActionNegative(action: ApiApprovalAction): boolean {
  return APPROVAL_ACTION_STYLE[action].tone === DANGER_TONE.tone;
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
