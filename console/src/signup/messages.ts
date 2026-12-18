export type SignupLanguage = "ko" | "en";

export const SIGNUP_FIELDS = [
  "loginId",
  "password",
  "passwordConfirm",
  "currentPassword",
  "newPassword",
  "name",
  "department",
  "groupId",
  "email",
  "phone",
  "purpose",
] as const;
export type SignupField = (typeof SIGNUP_FIELDS)[number];

/** Why a typed value is refused before sending, or by the server. */
export type FieldProblem =
  | "required"
  | "loginId"
  | "passwordLength"
  | "passwordHasLoginId"
  | "passwordMismatch"
  | "tooLong"
  | "purposeLength"
  | "server";

interface Messages {
  title: string;
  subtitle: string;
  language: string;
  titleResubmit: string;
  rejectedBefore: string;
  newHere: string;
  toResubmit: string;
  toNew: string;
  idTakenHint: string;
  resubmitIntro: string;
  loginId: string;
  loginIdHint: string;
  password: string;
  passwordHint: string;
  passwordConfirm: string;
  currentPassword: string;
  newPassword: string;
  newPasswordHint: string;
  name: string;
  department: string;
  departmentHint: string;
  group: string;
  groupHint: string;
  groupUnassigned: string;
  email: string;
  phone: string;
  phoneHint: string;
  purpose: string;
  purposeHint: string;
  termsHeading: (version: string) => string;
  termsAgree: string;
  submit: string;
  resubmit: string;
  submitting: string;
  loading: string;
  loadFailed: string;
  retry: string;
  closedTitle: string;
  closedBody: string;
  doneTitle: string;
  doneBody: string;
  doneResubmitBody: string;
  showPassword: string;
  hidePassword: string;
  problems: Record<FieldProblem, (limit?: number) => string>;
  serverFieldProblem: Record<string, string>;
  errors: Record<string, string>;
  fallbackError: string;
  retryAfter: (seconds: number) => string;
}

