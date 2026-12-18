import { ApiClientError } from "./api-client";
import { getMessages, type ConsoleLanguage } from "./i18n";

/** A 409 means the row on screen is stale, so the caller reloads before the admin retries. */
export function isConflict(error: unknown): boolean {
  return error instanceof ApiClientError && error.status === 409;
}

const CONFLICT_MESSAGE =
  "다른 곳에서 먼저 변경되어 처리하지 않았습니다. 다시 불러온 내용을 확인해 주세요.";

const CONFLICT_MESSAGE_EN =
  "The item was modified elsewhere. Please review the reloaded state and try again.";

/** The request on screen is stale: somebody decided, withdrew or deleted it meanwhile. */
export function isStaleRequest(error: unknown): error is ApiClientError {
  return error instanceof ApiClientError && (error.status === 409 || error.status === 404);
}

function conflictMessage(lang: ConsoleLanguage = "ko"): string {
  return lang === "en" ? CONFLICT_MESSAGE_EN : CONFLICT_MESSAGE;
}

const KO_ERROR_BY_CODE: Record<string, string> = {
  invalid_credentials: "아이디 또는 비밀번호가 올바르지 않습니다.",
  account_inactive: "관리자 계정이 활성 상태가 아닙니다.",
  unauthorized: "관리자 인증이 필요하거나 세션이 만료되었습니다. 다시 로그인해 주세요.",
  session_revoked: "세션이 만료되었거나 종료되었습니다. 다시 로그인해 주세요.",
  forbidden: "이 작업을 수행할 관리자 권한이 없습니다.",
  csrf_invalid: "보안 토큰이 유효하지 않습니다. 페이지를 새로고침한 뒤 다시 시도해 주세요.",
  reauth_required: "이 작업을 수행하려면 관리자 비밀번호 재확인이 필요합니다.",
  version_conflict: CONFLICT_MESSAGE,
  invalid_status_transition: "현재 계정 또는 리소스 상태에서는 이 작업을 수행할 수 없습니다.",
  self_action_forbidden: "본인 계정에 대해서는 이 작업을 수행할 수 없습니다.",
  privilege_escalation_forbidden:
    "관리자 역할이나 대리 승인 권한이 있는 계정의 상태나 정보는 변경할 수 없습니다.",
  delegate_exists: "이미 지정된 대리자입니다. 기간을 바꾸려면 해제한 뒤 다시 지정하세요.",
  invalid_delegate_target: "활성화 상태인 사용자의 아이디만 대리자로 지정할 수 있습니다.",
  last_system_admin_protected: "마지막 시스템 관리자 권한은 제거·철회·삭제할 수 없습니다.",
  pending_review_exists: "대기 중인 신청이 있습니다. 먼저 승인하거나 반려해 주세요.",
  owner_not_active: "게시자가 활성 상태가 아니어서 승인할 수 없습니다. 반려하거나 소유자를 변경해 주세요.",
  invalid_transfer_target: "소유권을 이전할 수 없는 대상입니다. 활성 상태의 사용자만 지정할 수 있습니다.",
  too_many_attempts: "요청 횟수가 너무 많습니다. 잠시 후 다시 시도해 주세요.",
  terms_changed: "다른 관리자가 이 약관을 먼저 바꿨습니다. 목록을 새로 불러왔으니 바뀐 내용을 확인해 주세요.",
  terms_version_exists: "이미 있는 버전 이름입니다. 다른 이름을 입력해 주세요.",
  terms_not_editable: "배포한 약관은 수정할 수 없습니다. 새 약관을 추가해 주세요.",
  terms_not_publishable: "배포 전인 약관만 배포할 수 있습니다.",
  terms_published: "배포 중인 약관은 삭제할 수 없습니다. 다른 약관을 먼저 배포해 주세요.",
  group_name_taken: "이미 사용 중인 그룹 이름입니다. 다른 이름을 입력해 주세요.",
  group_request_exists: "이미 대기 중인 동일한 그룹 요청이 있습니다.",
  group_leader_protected:
    "그룹 리더로 지정된 계정은 철회하거나 삭제할 수 없습니다. 그룹 화면에서 후임 리더를 먼저 지정해 주세요.",
  leader_cannot_be_removed:
    "그룹 리더는 구성원에서 제외할 수 없습니다. 후임 리더를 먼저 지정해 주세요.",
  invalid_leader: "활성화 상태의 사용자만 그룹 리더로 지정할 수 있습니다.",
  invalid_member: "활성화 상태의 사용자만 그룹 구성원으로 추가할 수 있습니다.",
  invalid_group: "선택한 그룹을 찾을 수 없거나 삭제되었습니다.",
  not_group_member: "본인이 속한 그룹에만 배포할 수 있습니다.",
  group_id_required: "그룹 지정 스킬을 결재하려면 대상 그룹을 지정해야 합니다.",
  not_found: "요청한 대상을 찾을 수 없습니다.",
  mail_not_configured: "메일 연결이 저장되어 있지 않습니다. 먼저 연결을 저장해 주세요.",
  mail_unavailable: "이 서버에는 사용할 수 있는 메일 연결이 없습니다. 관리자에게 문의해 주세요.",
  email_not_registered: "이 계정에는 등록된 이메일 주소가 없습니다.",
  email_already_verified: "이미 인증된 이메일 주소입니다.",
  skill_disabled: "비활성화된 스킬에는 이 작업을 할 수 없습니다. 먼저 활성화해 주세요.",
  reactivation_request_closed: "이미 처리되었거나 취소된 활성화 요청입니다.",
  reactivation_request_pending: "이미 처리를 기다리는 활성화 요청이 있습니다.",
  device_reset_request_closed: "이미 처리되었거나 취소된 기기 초기화 요청입니다.",
  recovery_request_closed:
    "이미 처리된 찾기 요청이거나, 계정이 더 이상 요청을 받을 수 없는 상태입니다.",
  service_unavailable: "서버 저장소 또는 키 상태를 확인할 수 없습니다. 잠시 후 다시 시도해 주세요.",
  internal_error: "서버 내부 오류가 발생했습니다. 잠시 후 다시 시도해 주세요.",
  payload_too_large: "요청 데이터 크기가 허용 한도를 초과했습니다.",
};