const ko: Messages = {
  title: "Synapse Lab 가입 신청",
  subtitle: "신청하면 관리자가 확인한 뒤 승인합니다.",
  language: "언어",
  titleResubmit: "Synapse Lab 다시 신청",
  rejectedBefore: "신청했다가 반려된 적이 있나요?",
  newHere: "처음 가입하나요?",
  toResubmit: "다시 신청하기",
  toNew: "가입하기",
  idTakenHint: "이전에 신청했다가 반려된 아이디라면",
  resubmitIntro:
    "반려된 신청을 고쳐서 다시 냅니다. 본인 확인을 위해 아이디와 현재 비밀번호를 입력하세요. 바꾸지 않을 항목도 다시 입력해야 합니다.",
  loginId: "아이디",
  loginIdHint: "영문 소문자로 시작하고, 소문자·숫자·점(.)·밑줄(_)·하이픈(-)으로 4~32자. 한번 정하면 바꿀 수 없습니다.",
  password: "비밀번호",
  passwordHint: "10~128자. 아이디를 포함하거나 흔한 비밀번호는 쓸 수 없습니다.",
  passwordConfirm: "비밀번호 확인",
  currentPassword: "현재 비밀번호",
  newPassword: "새 비밀번호 (선택)",
  newPasswordHint: "비워 두면 현재 비밀번호를 그대로 씁니다.",
  name: "이름",
  department: "부서 (선택)",
  departmentHint: "직접 적습니다. 비워 둘 수 있습니다.",
  group: "소속 그룹 (선택)",
  groupHint: "가입 후 소속될 그룹을 고릅니다. 그룹 리더가 지정된 경우 해당 리더가 결재합니다.",
  groupUnassigned: "미지정",
  email: "이메일 (선택)",
  phone: "전화번호 (선택)",
  phoneHint: "국내·국제 형식 모두 가능합니다. 예: 010-1234-5678, +82 10-1234-5678",
  purpose: "사용 목적",
  purposeHint: "10~500자로 적어 주세요.",
  termsHeading: (version) => `개인정보·이용 약관 (${version})`,
  termsAgree: "위 약관을 읽었으며 동의합니다.",
  submit: "가입 신청",
  resubmit: "다시 신청",
  submitting: "보내는 중",
  loading: "불러오는 중",
  loadFailed: "가입 안내를 불러오지 못했습니다. 잠시 뒤 다시 시도하세요.",
  retry: "다시 불러오기",
  closedTitle: "지금은 가입을 받지 않습니다",
  closedBody: "관리자가 신청 접수를 멈춘 상태입니다. 관리자에게 문의하세요.",
  doneTitle: "신청이 접수되었습니다",
  doneBody:
    "관리자가 승인하면 Synapse Lab에서 이 아이디와 비밀번호로 로그인할 수 있습니다. 승인 결과를 따로 알려 드리지 않으니, 로그인해 보며 확인하세요.",
  doneResubmitBody:
    "다시 신청했습니다. 관리자가 승인하면 Synapse Lab에서 로그인할 수 있습니다. 로그인해 보며 결과를 확인하세요.",
  showPassword: "비밀번호 보기",
  hidePassword: "비밀번호 숨기기",
  problems: {
    required: () => "필수 항목입니다.",
    loginId: () => "영문 소문자로 시작하고 소문자·숫자·점(.)·밑줄(_)·하이픈(-)으로 4~32자여야 합니다.",
    passwordLength: () => "10~128자여야 합니다.",
    passwordHasLoginId: () => "아이디를 포함할 수 없습니다.",
    passwordMismatch: () => "비밀번호가 서로 다릅니다.",
    tooLong: (limit) => `${limit}자 이하로 적어 주세요.`,
    purposeLength: () => "10~500자로 적어 주세요.",
    server: () => "값을 확인해 주세요.",
  },
  serverFieldProblem: {
    loginId: "아이디 형식이 맞지 않습니다.",
    password: "사용할 수 없는 비밀번호입니다. 길이, 아이디 포함 여부, 흔한 비밀번호인지 확인하세요.",
    name: "이름을 확인해 주세요.",
    department: "부서를 확인해 주세요.",
    groupId: "선택한 그룹을 다시 확인해 주세요.",
    email: "이메일 형식이 맞지 않습니다.",
    phone: "전화번호 형식이 맞지 않습니다. 숫자 7~15자리여야 합니다.",
    purpose: "사용 목적은 10~500자로 적어 주세요.",
  },
  errors: {
    login_id_unavailable: "사용할 수 없는 아이디입니다. 다른 아이디를 입력하세요.",
    signup_disabled: "관리자가 가입 접수를 멈췄습니다.",
    terms_version_mismatch:
      "그 사이 약관이 바뀌었습니다. 새 약관을 확인하고 다시 동의해 주세요.",
    invalid_credentials: "아이디 또는 비밀번호가 맞지 않습니다.",
    invalid_status_transition:
      "반려된 신청이 아닙니다. Synapse Lab에서 로그인해 신청 상태를 확인하세요.",
    idempotency_conflict: "신청을 처리하지 못했습니다. 다시 눌러 주세요.",
    invalid_group: "선택한 그룹이 삭제되었거나 유효하지 않습니다. 그룹 목록을 다시 확인해 주세요.",
    too_many_attempts: "시도가 너무 많습니다. 잠시 뒤 다시 시도하세요.",
  },
  fallbackError: "신청을 보내지 못했습니다. 잠시 뒤 다시 시도하세요.",
  retryAfter: (seconds) => `${Math.max(1, Math.ceil(seconds / 60))}분 뒤 다시 시도하세요.`,
};

const en: Messages = {
  title: "Synapse Lab signup",
  subtitle: "An administrator reviews your request and approves it.",
  language: "Language",
  titleResubmit: "Synapse Lab resubmission",
  rejectedBefore: "Was your request rejected before?",
  newHere: "New here?",
  toResubmit: "Resubmit it",
  toNew: "Sign up",
  idTakenHint: "If it belongs to a request that was rejected:",
  resubmitIntro:
    "Correct a rejected request and send it again. Enter your ID and current password so we know it is you. Re-enter the items you do not change as well.",
  loginId: "ID",
  loginIdHint:
    "Starts with a lowercase letter; 4–32 of lowercase letters, digits, . _ -. It cannot be changed later.",
  password: "Password",
  passwordHint: "10–128 characters. It must not contain your ID or be a common password.",
  passwordConfirm: "Confirm password",
  currentPassword: "Current password",
  newPassword: "New password (optional)",
  newPasswordHint: "Leave empty to keep the current password.",
  name: "Name",
  department: "Department (optional)",
  departmentHint: "Write it yourself. You can leave it empty.",
  group: "Group (optional)",
  groupHint: "Choose a group to join. If it has a leader, that leader reviews your request.",
  groupUnassigned: "Unassigned",
  email: "Email (optional)",
  phone: "Phone number (optional)",
  phoneHint: "Domestic or international. For example 010-1234-5678 or +82 10-1234-5678",
  purpose: "Purpose of use",
  purposeHint: "Write 10 to 500 characters.",
  termsHeading: (version) => `Privacy and usage terms (${version})`,
  termsAgree: "I have read the terms above and agree.",
  submit: "Request signup",
  resubmit: "Resubmit",
  submitting: "Sending",
  loading: "Loading",
  loadFailed: "Could not load the signup information. Try again in a moment.",
  retry: "Load again",
  closedTitle: "Signups are closed right now",
  closedBody: "An administrator has paused new requests. Contact an administrator.",
  doneTitle: "Your request was received",
  doneBody:
    "Once an administrator approves it, you can sign in to Synapse Lab with this ID and password. No notice is sent, so try signing in to see the result.",
  doneResubmitBody:
    "Your request was sent again. Once an administrator approves it, you can sign in to Synapse Lab. Try signing in to see the result.",
  showPassword: "Show password",
  hidePassword: "Hide password",
  problems: {
    required: () => "This is required.",
    loginId: () =>
      "Start with a lowercase letter and use 4–32 of lowercase letters, digits, . _ -.",
    passwordLength: () => "Use 10 to 128 characters.",
    passwordHasLoginId: () => "It must not contain the ID.",
    passwordMismatch: () => "The passwords do not match.",
    tooLong: (limit) => `Use at most ${limit} characters.`,
    purposeLength: () => "Write 10 to 500 characters.",
    server: () => "Check this value.",
  },
  serverFieldProblem: {
    loginId: "The ID format is not valid.",
    password:
      "This password cannot be used. Check its length, that it does not contain your ID, and that it is not a common password.",
    name: "Check the name.",
    department: "Check the department.",
    groupId: "Check the selected group.",
    email: "The email format is not valid.",
    phone: "The phone number format is not valid. It needs 7 to 15 digits.",
    purpose: "Write the purpose in 10 to 500 characters.",
  },
  errors: {
    login_id_unavailable: "That ID cannot be used. Enter another one.",
    signup_disabled: "An administrator has paused signups.",
    terms_version_mismatch: "The terms changed in the meantime. Read the new terms and agree again.",
    invalid_credentials: "The ID or password is not correct.",
    invalid_status_transition:
      "This request was not rejected. Sign in to Synapse Lab to see its status.",
    idempotency_conflict: "The request could not be handled. Press the button again.",
    invalid_group: "The selected group is no longer available. Reload and choose again.",
    too_many_attempts: "Too many attempts. Try again in a moment.",
  },
  fallbackError: "Could not send the request. Try again in a moment.",
  retryAfter: (seconds) => `Try again in ${Math.max(1, Math.ceil(seconds / 60))} min.`,
};

export function signupMessages(lang: SignupLanguage): Messages {
  return lang === "en" ? en : ko;
}

export type { Messages as SignupMessages };

/** Words of the two recovery pages, which only point to an administrator for now (ADR-0044). */
export interface RecoveryMessages {
  language: string;
  title: Record<"password" | "loginId", string>;
  subtitle: string;
  heading: string;
  body: Record<"password" | "loginId", string>;
  toLogin: string;
  /** The request to an administrator (ADR-0044 decision 6, ADR-0053); shown on every installation. */
  admin: {
    heading: string;
    intro: Record<"password" | "loginId", string>;
    submit: string;
    submitting: string;
    sentHeading: string;
    sentBody: Record<"password" | "loginId", string>;
    sentNote: string;
  };
  /** The way through the linked client (ADR-0049); shown only when the server offers it. */
  app: {
    heading: string;
    intro: Record<"password" | "loginId", string>;
    loginId: string;
    name: string;
    department: string;
    submit: string;
    submitting: string;
    waitingHeading: string;
    waitingBody: string;
    refuseNote: string;
    remaining: (seconds: number) => string;
    expiredHeading: string;
    expiredBody: string;
    again: string;
    doneHeading: Record<"password" | "loginId", string>;
    doneBody: Record<"password" | "loginId", string>;
    once: string;
    adminAlso: string;
    required: string;
    errors: Record<string, string>;
    fallbackError: string;
    retryAfter: (seconds: number) => string;
  };
}