const EN_ERROR_BY_CODE: Record<string, string> = {
  invalid_credentials: "Invalid login ID or password.",
  account_inactive: "Administrator account is not active.",
  unauthorized: "Administrator authentication is required or the session has expired.",
  session_revoked: "Session is invalid or revoked.",
  forbidden: "Insufficient administrator role for this action.",
  csrf_invalid: "Security token is invalid. Please refresh the page and retry.",
  reauth_required: "Recent password re-authentication is required for this action.",
  version_conflict: CONFLICT_MESSAGE_EN,
  invalid_status_transition: "This action is not allowed in the current state.",
  self_action_forbidden: "You cannot perform this action on your own account.",
  privilege_escalation_forbidden:
    "You cannot modify an account that holds an administrator role or a deputy appointment.",
  delegate_exists: "Already appointed. Release the deputy first to change the period.",
  invalid_delegate_target: "Only an active user can be appointed as a deputy.",
  last_system_admin_protected: "Cannot remove, revoke, or delete the last system administrator.",
  pending_review_exists: "A request is still pending. Approve or reject it first.",
  owner_not_active: "The publisher is not active, so this cannot be approved. Reject it or change the owner.",
  invalid_transfer_target: "Target user must be an active user to receive ownership.",
  too_many_attempts: "Too many attempts; please retry later.",
  terms_changed: "Another administrator changed these terms first. The list was reloaded; review the changes.",
  terms_version_exists: "Another set of terms already uses this version name.",
  terms_not_editable: "Published terms cannot be edited. Add new terms instead.",
  terms_not_publishable: "Only unpublished terms can be published.",
  terms_published: "The terms in force cannot be deleted. Publish other terms first.",
  group_name_taken: "A group with this name already exists. Enter a different name.",
  group_request_exists: "A matching pending group request already exists.",
  group_leader_protected:
    "An account leading a group cannot be revoked or deleted. Assign a successor leader in Groups first.",
  leader_cannot_be_removed:
    "The group leader cannot be removed from members. Assign a successor leader first.",
  invalid_leader: "Only an active user can be assigned as a group leader.",
  invalid_member: "Only an active user can be added as a group member.",
  invalid_group: "The selected group could not be found or has been deleted.",
  not_group_member: "You can only deploy to groups you belong to.",
  group_id_required: "A target group must be specified when deciding a group-scoped skill.",
  not_found: "Resource not found.",
  mail_not_configured: "The mail connection is not saved. Save the connection first.",
  mail_unavailable: "This server has no usable mail connection. Ask an administrator.",
  email_not_registered: "This account has no email address on file.",
  email_already_verified: "The email address is already verified.",
  skill_disabled: "The skill is inactive. Activate it first.",
  reactivation_request_closed: "The activation request was already decided or withdrawn.",
  recovery_request_closed:
    "The recovery request was already decided, or the account can no longer receive it.",
  reactivation_request_pending: "An activation request is already waiting for a decision.",
  service_unavailable: "Service temporarily unavailable; please retry later.",
  internal_error: "An internal server error occurred.",
  payload_too_large: "Request payload exceeds the maximum allowed size.",
};

const KO_FIELD_LABELS: Record<string, string> = {
  loginId: "아이디",
  password: "비밀번호",
  newPassword: "새 비밀번호",
  currentPassword: "현재 비밀번호",
  name: "이름",
  reason: "사유",
  ownerLoginId: "새 소유자 아이디",
  expiresAt: "종료일",
  department: "부서",
  email: "이메일",
  phone: "전화번호",
  maxPendingSignups: "최대 가입 대기 수",
  version: "버전",
  text: "약관 내용",
  cursor: "목록 커서",
  skill: "스킬 이름",
  path: "파일 경로",
  description: "설명",
  groupId: "그룹",
  leaderUserId: "그룹 리더",
  host: "메일 서버 주소",
  port: "포트",
  security: "암호화 방식",
  username: "계정",
  fromAddress: "보내는 주소",
  fromName: "보내는 이름",
  caPem: "사설 CA 인증서",
  to: "받는 주소",
};

function formatValidationError(
  error: ApiClientError,
  lang: ConsoleLanguage
): string {
  const details = error.body.details;
  const field =
    details && typeof details === "object" && "field" in details && typeof details.field === "string"
      ? details.field
      : null;

  if (lang === "en") {
    return error.body.message || "Please check the submitted input.";
  }

  const fieldKo = field ? (KO_FIELD_LABELS[field] ?? field) : null;
  const rawMsg = error.body.message.toLowerCase();
  if (rawMsg.includes("must not contain loginid")) {
    return "비밀번호에는 아이디를 포함할 수 없습니다.";
  }
  if (rawMsg.includes("too common")) {
    return "흔히 쓰이는 비밀번호는 쓸 수 없습니다.";
  }
  if (rawMsg.includes("between 10 and 128")) {
    return "비밀번호는 10자 이상 128자 이하로 입력해 주세요.";
  }
  if (rawMsg.includes("must differ from current")) {
    return "새 비밀번호는 현재 비밀번호와 달라야 합니다.";
  }
  if (rawMsg.includes("empty") || rawMsg.includes("required")) {
    return fieldKo ? `${fieldKo} 항목을 입력해 주세요.` : "필수 입력 항목이 비어 있습니다.";
  }
  if (rawMsg.includes("too long") || rawMsg.includes("max")) {
    return fieldKo
      ? `${fieldKo} 길이가 허용 범위를 초과했습니다.`
      : "입력 길이가 허용 범위를 초과했습니다.";
  }
  if (rawMsg.includes("too short") || rawMsg.includes("min")) {
    return fieldKo
      ? `${fieldKo} 길이가 최소 요구 길이보다 짧습니다.`
      : "입력 길이가 최소 요구 길이보다 짧습니다.";
  }
  if (fieldKo) {
    return `${fieldKo} 입력값이 올바르지 않습니다.`;
  }
  return "입력값이 올바르지 않습니다. 내용을 확인한 뒤 다시 시도해 주세요.";
}

/** A failure as the banner shows it: a title and one to three lines of detail. */
export interface Failure {
  title: string;
  details: string[];
}

const MAX_DETAIL_LINES = 3;