const recoveryKo: RecoveryMessages = {
  language: "언어",
  title: { password: "Synapse Lab 비밀번호 찾기", loginId: "Synapse Lab 아이디 찾기" },
  subtitle: "관리자가 본인을 확인한 뒤 알려 드립니다.",
  heading: "지금은 관리자에게 요청해 주세요",
  body: {
    password:
      "비밀번호는 관리자가 초기화합니다. 관리자에게 아이디와 이름을 알려 주세요. 본인을 확인한 뒤 24시간 동안 쓸 수 있는 임시 비밀번호를 따로 전달하며, 처음 로그인할 때 새 비밀번호로 바꿔야 합니다.",
    loginId: "관리자에게 이름과 부서를 알려 주세요. 본인을 확인한 뒤 아이디를 따로 알려 드립니다.",
  },
  toLogin: "로그인으로 돌아가기",
  admin: {
    heading: "관리자에게 요청",
    intro: {
      password:
        "아이디와 이름을 입력하면 관리자에게 요청이 전달됩니다. 관리자가 본인을 확인한 뒤 임시 비밀번호를 따로 전달합니다.",
      loginId:
        "이름을 입력하면 관리자에게 요청이 전달됩니다. 관리자가 본인을 확인한 뒤 아이디를 따로 알려 드립니다. 같은 이름이 둘 이상이면 부서까지 같아야 합니다.",
    },
    submit: "관리자에게 요청",
    submitting: "요청하는 중",
    sentHeading: "요청을 접수했습니다",
    sentBody: {
      password:
        "입력한 내용이 맞는 계정이면 관리자 결재함에 요청이 올라갑니다. 관리자가 본인을 확인한 뒤 임시 비밀번호를 직접 전달합니다.",
      loginId:
        "입력한 내용이 맞는 계정이면 관리자 결재함에 요청이 올라갑니다. 관리자가 본인을 확인한 뒤 아이디를 직접 알려 드립니다.",
    },
    sentNote:
      "처리 결과는 이 화면에 나타나지 않습니다. 오래 연락이 없으면 관리자에게 직접 문의하세요.",
  },
  app: {
    heading: "연계 클라이언트로 바로 확인",
    intro: {
      password:
        "Synapse Lab 클라이언트에 로그인한 PC가 있으면, 관리자 없이 바로 임시 비밀번호를 받을 수 있습니다. 아이디와 이름을 입력하세요.",
      loginId:
        "Synapse Lab 클라이언트에 로그인한 PC가 있으면, 관리자 없이 바로 아이디를 확인할 수 있습니다. 이름을 입력하세요. 같은 이름이 둘 이상이면 부서까지 같아야 합니다.",
    },
    loginId: "아이디",
    name: "이름",
    department: "부서 (선택)",
    submit: "확인 요청",
    submitting: "요청하는 중",
    waitingHeading: "클라이언트에서 이 숫자를 입력하세요",
    waitingBody:
      "Synapse Lab 클라이언트의 승인 요청 화면에서 아래 숫자 네 자리를 입력하면 이 화면이 자동으로 이어집니다.",
    refuseNote: "직접 요청하지 않았는데 승인 요청이 보이면 숫자를 입력하지 말고 '요청하지 않았습니다'를 누르세요.",
    remaining: (s) => `남은 시간 ${Math.floor(s / 60)}분 ${String(s % 60).padStart(2, "0")}초`,
    expiredHeading: "요청이 끝났습니다",
    expiredBody:
      "시간이 지났거나 승인되지 않았습니다. 다시 요청하거나 관리자에게 도움을 요청하세요.",
    again: "다시 요청하기",
    doneHeading: { password: "임시 비밀번호", loginId: "아이디" },
    doneBody: {
      password:
        "24시간 안에 이 비밀번호로 로그인하고 새 비밀번호로 바꾸세요. 이전 로그인은 모두 끝났습니다.",
      loginId: "이 아이디로 로그인하세요.",
    },
    once: "이 화면을 닫거나 새로 고치면 다시 볼 수 없습니다.",
    adminAlso: "클라이언트를 쓸 수 없다면 아래처럼 관리자에게 요청할 수 있습니다.",
    required: "모두 입력해 주세요.",
    errors: {
      validation_error: "입력을 확인해 주세요.",
      too_many_attempts: "요청이 너무 많습니다. 잠시 뒤에 다시 시도하세요.",
      two_factor_disabled: "지금은 이 방법을 쓸 수 없습니다. 관리자에게 요청해 주세요.",
    },
    fallbackError: "요청을 보내지 못했습니다. 잠시 뒤에 다시 시도하세요.",
    retryAfter: (s) => `${Math.max(1, Math.ceil(s / 60))}분 뒤에 다시 시도하세요.`,
  },
};

const recoveryEn: RecoveryMessages = {
  language: "Language",
  title: { password: "Synapse Lab password help", loginId: "Synapse Lab ID help" },
  subtitle: "An administrator checks who you are and tells you.",
  heading: "For now, ask an administrator",
  body: {
    password:
      "An administrator resets passwords. Tell them your ID and name. Once they know it is you, they hand you a temporary password, valid for 24 hours, separately; you must change it when you first sign in.",
    loginId:
      "Tell an administrator your name and department. Once they know it is you, they tell you your ID separately.",
  },
  toLogin: "Back to sign in",
  admin: {
    heading: "Ask an administrator",
    intro: {
      password:
        "Enter your ID and name and the request goes to an administrator. Once they know it is you, they hand you a temporary password separately.",
      loginId:
        "Enter your name and the request goes to an administrator. Once they know it is you, they tell you your ID separately. If two people share a name, the department must match too.",
    },
    submit: "Ask an administrator",
    submitting: "Sending",
    sentHeading: "Your request was received",
    sentBody: {
      password:
        "If what you typed matches an account, the request waits in the administrators' queue. Once they know it is you, they hand you a temporary password themselves.",
      loginId:
        "If what you typed matches an account, the request waits in the administrators' queue. Once they know it is you, they tell you your ID themselves.",
    },
    sentNote:
      "The result does not appear on this page. If you hear nothing for a long time, contact an administrator directly.",
  },
  app: {
    heading: "Check with the linked client",
    intro: {
      password:
        "If a PC is signed in to the Synapse Lab client, you can get a temporary password at once without an administrator. Enter your ID and name.",
      loginId:
        "If a PC is signed in to the Synapse Lab client, you can see your ID at once without an administrator. Enter your name. If two people share a name, the department must match too.",
    },
    loginId: "ID",
    name: "Name",
    department: "Department (optional)",
    submit: "Ask for approval",
    submitting: "Sending",
    waitingHeading: "Type this number in the client",
    waitingBody:
      "Enter the four digits below on the approval request in the Synapse Lab client. This page continues by itself.",
    refuseNote:
      "If an approval request appears that you did not ask for, do not enter the number; choose \"I did not ask for this\".",
    remaining: (s) => `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s left`,
    expiredHeading: "The request is over",
    expiredBody: "It ran out of time or was not approved. Ask again, or ask an administrator.",
    again: "Ask again",
    doneHeading: { password: "Temporary password", loginId: "Your ID" },
    doneBody: {
      password:
        "Sign in with it within 24 hours and set a new password. Every earlier sign-in has ended.",
      loginId: "Sign in with this ID.",
    },
    once: "You cannot see this again once you close or reload this page.",
    adminAlso: "If you cannot use the client, you can ask an administrator as follows.",
    required: "Fill in every box.",
    errors: {
      validation_error: "Check what you typed.",
      too_many_attempts: "Too many requests. Try again in a moment.",
      two_factor_disabled: "This way is not available now. Ask an administrator.",
    },
    fallbackError: "Could not send the request. Try again in a moment.",
    retryAfter: (s) => `Try again in ${Math.max(1, Math.ceil(s / 60))} min.`,
  },
};

export function recoveryMessages(lang: SignupLanguage): RecoveryMessages {
  return lang === "en" ? recoveryEn : recoveryKo;
}