/** What to do next, for the reasons above that do not already say it. */
const KO_ACTION_BY_CODE: Record<string, string> = {
  account_inactive: "시스템 관리자에게 계정 상태를 확인해 주세요.",
  forbidden: "필요한 권한이 있는지 시스템 관리자에게 확인해 주세요.",
  reauth_required: "비밀번호를 다시 입력해 시도해 주세요.",
  invalid_status_transition: "새로고침해 현재 상태를 확인해 주세요.",
  self_action_forbidden: "다른 관리자에게 요청해 주세요.",
  privilege_escalation_forbidden: "시스템 관리자에게 요청해 주세요.",
  invalid_delegate_target: "대상의 상태를 확인한 뒤 다시 지정해 주세요.",
  last_system_admin_protected: "다른 시스템 관리자를 먼저 지정해 주세요.",
  group_leader_protected: "그룹 화면에서 후임 리더를 지정하거나 그룹을 먼저 삭제해 주세요.",
  leader_cannot_be_removed: "후임 리더를 먼저 지정해 주세요.",
  not_found: "새로고침해 현재 목록을 확인해 주세요.",
  payload_too_large: "요청 크기를 줄여 다시 시도해 주세요.",
  validation_error: "입력값을 확인한 뒤 다시 시도해 주세요.",
};

const EN_ACTION_BY_CODE: Record<string, string> = {
  account_inactive: "Ask a system administrator to check the account.",
  forbidden: "Ask a system administrator whether you have the required role.",
  reauth_required: "Enter your password again and retry.",
  invalid_status_transition: "Refresh and check the current state.",
  self_action_forbidden: "Ask another administrator to do it.",
  privilege_escalation_forbidden: "Ask a system administrator to do it.",
  invalid_delegate_target: "Check the user's status, then appoint again.",
  last_system_admin_protected: "Appoint another system administrator first.",
  group_leader_protected: "Assign a successor leader or delete the group first.",
  leader_cannot_be_removed: "Assign a successor leader first.",
  not_found: "Refresh and check the current list.",
  payload_too_large: "Make the request smaller and retry.",
  validation_error: "Check the input and retry.",
};

const KO_FAILURE_WORDS = {
  actions: KO_ACTION_BY_CODE,
  noAnswer: [
    "서버의 응답을 확인하지 못했습니다.",
    "네트워크 연결을 확인하고 새로고침해 현재 상태를 확인해 주세요.",
  ],
  refused: "서버가 요청을 처리하지 않았습니다.",
  retry: "잠시 후 다시 시도해 주세요.",
};

const EN_FAILURE_WORDS: typeof KO_FAILURE_WORDS = {
  actions: EN_ACTION_BY_CODE,
  noAnswer: [
    "No answer from the server could be confirmed.",
    "Check the network, then refresh to see the current state.",
  ],
  refused: "The server did not process the request.",
  retry: "Please retry later.",
};

const sentences = (text: string) => text.split(/(?<=\.)\s+/).filter(Boolean);

/** A failure the console explains in its own words, one sentence to a line. */
export function explainFailure(title: string, explanation: string): Failure {
  return { title, details: sentences(explanation).slice(0, MAX_DETAIL_LINES) };
}

/** A failed request: why it failed, what to do about it, and anything else worth knowing. */
export function describeFailure(
  error: unknown,
  title: string,
  lang: ConsoleLanguage = "ko",
  note?: string
): Failure {
  const words = lang === "en" ? EN_FAILURE_WORDS : KO_FAILURE_WORDS;
  let lines: string[];
  if (error instanceof ApiClientError) {
    const fallback = error.status === 409 ? conflictMessage(lang) : "";
    const [reason = words.refused, ...rest] = sentences(errorMessage(error, fallback, lang));
    lines = [reason, rest.join(" ") || words.actions[error.body.code] || words.retry];
  } else {
    // Without an answer the change may or may not have happened, so the advice is to look.
    lines = [...words.noAnswer];
  }
  if (note) lines.push(note);
  return { title, details: lines.slice(0, MAX_DETAIL_LINES) };
}

/** The wait as people read it: whole minutes from a minute on, otherwise seconds. */
function waitText(seconds: number, lang: ConsoleLanguage): string {
  if (seconds >= 60) {
    const minutes = Math.ceil(seconds / 60);
    return lang === "en" ? `${minutes} minute${minutes === 1 ? "" : "s"}` : `${minutes}분`;
  }
  return lang === "en" ? `${seconds} seconds` : `${seconds}초`;
}

/** `{failedAttempts, maxAttempts}` of a refusal from a current-password check, if it has them. */
function attemptCount(error: ApiClientError): { n: number; max: number } | null {
  const details = error.body.details;
  if (!details || typeof details !== "object") return null;
  const d = details as Record<string, unknown>;
  return typeof d.failedAttempts === "number" && typeof d.maxAttempts === "number"
    ? { n: d.failedAttempts, max: d.maxAttempts }
    : null;
}

/**
 * What a form that asks for the current password says under its fields when the server refuses
 * the password (ADR-0033): a wrong one with which wrong answer in a row it was (`2/5`), or the
 * lock after the last one, with the time left and that the sign-in stays. `null` for any other
 * error, which goes to the failure notice at the top as before.
 */
export function passwordCheckMessage(
  error: unknown,
  lang: ConsoleLanguage = "ko"
): string | null {
  if (!(error instanceof ApiClientError)) return null;
  const count = attemptCount(error);
  const tally = count ? ` (${count.n}/${count.max})` : "";
  if (error.body.code === "invalid_credentials") {
    return getMessages(lang).settings.passwordCurrentWrong + tally;
  }
  if (error.body.code !== "too_many_attempts") return null;
  const wait = lockWait(error);
  return lang === "en"
    ? `The current password was wrong too many times${tally}.${
        wait === null ? "" : ` Try again in ${waitText(wait, lang)}.`
      } You stay signed in and can use the rest of the console.`
    : `현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다${tally}.${
        wait === null ? "" : ` ${waitText(wait, lang)} 뒤에 다시 시도해 주세요.`
      } 로그인은 유지되며 다른 화면은 그대로 쓸 수 있습니다.`;
}

/** Seconds left of the lock a `429 too_many_attempts` reports; `null` for any other error. */
export function passwordLockSeconds(error: unknown): number | null {
  return error instanceof ApiClientError && error.body.code === "too_many_attempts"
    ? lockWait(error)
    : null;
}

/** Why the buttons that ask for the current password are off, with the time left. */
export function passwordLockHint(seconds: number, lang: ConsoleLanguage = "ko"): string {
  return lang === "en"
    ? `The current password was wrong too many times. Try again in ${waitText(seconds, lang)}.`
    : `현재 비밀번호를 여러 번 잘못 입력해 잠겼습니다. ${waitText(seconds, lang)} 뒤에 다시 시도할 수 있습니다.`;
}

function lockWait(error: ApiClientError): number | null {
  const details = error.body.details;
  return details &&
    typeof details === "object" &&
    "retryAfterSeconds" in details &&
    typeof details.retryAfterSeconds === "number"
    ? details.retryAfterSeconds
    : null;
}

export function errorMessage(
  error: unknown,
  fallback: string,
  lang: ConsoleLanguage = "ko"
): string {
  if (!(error instanceof ApiClientError)) {
    return fallback;
  }

  const { code, message, details } = error.body;
  if (code === "validation_error") {
    return formatValidationError(error, lang);
  }
  if (code === "too_many_attempts") {
    const retrySecs =
      details &&
      typeof details === "object" &&
      "retryAfterSeconds" in details &&
      typeof details.retryAfterSeconds === "number"
        ? details.retryAfterSeconds
        : null;
    if (retrySecs !== null) {
      return lang === "en"
        ? `Too many attempts. Please retry in ${waitText(retrySecs, lang)}.`
        : `요청 횟수가 너무 많습니다. ${waitText(retrySecs, lang)} 후 다시 시도해 주세요.`;
    }
  }
  if (code === "http_error") {
    return lang === "en"
      ? `Server returned HTTP ${error.status}.`
      : `서버 요청 처리에 실패했습니다 (HTTP ${error.status}).`;
  }

  const localized = (lang === "en" ? EN_ERROR_BY_CODE : KO_ERROR_BY_CODE)[code];
  if (localized) {
    return localized;
  }

  if (lang === "en") {
    return message || fallback;
  }
  // In Korean mode, avoid displaying unlocalized raw English error messages when fallback is Korean.
  return /[가-힣]/.test(message) ? message : fallback;
}
