import type {
  ApiAdminRole,
  ApiApprovalAction,
  ApiApprovalTargetType,
  ApiSkillRequestKind,
  ApiSkillVersionStatus,
} from "./api-client";
import type { DeletionWidening } from "./retention";

export type ConsoleLanguage = "ko" | "en";

export function roleLabel(role: ApiAdminRole, lang: ConsoleLanguage): string {
  const ko: Record<ApiAdminRole, string> = {
    SYSTEM_ADMIN: "시스템 관리자",
    USER_ADMIN: "사용자 관리자",
    SKILL_ADMIN: "스킬 관리자",
    AUDITOR: "감사자",
  };
  const en: Record<ApiAdminRole, string> = {
    SYSTEM_ADMIN: "System Admin",
    USER_ADMIN: "User Admin",
    SKILL_ADMIN: "Skill Admin",
    AUDITOR: "Auditor",
  };
  return (lang === "en" ? en : ko)[role] ?? role;
}

export function userStatusLabel(
  status: string,
  locked: boolean | undefined,
  lang: ConsoleLanguage
): string {
  if (locked) {
    return lang === "en" ? "Temporarily Locked" : "일시 잠금";
  }
  const ko: Record<string, string> = {
    ACTIVE: "활성화",
    PENDING: "승인 대기",
    REVOKED: "비활성화",
    REJECTED: "반려됨",
    DELETED: "폐기",
  };
  const en: Record<string, string> = {
    ACTIVE: "Active",
    PENDING: "Pending",
    REVOKED: "Inactive",
    REJECTED: "Rejected",
    DELETED: "Disposed",
  };
  return (lang === "en" ? en : ko)[status] ?? status;
}

export function approvalActionLabel(
  action: ApiApprovalAction,
  lang: ConsoleLanguage,
  targetType: ApiApprovalTargetType = "user"
): string {
  const ko: Record<ApiApprovalAction, string> = {
    REQUESTED:
      targetType === "skill" ? "게시 요청" : targetType === "group" ? "생성 요청" : "가입 신청",
    RESUBMITTED: "재신청",
    CREATED: targetType === "group" ? "그룹 생성" : "생성",
    APPROVED: "승인",
    REJECTED: "반려",
    REVOKED: "비활성화",
    REINSTATED: "활성화",
    DISABLED: "비활성화",
    ENABLED: "활성화",
    AUTO_DEACTIVATED: "자동 비활성화",
    REACTIVATION_REQUESTED: "활성화 요청",
    REACTIVATION_REJECTED: "활성화 요청 반려",
    DEVICE_RESET_REQUESTED: "기기 초기화 요청",
    DEVICE_RESET_APPROVED: "기기 초기화",
    DEVICE_RESET_REJECTED: "기기 초기화 요청 반려",
    DEVICE_REGISTERED: "기기 등록",
    DEVICE_RELEASED: "기기 해제",
    DEVICE_RESET_DIRECT: "기기 초기화(관리자 직접)",
    DEVICE_RESET_WITHDRAWN: "기기 초기화 요청 철회(등록된 기기)",
    PASSWORD_RECOVERY_REQUESTED: "비밀번호 찾기 요청",
    PASSWORD_RECOVERY_APPROVED: "임시 비밀번호 발급",
    PASSWORD_RECOVERY_REJECTED: "비밀번호 찾기 요청 반려",
    LOGIN_ID_RECOVERY_REQUESTED: "아이디 찾기 요청",
    LOGIN_ID_RECOVERY_APPROVED: "아이디 전달",
    LOGIN_ID_RECOVERY_REJECTED: "아이디 찾기 요청 반려",
    DELETED: "삭제",
    BLOCKED: "차단",
    UNBLOCKED: "차단 해제",
    WITHDRAWN: "요청 취소",
    OWNER_DELETED: "게시자 삭제",
    AUTO_REJECTED: "자동 반려",
    DELETE_REQUESTED:
      targetType === "user" ? "폐기 신청" : targetType === "group" ? "삭제 요청" : "폐기 요청",
    DELETE_REQUEST_REJECTED:
      targetType === "user"
        ? "폐기 신청 반려"
        : targetType === "group"
          ? "삭제 요청 반려"
          : "폐기 요청 반려",
    DELETE_REQUEST_WITHDRAWN:
      targetType === "user"
        ? "폐기 신청 취소"
        : targetType === "group"
          ? "삭제 요청 취소"
          : "폐기 요청 취소",
    SKILL_ACCESS_REVOKED: "스킬 사용 차단",
    SKILL_ACCESS_GRANTED: "스킬 사용 허용",
  };
  const en: Record<ApiApprovalAction, string> = {
    REQUESTED:
      targetType === "skill"
        ? "Share requested"
        : targetType === "group"
          ? "Creation requested"
          : "Signup requested",
    RESUBMITTED: "Resubmitted",
    CREATED: targetType === "group" ? "Group created" : "Created",
    APPROVED: "Approved",
    REJECTED: "Rejected",
    REVOKED: "Deactivated",
    REINSTATED: "Activated",
    DISABLED: "Deactivated",
    ENABLED: "Activated",
    AUTO_DEACTIVATED: "Deactivated automatically",
    REACTIVATION_REQUESTED: "Activation requested",
    REACTIVATION_REJECTED: "Activation request rejected",
    DEVICE_RESET_REQUESTED: "Device reset requested",
    DEVICE_RESET_APPROVED: "Device reset",
    DEVICE_RESET_REJECTED: "Device reset request rejected",
    DEVICE_REGISTERED: "Device registered",
    DEVICE_RELEASED: "Device released",
    DEVICE_RESET_DIRECT: "Device reset (by an administrator)",
    DEVICE_RESET_WITHDRAWN: "Device reset request withdrawn (by the registered device)",
    PASSWORD_RECOVERY_REQUESTED: "Password help requested",
    PASSWORD_RECOVERY_APPROVED: "Temporary password issued",
    PASSWORD_RECOVERY_REJECTED: "Password help request rejected",
    LOGIN_ID_RECOVERY_REQUESTED: "Login ID help requested",
    LOGIN_ID_RECOVERY_APPROVED: "Login ID handed over",
    LOGIN_ID_RECOVERY_REJECTED: "Login ID help request rejected",
    DELETED: "Deleted",
    BLOCKED: "Blocked",
    UNBLOCKED: "Unblocked",
    WITHDRAWN: "Withdrawn",
    OWNER_DELETED: "Deleted by publisher",
    AUTO_REJECTED: "Auto-rejected",
    DELETE_REQUESTED: "Deletion requested",
    DELETE_REQUEST_REJECTED: "Deletion request rejected",
    DELETE_REQUEST_WITHDRAWN: "Deletion request withdrawn",
    SKILL_ACCESS_REVOKED: "Skill access blocked",
    SKILL_ACCESS_GRANTED: "Skill access allowed",
  };
  return (lang === "en" ? en : ko)[action] ?? action;
}

export function skillVersionStatusLabel(
  status: ApiSkillVersionStatus,
  lang: ConsoleLanguage
): string {
  const ko: Record<ApiSkillVersionStatus, string> = {
    PENDING: "승인 대기",
    ACTIVE: "승인",
    REJECTED: "반려",
    WITHDRAWN: "요청 취소",
    BLOCKED: "차단",
  };
  const en: Record<ApiSkillVersionStatus, string> = {
    PENDING: "Pending",
    ACTIVE: "Approved",
    REJECTED: "Rejected",
    WITHDRAWN: "Withdrawn",
    BLOCKED: "Blocked",
  };
  return (lang === "en" ? en : ko)[status];
}

/**
 * What an account has been granted, worded for the account page and the sidebar: its admin roles,
 * then its deputy appointments. Empty for an account with neither.
 */
export function permissionLabels(
  admin: {
    roles: readonly ApiAdminRole[];
    delegations: readonly ApiApprovalTargetType[];
    leaderGroups?: readonly { id: string; name: string }[];
  },
  lang: ConsoleLanguage
): string[] {
  const d = getMessages(lang).delegates;
  const labels = [
    ...admin.roles.map((role) => roleLabel(role, lang)),
    ...admin.delegations.map((kind) => (kind === "user" ? d.userTitle : d.skillTitle)),
  ];
  if (admin.leaderGroups && admin.leaderGroups.length > 0) {
    labels.push(lang === "en" ? "Group Leader" : "그룹 리더");
  }
  return labels;
}

export function skillRequestKindLabel(kind: ApiSkillRequestKind, lang: ConsoleLanguage): string {
  if (kind === "NEW_SKILL") return lang === "en" ? "New" : "신규";
  return lang === "en" ? "Change" : "변경";
}

export function auditResultLabel(result: string, lang: ConsoleLanguage): string {
  const normalized = result.trim().toUpperCase();
  const ko: Record<string, string> = {
    SUCCESS: "성공",
    OK: "성공",
    DENIED: "거부",
    REJECTED: "반려",
    REVOKED: "철회",
    FAILURE: "실패",
    FAILED: "실패",
    ERROR: "오류",
  };
  const en: Record<string, string> = {
    SUCCESS: "Success",
    OK: "Success",
    DENIED: "Denied",
    REJECTED: "Rejected",
    REVOKED: "Revoked",
    FAILURE: "Failure",
    FAILED: "Failed",
    ERROR: "Error",
  };
  return (lang === "en" ? en : ko)[normalized] ?? result;
}

export function countLabel(count: number, unitKo: string, unitEn: string, lang: ConsoleLanguage): string {
  return lang === "en" ? `${count} ${unitEn}` : `${count}${unitKo}`;
}

export interface ConsoleMessages {
  common: {
    brandName: string;
    checkingSession: string;
    refresh: string;
    close: string;
    closeDetail: string;
    copy: string;
    cancel: string;
    processing: string;
    contactReveal: string;
    contactHide: string;
    contactRevealNote: string;
    contactRevealFailed: string;
    query: string;
    pagerAria: string;
    pagerPrev: string;
    pagerNext: string;
    pagerPage: (page: number) => string;
    periodPresetsAria: string;
    periodAll: string;
    periodToday: string;
    periodLastDays: (days: number) => string;
    periodCustom: string;
    periodApply: string;
    periodClear: string;
    periodOrderError: string;
    periodFrom: string;
    periodTo: string;
    none: string;
    logout: string;
    sidebarResize: string;
    railCollapse: string;
    railExpand: string;
    railOpen: string;
    navAriaLabel: string;
    dragToResizeTitle: string;
    dismissNotice: string;
    screenLoadFailed: (screen: string) => string;
    detailLoadFailed: (name: string) => string;
    reloadFailed: string;
    changeApplied: string;
    requestFailed: string;
  };
  login: {
    title: string;
    subtitle: string;
    loginId: string;
    password: string;
    submit: string;
    submitting: string;
    fallbackError: string;
    /**
     * Shown after the console signed out an unused session. It names no time: whoever sees the
     * login screen next need not learn the account's setting.
     */
    idleSignedOut: string;
    /** What the screen says when the password matched but the account is not approved (ADR-0044). */
    notice: {
      pendingTitle: string;
      pendingBody: string;
      rejectedTitle: string;
      rejectedReason: (reason: string) => string;
      resubmit: string;
      revokedTitle: string;
      revokedBody: string;
      dormantTitle: string;
      dormantBody: string;
      dormantReasonLabel: string;
      dormantSubmit: string;
      dormantPending: string;
      dormantRejected: (reason: string) => string;
      dormantFailed: string;
    };
    /** The box under the password that keeps the login ID, and only that, in this browser. */
    rememberId: string;
    /** Links under the sign-in to the server's open account pages. */
    links: { label: string; signup: string; forgotPassword: string; forgotLoginId: string };
  };
  rail: {
    /** The question-mark icon at the foot of the rail; it shows nothing yet (issue #75). */
    info: string;
    infoSoon: string;
    /** The sidebar card's one line for several permissions: the first and how many more. */
    permissionsMore: (first: string, more: number) => string;
    groups: {
      inbox: string;
      content: string;
      operations: string;
    };
    tabs: {
      pending: string;
      reviews: string;
      history: string;
      users: string;
      groups: string;
      skills: string;
      audit: string;
      settings: string;
    };
    pendingBadge: (count: number) => string;
  };
  history: {
    title: string;
    subtitle: string;
    inspectorResizeLabel: string;
    searchAria: string;
    searchPlaceholder: string;
    actionFilterAria: string;
    actionFilterLabel: string;
    targetFilterLabel: string;
    periodFilterLabel: string;
    periodFilterAria: string;
    allActions: string;
    colKind: string;
    colTime: string;
    colAction: string;
    colTarget: string;
    empty: string;
    deletedAccount: string;
    systemActor: string;
    loginIdLabel: string;
    departmentLabel: string;
    timelineTitle: string;
    selectedMarker: string;
    selectedTitle: string;
    timeLabel: string;
    reasonLabel: string;
    nameLabel: string;
    purposeLabel: string;
    emailLabel: string;
    phoneLabel: string;
    submittedAtLabel: string;
    applicationTitle: (kind: string) => string;
    applicationMissing: string;
    applicationWiped: string;
    flowShowAll: (count: number) => string;
    flowCollapse: string;
    profileChangeLabel: string;
    profileChangeFields: string;
    flowEmpty: string;
    deleteCount: (count: number) => string;
    actorLabel: string;
    openUser: string;
    loadFailed: string;
    detailLoadFailed: string;
    deleteButton: string;
    deleteBlockedPending: string;
    deleteBlockedSelf: string;
    deleteTitle: string;
    deleteSignupDesc: (name: string) => string;
    deleteHistoryDesc: (name: string) => string;
    deleteDeletedDesc: string;
    deleteConfirm: string;
    deleteFailed: (name: string) => string;
    targetFilterAria: string;
    targetUsers: string;
    targetSkills: string;
    targetGroups: string;
    groupLabel: string;
    leaderLabel: string;
    openGroup: string;
    groupDeleted: string;
    publisherLabel: string;
    versionLabel: string;
    openSkill: string;
    skillDeleted: string;
    deleteSkillDesc: (name: string) => string;
    deleteSkillHistoryDesc: (name: string) => string;
  };
  reviews: {
    kindAria: string;
    kindAll: string;
    kindFilterLabel: string;
    periodLabel: string;
    periodAria: string;
    title: string;
    subtitle: string;
    inspectorResizeLabel: string;
    searchAria: string;
    searchPlaceholder: string;
    colName: string;
    colPublisher: string;
    colKind: string;
    colScripts: string;
    colRequestedAt: string;
    empty: string;
    /** The "all" view, which lists deletion requests too. */
    emptyAll: string;
    scriptsBadge: string;
    publisherLabel: string;
    versionLabel: string;
    requestedAtLabel: string;
    releaseNotesLabel: string;
    descriptionLabel: string;
    changesLabel: string;
    comparedWith: (versionId: string) => string;
    noBaseline: string;
    changeSummary: (added: number, changed: number, removed: number) => string;
    added: string;
    changed: string;
    removed: string;
    scopeLabel: string;
    scopeNone: string;
    scopeHelp: string;
    scopeTargetGroup: string;
    groupReviewPending: string;
    groupReviewApproved: string;
    groupReviewRejected: string;
    groupReviewWithdrawn: string;
    approve: string;
    reject: string;
    ownerInactive: (statusText: string) => string;
    contributionBadge: string;
    contributionNote: (ownerName: string, ownerLoginId: string) => string;
    ownerLabel: string;
    baseLabel: string;
    baseValue: (number: number | null | undefined, id: string) => string;
    baseOutdatedWarning: (base: string, latest: string) => string;
    kindDeletion: string;
    deletionEmpty: string;
    deletionColOwner: string;
    deletionColReason: string;
    deletionOwnerLabel: string;
    deletionRequesterLabel: string;
    deletionReasonLabel: string;
    deletionImpactLabel: string;
    deletionImpact: (installers: number, downloads: number) => string;
    deletionPendingVersion: string;
    deletionNotice: string;
    deletionApprove: string;
    deletionApproveTitle: string;
    deletionApproveDesc: (name: string) => string;
    deletionApproveConfirm: string;
    deletionApproveFailed: (name: string) => string;
    deletionRejectTitle: string;
    deletionRejectDesc: (name: string) => string;
    deletionRejectFailed: (name: string) => string;
    deletionLoadFailed: string;
    deletionAlreadyDecided: string;
    rejectTitle: string;
    rejectDesc: (name: string) => string;
    rejectConfirm: string;
    rejectFailed: (name: string) => string;
    openFailed: (name: string) => string;
    alreadyDecided: string;
    loadFailed: string;
    detailLoadFailed: string;
    approveFailed: (name: string) => string;
    colSelect: string;
    selectAria: (name: string) => string;
    bulkApprove: (count: number) => string;
    bulkRefused: (refused: number, total: number) => string;
    bulkRefusedList: (names: string[]) => string;
    bulkMixedReason: string;
    bulkAction: string;
    bulkApproveFailed: (count: number) => string;
    /** Bulk approval that includes deletion requests (ADR-0028). */
    bulkDeletionTitle: string;
    bulkDeletionDesc: (deletions: number, others: number) => string;
    bulkDeletionConfirm: string;
    bulkRefusedAny: (refused: number, total: number) => string;
    scanWarningBadge: (count: number) => string;
    scanWarningTitle: (count: number) => string;
    scanWarningHelp: string;
    scanWarningMore: (count: number) => string;
  };
  userSearch: {
    placeholder: string;
    listAria: (label: string) => string;
    clearAria: (label: string) => string;
    searching: string;
    empty: string;
    more: string;
    failed: string;
  };
  delegates: {
    userTitle: string;
    skillTitle: string;
    empty: string;
    untilPrefix: string;
    untilSuffix: string;
    untilReleased: string;
    untilLabel: string;
    untilAria: (kind: string) => string;
    searchAria: (kind: string) => string;
    oneself: string;
    alreadyAppointed: string;
    appoint: string;
    appointAria: (kind: string) => string;
    appointDesc: (loginId: string, kind: string, until: string) => string;
    appointConfirm: string;
    appointFailed: (loginId: string) => string;
    release: string;
    releaseAria: (loginId: string, kind: string) => string;
    releaseTitle: string;
    releaseDesc: (loginId: string, kind: string) => string;
    releaseConfirm: string;
    releaseFailed: (loginId: string) => string;
    loadFailed: string;
  };
  termsVersions: {
    intro: string;
    add: string;
    /** Shown for terms the server made itself, which have no author. */
    systemAuthor: string;
    sectionPublished: string;
    sectionUnpublished: string;
    sectionUnpublishedHint: string;
    sectionRetired: string;
    emptyUnpublished: string;
    emptyRetired: string;
    /** A row's second line: when the terms were written and when they were in force. */
    metaPublished: (written: string, since: string) => string;
    metaUnpublished: (written: string) => string;
    metaRetired: (written: string, from: string, to: string) => string;
    /** Read out for a row's publication number, e.g. `배포 순번 3`. */
    seqAria: (seq: number) => string;
    toggleAria: (version: string, open: boolean) => string;
    textAria: (version: string) => string;
    inForceNote: string;
    retiredNote: string;
    edit: string;
    publish: string;
    deleteAria: (version: string) => string;
    deleteBlocked: string;
    addTitle: string;
    editTitle: (version: string) => string;
    addHelp: string;
    editHelp: string;
    versionLabel: string;
    versionHint: string;
    latestWritten: (version: string) => string;
    textLabel: string;
    textHint: string;
    save: string;
    saveAndPublish: string;
    publishTitle: (version: string) => string;
    publishDesc: (version: string, seq: number, inForce: string | null) => string;
    publishWarning: string;
    otherUnpublished: (versions: string) => string;
    publishConfirm: string;
    deleteTitle: (version: string) => string;
    deleteDescUnpublished: string;
    deleteDescRetired: (seq: number) => string;
    deleteConfirm: string;
    loadFailed: string;
    saveFailed: string;
    publishFailed: string;
    deleteFailed: string;
  };
  filterRules: {
    builtinTitle: string;
    customTitle: string;
    actions: Record<"REJECT" | "WARN" | "OFF", { label: string; hint: string }>;
    actionGroupAria: (name: string) => string;
    switchAria: (name: string) => string;
    actionColumn: string;
    legend: Record<"REJECT" | "WARN" | "OFF", { label: string; hint: string }>;
    matchTypes: Record<"TEXT" | "REGEX", string>;
    caseInsensitive: string;
    caseSensitive: string;
    editExceptions: string;
    viewExceptions: string;
    hideDetails: string;
    edit: string;
    remove: string;
    add: string;
    addAria: string;
    editorAddTitle: string;
    editorEditTitle: string;
    nameLabel: string;
    matchTypeLabel: string;
    patternLabel: string;
    descriptionLabel: string;
    actionLabel: string;
    regexExample: string;
    commonWordHint: string;
    regexHint: string;
    save: string;
    cancel: string;
    allowTitle: string;
    allowHelpIntro: string;
    allowHelpKinds: Record<"VALUE" | "PATH", string>;
    allowKindAria: string;
    allowKinds: Record<"VALUE" | "PATH", string>;
    allowValuePlaceholder: string;
    allowPathPlaceholder: string;
    allowAdd: string;
    allowRemove: string;
    allowSave: string;
    testTitle: string;
    testHelp: string;
    testSampleLabel: string;
    testPathLabel: string;
    testRun: string;
    testNoMatch: string;
    testResult: (count: number, truncated: boolean) => string;
    testAllowed: string;
    lineLabel: (line: number) => string;
    actionTitle: string;
    actionDesc: (name: string, from: string, to: string) => string;
    lowerWarning: string;
    createTitle: string;
    createDesc: (name: string) => string;
    updateTitle: string;
    updateDesc: (name: string) => string;
    allowConfirmTitle: string;
    allowConfirmDesc: (name: string, count: number) => string;
    deleteTitle: string;
    deleteDesc: (name: string) => string;
    confirm: string;
    deleteConfirm: string;
    loadFailed: string;
    changeFailed: (name: string) => string;
    createFailed: string;
    deleteFailed: (name: string) => string;
    testFailed: string;
  };
  retention: {
    approvalsTitle: string;
    autoDeleteLabel: string;
    autoDeleteHelp: string;
    userApprovalLabel: string;
    userApprovalHelp: string;
    skillApprovalLabel: string;
    skillApprovalHelp: string;
    notificationsTitle: string;
    notificationsHelp: string;
    readLabel: string;
    readHelp: string;
    unreadLabel: string;
    unreadHelp: string;
    daysSuffix: string;
    afterDaysSuffix: string;
    confirmTitle: string;
    confirmDesc: (widening: DeletionWidening) => string;
    confirmButton: string;
  };
  tempPassword: {
    title: string;
    description: (loginId: string) => string;
    onceOnly: (expiresAt: string) => string;
    copied: string;
    copyFailed: string;
  };
  modal: {
    reasonLabel: string;
    reasonPlaceholder: string;
    reauthLabel: string;
    reauthPlaceholder: string;
  };
  terms: {
    label: string;
    view: string;
    viewAria: (version: string) => string;
    heading: (version: string) => string;
    closeAria: string;
    notKept: string;
  };
  pending: {
    periodLabel: string;
    periodAria: string;
    searchAria: string;
    searchPlaceholder: string;
    title: string;
    subtitle: string;
    bulkApprove: (count: number) => string;
    inspectorResizeLabel: string;
    colSelect: string;
    colLoginId: string;
    colName: string;
    colRequestedAt: string;
    selectAria: (loginId: string) => string;
    empty: string;
    requestedAt: string;
    department: string;
    purposeLabel: string;
    approveConfirm: string;
    rejectReasonBtn: string;
    approveFailed: (loginId: string) => string;
    bulkRefused: (refused: number, total: number) => string;
    bulkRefusedList: (loginIds: string[]) => string;
    bulkMixedReason: string;
    bulkAction: string;
    bulkApproveFailed: (count: number) => string;
    /** Bulk approval that includes deletion requests (ADR-0028). */
    bulkDeletionTitle: string;
    bulkDeletionDesc: (deletions: number, others: number) => string;
    bulkDeletionConfirm: string;
    bulkRefusedAny: (refused: number, total: number) => string;
    rejectModalTitle: string;
    rejectModalDesc: (loginId: string) => string;
    rejectModalConfirm: string;
    kindFilterLabel: string;
    kindAria: string;
    kindAll: string;
    kindSignup: string;
    kindResubmit: string;
    kindDeletion: string;
    kindGroupCreate: string;
    kindGroupDelete: string;
    kindReactivation: string;
    reactivationReasonLabel: string;
    reactivationLastActive: string;
    reactivationNotice: string;
    reactivationApprove: string;
    reactivationReject: string;
    reactivationRejectTitle: string;
    reactivationRejectDesc: (loginId: string) => string;
    reactivationRejectConfirm: string;
    reactivationApproveFailed: (loginId: string) => string;
    reactivationRejectFailed: (loginId: string) => string;
    kindDeviceReset: string;
    deviceResetReasonLabel: string;
    deviceResetDeviceLabel: string;
    deviceResetNotice: string;
    deviceResetOwnRequest: string;
    deviceResetNeedsSystemAdmin: string;
    deviceResetApprove: string;
    deviceResetApproveTitle: string;
    deviceResetApproveDesc: (loginId: string) => string;
    deviceResetApproveConfirm: string;
    deviceResetReject: string;
    deviceResetRejectTitle: string;
    deviceResetRejectDesc: (loginId: string) => string;
    deviceResetRejectConfirm: string;
    deviceResetApproveFailed: (loginId: string) => string;
    deviceResetRejectFailed: (loginId: string) => string;
    kindRecovery: string;
    recoveryKindPassword: string;
    recoveryKindLoginId: string;
    recoveryAskedLabel: string;
    recoveryNoticePassword: string;
    recoveryNoticeLoginId: string;
    recoveryOwnRequest: string;
    recoveryNeedsSystemAdmin: string;
    recoveryApprovePassword: string;
    recoveryApproveLoginId: string;
    recoveryApproveTitlePassword: string;
    recoveryApproveTitleLoginId: string;
    recoveryApproveDescPassword: (loginId: string) => string;
    recoveryApproveDescLoginId: (loginId: string) => string;
    recoveryApproveConfirmPassword: string;
    recoveryApproveConfirmLoginId: string;
    recoveryReject: string;
    recoveryRejectTitle: string;
    recoveryRejectDesc: (loginId: string) => string;
    recoveryRejectConfirm: string;
    recoveryApproveFailed: (loginId: string) => string;
    recoveryRejectFailed: (loginId: string) => string;
    recoveryLoginIdTitle: string;
    recoveryLoginIdDesc: (loginId: string) => string;
    recoveryLoginIdOnce: string;
    recoveryLoginIdClose: string;
    colKind: string;
    colTarget: string;
    colInfo: string;
    requestedGroupLabel: string;
    requestedGroupNone: string;
    groupRequesterLabel: string;
    groupDescriptionLabel: string;
    groupLeaderWantedLabel: string;
    groupLeaderWantedYes: string;
    groupLeaderWantedNo: string;
    groupLeaderAssignLabel: string;
    groupLeaderUnassigned: string;
    groupReasonLabel: string;
    groupCurrentLeaderLabel: string;
    groupImpactLabel: string;
    groupImpactSummary: (members: number, skills: number, pendingSignups: number) => string;
    groupDeleteWarning: string;
    groupApproveCreate: string;
    groupApproveDelete: string;
    groupApproveDeleteTitle: string;
    groupApproveDeleteDesc: (name: string) => string;
    groupApproveDeleteConfirm: string;
    groupApproveFailed: (name: string) => string;
    groupRejectTitle: string;
    groupRejectDesc: (name: string) => string;
    groupRejectConfirm: string;
    groupRejectFailed: (name: string) => string;
    groupRequesterInactiveNote: string;
    deletionEmpty: string;
    deletionColReason: string;
    deletionStatusLabel: string;
    deletionRolesLabel: string;
    deletionOwnedLabel: string;
    deletionOwned: (skills: number, artifacts: number) => string;
    deletionReasonLabel: string;
    deletionAdminNote: string;
    deletionNotice: string;
    deletionApprove: string;
    deletionApproveTitle: string;
    deletionApproveDesc: (loginId: string) => string;
    deletionApproveConfirm: string;
    deletionApproveFailed: (loginId: string) => string;
    dispositionLabel: string;
    dispositionDispose: string;
    dispositionTransfer: string;
    transferTargetLabel: string;
    transferSelf: string;
    deletionRejectTitle: string;
    deletionRejectDesc: (loginId: string) => string;
    deletionRejectFailed: (loginId: string) => string;
    deletionLoadFailed: string;
    deletionAlreadyDecided: string;
  };
  users: {
    skillAccessFilterLabel: string;
    skillAccessFilterAria: string;
    skillAccessFilterAll: string;
    searchAria: string;
    title: string;
    subtitle: string;
    inspectorResizeLabel: string;
    summaryTotalLabel: string;
    summaryTotalCount: (count: number) => string;
    summaryActive: string;
    summaryInactive: string;
    summaryDeleted: string;
    lockedBannerBadge: (count: number) => string;
    lockedBannerHelp: string;
    searchPlaceholder: string;
    statusFilterAria: string;
    statusFilterLabel: string;
    statusAll: string;
    colLoginId: string;
    colName: string;
    colStatus: string;
    colRoles: string;
    colLastLogin: string;
    empty: string;
    deptLabel: string;
    groupsLabel: string;
    twoFactorDeviceLabel: string;
    twoFactorDeviceNone: string;
    twoFactorDeviceLocked: string;
    twoFactorReset: string;
    twoFactorResetModalTitle: string;
    twoFactorResetModalDesc: (loginId: string) => string;
    twoFactorResetModalConfirm: string;
    requestedGroupLabel: string;
    leaderBadge: string;
    sessionsLabel: string;
    purposeLabel: string;
    emailLabel: string;
    phoneLabel: string;
    reinstate: string;
    reinstateFailed: (loginId: string) => string;
    resetPassword: string;
    resetPasswordFailed: (loginId: string) => string;
    revokeSessions: string;
    revokeSessionsFailed: (loginId: string) => string;
    unlock: string;
    unlockFailed: (loginId: string) => string;
    revoke: string;
    delete: string;
    skillAccessLabel: string;
    skillAccessAllowed: string;
    skillAccessBlocked: string;
    skillAccessReason: string;
    skillAccessOff: string;
    skillAccessOn: string;
    skillAccessOffModalTitle: string;
    skillAccessOffModalDesc: (loginId: string) => string;
    skillAccessOffModalConfirm: string;
    skillAccessOnModalTitle: string;
    skillAccessOnModalDesc: (loginId: string) => string;
    skillAccessOnModalConfirm: string;
    skillAccessBadge: string;
    revokedReasonLabel: string;
    revokedReasonAdmin: string;
    revokedReasonInactivity: string;
    lastActiveLabel: string;
    adminRolesHeading: string;
    revokeModalTitle: string;
    revokeModalDesc: (loginId: string) => string;
    revokeModalConfirm: string;
    deleteModalTitle: string;
    deleteModalDesc: (loginId: string) => string;
    deleteModalConfirm: string;
    rolesModalTitle: string;
    rolesModalDesc: (loginId: string, nextRolesText: string) => string;
    rolesModalConfirm: string;
  };
  skills: {
    statusFilterLabel: string;
    title: string;
    subtitle: string;
    inspectorResizeLabel: string;
    summaryTotalLabel: string;
    summaryTotalCount: (count: number) => string;
    summaryActive: string;
    summaryInactive: string;
    summaryDeleted: string;
    blockedBannerBadge: (count: number) => string;
    blockedBannerHelp: string;
    searchPlaceholder: string;
    searchAria: string;
    statusFilterAria: string;
    filterAll: string;
    filterActive: string;
    filterDeleted: string;
    colName: string;
    colOwner: string;
    colVersion: string;
    scopeLabel: string;
    scopeOrg: string;
    scopeGroups: string;
    scopeNoneDeployed: string;
    scopeEdit: string;
    scopeSave: string;
    scopeCancel: string;
    scopeLeaderExclude: (groupName: string) => string;
    scopeLeaderInclude: (groupName: string) => string;
    scopeEmptyGroupsError: string;
    scopeUpdateFailed: (name: string) => string;
    scopeGroupsLoadFailed: string;
    empty: string;
    deletedBadge: string;
    blockedBadge: (count: number) => string;
    packageIdLabel: string;
    ownerLabel: string;
    ownerInactiveWarning: (statusText: string) => string;
    policyLabel: string;
    policyValue: (policy: "owner_only" | "open") => string;
    statsLabel: string;
    statsValue: (
      downloads: number,
      installers: number,
      recentInstallers: number,
      rank: number | null | undefined
    ) => string;
    versionNumber: (n: number) => string;
    versionPublisher: (loginId: string) => string;
    contributionBadge: string;
    autoRejectionTitle: (rulesVersion: number, total: number) => string;
    autoRejectionMore: (hidden: number) => string;
    newOwnerPlaceholder: string;
    newOwnerAria: string;
    changeOwner: string;
    deleteSkill: string;
    deletedSkillNotice: (deletedAt: string) => string;
    versionAria: (id: string) => string;
    pendingChip: (count: number) => string;
    pendingChipTip: (count: number) => string;
    pendingNotice: string;
    unapprovedChip: string;
    rejectionReasonPrefix: (reason: string) => string;
    unblockVersion: string;
    blockVersion: string;
    blockReasonPrefix: (reason: string) => string;
    executableBadge: string;
    binaryBadge: string;
    viewFile: string;
    viewFileAria: (skillName: string, path: string) => string;
    closeFileAria: string;
    fileViewAuditNotice: string;
    binaryHidden: string;
    listLoadFailed: string;
    detailLoadFailed: string;
    fileLoadFailed: string;
    blockFailed: (name: string, versionId: string) => string;
    unblockFailed: (name: string, versionId: string) => string;
    ownerFailed: (name: string) => string;
    deleteFailed: (name: string) => string;
    modalBlockTitle: string;
    modalBlockDesc: (name: string, versionId: string) => string;
    modalBlockConfirm: string;
    modalUnblockTitle: string;
    modalUnblockDesc: (name: string, versionId: string) => string;
    modalUnblockConfirm: string;
    modalOwnerTitle: string;
    modalOwnerDesc: (name: string, fromLogin: string, toLogin: string) => string;
    modalOwnerConfirm: string;
    modalDeleteTitle: string;
    modalDeleteDesc: (name: string) => string;
    modalDeleteConfirm: string;
    filterDisabled: string;
    disabledBadge: string;
    disabledNotice: string;
    disableSkill: string;
    enableSkill: string;
    disableFailed: (name: string) => string;
    enableFailed: (name: string) => string;
    modalDisableTitle: string;
    modalDisableDesc: (name: string) => string;
    modalDisableConfirm: string;
    modalEnableTitle: string;
    modalEnableDesc: (name: string) => string;
    modalEnableConfirm: string;
  };
  groups: {
    title: string;
    subtitle: string;
    summaryTotal: (count: number) => string;
    summaryActive: string;
    summaryInactive: string;
    unassignedBannerBadge: (count: number) => string;
    unassignedBannerHelp: string;
    summaryLoadFailed: string;
    inspectorResizeLabel: string;
    createButton: string;
    requestCreateButton: string;
    viewFilterLabel: string;
    viewFilterAria: string;
    viewAll: string;
    viewMine: string;
    viewLeading: string;
    viewMyRequests: string;
    leaderFilterLabel: string;
    leaderFilterAria: string;
    leaderAll: string;
    leaderAssigned: string;
    leaderUnassigned: string;
    searchPlaceholder: string;
    searchAria: string;
    colName: string;
    colLeader: string;
    colMembers: string;
    colSkills: string;
    colCreatedAt: string;
    colReqKind: string;
    colReqTarget: string;
    colReqStatus: string;
    colReqDate: string;
    colReqAction: string;
    empty: string;
    emptyRequests: string;
    leaderBadge: string;
    leaderAssignedBadge: string;
    leaderUnassignedBadge: string;
    leaderUnassignedText: string;
    leaderUnassignedHelp: string;
    deletionPendingBadge: string;
    leaderSectionTitle: string;
    assignLeader: string;
    changeLeader: string;
    assignLeaderHelp: string;
    leaderSearchLabel: string;
    membersSectionTitle: (count: number) => string;
    addMemberLabel: string;
    addMemberButton: string;
    removeMember: string;
    removeMemberAria: (name: string, loginId: string) => string;
    emptyMembers: string;
    skillsSectionTitle: (count: number) => string;
    emptySkills: string;
    editGroup: string;
    deleteGroup: string;
    requestDeleteGroup: string;
    withdrawRequest: string;
    reqKindCreate: string;
    reqKindDelete: string;
    reqStatusPending: string;
    reqStatusApproved: string;
    reqStatusRejected: string;
    reqStatusWithdrawn: string;
    createModalTitle: string;
    requestModalTitle: string;
    editModalTitle: string;
    nameLabel: string;
    namePlaceholder: string;
    descriptionLabel: string;
    descriptionPlaceholder: string;
    initialLeaderLabel: string;
    initialLeaderOptionalHint: string;
    requestLeaderLabel: string;
    reasonLabel: string;
    reasonPlaceholder: string;
    save: string;
    submitRequest: string;
    deleteModalTitle: string;
    deleteModalDesc: (name: string) => string;
    deleteModalConfirm: string;
    deleteRequestModalTitle: string;
    deleteRequestModalDesc: (name: string) => string;
    deleteRequestModalConfirm: string;
    loadFailed: string;
    detailLoadFailed: (name: string) => string;
    updateFailed: (name: string) => string;
    deleteFailed: (name: string) => string;
    leaderUpdateFailed: (name: string) => string;
    memberAddFailed: string;
    memberRemoveFailed: (loginId: string) => string;
    requestDeleteFailed: (name: string) => string;
    requestWithdrawFailed: string;
    requestsLoadFailed: string;
    candidateSearchPlaceholder: string;
    candidateSearching: string;
    candidateEmpty: string;
    candidateFailed: string;
    descriptionEmpty: string;
    statusFilterLabel: string;
    statusFilterAria: string;
    statusAll: string;
    statusActive: string;
    statusDisabled: string;
    statusDeleted: string;
    summaryDeleted: string;
    disabledNotice: string;
    deletedNotice: string;
    disableGroup: string;
    enableGroup: string;
    disableFailed: (name: string) => string;
    enableFailed: (name: string) => string;
    disableModalTitle: string;
    disableModalDesc: (name: string) => string;
    disableModalConfirm: string;
    enableModalTitle: string;
    enableModalDesc: (name: string) => string;
    enableModalConfirm: string;
  };
  audit: {
    outcomeLabel: string;
    outcomeAria: string;
    outcomeAll: string;
    outcomeSuccess: string;
    outcomeOther: string;
    periodLabel: string;
    periodAria: string;
    searchAria: string;
    searchPlaceholder: string;
    title: string;
    subtitle: string;
    inspectorResizeLabel: string;
    colTime: string;
    colAction: string;
    colActor: string;
    colTarget: string;
    colResult: string;
    empty: string;
    logIdLabel: string;
    actorLabel: string;
    targetLabel: string;
    resultLabel: string;
    appendOnlyNotice: string;
  };
  settings: {
    title: string;
    backToConsole: string;
    /** The X at the right of the settings page heading; it does what backToConsole does. */
    close: string;
    navAriaLabel: string;
    /** Each settings menu item: its name in the rail and the title of its page. */
    sections: Record<
      | "account"
      | "display"
      | "policy"
      | "session"
      | "retention"
      | "delegates"
      | "terms"
      | "filterRules"
      | "server"
      | "inactivity"
      | "twoFactor"
      | "integrations",
      { title: string }
    >;
    languageLabel: string;
    languageHelp: string;
    languageAria: string;
    languageKo: string;
    languageEn: string;
    themeLabel: string;
    themeHelp: string;
    themeAria: string;
    themeLight: string;
    themeDark: string;
    signupEnabledLabel: string;
    signupEnabledHelp: string;
    invalidRetention: string;
    loadFailed: string;
    unsentNote: (count: number) => string;
    signupFailed: string;
    autoDeleteFailed: string;
    retentionFailed: string;
    sessionIdleLabel: string;
    sessionIdleHelp: string;
    sessionIdleAria: string;
    /** One idle timeout choice, e.g. `30분`, `1시간`. */
    durationLabel: (minutes: number) => string;
    sessionIdleFailed: string;
    sessionLoadFailed: string;
    inactivityLabel: string;
    inactivityHelp: string;
    inactivityAria: string;
    inactivityDays: (days: number) => string;
    inactivityModalTitle: string;
    inactivityModalDesc: (days: number) => string;
    inactivityModalConfirm: string;
    inactivityLoadFailed: string;
    inactivitySaveFailed: string;
    twoFactorAppLabel: string;
    twoFactorAppHelp: string;
    twoFactorUnavailable: string;
    twoFactorOffTitle: string;
    twoFactorOffDesc: string;
    twoFactorOffConfirm: string;
    twoFactorOnTitle: string;
    twoFactorOnDesc: string;
    twoFactorOnConfirm: string;
    twoFactorDeviceSection: string;
    twoFactorMethodSection: string;
    deviceRequiredLabel: string;
    deviceRequiredHelp: (registered: number, unregistered: number) => string;
    deviceRequiredOffNote: string;
    deviceRequiredOffTitle: string;
    deviceRequiredOffDesc: string;
    deviceRequiredOffConfirm: string;
    deviceRequiredOnTitle: string;
    deviceRequiredOnDesc: (unregistered: number) => string;
    deviceRequiredOnConfirm: string;
    twoFactorLoadFailed: string;
    twoFactorSaveFailed: string;
    mail: {
      heading: string;
      help: string;
      statusNone: string;
      statusUntested: string;
      statusAvailable: string;
      testedAt: string;
      serverRow: string;
      securityRow: string;
      accountRow: string;
      fromRow: string;
      caRow: string;
      caSaved: string;
      noAccount: string;
      passwordSaved: string;
      securityNames: Record<"TLS" | "STARTTLS" | "NONE", string>;
      register: string;
      edit: string;
      test: string;
      remove: string;
      smsHeading: string;
      smsHelp: string;
      editTitle: string;
      registerTitle: string;
      editDesc: string;
      editConfirm: string;
      hostLabel: string;
      portLabel: string;
      securityLabel: string;
      securityNoneWarning: string;
      usernameLabel: string;
      usernameHelp: string;
      passwordLabel: string;
      passwordKeepPlaceholder: string;
      fromAddressLabel: string;
      fromNameLabel: string;
      caLabel: string;
      caHelp: string;
      testTitle: string;
      testDesc: string;
      testToLabel: string;
      testConfirm: string;
      testFailures: Record<string, string>;
      removeTitle: string;
      removeDesc: string;
      removeConfirm: string;
      loadFailed: string;
      saveFailed: string;
      removeFailed: string;
      testFailed: string;
      /** What the send queue has done (ADR-0054). */
      outboxRow: string;
      outboxText: (queued: number, sent: number, failed: number) => string;
      outboxLastFailure: string;
      outboxFailures: Record<string, string>;
    };
    passwordCurrentLabel: string;
    passwordNewLabel: string;
    passwordConfirmLabel: string;
    passwordPolicyHelp: string;
    passwordMismatch: string;
    passwordSubmit: string;
    passwordChangeFailed: string;
    serverVersionLabel: string;
    serverVersionHelp: string;
    masterKeyLabel: string;
    masterKeyHelp: string;
    storageLabel: string;
    storageHelp: string;
    clientAddressLabel: string;
    clientAddressHelp: string;
    /** No proxy is trusted: the forwarding header is never read. */
    clientAddressDirect: string;
    /** The proxies whose forwarding header is believed, joined for display. */
    clientAddressProxies: (list: string) => string;
    clientAddressIgnored: string;
    serverInfoLoadFailed: string;
    passwordCurrentWrong: string;
    /** The eye button beside a password field, named after the field. */
    passwordShow: (field: string) => string;
    passwordHide: (field: string) => string;
  };
  /** The account page under 설정 > 계정 (issue #62). */
  account: {
    profileTitle: string;
    nameLabel: string;
    emailLabel: string;
    phoneLabel: string;
    departmentLabel: string;
    passwordLabel: string;
    /** Shown where the account has no email or phone number on file. */
    notRegistered: string;
    avatarChange: string;
    avatarHelp: string;
    avatarDialogTitle: string;
    avatarCategoryLabel: string;
    avatarCategories: {
      human: string;
      critter: string;
      geo: string;
      pixel: string;
    };
    avatarDefaultName: string;
    avatarFaceName: (n: number) => string;
    avatarCritterName: (n: number) => string;
    avatarGeoName: (n: number) => string;
    avatarPixelName: (n: number) => string;
    avatarSave: string;
    avatarSaveFailed: string;
    profileEdit: string;
    profileSave: string;
    profileSaveFailed: string;
    profileEditPasswordHelp: string;
    passwordChangeButton: string;
    passwordDialogTitle: string;
    passwordSessionsEndNote: string;
    /** The proof of the email address on file (issue #93, ADR-0054). */
    emailVerification: {
      verified: string;
      unverified: string;
      verifyButton: string;
      title: string;
      desc: (address: string) => string;
      sendButton: string;
      resendButton: string;
      resendWait: (seconds: number) => string;
      queued: string;
      sent: string;
      failed: string;
      codeLabel: string;
      confirmButton: string;
      close: string;
      wrongCode: (left: number) => string;
      wrongCodeNoneLeft: string;
      requestFailed: string;
      confirmFailed: string;
      loadFailed: string;
    };
    permissionsTitle: string;
    permissionsNone: string;
    groupsTitle: string;
    groupsEmpty: string;
    activityTitle: string;
    activityEmpty: string;
    activityShowMore: string;
    activityLoadFailed: string;
    activityMoreFailed: string;
    activityFailedResult: string;
    activityFallback: string;
    logoutFailed: string;
    today: string;
    yesterday: string;
    /** Sunday first, as `Date#getDay` counts. */
    weekdays: readonly string[];
    /** The lines under an activity entry; the server names only a fixed set of keys. */
    detail: {
      changedLabel: string;
      changeLabel: string;
      reasonLabel: string;
      endedSessionsLabel: string;
      fields: Record<
        "name" | "email" | "phone" | "department" | "groupName" | "groupDescription" | "groupLeader",
        string
      >;
      avatarDefault: string;
      endedSessions: (consoleCount: number, appCount: number) => string;
    };
    loadFailed: string;
    /** `action` is the audit action code; unknown ones fall back to `activityFallback`. */
    actions: Record<string, string>;
  };
}

/** `30분`, `1시간`, `1시간 30분`. */
function koDuration(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${rest}분`;
  return rest === 0 ? `${hours}시간` : `${hours}시간 ${rest}분`;
}

/** `30 minutes`, `1 hour`, `3 hours`. */
function enDuration(minutes: number): string {
  const unit = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return unit(rest, "minute");
  return rest === 0 ? unit(hours, "hour") : `${unit(hours, "hour")} ${unit(rest, "minute")}`;
}

const KO_MESSAGES: ConsoleMessages = {
  common: {
    brandName: "Synapse Lab Console",
    checkingSession: "세션 확인 중...",
    refresh: "새로고침",
    close: "닫기",
    closeDetail: "상세 닫기",
    copy: "복사",
    cancel: "취소",
    processing: "처리 중...",
    contactReveal: "연락처 보기",
    contactHide: "가리기",
    contactRevealNote: "보면 감사 로그에 기록됩니다",
    contactRevealFailed: "연락처를 불러오지 못했습니다",
    query: "조회",
    pagerAria: "목록 페이지",
    pagerPrev: "이전",
    pagerNext: "다음",
    pagerPage: (page) => `${page}페이지`,
    periodPresetsAria: "빠른 기간 선택",
    periodAll: "전체",
    periodToday: "오늘",
    periodLastDays: (days) => `최근 ${days}일`,
    periodCustom: "직접 지정",
    periodApply: "적용",
    periodClear: "초기화",
    periodOrderError: "시작일이 종료일보다 늦습니다. 날짜를 다시 고르세요.",
    periodFrom: "시작일",
    periodTo: "종료일",
    none: "없음",
    logout: "로그아웃",
    sidebarResize: "사이드바 너비 조절",
    railCollapse: "사이드바 접기",
    railExpand: "사이드바 펼치기",
    railOpen: "사이드바 열기",
    navAriaLabel: "관리 메뉴",
    dragToResizeTitle: "드래그하여 너비 조절 (더블클릭 시 기본값 복원)",
    dismissNotice: "알림 닫기",
    screenLoadFailed: (screen) => `${screen} 화면을 불러오지 못했습니다.`,
    detailLoadFailed: (name) => `${name}의 상세 정보를 불러오지 못했습니다.`,
    reloadFailed: "처리한 뒤 화면을 다시 불러오지 못했습니다.",
    changeApplied: "요청한 변경은 서버에 적용되었습니다.",
    requestFailed: "요청 처리에 실패했습니다.",
  },
  login: {
    title: "Synapse Lab Console 로그인",
    subtitle: "관리자 역할이 부여된 계정으로 로그인합니다.",
    loginId: "아이디",
    password: "비밀번호",
    submit: "로그인",
    submitting: "확인 중...",
    fallbackError: "로그인에 실패했습니다. 다시 시도해 주세요.",
    idleSignedOut: "세션 만료 시간이 초과되었습니다.",
    rememberId: "아이디 저장",
    notice: {
      pendingTitle: "승인 대기 중입니다",
      pendingBody: "관리자가 가입 신청을 확인하고 있습니다. 승인되면 로그인할 수 있습니다.",
      rejectedTitle: "가입 신청이 반려되었습니다",
      rejectedReason: (reason) => `반려 사유: ${reason}`,
      resubmit: "다시 신청하기",
      revokedTitle: "계정이 비활성화되었습니다",
      revokedBody: "자세한 내용은 관리자에게 문의하세요.",
      dormantTitle: "오래 사용하지 않아 계정이 비활성화되었습니다",
      dormantBody:
        "활성화를 요청하면 관리자 또는 그룹 리더가 확인합니다. 승인되면 다시 로그인할 수 있습니다.",
      dormantReasonLabel: "요청 사유 (필수)",
      dormantSubmit: "활성화 요청",
      dormantPending: "활성화 요청을 보냈습니다. 승인되면 로그인할 수 있습니다.",
      dormantRejected: (reason) => `이전 요청이 반려되었습니다. 사유: ${reason}`,
      dormantFailed: "활성화 요청을 보내지 못했습니다.",
    },
    links: {
      label: "계정 도움말",
      signup: "회원가입",
      forgotPassword: "비밀번호 찾기",
      forgotLoginId: "아이디 찾기",
    },
  },
  rail: {
    info: "정보",
    infoSoon: "정보 (추후 제공)",
    permissionsMore: (first, more) => `${first} 외 ${more}`,
    groups: {
      inbox: "결재함",
      content: "콘텐츠 통제",
      operations: "운영",
    },
    tabs: {
      pending: "계정·그룹 결재",
      reviews: "스킬 결재",
      history: "처리 이력",
      users: "사용자",
      groups: "그룹",
      skills: "스킬",
      audit: "감사 로그",
      settings: "설정",
    },
    pendingBadge: (count) => `대기 ${count}건`,
  },
  history: {
    title: "처리 이력",
    subtitle: "사용자와 스킬의 승인, 반려, 철회, 차단, 삭제와 스킬 사용 권한 변경 내역을 확인합니다.",
    inspectorResizeLabel: "처리 이력 상세 패널 너비 조절",
    searchAria: "대상 아이디 또는 이름 검색",
    searchPlaceholder: "아이디, 이름, 스킬 이름 검색",
    actionFilterAria: "처리 종류 필터",
    actionFilterLabel: "처리",
    targetFilterLabel: "대상",
    periodFilterLabel: "기간",
    periodFilterAria: "기간 필터",
    allActions: "전체",
    colKind: "종류",
    colTime: "처리 시각",
    colAction: "처리",
    colTarget: "대상",
    empty: "조건에 맞는 처리 이력이 없습니다.",
    deletedAccount: "삭제된 사용자",
    systemActor: "시스템",
    loginIdLabel: "아이디",
    departmentLabel: "부서",
    timelineTitle: "처리 흐름",
    selectedMarker: "선택",
    selectedTitle: "선택한 처리",
    timeLabel: "처리 시각",
    reasonLabel: "사유",
    nameLabel: "이름",
    purposeLabel: "사용 목적",
    emailLabel: "이메일",
    phoneLabel: "전화번호",
    submittedAtLabel: "신청 시각",
    applicationTitle: (kind) => `${kind} 내용`,
    applicationMissing: "기록 기능을 도입하기 전의 신청이라 신청 내용이 남아 있지 않습니다.",
    applicationWiped: "삭제된 사용자라 신청 내용이 남아 있지 않습니다.",
    flowShowAll: (count) => `전체 보기 (${count}건)`,
    flowCollapse: "접기",
    profileChangeLabel: "정보 변경",
    profileChangeFields: "바뀐 항목",
    flowEmpty: "처리 이력이 없습니다.",
    deleteCount: (count) => `처리 이력 ${count}건이 함께 삭제됩니다.`,
    actorLabel: "처리자",
    openUser: "사용자 상세로 이동",
    loadFailed: "처리 이력을 불러오지 못했습니다.",
    detailLoadFailed: "처리 흐름을 불러오지 못했습니다.",
    deleteButton: "처리 이력 삭제",
    deleteBlockedPending: "대기 중인 신청이 있어 삭제할 수 없습니다. 먼저 승인하거나 반려하세요.",
    deleteBlockedSelf: "자기 계정의 처리 이력은 삭제할 수 없습니다.",
    deleteTitle: "처리 이력 삭제",
    deleteSignupDesc: (name) =>
      `${name}의 가입 신청 정보와 처리 이력을 모두 삭제합니다. 같은 아이디로 다시 가입할 수 있게 됩니다. 삭제하면 되돌릴 수 없습니다.`,
    deleteHistoryDesc: (name) =>
      `${name}의 처리 이력만 삭제합니다. 계정은 그대로 유지됩니다. 삭제하면 되돌릴 수 없습니다.`,
    deleteDeletedDesc: "삭제된 사용자의 남은 처리 이력을 삭제합니다. 삭제하면 되돌릴 수 없습니다.",
    deleteConfirm: "삭제 확정",
    deleteFailed: (name) => `${name}의 처리 이력을 삭제하지 못했습니다.`,
    targetFilterAria: "대상 필터",
    targetUsers: "사용자",
    targetSkills: "스킬",
    targetGroups: "그룹",
    groupLabel: "그룹",
    leaderLabel: "그룹 리더",
    openGroup: "그룹 상세로 이동",
    groupDeleted: "삭제된 그룹",
    publisherLabel: "게시자",
    versionLabel: "버전",
    openSkill: "스킬 상세로 이동",
    skillDeleted: "삭제된 스킬",
    deleteSkillDesc: (name) =>
      `${name}은(는) 승인된 버전이 없어 스킬, 버전 데이터, 처리 이력을 모두 삭제합니다. 같은 이름으로 다시 게시할 수 있게 됩니다. 삭제하면 되돌릴 수 없습니다.`,
    deleteSkillHistoryDesc: (name) =>
      `${name}의 처리 이력과 반려되었거나 취소된 버전의 데이터를 삭제합니다. 스킬과 승인되었거나 차단된 버전은 유지됩니다. 삭제하면 되돌릴 수 없습니다.`,
  },
  reviews: {
    kindAria: "구분 필터",
    kindAll: "전체",
    kindFilterLabel: "구분",
    periodLabel: "기간",
    periodAria: "기간 필터",
    title: "스킬 결재",
    subtitle: "게시자가 공유를 요청한 스킬 버전을 확인하고 승인하거나 반려합니다.",
    inspectorResizeLabel: "스킬 결재 상세 패널 너비 조절",
    searchAria: "스킬 이름 또는 게시자 검색",
    searchPlaceholder: "스킬 이름 또는 게시자 아이디 검색",
    colName: "스킬명",
    colPublisher: "게시자",
    colKind: "구분",
    colScripts: "검토 결과",
    colRequestedAt: "요청 시각",
    empty: "대기 중인 공유 요청이 없습니다.",
    emptyAll: "대기 중인 요청이 없습니다.",
    scriptsBadge: "스크립트 포함",
    publisherLabel: "게시자",
    versionLabel: "버전",
    requestedAtLabel: "요청 시각",
    releaseNotesLabel: "릴리스 노트",
    descriptionLabel: "설명",
    changesLabel: "직전 승인 버전 대비",
    comparedWith: (versionId) => `비교 기준 ${versionId}`,
    noBaseline: "비교할 승인 버전이 없어 모든 파일이 새 파일입니다.",
    changeSummary: (added, changed, removed) => `추가 ${added}, 변경 ${changed}, 삭제 ${removed}`,
    added: "추가",
    changed: "변경",
    removed: "삭제",
    scopeLabel: "공유 범위",
    scopeNone: "없음 (모든 승인 사용자에게 공유)",
    scopeHelp: "게시자가 지정한 배포 범위로 승인됩니다. 그룹 지정 스킬은 각 그룹 리더가 독립적으로 결재합니다.",
    scopeTargetGroup: "결재 대상 그룹",
    groupReviewPending: "대기",
    groupReviewApproved: "승인",
    groupReviewRejected: "반려",
    groupReviewWithdrawn: "취소",
    approve: "승인 확정",
    reject: "반려 사유 입력",
    ownerInactive: (statusText) =>
      `게시자가 활성 상태가 아니어서 승인할 수 없습니다 (${statusText}). 반려하거나 소유자를 변경하세요.`,
    contributionBadge: "소유자가 아닌 사용자의 버전",
    contributionNote: (ownerName, ownerLoginId) =>
      `소유자가 아닌 사용자가 올린 버전입니다. 소유자 ${ownerName || "-"} (${ownerLoginId})이(가) 기여를 허용한 스킬이라 소유자의 별도 승인 없이 관리자가 결정합니다.`,
    ownerLabel: "소유자",
    baseLabel: "기준 버전",
    baseValue: (number, id) => (number ? `v${number}` : id),
    baseOutdatedWarning: (base, latest) =>
      `기준 버전(${base})이 최신 승인 버전(${latest})과 다릅니다. 최신 변경이 반영되지 않았을 수 있으니 내용을 비교해 확인하세요.`,
    kindDeletion: "폐기",
    deletionEmpty: "대기 중인 폐기 요청이 없습니다.",
    deletionColOwner: "소유자",
    deletionColReason: "사유",
    deletionOwnerLabel: "소유자",
    deletionRequesterLabel: "요청자",
    deletionReasonLabel: "폐기 사유",
    deletionImpactLabel: "영향",
    deletionImpact: (installers, downloads) =>
      `내려받은 사용자 ${installers}명, 내려받은 횟수 ${downloads}회`,
    deletionPendingVersion:
      "검토 대기 중인 버전이 있습니다. 폐기를 승인하면 그 버전은 취소됩니다.",
    deletionNotice:
      "폐기를 승인하면 스킬이 삭제됩니다. 이미 설치한 사용자는 상태 조회에서 폐기를 알게 됩니다. 되돌릴 수 없습니다.",
    deletionApprove: "폐기 승인",
    deletionApproveTitle: "스킬 폐기 승인",
    deletionApproveDesc: (name) =>
      `${name}을(를) 폐기합니다. 이 작업은 되돌릴 수 없으므로 관리자 비밀번호를 다시 확인합니다.`,
    deletionApproveConfirm: "폐기 확정",
    deletionApproveFailed: (name) => `${name} 폐기 요청을 승인하지 못했습니다.`,
    deletionRejectTitle: "폐기 요청 반려",
    deletionRejectDesc: (name) =>
      `${name}의 폐기 요청을 반려합니다. 스킬은 유지되고 입력한 사유는 소유자에게 보입니다.`,
    deletionRejectFailed: (name) => `${name} 폐기 요청을 반려하지 못했습니다.`,
    deletionLoadFailed: "대기 중인 폐기 요청을 불러오지 못했습니다.",
    deletionAlreadyDecided: "이미 처리되었거나 취소된 요청입니다. 목록을 다시 불러왔습니다.",
    rejectTitle: "공유 요청 반려",
    rejectDesc: (name) => `${name}의 공유 요청을 반려합니다. 입력한 사유는 게시자에게 보입니다.`,
    rejectConfirm: "반려 확정",
    rejectFailed: (name) => `${name} 공유 요청을 반려하지 못했습니다.`,
    openFailed: (name) => `${name} 공유 요청을 열지 못했습니다.`,
    alreadyDecided: "이미 처리되었거나 취소된 요청입니다. 목록을 다시 불러왔습니다.",
    loadFailed: "대기 중인 공유 요청을 불러오지 못했습니다.",
    detailLoadFailed: "공유 요청 상세를 불러오지 못했습니다.",
    approveFailed: (name) => `${name} 공유 요청을 승인하지 못했습니다.`,
    colSelect: "선택",
    selectAria: (name) => `${name} 선택`,
    bulkApprove: (count) => `선택 승인 (${count})`,
    bulkRefused: (refused, total) => `공유 요청 ${total}건 중 ${refused}건을 승인하지 못했습니다.`,
    bulkRefusedList: (names) =>
      `대상: ${names.slice(0, 3).join(", ")}${names.length > 3 ? ` 외 ${names.length - 3}건` : ""}`,
    bulkMixedReason: "요청마다 승인하지 못한 이유가 다릅니다.",
    bulkAction: "목록을 확인한 뒤 다시 시도해 주세요.",
    bulkApproveFailed: (count) => `선택한 공유 요청 ${count}건을 일괄 승인하지 못했습니다.`,
    bulkDeletionTitle: "폐기 요청 포함 선택 승인",
    bulkDeletionDesc: (deletions, others) =>
      `폐기 요청 ${deletions}건을 승인하면 해당 스킬이 바로 폐기되며 되돌릴 수 없습니다.` +
      (others > 0 ? ` 공유 요청 ${others}건도 함께 승인합니다.` : ""),
    bulkDeletionConfirm: "선택 승인 확정",
    bulkRefusedAny: (refused, total) => `선택한 요청 ${total}건 중 ${refused}건을 승인하지 못했습니다.`,
    scanWarningBadge: (count) => `경고 ${count}건`,
    scanWarningTitle: (count) => `비밀 정보로 보일 수 있는 내용 ${count}건`,
    scanWarningHelp:
      "경고 동작인 필터 규칙에 걸렸습니다. 파일을 열어 실제 비밀인지 확인한 뒤 승인 여부를 정하세요. 값은 저장되지 않아 파일·줄·규칙만 보입니다.",
    scanWarningMore: (count) => `외 ${count}건`,
  },
  userSearch: {
    placeholder: "이름 또는 아이디로 검색",
    listAria: (label) => `${label} 결과`,
    clearAria: (label) => `${label} 선택 해제`,
    searching: "검색 중...",
    empty: "일치하는 사용 승인 사용자가 없습니다.",
    more: "더 있습니다. 검색어를 더 입력하세요.",
    failed: "사용자를 검색하지 못했습니다. 다시 입력해 주세요.",
  },
  delegates: {
    userTitle: "사용자 승인 대리자",
    skillTitle: "스킬 승인 대리자",
    empty: "지정한 대리자가 없습니다.",
    untilPrefix: "",
    untilSuffix: "까지",
    untilReleased: "해제할 때까지",
    untilLabel: "종료일(선택)",
    untilAria: (kind) => `${kind} 종료일`,
    searchAria: (kind) => `${kind} 검색`,
    oneself: "본인",
    alreadyAppointed: "이미 지정됨",
    appoint: "대리자 지정",
    appointAria: (kind) => `${kind} 지정`,
    appointDesc: (loginId, kind, until) =>
      `${loginId}를 ${kind}로 지정합니다. ${
        until ? `${until} 23:59까지 유효합니다.` : "해제할 때까지 유지됩니다."
      } 대리자는 자기 계정으로 콘솔에 로그인해 대기 중인 요청을 승인하거나 반려할 수 있습니다.`,
    appointConfirm: "지정 확정",
    appointFailed: (loginId) => `${loginId} 계정을 대리자로 지정하지 못했습니다.`,
    release: "해제",
    releaseAria: (loginId, kind) => `${loginId} ${kind} 해제`,
    releaseTitle: "대리자 해제",
    releaseDesc: (loginId, kind) =>
      `${loginId}의 ${kind} 지정을 해제합니다. 다음 요청부터 권한이 없습니다.`,
    releaseConfirm: "해제 확정",
    releaseFailed: (loginId) => `${loginId} 계정의 대리자 지정을 해제하지 못했습니다.`,
    loadFailed: "대리자 목록을 불러오지 못했습니다.",
  },
  termsVersions: {
    intro: "가입 화면에는 배포 중인 약관이 표시됩니다. 배포 전 약관만 편집할 수 있습니다.",
    add: "약관 추가",
    systemAuthor: "서버",
    sectionPublished: "배포 중",
    sectionUnpublished: "배포 전",
    sectionUnpublishedHint: "배포 순번은 배포할 때 정해집니다",
    sectionRetired: "배포 이력",
    emptyUnpublished: "저장해 둔 약관이 없습니다. \"약관 추가\"로 작성하세요.",
    emptyRetired: "배포가 끝난 약관이 없습니다.",
    metaPublished: (written, since) => `작성 ${written} · 배포 ${since}부터`,
    metaUnpublished: (written) => `작성 ${written}`,
    metaRetired: (written, from, to) => `작성 ${written} · 배포 ${from} ~ ${to}`,
    seqAria: (seq) => `배포 순번 ${seq}`,
    toggleAria: (version, open) => `${version} 본문 ${open ? "접기" : "펼치기"}`,
    textAria: (version) => `${version} 약관 본문`,
    inForceNote: "배포 중인 약관은 수정하거나 삭제할 수 없습니다. 바꾸려면 새 약관을 추가해 배포하세요.",
    retiredNote: "배포가 끝난 약관은 수정할 수 없고 다시 배포할 수 없습니다.",
    edit: "편집",
    publish: "배포",
    deleteAria: (version) => `${version} 삭제`,
    deleteBlocked: "배포 중인 약관은 삭제할 수 없습니다",
    addTitle: "약관 추가",
    editTitle: (version) => `약관 편집 · ${version}`,
    addHelp: "배포하기 전까지는 수정할 수 있고, 배포 순번은 배포할 때 정해집니다.",
    editHelp: "배포하기 전까지는 수정할 수 있습니다. 배포하면 더는 수정할 수 없습니다.",
    versionLabel: "버전",
    versionHint: "1~40자, 이미 있는 이름은 쓸 수 없습니다. 순서와는 무관한 이름입니다.",
    latestWritten: (version) => `가장 최근에 작성한 약관 ${version}`,
    textLabel: "약관 내용",
    textHint: "글자 그대로 표시됩니다(서식·링크 없음). 1~10,000자.",
    save: "저장",
    saveAndPublish: "저장 후 배포",
    publishTitle: (version) => `${version}을(를) 배포할까요?`,
    publishDesc: (version, seq, inForce) =>
      inForce
        ? `${version}을(를) 배포하면 배포 순번 ${seq}번이 부여되고, 지금 배포 중인 ${inForce}은(는) 이력으로 옮겨져 다시 배포할 수 없습니다.`
        : `${version}을(를) 배포하면 배포 순번 ${seq}번이 부여됩니다.`,
    publishWarning:
      "가입 중이던 사용자는 약관을 다시 받습니다. 이미 동의한 사용자에게는 영향이 없습니다.",
    otherUnpublished: (versions) => `배포 전인 ${versions}은(는) 그대로 배포 전으로 남습니다.`,
    publishConfirm: "배포",
    deleteTitle: (version) => `${version}을(를) 삭제할까요?`,
    deleteDescUnpublished: "배포한 적 없는 약관이라 배포 순번에는 영향이 없습니다. 삭제한 약관은 복구할 수 없습니다.",
    deleteDescRetired: (seq) =>
      `삭제한 약관은 복구할 수 없고, 배포 순번 ${seq}번은 다시 쓰지 않습니다. 이 약관에 동의한 사용자의 동의 기록(본문 사본)은 그대로 남습니다.`,
    deleteConfirm: "삭제",
    loadFailed: "약관 목록을 불러오지 못했습니다.",
    saveFailed: "약관을 저장하지 못했습니다.",
    publishFailed: "약관을 배포하지 못했습니다.",
    deleteFailed: "약관을 삭제하지 못했습니다.",
  },
  filterRules: {
    builtinTitle: "기본 규칙",
    customTitle: "사용자 규칙",
    actions: {
      REJECT: { label: "차단", hint: "걸리면 자동 반려합니다. 승인 대기에 오르지 않습니다." },
      WARN: {
        label: "경고",
        hint: "요청은 받아 승인 대기로 두고, 관리자에게 규칙·파일·줄을 경고로 보여 줍니다. 승인 여부는 관리자가 정합니다.",
      },
      OFF: { label: "해제", hint: "이 규칙으로 검사하지 않습니다." },
    },
    actionGroupAria: (name) => `${name} 동작`,
    switchAria: (name) => `${name} 검사`,
    actionColumn: "필터 동작",
    legend: {
      REJECT: { label: "차단", hint: "걸리면 자동 반려합니다. 승인 대기에 오르지 않습니다." },
      WARN: {
        label: "경고",
        hint: "요청은 받아 승인 대기로 두고, 관리자에게 규칙·파일·줄을 경고로 보여 줍니다. 승인 여부는 관리자가 정합니다.",
      },
      OFF: { label: "토글 끔", hint: "이 규칙으로 검사하지 않습니다(해제). 켜면 차단·경고를 고를 수 있습니다." },
    },
    matchTypes: { TEXT: "글자 그대로", REGEX: "정규식" },
    caseInsensitive: "대소문자 무시",
    caseSensitive: "대소문자 구분",
    editExceptions: "예외 편집",
    viewExceptions: "예외 보기",
    hideDetails: "접기",
    edit: "수정",
    remove: "삭제",
    add: "추가",
    addAria: "규칙 추가",
    editorAddTitle: "규칙 추가",
    editorEditTitle: "규칙 수정",
    nameLabel: "이름",
    matchTypeLabel: "입력 방식",
    patternLabel: "패턴",
    descriptionLabel: "설명(선택)",
    actionLabel: "동작",
    regexExample: "정규식 예시",
    commonWordHint:
      "흔한 단어(password= 등)는 경고를 권합니다. 차단하면 설명서의 예시도 반려됩니다. 시험으로 오탐이 적은 것을 확인한 뒤 차단으로 올리세요.",
    regexHint:
      "앞뒤 조건(look-around)과 역참조는 쓸 수 없습니다. 정규식 예시는 비밀번호 대입문에서 값이 있을 때만 잡습니다.",
    save: "저장",
    cancel: "취소",
    allowTitle: "예외 목록",
    allowHelpIntro:
      "규칙에 걸렸지만 실제 비밀 정보가 아닌 것을 여기에 등록하면, 다음 검사부터 이 규칙이 그것을 건너뜁니다.",
    allowHelpKinds: {
      VALUE:
        "걸린 글자를 그대로 적습니다. 글자가 완전히 같을 때만 건너뜁니다. 예를 들어 설명서에 예시로 넣은 키가 여기에 해당합니다.",
      PATH: "이 위치의 파일은 이 규칙으로 검사하지 않습니다. 예를 들어 skills/*/docs/** 는 모든 스킬의 docs 폴더입니다. * 는 폴더 한 단계, ** 는 그 아래 전부를 뜻합니다.",
    },
    allowKindAria: "예외 종류",
    allowKinds: { VALUE: "값", PATH: "경로" },
    allowValuePlaceholder: "문서의 예시 키",
    allowPathPlaceholder: "skills/*/docs/**",
    allowAdd: "추가",
    allowRemove: "예외 삭제",
    allowSave: "저장",
    testTitle: "시험",
    testHelp: "샘플은 서버에 저장되거나 기록되지 않습니다.",
    testSampleLabel: "샘플 텍스트",
    testPathLabel: "경로(선택)",
    testRun: "시험",
    testNoMatch: "맞는 곳이 없습니다.",
    testResult: (count, truncated) =>
      `${count}곳이 맞습니다${truncated ? "(처음 200곳만 표시)" : ""}.`,
    testAllowed: "예외",
    lineLabel: (line) => `${line}줄`,
    actionTitle: "동작 변경",
    actionDesc: (name, from, to) => `${name} 규칙의 동작을 ${from}에서 ${to}(으)로 바꿉니다.`,
    lowerWarning: "보안 수준이 낮아집니다. 이 종류의 내용이 배포될 수 있습니다.",
    createTitle: "규칙 추가",
    createDesc: (name) => `${name} 규칙을 추가합니다.`,
    updateTitle: "규칙 수정",
    updateDesc: (name) => `${name} 규칙을 고칩니다.`,
    allowConfirmTitle: "예외 변경",
    allowConfirmDesc: (name, count) => `${name} 규칙의 예외를 ${count}개로 바꿉니다.`,
    deleteTitle: "규칙 삭제",
    deleteDesc: (name) => `${name} 규칙을 삭제합니다. 다음 확정부터 검사하지 않습니다.`,
    confirm: "적용",
    deleteConfirm: "삭제",
    loadFailed: "필터 규칙을 불러오지 못했습니다.",
    changeFailed: (name) => `${name} 규칙을 바꾸지 못했습니다.`,
    createFailed: "규칙을 추가하지 못했습니다.",
    deleteFailed: (name) => `${name} 규칙을 삭제하지 못했습니다.`,
    testFailed: "시험하지 못했습니다.",
  },
  retention: {
    approvalsTitle: "결재 기록",
    autoDeleteLabel: "자동 삭제",
    autoDeleteHelp:
      "반려되었거나 처리되지 않은 가입 신청, 반려되었거나 취소된 계정 폐기 신청과 스킬 요청(공유·폐기)을 아래 보존 기간이 지난 뒤 삭제합니다. 대기 중인 요청, 승인된 사용자와 스킬 버전, 감사 로그는 삭제하지 않습니다.",
    userApprovalLabel: "사용자 결재 보존 기간",
    userApprovalHelp: "가입 신청과 계정 폐기 신청에 적용합니다. 1일부터 365일까지 입력합니다.",
    skillApprovalLabel: "스킬 결재 보존 기간",
    skillApprovalHelp: "스킬 공유 요청과 폐기 요청에 적용합니다. 1일부터 365일까지 입력합니다.",
    notificationsTitle: "사용자 알림 (항상 적용)",
    notificationsHelp:
      "자동 삭제 설정과 관계없이 지웁니다. 지우지 않으면 사용자 수만큼 계속 쌓이므로 끌 수 없습니다.",
    readLabel: "읽은 알림",
    readHelp: "읽은 때부터 센 기간입니다. 1일부터 365일까지 입력합니다.",
    unreadLabel: "읽지 않은 알림",
    unreadHelp: "받은 때부터 센 기간입니다. 1일부터 365일까지 입력합니다.",
    daysSuffix: "일",
    afterDaysSuffix: "일 뒤 삭제",
    confirmTitle: "삭제 범위 확대",
    confirmDesc: (w) => {
      const parts: string[] = [];
      if (w.enabled) {
        parts.push(
          `자동 삭제를 켜면 사용자 결재는 ${w.enabled.userDays}일, 스킬 결재는 ${w.enabled.skillDays}일이 지난 반려·미처리·취소된 기록이 다음 정리 때 삭제됩니다.`
        );
      }
      if (w.userDays !== undefined) {
        parts.push(
          `${w.userDays}일이 지난 반려·미처리 가입 신청과 반려·취소된 계정 폐기 신청이 다음 정리 때 삭제됩니다.`
        );
      }
      if (w.skillDays !== undefined) {
        parts.push(
          `${w.skillDays}일이 지난 반려·취소된 스킬 요청이 다음 정리 때 삭제됩니다.`
        );
      }
      if (w.readDays !== undefined) {
        parts.push(`읽은 지 ${w.readDays}일이 지난 알림이 다음 정리 때 삭제됩니다.`);
      }
      if (w.unreadDays !== undefined) {
        parts.push(`받은 지 ${w.unreadDays}일이 지난 읽지 않은 알림이 다음 정리 때 삭제됩니다.`);
      }
      return `저장하면 ${parts.join(" ")} 삭제한 데이터는 되돌릴 수 없습니다.`;
    },
    confirmButton: "저장 확정",
  },
  tempPassword: {
    title: "임시 비밀번호",
    description: (loginId) =>
      `${loginId} 계정의 비밀번호를 초기화하고 모든 세션을 종료했습니다. 다음 로그인 때 비밀번호를 바꿔야 합니다.`,
    onceOnly: (expiresAt) => `이 창을 닫으면 다시 볼 수 없습니다. 만료 ${expiresAt}`,
    copied: "복사했습니다.",
    copyFailed: "복사하지 못했습니다. 비밀번호를 선택해 직접 복사해 주세요.",
  },
  modal: {
    reasonLabel: "사유 (필수)",
    reasonPlaceholder: "감사 로그에 기록될 사유를 입력하세요",
    reauthLabel: "관리자 비밀번호 재확인 (필수)",
    reauthPlaceholder: "현재 관리자 비밀번호",
  },
  terms: {
    label: "약관 동의",
    view: "열람",
    viewAria: (version) => `약관 ${version} 열람`,
    heading: (version) => `약관 ${version}`,
    closeAria: "약관 닫기",
    notKept: "이 동의를 기록할 때 약관 본문을 보관하지 않아 볼 수 없습니다.",
  },
  pending: {
    periodLabel: "기간",
    periodAria: "기간 필터",
    searchAria: "신청자 아이디 또는 이름 검색",
    searchPlaceholder: "아이디, 이름 검색",
    title: "계정·그룹 결재",
    subtitle:
      "가입·폐기 신청과 그룹 생성·삭제 요청을 확인하고 승인하거나 사유를 적어 반려합니다.",
    bulkApprove: (count) => `선택 승인 (${count})`,
    inspectorResizeLabel: "계정·그룹 결재 상세 패널 너비 조절",
    colSelect: "선택",
    colLoginId: "아이디",
    colName: "이름",
    colRequestedAt: "신청 시각",
    selectAria: (loginId) => `${loginId} 선택`,
    empty: "승인 대기 중인 신청이 없습니다.",
    requestedAt: "신청 시각",
    department: "부서",
    purposeLabel: "사용 목적",
    approveConfirm: "승인 확정",
    rejectReasonBtn: "반려 사유 입력",
    approveFailed: (loginId) => `${loginId} 가입 신청을 승인하지 못했습니다.`,
    bulkRefused: (refused, total) => `가입 신청 ${total}건 중 ${refused}건을 승인하지 못했습니다.`,
    bulkRefusedList: (ids) =>
      `대상: ${ids.slice(0, 3).join(", ")}${ids.length > 3 ? ` 외 ${ids.length - 3}건` : ""}`,
    bulkMixedReason: "신청마다 승인하지 못한 이유가 다릅니다.",
    bulkAction: "목록을 확인한 뒤 다시 시도해 주세요.",
    bulkApproveFailed: (count) => `선택한 가입 신청 ${count}건을 일괄 승인하지 못했습니다.`,
    bulkDeletionTitle: "폐기 신청 포함 선택 승인",
    bulkDeletionDesc: (deletions, others) =>
      `계정 폐기 신청 ${deletions}건을 승인하면 계정이 바로 삭제되며 되돌릴 수 없습니다. ` +
      "소유한 스킬·아티팩트는 모두 함께 폐기됩니다. 다른 사용자에게 이관하려면 한 건씩 승인하세요." +
      (others > 0 ? ` 가입 신청 ${others}건도 함께 승인합니다.` : ""),
    bulkDeletionConfirm: "선택 승인 확정",
    bulkRefusedAny: (refused, total) => `선택한 신청 ${total}건 중 ${refused}건을 승인하지 못했습니다.`,
    rejectModalTitle: "가입 신청 반려",
    rejectModalDesc: (loginId) => `${loginId} 신청을 반려합니다.`,
    rejectModalConfirm: "반려 확정",
    kindFilterLabel: "구분",
    kindAria: "요청 구분 필터",
    kindAll: "전체",
    kindSignup: "신규",
    kindResubmit: "재신청",
    kindDeletion: "폐기",
    kindGroupCreate: "그룹 생성",
    kindGroupDelete: "그룹 삭제",
    kindReactivation: "활성화 요청",
    reactivationReasonLabel: "요청 사유",
    reactivationLastActive: "마지막 사용",
    reactivationNotice: "승인하면 계정이 바로 활성화되고 미접속 기간을 처음부터 다시 셉니다.",
    reactivationApprove: "활성화 승인",
    reactivationReject: "반려 (사유 입력)",
    reactivationRejectTitle: "활성화 요청 반려",
    reactivationRejectDesc: (loginId) =>
      `${loginId}의 활성화 요청을 반려합니다. 사유는 신청자가 다음 로그인 때 확인합니다.`,
    reactivationRejectConfirm: "반려 확정",
    reactivationApproveFailed: (loginId) => `${loginId} 활성화 요청을 승인하지 못했습니다.`,
    reactivationRejectFailed: (loginId) => `${loginId} 활성화 요청을 반려하지 못했습니다.`,
    kindDeviceReset: "기기 초기화",
    deviceResetReasonLabel: "요청 사유",
    deviceResetDeviceLabel: "등록된 기기",
    deviceResetNotice:
      "승인하기 전에 전화나 대면 등 이 시스템 밖에서 신청자 본인이 맞는지 확인하세요. 승인하면 등록된 기기가 지워지고 이 계정의 앱 로그인이 모두 끝납니다. 신청자는 새 PC에서 다시 로그인해 기기를 등록합니다.",
    deviceResetOwnRequest:
      "본인의 요청은 직접 결정할 수 없습니다. 다른 시스템 관리자가 결정합니다.",
    deviceResetNeedsSystemAdmin:
      "관리자 역할이 있는 계정의 요청은 시스템 관리자만 결정할 수 있습니다.",
    deviceResetApprove: "초기화 승인",
    deviceResetApproveTitle: "기기 초기화 승인",
    deviceResetApproveDesc: (loginId) =>
      `${loginId}의 등록된 기기를 지우고 앱 로그인을 모두 끝냅니다. 신청자가 본인인지 이미 확인했는지 다시 확인하세요.`,
    deviceResetApproveConfirm: "초기화 승인",
    deviceResetReject: "반려 (사유 입력)",
    deviceResetRejectTitle: "기기 초기화 요청 반려",
    deviceResetRejectDesc: (loginId) =>
      `${loginId}의 기기 초기화 요청을 반려합니다. 사유는 신청자가 다른 PC에서 로그인할 때 확인합니다.`,
    deviceResetRejectConfirm: "반려 확정",
    deviceResetApproveFailed: (loginId) => `${loginId} 기기 초기화 요청을 승인하지 못했습니다.`,
    deviceResetRejectFailed: (loginId) => `${loginId} 기기 초기화 요청을 반려하지 못했습니다.`,
    kindRecovery: "찾기 요청",
    recoveryKindPassword: "비밀번호",
    recoveryKindLoginId: "아이디",
    recoveryAskedLabel: "요청한 것",
    recoveryNoticePassword:
      "로그인 없이 열린 화면에서 접수된 요청입니다. 이름과 아이디가 맞았을 뿐 요청한 사람이 본인이라는 뜻은 아닙니다. 승인하기 전에 전화나 대면 등 이 시스템 밖에서 본인인지 확인하세요. 승인하면 비밀번호가 임시 비밀번호로 바뀌고 이 계정의 모든 세션이 끝납니다. 임시 비밀번호는 서버가 신청자에게 보내지 않으니 직접 전달해야 합니다.",
    recoveryNoticeLoginId:
      "로그인 없이 열린 화면에서 접수된 요청입니다. 이름(과 부서)이 맞았을 뿐 요청한 사람이 본인이라는 뜻은 아닙니다. 승인하기 전에 전화나 대면 등 이 시스템 밖에서 본인인지 확인하세요. 승인하면 아이디가 한 번 표시되며, 신청자에게 직접 전달해야 합니다.",
    recoveryOwnRequest: "본인의 요청은 직접 결정할 수 없습니다. 다른 관리자가 결정합니다.",
    recoveryNeedsSystemAdmin:
      "그룹장이나 대리 승인자인 계정의 요청은 시스템 관리자만 결정할 수 있습니다.",
    recoveryApprovePassword: "임시 비밀번호 발급",
    recoveryApproveLoginId: "아이디 확인",
    recoveryApproveTitlePassword: "임시 비밀번호 발급",
    recoveryApproveTitleLoginId: "아이디 전달",
    recoveryApproveDescPassword: (loginId) =>
      `${loginId}의 비밀번호를 임시 비밀번호로 바꾸고 모든 세션을 끝냅니다. 신청자가 본인인지 이미 확인했는지 다시 확인하세요.`,
    recoveryApproveDescLoginId: (loginId) =>
      `${loginId} 아이디를 한 번 보여 드립니다. 신청자가 본인인지 이미 확인했는지 다시 확인하세요.`,
    recoveryApproveConfirmPassword: "발급",
    recoveryApproveConfirmLoginId: "확인",
    recoveryReject: "반려 (사유 입력)",
    recoveryRejectTitle: "찾기 요청 반려",
    recoveryRejectDesc: (loginId) =>
      `${loginId}의 찾기 요청을 반려합니다. 계정은 바뀌지 않으며, 결과는 서버가 신청자에게 알리지 않습니다.`,
    recoveryRejectConfirm: "반려 확정",
    recoveryApproveFailed: (loginId) => `${loginId} 찾기 요청을 승인하지 못했습니다.`,
    recoveryRejectFailed: (loginId) => `${loginId} 찾기 요청을 반려하지 못했습니다.`,
    recoveryLoginIdTitle: "아이디",
    recoveryLoginIdDesc: (loginId) =>
      `${loginId} 계정의 아이디입니다. 신청자에게 이 시스템 밖에서 직접 전달하세요.`,
    recoveryLoginIdOnce: "이 창을 닫으면 요청 목록에서 사라지며, 아이디는 계정 목록에서 다시 볼 수 있습니다.",
    recoveryLoginIdClose: "닫기",
    colKind: "구분",
    colTarget: "대상",
    colInfo: "요청 정보",
    requestedGroupLabel: "희망 그룹",
    requestedGroupNone: "미지정",
    groupRequesterLabel: "요청자",
    groupDescriptionLabel: "설명",
    groupLeaderWantedLabel: "리더 희망",
    groupLeaderWantedYes: "요청자 본인을 초대 리더로 지정 희망",
    groupLeaderWantedNo: "리더 미지정으로 요청",
    groupLeaderAssignLabel: "승인 시 초대 리더",
    groupLeaderUnassigned: "미지정 (추후 지정)",
    groupReasonLabel: "요청 사유",
    groupCurrentLeaderLabel: "현재 리더",
    groupImpactLabel: "삭제 영향",
    groupImpactSummary: (members, skills, pendingSignups) =>
      `구성원 ${members}명 · 연결 스킬 ${skills}개 · 가입 대기 ${pendingSignups}건`,
    groupDeleteWarning:
      "그룹을 삭제하면 대기 중인 가입 신청은 미지정으로 전환되며, 이 그룹에만 배포되던 스킬은 전체 공개되지 않고 배포가 중단됩니다.",
    groupApproveCreate: "생성 승인",
    groupApproveDelete: "삭제 승인",
    groupApproveDeleteTitle: "그룹 삭제 요청 승인",
    groupApproveDeleteDesc: (name) =>
      `그룹 '${name}'을(를) 삭제합니다. 되돌릴 수 없으므로 관리자 비밀번호를 다시 확인합니다.`,
    groupApproveDeleteConfirm: "삭제 확정",
    groupApproveFailed: (name) => `그룹 요청 '${name}'을(를) 승인하지 못했습니다.`,
    groupRejectTitle: "그룹 요청 반려",
    groupRejectDesc: (name) => `'${name}' 그룹 요청을 반려합니다. 사유는 요청자에게 알림으로 전달됩니다.`,
    groupRejectConfirm: "반려 확정",
    groupRejectFailed: (name) => `그룹 요청 '${name}'을(를) 반려하지 못했습니다.`,
    groupRequesterInactiveNote: "요청자가 활성 상태가 아니어서 리더로 자동 지정할 수 없습니다.",
    deletionEmpty: "대기 중인 폐기 신청이 없습니다.",
    deletionColReason: "사유",
    deletionStatusLabel: "계정 상태",
    deletionRolesLabel: "관리자 역할",
    deletionOwnedLabel: "소유",
    deletionOwned: (skills, artifacts) => `스킬 ${skills}개, 아티팩트 ${artifacts}개`,
    deletionReasonLabel: "폐기 사유",
    deletionAdminNote:
      "관리자 역할이 있는 계정입니다. 승인하면 역할과 대리 승인 지정도 함께 해제됩니다.",
    deletionNotice:
      "승인하면 계정이 삭제되어 되돌릴 수 없습니다. 이름·부서·연락처 등 개인정보를 지우고, 같은 아이디로 다시 가입할 수 없습니다.",
    deletionApprove: "폐기 승인",
    deletionApproveTitle: "계정 폐기 승인",
    deletionApproveDesc: (loginId) =>
      `${loginId} 계정을 삭제하고 모든 세션을 종료합니다. 되돌릴 수 없습니다.`,
    deletionApproveConfirm: "폐기 확정",
    deletionApproveFailed: (loginId) => `${loginId} 폐기 신청을 승인하지 못했습니다.`,
    dispositionLabel: "소유 스킬·아티팩트 처리",
    dispositionDispose: "함께 폐기",
    dispositionTransfer: "다른 사용자에게 이관",
    transferTargetLabel: "이관 받을 사용자",
    transferSelf: "신청자 본인",
    deletionRejectTitle: "폐기 신청 반려",
    deletionRejectDesc: (loginId) =>
      `${loginId} 계정의 폐기 신청을 반려합니다. 사유는 신청자에게 알림으로 전달됩니다.`,
    deletionRejectFailed: (loginId) => `${loginId} 폐기 신청을 반려하지 못했습니다.`,
    deletionLoadFailed: "대기 중인 폐기 신청을 불러오지 못했습니다.",
    deletionAlreadyDecided: "이미 처리되었거나 취소된 신청입니다. 목록을 다시 불러왔습니다.",
  },
  users: {
    skillAccessFilterLabel: "스킬 사용",
    skillAccessFilterAria: "스킬 사용 필터",
    skillAccessFilterAll: "전체",
    searchAria: "사용자 아이디 또는 이름 검색",
    title: "사용자",
    subtitle: "사용자 계정 상태와 관리자 역할을 조회하고 철회·세션 종료를 실행합니다.",
    inspectorResizeLabel: "사용자 상세 패널 너비 조절",
    summaryTotalLabel: "총",
    summaryTotalCount: (count) => `${count}명`,
    summaryActive: "활성화",
    summaryInactive: "비활성화",
    summaryDeleted: "폐기",
    lockedBannerBadge: (count) => `일시 잠금 ${count}명`,
    lockedBannerHelp: "로그인 실패가 반복되어 일시 잠금 상태인 계정이 있습니다.",
    searchPlaceholder: "아이디 또는 이름 검색",
    statusFilterAria: "상태 필터",
    statusFilterLabel: "상태",
    statusAll: "전체",
    colLoginId: "아이디",
    colName: "이름",
    colStatus: "상태",
    colRoles: "역할",
    colLastLogin: "최근 접속",
    empty: "조건에 맞는 사용자가 없습니다.",
    deptLabel: "부서",
    groupsLabel: "소속 그룹",
    twoFactorDeviceLabel: "2차 인증 기기",
    twoFactorDeviceNone: "등록 안 됨",
    twoFactorDeviceLocked: "승인 잠금 중",
    twoFactorReset: "2차 인증 기기 초기화",
    twoFactorResetModalTitle: "2차 인증 기기 초기화",
    twoFactorResetModalDesc: (loginId) =>
      `${loginId}의 등록된 기기를 지우고 대기 중인 인증 요청을 끝냅니다. 기기를 잃어버렸거나 클라이언트를 다시 설치한 경우에 쓰며, 사용자는 설정에서 새 기기를 등록해야 합니다. 본인이 맞는지 확인한 뒤에 진행하세요.`,
    twoFactorResetModalConfirm: "초기화",
    requestedGroupLabel: "희망 그룹",
    leaderBadge: "리더",
    sessionsLabel: "활성 세션",
    purposeLabel: "사용 목적",
    emailLabel: "이메일",
    phoneLabel: "전화번호",
    reinstate: "활성화",
    reinstateFailed: (loginId) => `${loginId} 계정을 활성화하지 못했습니다.`,
    resetPassword: "비밀번호 초기화",
    resetPasswordFailed: (loginId) => `${loginId} 계정의 비밀번호를 초기화하지 못했습니다.`,
    revokeSessions: "세션 강제 종료",
    revokeSessionsFailed: (loginId) => `${loginId} 계정의 세션을 종료하지 못했습니다.`,
    unlock: "잠금 해제",
    unlockFailed: (loginId) => `${loginId} 계정의 잠금을 해제하지 못했습니다.`,
    revoke: "비활성화",
    delete: "삭제",
    skillAccessLabel: "스킬 사용",
    skillAccessAllowed: "허용",
    skillAccessBlocked: "차단됨",
    skillAccessReason: "차단 사유",
    skillAccessOff: "스킬 사용 차단",
    skillAccessOn: "스킬 사용 허용",
    skillAccessOffModalTitle: "스킬 사용 차단",
    skillAccessOffModalDesc: (loginId) =>
      `${loginId}의 스킬 검색, 내려받기, 게시를 차단합니다. 로그인과 아티팩트는 계속 쓸 수 있고, 이미 받은 파일은 회수되지 않습니다.`,
    skillAccessOffModalConfirm: "차단 확정",
    skillAccessOnModalTitle: "스킬 사용 허용",
    skillAccessOnModalDesc: (loginId) => `${loginId}의 스킬 사용을 다시 허용합니다.`,
    skillAccessOnModalConfirm: "허용 확정",
    skillAccessBadge: "스킬 차단",
    revokedReasonLabel: "비활성화 구분",
    revokedReasonAdmin: "관리자 처리",
    revokedReasonInactivity: "장기 미접속 (자동)",
    lastActiveLabel: "마지막 사용",
    adminRolesHeading: "관리자 역할",
    revokeModalTitle: "사용자 비활성화",
    revokeModalDesc: (loginId) => `${loginId}의 모든 세션이 즉시 종료됩니다.`,
    revokeModalConfirm: "비활성화 확정",
    deleteModalTitle: "사용자 영구 삭제",
    deleteModalDesc: (loginId) =>
      `${loginId} 계정을 삭제하고 개인정보를 지웁니다. 복구할 수 없습니다.`,
    deleteModalConfirm: "영구 삭제",
    rolesModalTitle: "관리자 역할 변경",
    rolesModalDesc: (loginId, nextRolesText) =>
      `${loginId}의 관리자 역할을 [${nextRolesText}](으)로 변경합니다.`,
    rolesModalConfirm: "역할 저장",
  },
  skills: {
    statusFilterLabel: "상태",
    title: "스킬",
    subtitle: "암호화 보관된 사내 스킬 번들을 감사 열람하고, 위험 버전을 차단하거나 소유자를 변경합니다.",
    inspectorResizeLabel: "스킬 상세 패널 너비 조절",
    summaryTotalLabel: "총",
    summaryTotalCount: (count) => `${count}개`,
    summaryActive: "활성화",
    summaryInactive: "비활성화",
    summaryDeleted: "폐기",
    blockedBannerBadge: (count) => `차단된 버전 ${count}건`,
    blockedBannerHelp: "정책·보안 사유로 배포가 차단된 버전이 포함되어 있습니다.",
    searchPlaceholder: "스킬 이름 검색",
    searchAria: "스킬 이름 검색",
    statusFilterAria: "스킬 상태 필터",
    filterAll: "전체",
    filterActive: "활성화",
    filterDisabled: "비활성화",
    filterDeleted: "폐기",
    colName: "스킬명",
    colOwner: "소유자",
    colVersion: "버전",
    scopeLabel: "배포 범위",
    scopeOrg: "전체",
    scopeGroups: "지정 그룹",
    scopeNoneDeployed: "배포 대상 없음 (비공개)",
    scopeEdit: "범위 변경",
    scopeSave: "범위 저장",
    scopeCancel: "취소",
    scopeLeaderExclude: (groupName) => `${groupName} 배포 제외`,
    scopeLeaderInclude: (groupName) => `${groupName} 배포 포함`,
    scopeEmptyGroupsError: "배포할 그룹을 하나 이상 선택하세요.",
    scopeUpdateFailed: (name) => `${name}의 배포 범위를 변경하지 못했습니다.`,
    scopeGroupsLoadFailed: "그룹 목록을 불러오지 못했습니다.",
    empty: "표시할 스킬이 없습니다.",
    deletedBadge: "폐기",
    disabledBadge: "비활성화",
    disabledNotice:
      "비활성화된 스킬입니다. 새로 설치할 수 없고 새 버전을 올리거나 승인할 수 없으며, 이미 설치한 사용자는 계속 쓸 수 있습니다.",
    disableSkill: "비활성화",
    enableSkill: "활성화",
    disableFailed: (name) => `${name} 스킬을 비활성화하지 못했습니다.`,
    enableFailed: (name) => `${name} 스킬을 활성화하지 못했습니다.`,
    modalDisableTitle: "스킬 비활성화",
    modalDisableDesc: (name) =>
      `${name}의 새 설치와 새 버전 승인을 막습니다. 이미 설치한 사용자의 파일은 회수되지 않습니다.`,
    modalDisableConfirm: "비활성화 확정",
    modalEnableTitle: "스킬 활성화",
    modalEnableDesc: (name) => `${name}을(를) 다시 설치할 수 있게 합니다.`,
    modalEnableConfirm: "활성화 확정",
    blockedBadge: (count) => `차단 ${count}`,
    packageIdLabel: "패키지 ID",
    ownerLabel: "소유자",
    ownerInactiveWarning: (statusText) =>
      `소유자가 활성 상태가 아닙니다 (${statusText}). 소유자를 변경하거나 버전을 차단하세요.`,
    policyLabel: "기여 정책",
    policyValue: (policy) => (policy === "open" ? "다른 사용자도 새 버전 제안 가능" : "소유자만"),
    statsLabel: "다운로드",
    statsValue: (downloads, installers, recentInstallers, rank) =>
      `${downloads}회 · 사용자 ${installers}명 (최근 30일 ${recentInstallers}명)${rank ? ` · 인기 ${rank}위` : ""}`,
    versionNumber: (n) => `v${n}`,
    versionPublisher: (loginId) => `게시자 ${loginId}`,
    contributionBadge: "소유자가 아닌 사용자의 버전",
    autoRejectionTitle: (rulesVersion, total) =>
      `비밀 정보 검사에서 자동 반려됨 (규칙 v${rulesVersion}, ${total}건). 발견된 값은 저장하지 않습니다.`,
    autoRejectionMore: (hidden) => `외 ${hidden}건`,
    newOwnerPlaceholder: "새 소유자 아이디",
    newOwnerAria: "새 소유자 아이디",
    changeOwner: "소유자 변경",
    deleteSkill: "스킬 삭제",
    deletedSkillNotice: (deletedAt) =>
      `${deletedAt}에 삭제된 스킬입니다. 파일 열람과 변경을 할 수 없습니다.`,
    versionAria: (id) => `버전 ${id}`,
    pendingChip: (count) => `변경 대기 ${count}건`,
    pendingChipTip: (count) =>
      `지금 쓰는 버전은 그대로입니다. 변경 ${count}건이 스킬 결재를 기다리고 있습니다.`,
    pendingNotice: "결재함의 스킬 결재에서 처리합니다.",
    unapprovedChip: "미승인",
    rejectionReasonPrefix: (reason) => `반려 사유: ${reason}`,
    unblockVersion: "차단 해제",
    blockVersion: "버전 차단",
    blockReasonPrefix: (reason) => `차단 사유: ${reason}`,
    executableBadge: "실행 파일",
    binaryBadge: "바이너리",
    viewFile: "열람",
    viewFileAria: (skillName, path) => `${skillName}/${path} 열람`,
    closeFileAria: "파일 닫기",
    fileViewAuditNotice: "이 열람은 감사 로그에 기록되었습니다.",
    binaryHidden: "바이너리 파일은 내용을 표시하지 않습니다.",
    listLoadFailed: "스킬 목록 조회에 실패했습니다.",
    detailLoadFailed: "스킬 상세 조회에 실패했습니다.",
    fileLoadFailed: "파일을 열람하지 못했습니다.",
    blockFailed: (name, versionId) => `${name} ${versionId} 버전을 차단하지 못했습니다.`,
    unblockFailed: (name, versionId) => `${name} ${versionId} 버전의 차단을 해제하지 못했습니다.`,
    ownerFailed: (name) => `${name}의 소유자를 변경하지 못했습니다.`,
    deleteFailed: (name) => `${name} 스킬을 삭제하지 못했습니다.`,
    modalBlockTitle: "버전 차단",
    modalBlockDesc: (name, versionId) =>
      `${name} ${versionId}의 신규 다운로드와 키 발급을 즉시 차단합니다. 이미 복사된 평문은 회수되지 않습니다.`,
    modalBlockConfirm: "차단 확정",
    modalUnblockTitle: "버전 차단 해제",
    modalUnblockDesc: (name, versionId) => `${name} ${versionId}를 다시 내려받을 수 있게 합니다.`,
    modalUnblockConfirm: "해제 확정",
    modalOwnerTitle: "스킬 소유자 변경",
    modalOwnerDesc: (name, fromLogin, toLogin) =>
      `${name}의 소유자를 ${fromLogin}에서 ${toLogin}(으)로 변경합니다.`,
    modalOwnerConfirm: "변경 확정",
    modalDeleteTitle: "스킬 삭제",
    modalDeleteDesc: (name) =>
      `${name}을(를) 삭제합니다. 복구할 수 없습니다.`,
    modalDeleteConfirm: "삭제 확정",
  },
  groups: {
    title: "그룹",
    subtitle: "조직 그룹을 구성하고 그룹 리더·구성원 및 배포 스킬을 관리합니다.",
    summaryTotal: (count) => `${count}개`,
    summaryActive: "활성화",
    summaryInactive: "비활성화",
    unassignedBannerBadge: (count) => `리더 미지정 ${count}개`,
    unassignedBannerHelp:
      "리더를 지정하기 전까지 해당 그룹의 가입·스킬 결재를 관리자가 대신 처리합니다.",
    summaryLoadFailed: "그룹 현황 요약을 불러오지 못했습니다.",
    inspectorResizeLabel: "그룹 상세 패널 너비 조절",
    createButton: "그룹 생성",
    requestCreateButton: "그룹 생성 요청",
    viewFilterLabel: "보기",
    viewFilterAria: "그룹 보기 필터",
    viewAll: "전체 그룹",
    viewMine: "내 소속 그룹",
    viewLeading: "내가 리더인 그룹",
    viewMyRequests: "내 요청",
    leaderFilterLabel: "리더",
    leaderFilterAria: "리더 지정 상태 필터",
    leaderAll: "전체",
    leaderAssigned: "리더 지정됨",
    leaderUnassigned: "리더 미지정",
    searchPlaceholder: "그룹명 또는 설명 검색",
    searchAria: "그룹 검색",
    colName: "그룹명",
    colLeader: "그룹 리더",
    colMembers: "구성원",
    colSkills: "배포 스킬",
    colCreatedAt: "생성일",
    colReqKind: "구분",
    colReqTarget: "대상 그룹명",
    colReqStatus: "상태",
    colReqDate: "요청일",
    colReqAction: "작업",
    empty: "표시할 그룹이 없습니다.",
    emptyRequests: "제출한 그룹 요청이 없습니다.",
    leaderBadge: "리더",
    leaderAssignedBadge: "리더 지정됨",
    leaderUnassignedBadge: "리더 미지정",
    leaderUnassignedText: "미지정",
    leaderUnassignedHelp:
      "리더 미지정 상태에서는 이 그룹의 가입·스킬 결재를 관리자가 대신 처리합니다.",
    deletionPendingBadge: "삭제 요청 대기",
    leaderSectionTitle: "그룹 리더",
    assignLeader: "리더 지정",
    changeLeader: "리더 변경",
    assignLeaderHelp: "그룹 리더는 그룹당 1명이며, 지정 시 자동으로 구성원에 포함됩니다.",
    leaderSearchLabel: "리더로 지정할 사용자 검색",
    membersSectionTitle: (count) => `구성원 (${count}명)`,
    addMemberLabel: "구성원 추가 검색",
    addMemberButton: "추가",
    removeMember: "구성원 제외",
    removeMemberAria: (name, loginId) => `${name} (${loginId}) 제외`,
    emptyMembers: "등록된 구성원이 없습니다.",
    skillsSectionTitle: (count) => `배포 스킬 (${count}개)`,
    emptySkills: "이 그룹에 배포된 스킬이 없습니다.",
    editGroup: "그룹 편집",
    deleteGroup: "그룹 삭제",
    requestDeleteGroup: "그룹 삭제 요청",
    withdrawRequest: "요청 취소",
    reqKindCreate: "생성 요청",
    reqKindDelete: "삭제 요청",
    reqStatusPending: "대기",
    reqStatusApproved: "승인",
    reqStatusRejected: "반려",
    reqStatusWithdrawn: "취소",
    createModalTitle: "그룹 생성",
    requestModalTitle: "그룹 생성 요청",
    editModalTitle: "그룹 편집",
    nameLabel: "그룹명",
    namePlaceholder: "예: 프론트엔드팀",
    descriptionLabel: "설명 (선택)",
    descriptionPlaceholder: "그룹의 역할이나 목적을 간단히 입력하세요",
    initialLeaderLabel: "그룹 리더 (선택)",
    initialLeaderOptionalHint:
      "비워 두면 리더 미지정 상태로 생성되며, 리더를 지정할 때까지 이 그룹의 가입·스킬 결재는 관리자가 처리합니다.",
    requestLeaderLabel: "승인 시 본인을 초대 그룹 리더로 지정 희망",
    reasonLabel: "요청 사유 (필수)",
    reasonPlaceholder: "그룹 생성이 필요한 이유를 입력하세요",
    save: "저장",
    submitRequest: "요청 제출",
    deleteModalTitle: "그룹 삭제",
    deleteModalDesc: (name) =>
      `그룹 '${name}'을(를) 삭제합니다. 가입 대기 신청은 미지정으로 인계되며 이 그룹에만 배포된 스킬은 배포가 중단됩니다. 되돌릴 수 없습니다.`,
    deleteModalConfirm: "삭제 확정",
    deleteRequestModalTitle: "그룹 삭제 요청",
    deleteRequestModalDesc: (name) =>
      `관리자에게 그룹 '${name}'의 삭제를 요청합니다. 승인 전까지 그룹은 유지됩니다.`,
    deleteRequestModalConfirm: "삭제 요청 제출",
    loadFailed: "그룹 목록을 불러오지 못했습니다.",
    detailLoadFailed: (name) => `그룹 '${name}'의 상세 정보를 불러오지 못했습니다.`,
    updateFailed: (name) => `그룹 '${name}' 정보를 수정하지 못했습니다.`,
    deleteFailed: (name) => `그룹 '${name}'을(를) 삭제하지 못했습니다.`,
    leaderUpdateFailed: (name) => `그룹 '${name}'의 리더를 변경하지 못했습니다.`,
    memberAddFailed: "구성원을 추가하지 못했습니다.",
    memberRemoveFailed: (loginId) => `${loginId} 사용자를 구성원에서 제외하지 못했습니다.`,
    requestDeleteFailed: (name) => `그룹 '${name}' 삭제 요청을 제출하지 못했습니다.`,
    requestWithdrawFailed: "그룹 요청을 취소하지 못했습니다.",
    requestsLoadFailed: "그룹 요청 목록을 불러오지 못했습니다.",
    candidateSearchPlaceholder: "이름 또는 아이디로 검색",
    candidateSearching: "검색 중...",
    candidateEmpty: "일치하는 활성 사용자가 없습니다.",
    candidateFailed: "사용자를 검색하지 못했습니다.",
    descriptionEmpty: "설명 없음",
    statusFilterLabel: "상태",
    statusFilterAria: "그룹 상태 필터",
    statusAll: "전체",
    statusActive: "활성화",
    statusDisabled: "비활성화",
    statusDeleted: "폐기",
    summaryDeleted: "폐기",
    disabledNotice:
      "비활성화된 그룹입니다. 그룹 배포 스킬이 구성원에게 제공되지 않고, 리더의 결재 권한이 멈추며, 가입할 때 선택할 수 없습니다. 구성원과 리더 지정은 유지됩니다.",
    deletedNotice: "폐기된 그룹입니다. 기록만 볼 수 있습니다.",
    disableGroup: "비활성화",
    enableGroup: "활성화",
    disableFailed: (name) => `그룹 '${name}'을(를) 비활성화하지 못했습니다.`,
    enableFailed: (name) => `그룹 '${name}'을(를) 활성화하지 못했습니다.`,
    disableModalTitle: "그룹 비활성화",
    disableModalDesc: (name) =>
      `그룹 '${name}'의 기능을 멈춥니다. 대기 중인 결재는 관리자가 처리합니다. 다시 활성화할 수 있습니다.`,
    disableModalConfirm: "비활성화 확정",
    enableModalTitle: "그룹 활성화",
    enableModalDesc: (name) => `그룹 '${name}'의 배포와 리더 결재를 다시 시작합니다.`,
    enableModalConfirm: "활성화 확정",
  },
  audit: {
    outcomeLabel: "결과",
    outcomeAria: "결과 필터",
    outcomeAll: "전체",
    outcomeSuccess: "성공",
    outcomeOther: "성공 외",
    periodLabel: "기간",
    periodAria: "기간 필터",
    searchAria: "행위자 아이디 또는 대상 검색",
    searchPlaceholder: "행위자 아이디, 대상 ID 검색",
    title: "감사 로그",
    subtitle: "로그인, 승인, 키 발급, 평문 열람, 차단 및 폐기 이력을 시간 순으로 조회합니다.",
    inspectorResizeLabel: "감사 로그 상세 패널 너비 조절",
    colTime: "시각",
    colAction: "행위",
    colActor: "행위자",
    colTarget: "대상",
    colResult: "결과",
    empty: "표시할 감사 로그가 없습니다.",
    logIdLabel: "로그 ID",
    actorLabel: "행위자",
    targetLabel: "대상",
    resultLabel: "결과",
    appendOnlyNotice:
      "감사 로그는 추가만 가능하며, 비밀번호·토큰·복호화 키 원문은 저장되지 않습니다.",
  },
  settings: {
    title: "설정",
    backToConsole: "콘솔로 돌아가기",
    close: "설정 닫기",
    navAriaLabel: "설정 메뉴",
    sections: {
      account: { title: "계정" },
      display: { title: "콘솔 표시" },
      policy: { title: "접근 정책" },
      session: { title: "로그인 세션" },
      retention: { title: "데이터 보존" },
      delegates: { title: "대리 승인" },
      terms: { title: "약관 관리" },
      filterRules: { title: "필터 규칙" },
      server: { title: "서버 정보" },
      inactivity: { title: "계정 비활성화" },
      twoFactor: { title: "인증" },
      integrations: { title: "연동" },
    },
    languageLabel: "언어 설정",
    languageHelp: "관리 콘솔 화면과 오류 메시지 표시 언어를 선택합니다. (기본값: 한국어)",
    languageAria: "언어 설정",
    languageKo: "한국어",
    languageEn: "English",
    themeLabel: "모드 설정",
    themeHelp: "콘솔 화면의 라이트·다크 테마를 선택합니다. (기본값: 라이트 모드)",
    themeAria: "모드 설정",
    themeLight: "라이트 모드",
    themeDark: "다크 모드",
    signupEnabledLabel: "신규 가입 접수",
    signupEnabledHelp: "비활성화하면 신규 가입이 차단됩니다.",
    invalidRetention: "보존 기간은 1부터 365까지의 정수로 입력하세요. 저장하지 않았습니다.",
    loadFailed: "운영 정책 설정을 불러오지 못했습니다.",
    unsentNote: (count) => `이어서 바꾼 설정 ${count}건도 보내지 않았습니다.`,
    signupFailed: "신규 가입 접수 설정을 바꾸지 못했습니다.",
    autoDeleteFailed: "자동 삭제 설정을 바꾸지 못했습니다.",
    retentionFailed: "보존 기간을 바꾸지 못했습니다.",
    sessionIdleLabel: "세션 만료 시간",
    sessionIdleHelp:
      "클릭·입력·스크롤·마우스 이동이 없는 상태로 이 시간이 지나면 로그아웃됩니다. (기본값: 30분)",
    sessionIdleAria: "세션 만료 시간",
    durationLabel: koDuration,
    sessionIdleFailed: "세션 만료 시간을 바꾸지 못했습니다.",
    sessionLoadFailed: "세션 만료 시간을 불러오지 못했습니다.",
    inactivityLabel: "미접속 자동 비활성화 기간",
    inactivityHelp:
      "마지막 로그인(앱·콘솔) 또는 앱 토큰 갱신 뒤 이 기간이 지나면 계정을 비활성화합니다. 마지막 시스템 관리자와 그룹 리더는 제외합니다. (기본값: 30일)",
    inactivityAria: "미접속 자동 비활성화 기간",
    inactivityDays: (days) => `${days}일`,
    inactivityModalTitle: "비활성화 기간 변경",
    inactivityModalDesc: (days) =>
      `${days}일 동안 쓰지 않은 계정을 비활성화합니다. 기존 계정에도 적용되며 1시간 안에 반영됩니다.`,
    inactivityModalConfirm: "변경 확정",
    inactivityLoadFailed: "비활성화 기간을 불러오지 못했습니다.",
    inactivitySaveFailed: "비활성화 기간을 바꾸지 못했습니다.",
    twoFactorAppLabel: "앱 숫자 매칭",
    twoFactorAppHelp:
      "웹에 보이는 4자리 숫자를 연계 클라이언트에서 입력해 본인임을 확인합니다. 본인 정보 변경과 비밀번호·아이디 찾기에 쓰며 로그인에는 쓰지 않습니다. 관리자 계정은 대상이 아닙니다. 숫자는 2분 안에 입력해야 하고, 3번 틀리면 그 요청이 닫히며, 5번 연속 틀리면 15분간 승인할 수 없습니다. (기본값: 켜짐)",
    twoFactorUnavailable: "먼저 연동 설정이 필요합니다.",
    twoFactorOffTitle: "앱 숫자 매칭 끄기",
    twoFactorOffDesc:
      "끄면 새 인증 요청이 만들어지지 않고 대기 중인 요청이 끝납니다. 등록된 기기는 그대로 남아 다시 켜면 바로 쓸 수 있습니다. 찾기 화면은 관리자 요청만 보여 줍니다.",
    twoFactorOffConfirm: "끄기",
    twoFactorOnTitle: "앱 숫자 매칭 켜기",
    twoFactorOnDesc: "다시 켜면 등록된 기기로 바로 본인 확인을 받을 수 있습니다.",
    twoFactorOnConfirm: "켜기",
    twoFactorDeviceSection: "기기",
    twoFactorMethodSection: "인증 방법",
    deviceRequiredLabel: "기기 등록 필수",
    deviceRequiredHelp: (registered, unregistered) =>
      `연계 클라이언트는 등록된 기기에서만 로그인하고 토큰을 갱신합니다. 기기는 계정마다 1대이고, 처음 로그인할 때 등록 창이 나옵니다. 등록 ${registered}명 / 미등록 ${unregistered}명. (기본값: 켜짐)`,
    deviceRequiredOffNote:
      "기기 등록 필수가 꺼져 있어 비밀번호만으로 어느 PC에서나 로그인할 수 있습니다.",
    deviceRequiredOffTitle: "기기 등록 필수 끄기",
    deviceRequiredOffDesc:
      "끄면 앱 로그인과 토큰 갱신이 기기를 확인하지 않아 비밀번호만으로 어느 PC에서나 로그인됩니다. 등록된 기기는 지워지지 않고, 등록은 클라이언트 설정에서 선택으로 할 수 있습니다.",
    deviceRequiredOffConfirm: "끄기",
    deviceRequiredOnTitle: "기기 등록 필수 켜기",
    deviceRequiredOnDesc: (unregistered) =>
      `켜면 기기를 등록하지 않은 ${unregistered}개 계정이 다음 로그인이나 토큰 갱신 때 기기 등록 창을 거칩니다. 이미 로그인된 앱은 다음 갱신 때 멈춥니다.`,
    deviceRequiredOnConfirm: "켜기",
    twoFactorLoadFailed: "2차 인증 설정을 불러오지 못했습니다.",
    twoFactorSaveFailed: "2차 인증 설정을 바꾸지 못했습니다.",
    mail: {
      heading: "메일(SMTP)",
      help: "이 서버가 메일을 보낼 때 쓰는 메일 서버입니다. 등록하지 않아도 모든 기능은 그대로 동작하고, 메일이 필요한 기능은 관리자 요청으로 처리합니다. 저장한 뒤 시험 발송에 성공해야 사용 가능 상태가 됩니다.",
      statusNone: "등록되지 않음",
      statusUntested: "등록됨, 시험 발송 전",
      statusAvailable: "사용 가능",
      testedAt: "마지막 시험 발송 성공",
      serverRow: "서버",
      securityRow: "암호화",
      accountRow: "계정",
      fromRow: "보내는 사람",
      caRow: "사설 CA",
      caSaved: "등록됨",
      noAccount: "로그인 없음",
      passwordSaved: "비밀번호 저장됨",
      securityNames: {
        TLS: "TLS (처음부터 암호화)",
        STARTTLS: "STARTTLS (연결 후 암호화)",
        NONE: "암호화 없음",
      },
      register: "메일 서버 등록",
      edit: "수정",
      test: "시험 발송",
      remove: "메일 연결 삭제",
      smsHeading: "문자(SMS)",
      smsHelp: "준비 중입니다. 문자 연동은 메일 다음에 추가됩니다.",
      registerTitle: "메일 서버 등록",
      editTitle: "메일 서버 수정",
      editDesc: "저장하면 시험 발송 결과가 지워지고, 다시 시험 발송에 성공해야 사용 가능 상태가 됩니다.",
      editConfirm: "저장",
      hostLabel: "서버 주소",
      portLabel: "포트",
      securityLabel: "암호화 방식",
      securityNoneWarning:
        "암호화 없이 보내면 메일 내용이 네트워크에서 그대로 보입니다. 사내 중계 서버처럼 믿을 수 있는 구간에서만 쓰세요. 이 방식에서는 계정과 비밀번호를 쓸 수 없습니다.",
      usernameLabel: "계정 (선택)",
      usernameHelp: "비워 두면 로그인 없이 보냅니다.",
      passwordLabel: "비밀번호",
      passwordKeepPlaceholder: "저장된 비밀번호 유지 (바꿀 때만 입력)",
      fromAddressLabel: "보내는 주소",
      fromNameLabel: "보내는 이름 (선택)",
      caLabel: "사설 CA 인증서 (선택)",
      caHelp: "메일 서버 인증서를 사내 인증기관이 발급했을 때 그 인증서를 PEM 글자로 붙여 넣습니다. 인증서 검증을 끌 수는 없습니다.",
      testTitle: "시험 발송",
      testDesc: "저장된 연결로 시험 메일 한 통을 보냅니다. 받는 주소는 저장하거나 기록하지 않습니다.",
      testToLabel: "받는 주소",
      testConfirm: "보내기",
      testFailures: {
        connect_failed: "메일 서버에 연결하지 못했습니다. 주소와 포트를 확인해 주세요.",
        timeout: "메일 서버가 시간 안에 응답하지 않았습니다.",
        tls_failed: "암호화 연결을 만들지 못했습니다. 암호화 방식과 인증서(사설 CA)를 확인해 주세요.",
        auth_failed: "메일 서버가 계정이나 비밀번호를 받아들이지 않았습니다.",
        rejected: "메일 서버가 보내는 주소나 받는 주소를 거절했습니다.",
        send_failed: "메일을 보내지 못했습니다.",
      },
      removeTitle: "메일 연결 삭제",
      removeDesc:
        "저장된 서버 정보와 비밀번호를 지웁니다. 메일이 필요한 기능은 다시 관리자 요청으로만 처리됩니다.",
      removeConfirm: "삭제",
      loadFailed: "메일 연결 설정을 불러오지 못했습니다.",
      saveFailed: "메일 연결 설정을 저장하지 못했습니다.",
      removeFailed: "메일 연결을 삭제하지 못했습니다.",
      testFailed: "시험 발송을 하지 못했습니다.",
      outboxRow: "발송 현황",
      outboxText: (queued, sent, failed) =>
        `대기 ${queued}건 · 최근 24시간 성공 ${sent}건 · 실패 ${failed}건`,
      outboxLastFailure: "마지막 실패 원인",
      outboxFailures: {
        connect_failed: "메일 서버에 연결하지 못함",
        timeout: "메일 서버가 시간 안에 응답하지 않음",
        tls_failed: "암호화 연결을 만들지 못함",
        auth_failed: "계정 또는 비밀번호가 거절됨",
        rejected: "받는 주소가 거절됨",
        send_failed: "보내지 못함",
        expired: "유효 시간이 지나 보내지 않음",
        not_configured: "메일 연결이 없어 보내지 않음",
        account_changed: "주소가 바뀌어 보내지 않음",
      },
    },
    passwordCurrentLabel: "현재 비밀번호",
    passwordNewLabel: "새 비밀번호",
    passwordConfirmLabel: "새 비밀번호 확인",
    passwordPolicyHelp:
      "10자 이상 128자 이하로 입력합니다. 아이디가 들어간 비밀번호와 흔히 쓰이는 비밀번호는 쓸 수 없습니다.",
    passwordMismatch: "새 비밀번호와 확인이 일치하지 않습니다.",
    passwordSubmit: "비밀번호 변경",
    passwordChangeFailed: "비밀번호를 바꾸지 못했습니다.",
    serverVersionLabel: "버전",
    serverVersionHelp: "실행 중인 서버 프로그램의 버전입니다.",
    masterKeyLabel: "마스터 키",
    masterKeyHelp: "저장 데이터를 암호화하는 현재 마스터 키의 식별자입니다.",
    storageLabel: "저장소",
    storageHelp: "서버가 데이터를 저장하는 데이터베이스입니다.",
    clientAddressLabel: "접속 주소 판별",
    clientAddressHelp:
      "가입·로그인 시도를 주소별로 세기 위해 요청의 출처 주소를 읽는 방식입니다. 서버를 띄우는 환경 설정(SYNAPSE_LAB_TRUSTED_PROXIES)으로 바꿉니다.",
    clientAddressDirect: "연결한 주소만 사용 (전달 헤더는 읽지 않음)",
    clientAddressProxies: (list) => `신뢰하는 프록시: ${list}`,
    clientAddressIgnored:
      "신뢰 목록에 없는 곳이 보낸 전달 헤더(X-Forwarded-For)가 무시되었습니다. 앞단에 프록시를 두었다면 목록에 추가하세요.",
    serverInfoLoadFailed: "서버 정보를 불러오지 못했습니다.",
    passwordCurrentWrong: "현재 비밀번호가 올바르지 않습니다. 다시 입력해 주세요.",
    passwordShow: (field) => `${field} 보기`,
    passwordHide: (field) => `${field} 숨기기`,
  },
  account: {
    profileTitle: "프로필",
    nameLabel: "이름",
    emailLabel: "이메일",
    phoneLabel: "전화번호",
    departmentLabel: "부서",
    passwordLabel: "비밀번호",
    notRegistered: "등록되지 않음",
    avatarChange: "아바타 변경",
    avatarHelp: "기본은 아이디 첫 글자이며, 아래에서 분류별 아바타를 고를 수 있습니다.",
    avatarDialogTitle: "아바타 변경",
    avatarCategoryLabel: "아바타 분류",
    avatarCategories: {
      human: "인물",
      critter: "동물",
      geo: "조형",
      pixel: "레트로",
    },
    avatarDefaultName: "기본 (아이디 첫 글자)",
    avatarFaceName: (n) => `얼굴 ${n}`,
    avatarCritterName: (n) => `동물 ${n}`,
    avatarGeoName: (n) => `조형 ${n}`,
    avatarPixelName: (n) => `레트로 ${n}`,
    avatarSave: "저장",
    avatarSaveFailed: "아바타를 바꾸지 못했습니다.",
    profileEdit: "프로필 편집",
    profileSave: "저장",
    profileSaveFailed: "계정 정보를 바꾸지 못했습니다.",
    profileEditPasswordHelp: "저장하려면 현재 비밀번호를 입력하세요.",
    passwordChangeButton: "비밀번호 변경",
    passwordDialogTitle: "비밀번호 변경",
    passwordSessionsEndNote:
      "비밀번호가 변경되면 연계 클라이언트에서 다시 로그인해야 합니다. 이 화면을 뺀 다른 콘솔 로그인도 모두 끝납니다.",
    emailVerification: {
      verified: "인증됨",
      unverified: "인증 안 됨",
      verifyButton: "인증하기",
      title: "이메일 인증",
      desc: (address) =>
        `${address} 주소로 6자리 인증 코드를 보냅니다. 코드는 10분 동안만 유효하고, 5번 틀리면 새로 받아야 합니다. 이메일 주소를 바꾸면 인증은 다시 받아야 합니다.`,
      sendButton: "코드 보내기",
      resendButton: "다시 보내기",
      resendWait: (seconds) => `${seconds}초 뒤에 다시 보낼 수 있습니다.`,
      queued: "코드 발송을 요청했습니다. 메일 서버로 보내는 중입니다.",
      sent: "메일 서버가 코드를 받았습니다. 메일함을 확인해 주세요. 오지 않으면 스팸함을 보거나 잠시 뒤 다시 보내 주세요.",
      failed: "코드를 보내지 못했습니다. 잠시 뒤 다시 보내고, 계속되면 관리자에게 알려 주세요.",
      codeLabel: "인증 코드 (6자리)",
      confirmButton: "확인",
      close: "닫기",
      wrongCode: (left) => `코드가 맞지 않거나 만료되었습니다. 남은 시도 ${left}번`,
      wrongCodeNoneLeft: "코드가 맞지 않거나 만료되었습니다. 코드를 다시 받아 주세요.",
      requestFailed: "인증 코드를 요청하지 못했습니다.",
      confirmFailed: "인증 코드를 확인하지 못했습니다.",
      loadFailed: "인증 상태를 불러오지 못했습니다.",
    },
    permissionsTitle: "부여된 권한",
    permissionsNone: "부여된 권한이 없습니다.",
    groupsTitle: "속한 그룹",
    groupsEmpty: "속한 그룹이 없습니다.",
    activityTitle: "활동 목록",
    activityEmpty: "아직 기록된 활동이 없습니다.",
    activityShowMore: "더보기",
    activityLoadFailed: "활동 목록을 불러오지 못했습니다.",
    activityMoreFailed: "다음 활동을 불러오지 못했습니다.",
    activityFailedResult: "실패",
    activityFallback: "기타 작업",
    logoutFailed: "로그아웃하지 못했습니다.",
    today: "오늘",
    yesterday: "어제",
    weekdays: ["일", "월", "화", "수", "목", "금", "토"],
    detail: {
      changedLabel: "바뀐 항목",
      changeLabel: "변경",
      reasonLabel: "사유",
      endedSessionsLabel: "종료된 세션",
      fields: {
        name: "이름",
        email: "이메일",
        phone: "전화번호",
        department: "부서",
        groupName: "그룹명",
        groupDescription: "설명",
        groupLeader: "그룹 리더",
      },
      avatarDefault: "기본",
      endedSessions: (consoleCount, appCount) => `콘솔 ${consoleCount}개, 앱 ${appCount}개`,
    },
    loadFailed: "계정 정보를 불러오지 못했습니다.",
    actions: {
        "admin.login": "관리자 로그인",
        "admin.logout": "관리자 로그아웃",
        "admin.password_change": "비밀번호 변경",
        "admin.password_check": "현재 비밀번호 확인 실패",
        "admin.idle_timeout.update": "세션 만료 시간 변경",
        "admin.avatar.update": "아바타 변경",
        "admin.account.update": "계정 정보 변경",
        "account.email_verification_request": "이메일 인증 코드 요청",
        "account.email_verified": "이메일 인증 완료",
        "account.email_verification_failed": "이메일 인증 코드 확인 실패",
        "auth.login": "로그인",
        "auth.logout": "로그아웃",
        "auth.password_change": "비밀번호 변경",
        "user.approve": "사용자 승인",
        "user.bulk_approve": "사용자 선택 승인",
        "user.reject": "사용자 반려",
        "user.revoke": "사용자 비활성화",
        "user.reinstate": "사용자 활성화",
        "user.auto_deactivate": "사용자 자동 비활성화",
        "user.reactivation_request": "계정 활성화 요청",
        "user.reactivation_approve": "계정 활성화 요청 승인",
        "user.reactivation_reject": "계정 활성화 요청 반려",
        "user.update": "사용자 정보 수정",
        "user.unlock": "사용자 잠금 해제",
        "user.delete": "사용자 삭제",
        "user.password_reset": "비밀번호 초기화",
        "user.password_recovery": "비밀번호 찾기(앱 확인)",
        "user.login_id_recovery": "아이디 찾기(앱 확인)",
        "user.roles_update": "관리자 역할 변경",
        "user.session_revoke": "사용자 세션 종료",
        "user.sessions_revoke_all": "사용자 세션 모두 종료",
        "user.skill_access_revoke": "스킬 사용 차단",
        "user.skill_access_grant": "스킬 사용 허용",
        "user.contact_view": "연락처 열람",
        "user.delete_approve": "사용자 폐기 승인",
        "user.delete_reject": "사용자 폐기 반려",
        "user.delete_bulk_approve": "사용자 폐기 선택 승인",
        "user.delete_request": "사용자 폐기 신청",
        "user.delete_withdraw": "사용자 폐기 신청 취소",
        "skill.publish": "스킬 등록",
        "skill.version_approve": "스킬 버전 승인",
        "skill.version_bulk_approve": "스킬 버전 선택 승인",
        "skill.version_reject": "스킬 버전 반려",
        "skill.version_block": "스킬 버전 차단",
        "skill.version_unblock": "스킬 버전 차단 해제",
        "skill.version_withdraw": "스킬 버전 철회",
        "skill.owner_change": "스킬 소유자 변경",
        "skill.admin_delete": "스킬 삭제",
        "skill.delete_request": "스킬 폐기 요청",
        "skill.delete_approve": "스킬 폐기 승인",
        "skill.delete_reject": "스킬 폐기 반려",
        "skill.delete_bulk_approve": "스킬 폐기 선택 승인",
        "skill.delete_withdraw": "스킬 폐기 요청 취소",
        "skill.plaintext_view": "스킬 내용 열람",
        "skill.file_view": "스킬 파일 열람",
        "skill.download": "스킬 내려받기",
        "skill.policy_change": "스킬 정책 변경",
        "settings.update": "운영 설정 변경",
        "settings.inactivity_update": "비활성화 기간 변경",
        "settings.two_factor_update": "2차 인증 설정 변경",
        "settings.mail_create": "메일 연결 등록",
        "settings.mail_update": "메일 연결 변경",
        "settings.mail_delete": "메일 연결 삭제",
        "settings.mail_test": "메일 시험 발송",
        "entry.limit_reached": "접수 제한 한도 도달",
        "two_factor.device_registered": "2차 인증 기기 등록",
        "two_factor.device_released": "2차 인증 기기 해제",
        "two_factor.device_reset": "2차 인증 기기 초기화",
        "two_factor.device_reset_requested": "기기 초기화 요청",
        "two_factor.device_reset_rejected": "기기 초기화 요청 반려",
        "two_factor.device_reset_withdrawn": "기기 초기화 요청 철회",
        "user.recovery_requested": "찾기 요청 접수(관리자 도움)",
        "user.recovery_request_approved": "찾기 요청 승인",
        "user.recovery_request_rejected": "찾기 요청 반려",
        "two_factor.challenge_issued": "2차 인증 요청 발급",
        "two_factor.challenge_approved": "2차 인증 승인",
        "two_factor.challenge_denied": "2차 인증 거절",
        "two_factor.challenge_failed": "2차 인증 숫자 오류로 닫힘",
        "two_factor.locked": "2차 인증 승인 잠금",
        "scan_rule.create": "필터 규칙 추가",
        "scan_rule.update": "필터 규칙 수정",
        "scan_rule.delete": "필터 규칙 삭제",
        "scan_rule.action_change": "필터 규칙 동작 변경",
        "scan_rule.allowlist_change": "필터 규칙 예외 변경",
        "terms.create": "약관 초안 작성",
        "terms.update": "약관 수정",
        "terms.publish": "약관 게시",
        "terms.delete": "약관 삭제",
        "approval_history.delete": "처리 이력 삭제",
        "approval_delegate.grant": "대리 승인자 지정",
        "approval_delegate.revoke": "대리 승인자 해제",
        "user.signup": "가입 신청",
        "user.resubmit": "가입 재신청",
        "auth.refresh_reuse_detected": "로그인 토큰 재사용으로 세션 종료",
        "two_factor.challenge_used": "2차 인증 완료",
        "skill.secret_scan_timeout": "비밀 정보 검사 시간 초과",
        "artifact.create": "산출물 등록",
        "artifact.update": "산출물 수정",
        "artifact.delete": "산출물 삭제",
        "artifact.download": "산출물 내려받기",
        "group.create": "그룹 생성",
        "group.update": "그룹 정보 수정",
        "group.delete": "그룹 삭제",
        "group.leader_update": "그룹 리더 변경",
        "group.member_add": "그룹 구성원 추가",
        "group.member_remove": "그룹 구성원 제외",
        "group.create_request": "그룹 생성 요청",
        "group.delete_request": "그룹 삭제 요청",
        "group.create_request_approve": "그룹 생성 요청 승인",
        "group.delete_request_approve": "그룹 삭제 요청 승인",
        "group.request_reject": "그룹 요청 반려",
        "group.request_withdraw": "그룹 요청 취소",
        "skill.scope_update": "스킬 배포 범위 변경",
        "skill.disable": "스킬 비활성화",
        "skill.enable": "스킬 활성화",
        "group.disable": "그룹 비활성화",
        "group.enable": "그룹 활성화",
      },
  },
};

const EN_MESSAGES: ConsoleMessages = {
  common: {
    brandName: "Synapse Lab Console",
    checkingSession: "Checking session...",
    refresh: "Refresh",
    close: "Close",
    closeDetail: "Close details",
    copy: "Copy",
    cancel: "Cancel",
    processing: "Processing...",
    contactReveal: "Show contact",
    contactHide: "Hide",
    contactRevealNote: "Viewing is recorded in the audit log",
    contactRevealFailed: "Could not load the contact details",
    query: "Search",
    pagerAria: "List pages",
    pagerPrev: "Previous",
    pagerNext: "Next",
    pagerPage: (page) => `Page ${page}`,
    periodPresetsAria: "Quick periods",
    periodAll: "All",
    periodToday: "Today",
    periodLastDays: (days) => `Last ${days} days`,
    periodCustom: "Custom range",
    periodApply: "Apply",
    periodClear: "Clear",
    periodOrderError: "The start date is after the end date. Pick the dates again.",
    periodFrom: "From",
    periodTo: "To",
    none: "None",
    logout: "Log out",
    sidebarResize: "Resize sidebar",
    railCollapse: "Collapse sidebar",
    railExpand: "Expand sidebar",
    railOpen: "Open sidebar",
    navAriaLabel: "Admin navigation",
    dragToResizeTitle: "Drag to resize (double-click to reset)",
    dismissNotice: "Dismiss notice",
    screenLoadFailed: (screen) => `Could not load ${screen}.`,
    detailLoadFailed: (name) => `Could not load the details of ${name}.`,
    reloadFailed: "The screen could not be reloaded afterwards.",
    changeApplied: "The change itself was applied on the server.",
    requestFailed: "Failed to process request.",
  },
  login: {
    title: "Synapse Lab Console Sign In",
    subtitle: "Sign in with an account assigned an administrator role.",
    loginId: "ID",
    password: "Password",
    submit: "Sign In",
    submitting: "Signing in...",
    fallbackError: "Sign in failed. Please try again.",
    idleSignedOut: "Your session timed out.",
    rememberId: "Remember ID",
    notice: {
      pendingTitle: "Awaiting approval",
      pendingBody: "An administrator is reviewing your signup request. You can sign in once it is approved.",
      rejectedTitle: "Your signup request was rejected",
      rejectedReason: (reason) => `Reason: ${reason}`,
      resubmit: "Resubmit",
      revokedTitle: "Your account is inactive",
      revokedBody: "Contact an administrator for details.",
      dormantTitle: "Your account became inactive after a long period without use",
      dormantBody:
        "Request activation and an administrator or your group leader will review it. You can sign in again once approved.",
      dormantReasonLabel: "Reason (required)",
      dormantSubmit: "Request Activation",
      dormantPending: "Your activation request was sent. You can sign in once it is approved.",
      dormantRejected: (reason) => `Your previous request was rejected. Reason: ${reason}`,
      dormantFailed: "Could not send the activation request.",
    },
    links: {
      label: "Account help",
      signup: "Sign up",
      forgotPassword: "Forgot password",
      forgotLoginId: "Forgot ID",
    },
  },
  rail: {
    info: "Information",
    infoSoon: "Information (coming later)",
    permissionsMore: (first, more) => `${first} +${more}`,
    groups: {
      inbox: "Approvals",
      content: "Content Governance",
      operations: "Operations",
    },
    tabs: {
      pending: "Account & Group Approvals",
      reviews: "Skill Approvals",
      history: "Decision History",
      users: "Users",
      groups: "Groups",
      skills: "Skills",
      audit: "Audit Logs",
      settings: "Settings",
    },
    pendingBadge: (count) => `${count} pending`,
  },
  history: {
    title: "Decision History",
    subtitle: "Review user and skill approvals, rejections, revocations, blocks, deletions, and skill access changes.",
    inspectorResizeLabel: "Resize decision history detail panel",
    searchAria: "Search target ID or name",
    searchPlaceholder: "Search ID, name, or skill",
    actionFilterAria: "Decision type filter",
    actionFilterLabel: "Decision",
    targetFilterLabel: "Target",
    periodFilterLabel: "Period",
    periodFilterAria: "Period filter",
    allActions: "All",
    colKind: "Type",
    colTime: "Decided At",
    colAction: "Decision",
    colTarget: "Target",
    empty: "No decisions match these filters.",
    deletedAccount: "Deleted user",
    systemActor: "System",
    loginIdLabel: "ID",
    departmentLabel: "Department",
    timelineTitle: "Flow",
    selectedMarker: "Selected",
    selectedTitle: "Selected decision",
    timeLabel: "Time",
    reasonLabel: "Reason",
    nameLabel: "Name",
    purposeLabel: "Purpose",
    emailLabel: "Email",
    phoneLabel: "Phone",
    submittedAtLabel: "Submitted",
    applicationTitle: (kind) => `${kind}: submitted details`,
    applicationMissing: "This request predates submission records, so its details are not kept.",
    applicationWiped: "The user was deleted, so the submitted details are gone.",
    flowShowAll: (count) => `Show all (${count})`,
    flowCollapse: "Collapse",
    profileChangeLabel: "Details changed",
    profileChangeFields: "Changed",
    flowEmpty: "No decisions yet.",
    deleteCount: (count) => `${count} history ${count === 1 ? "entry is" : "entries are"} deleted with it.`,
    actorLabel: "By",
    openUser: "Open user details",
    loadFailed: "Failed to load decision history.",
    detailLoadFailed: "Failed to load the target's flow.",
    deleteButton: "Delete decision history",
    deleteBlockedPending: "A request is still pending. Approve or reject it before deleting.",
    deleteBlockedSelf: "You cannot delete the history of your own account.",
    deleteTitle: "Delete Decision History",
    deleteSignupDesc: (name) =>
      `Deletes ${name}'s signup application together with its decision history. The ID can be registered again. This cannot be undone.`,
    deleteHistoryDesc: (name) =>
      `Deletes only the decision history of ${name}. The account is kept. This cannot be undone.`,
    deleteDeletedDesc: "Deletes the remaining decision history of a deleted user. This cannot be undone.",
    deleteConfirm: "Confirm Deletion",
    deleteFailed: (name) => `Could not delete the decision history of ${name}.`,
    targetFilterAria: "Target filter",
    targetUsers: "Users",
    targetSkills: "Skills",
    targetGroups: "Groups",
    groupLabel: "Group",
    leaderLabel: "Group Leader",
    openGroup: "Open group details",
    groupDeleted: "Deleted group",
    publisherLabel: "Publisher",
    versionLabel: "Version",
    openSkill: "Open skill details",
    skillDeleted: "Deleted skill",
    deleteSkillDesc: (name) =>
      `${name} has no approved version, so the skill, its version data, and its decision history are all deleted. The name can be published again. This cannot be undone.`,
    deleteSkillHistoryDesc: (name) =>
      `Deletes the decision history of ${name} and the data of its rejected or withdrawn versions. The skill and its approved or blocked versions are kept. This cannot be undone.`,
  },
  reviews: {
    kindAria: "Kind filter",
    kindAll: "All",
    kindFilterLabel: "Kind",
    periodLabel: "Period",
    periodAria: "Period filter",
    title: "Skill Approvals",
    subtitle: "Review skill versions publishers asked to share, then approve or reject them.",
    inspectorResizeLabel: "Resize skill approval detail panel",
    searchAria: "Search skill name or publisher",
    searchPlaceholder: "Search skill name or publisher ID",
    colName: "Skill name",
    colPublisher: "Publisher",
    colKind: "Kind",
    colScripts: "Review",
    colRequestedAt: "Requested At",
    empty: "No share requests are waiting.",
    emptyAll: "No requests are waiting.",
    scriptsBadge: "Has scripts",
    publisherLabel: "Publisher",
    versionLabel: "Version",
    requestedAtLabel: "Requested At",
    releaseNotesLabel: "Release Notes",
    descriptionLabel: "Description",
    changesLabel: "Changes Since Last Approved Version",
    comparedWith: (versionId) => `Compared with ${versionId}`,
    noBaseline: "There is no approved version to compare with, so every file is new.",
    changeSummary: (added, changed, removed) =>
      `Added ${added}, changed ${changed}, removed ${removed}`,
    added: "Added",
    changed: "Changed",
    removed: "Removed",
    scopeLabel: "Sharing Scope",
    scopeNone: "None (shared with every approved user)",
    scopeHelp:
      "Approved with the publisher's requested scope. Group-scoped skills are reviewed independently by each target group leader.",
    scopeTargetGroup: "Target group",
    groupReviewPending: "Pending",
    groupReviewApproved: "Approved",
    groupReviewRejected: "Rejected",
    groupReviewWithdrawn: "Withdrawn",
    approve: "Confirm Approval",
    reject: "Enter Rejection Reason",
    ownerInactive: (statusText) =>
      `The publisher is not active (${statusText}), so this cannot be approved. Reject it or change the owner.`,
    contributionBadge: "Version from someone other than the owner",
    contributionNote: (ownerName, ownerLoginId) =>
      `This version was posted by someone other than the owner. The owner, ${ownerName || "-"} (${ownerLoginId}), allows contributions to this skill; an administrator decides, with no separate approval from the owner.`,
    ownerLabel: "Owner",
    baseLabel: "Based on",
    baseValue: (number, id) => (number ? `v${number}` : id),
    baseOutdatedWarning: (base, latest) =>
      `The base version (${base}) is not the newest approved version (${latest}). Recent changes may be missing, so compare the contents before approving.`,
    kindDeletion: "Deletion",
    deletionEmpty: "No deletion requests are waiting.",
    deletionColOwner: "Owner",
    deletionColReason: "Reason",
    deletionOwnerLabel: "Owner",
    deletionRequesterLabel: "Requested by",
    deletionReasonLabel: "Reason for deletion",
    deletionImpactLabel: "Impact",
    deletionImpact: (installers, downloads) =>
      `${installers} users downloaded it, ${downloads} downloads in all`,
    deletionPendingVersion:
      "A version is waiting for review. Approving the deletion withdraws it.",
    deletionNotice:
      "Approving deletes the skill. Users who installed it learn of the deletion from the status check. This cannot be undone.",
    deletionApprove: "Approve deletion",
    deletionApproveTitle: "Approve Skill Deletion",
    deletionApproveDesc: (name) =>
      `Deletes ${name}. This cannot be undone, so the administrator password is checked again.`,
    deletionApproveConfirm: "Confirm Deletion",
    deletionApproveFailed: (name) => `Could not approve the deletion request for ${name}.`,
    deletionRejectTitle: "Reject Deletion Request",
    deletionRejectDesc: (name) =>
      `Rejects the deletion request for ${name}. The skill stays and the owner can read the reason.`,
    deletionRejectFailed: (name) => `Could not reject the deletion request for ${name}.`,
    deletionLoadFailed: "Failed to load pending deletion requests.",
    deletionAlreadyDecided: "This request was already decided or withdrawn. The list has been reloaded.",
    rejectTitle: "Reject Share Request",
    rejectDesc: (name) => `Rejects the share request for ${name}. The publisher can read the reason.`,
    rejectConfirm: "Confirm Rejection",
    rejectFailed: (name) => `Could not reject the share request for ${name}.`,
    openFailed: (name) => `Could not open the share request for ${name}.`,
    alreadyDecided: "This request was already decided or withdrawn. The list has been reloaded.",
    loadFailed: "Failed to load pending share requests.",
    detailLoadFailed: "Failed to load the share request.",
    approveFailed: (name) => `Could not approve the share request for ${name}.`,
    colSelect: "Select",
    selectAria: (name) => `Select ${name}`,
    bulkApprove: (count) => `Approve Selected (${count})`,
    bulkRefused: (refused, total) => `Could not approve ${refused} of ${total} share requests.`,
    bulkRefusedList: (names) =>
      `Affected: ${names.slice(0, 3).join(", ")}${names.length > 3 ? ` and ${names.length - 3} more` : ""}`,
    bulkMixedReason: "The requests were refused for different reasons.",
    bulkAction: "Check the list and retry.",
    bulkApproveFailed: (count) => `Could not bulk approve the ${count} selected share requests.`,
    bulkDeletionTitle: "Approve Selected, Including Deletions",
    bulkDeletionDesc: (deletions, others) =>
      `Approving ${deletions} deletion request(s) deletes those skills at once. This cannot be undone.` +
      (others > 0 ? ` ${others} share request(s) are approved as well.` : ""),
    bulkDeletionConfirm: "Confirm Approval",
    bulkRefusedAny: (refused, total) => `Could not approve ${refused} of the ${total} selected requests.`,
    scanWarningBadge: (count) => `${count} warning${count === 1 ? "" : "s"}`,
    scanWarningTitle: (count) => `${count} possible secret${count === 1 ? "" : "s"}`,
    scanWarningHelp:
      "Filter rules set to warn matched. Open the file, check whether it is a real secret, then decide. Values are not stored, so only the file, line and rule are shown.",
    scanWarningMore: (count) => `and ${count} more`,
  },
  userSearch: {
    placeholder: "Search by name or ID",
    listAria: (label) => `${label} results`,
    clearAria: (label) => `Clear ${label}`,
    searching: "Searching...",
    empty: "No active user matches.",
    more: "There are more. Type more to narrow the list.",
    failed: "Could not search users. Type again.",
  },
  delegates: {
    userTitle: "User Approval Deputies",
    skillTitle: "Skill Approval Deputies",
    empty: "No deputy appointed.",
    untilPrefix: "Until ",
    untilSuffix: "",
    untilReleased: "Until released",
    untilLabel: "End date (optional)",
    untilAria: (kind) => `${kind} end date`,
    searchAria: (kind) => `Search ${kind}`,
    oneself: "You",
    alreadyAppointed: "Already appointed",
    appoint: "Appoint Deputy",
    appointAria: (kind) => `Appoint to ${kind}`,
    appointDesc: (loginId, kind, until) =>
      `Appoints ${loginId} to ${kind}. ${
        until ? `Valid until ${until} 23:59.` : "It lasts until released."
      } The deputy signs in to the console with their own account and can approve or reject pending requests.`,
    appointConfirm: "Confirm Appointment",
    appointFailed: (loginId) => `Could not appoint ${loginId} as a deputy.`,
    release: "Release",
    releaseAria: (loginId, kind) => `Release ${loginId} from ${kind}`,
    releaseTitle: "Release Deputy",
    releaseDesc: (loginId, kind) =>
      `Releases ${loginId} from ${kind}. The permission ends with the next request.`,
    releaseConfirm: "Confirm Release",
    releaseFailed: (loginId) => `Could not release ${loginId} as a deputy.`,
    loadFailed: "Failed to load deputies.",
  },
  termsVersions: {
    intro: "Signups show the terms in force. Only unpublished terms can be edited.",
    add: "Add Terms",
    systemAuthor: "server",
    sectionPublished: "In Force",
    sectionUnpublished: "Unpublished",
    sectionUnpublishedHint: "The publication number is given when you publish",
    sectionRetired: "Publish History",
    emptyUnpublished: "No terms are saved. Use \"Add Terms\" to write some.",
    emptyRetired: "No terms have been retired.",
    metaPublished: (written, since) => `Written ${written} · in force since ${since}`,
    metaUnpublished: (written) => `Written ${written}`,
    metaRetired: (written, from, to) => `Written ${written} · in force ${from} ~ ${to}`,
    seqAria: (seq) => `Publication number ${seq}`,
    toggleAria: (version, open) => `${open ? "Collapse" : "Expand"} text of ${version}`,
    textAria: (version) => `Text of terms ${version}`,
    inForceNote:
      "Terms in force cannot be edited or deleted. To change them, add new terms and publish those.",
    retiredNote: "Retired terms cannot be edited or published again.",
    edit: "Edit",
    publish: "Publish",
    deleteAria: (version) => `Delete ${version}`,
    deleteBlocked: "Terms in force cannot be deleted",
    addTitle: "Add Terms",
    editTitle: (version) => `Edit Terms · ${version}`,
    addHelp: "You can edit them until they are published; the publication number is given on publishing.",
    editHelp: "You can edit them until they are published. Once published they can no longer be edited.",
    versionLabel: "Version",
    versionHint: "1 to 40 characters, not used by other terms. The name carries no order.",
    latestWritten: (version) => `Most recently written terms: ${version}`,
    textLabel: "Terms Text",
    textHint: "Shown as typed (no formatting or links). 1 to 10,000 characters.",
    save: "Save",
    saveAndPublish: "Save and Publish",
    publishTitle: (version) => `Publish ${version}?`,
    publishDesc: (version, seq, inForce) =>
      inForce
        ? `Publishing ${version} gives it publication number ${seq} and retires ${inForce}, which is in force now and cannot be published again.`
        : `Publishing ${version} gives it publication number ${seq}.`,
    publishWarning:
      "Users in the middle of signing up are asked to agree again. Users who already agreed are not affected.",
    otherUnpublished: (versions) => `${versions} stays unpublished.`,
    publishConfirm: "Publish",
    deleteTitle: (version) => `Delete ${version}?`,
    deleteDescUnpublished:
      "These terms were never published, so no publication number is affected. Deleted terms cannot be restored.",
    deleteDescRetired: (seq) =>
      `Deleted terms cannot be restored and publication number ${seq} is not given again. Agreements to these terms keep their copy of the text.`,
    deleteConfirm: "Delete",
    loadFailed: "Could not load the terms.",
    saveFailed: "Could not save the terms.",
    publishFailed: "Could not publish the terms.",
    deleteFailed: "Could not delete the terms.",
  },
  filterRules: {
    builtinTitle: "Built-in rules",
    customTitle: "Your rules",
    actions: {
      REJECT: { label: "Block", hint: "A match is rejected automatically and never reaches the approval queue." },
      WARN: {
        label: "Warn",
        hint: "The request is accepted as pending and the approver sees the rule, file and line as a warning, then decides.",
      },
      OFF: { label: "Off", hint: "The rule is not checked." },
    },
    actionGroupAria: (name) => `${name} action`,
    switchAria: (name) => `Check ${name}`,
    actionColumn: "Filter actions",
    legend: {
      REJECT: { label: "Block", hint: "A match is rejected automatically and never reaches the approval queue." },
      WARN: {
        label: "Warn",
        hint: "The request is accepted as pending and the approver sees the rule, file and line as a warning, then decides.",
      },
      OFF: { label: "Switch off", hint: "The rule is not checked (off). Switch it on to choose block or warn." },
    },
    matchTypes: { TEXT: "Text as typed", REGEX: "Regular expression" },
    caseInsensitive: "Ignore case",
    caseSensitive: "Match case",
    editExceptions: "Edit exceptions",
    viewExceptions: "View exceptions",
    hideDetails: "Collapse",
    edit: "Edit",
    remove: "Delete",
    add: "Add",
    addAria: "Add rule",
    editorAddTitle: "Add Rule",
    editorEditTitle: "Edit Rule",
    nameLabel: "Name",
    matchTypeLabel: "Input type",
    patternLabel: "Pattern",
    descriptionLabel: "Description (optional)",
    actionLabel: "Action",
    regexExample: "Regex example",
    commonWordHint:
      "Use Warn for common words such as password=. Blocking them also rejects examples in documentation. Test the rule and switch it to Block once it rarely misfires.",
    regexHint:
      "Look-around and back-references are not supported. The regex example only catches password assignments that carry a value.",
    save: "Save",
    cancel: "Cancel",
    allowTitle: "Exceptions",
    allowHelpIntro:
      "Add things this rule catches that are not real secrets, and later checks will skip them.",
    allowHelpKinds: {
      VALUE:
        "Write the caught text exactly. It is skipped only when it matches character for character, such as an example key in the documentation.",
      PATH: "Files in this place are not checked by this rule. For example, skills/*/docs/** is the docs folder of every skill. * is one folder level, ** everything below.",
    },
    allowKindAria: "Exception type",
    allowKinds: { VALUE: "Value", PATH: "Path" },
    allowValuePlaceholder: "Example key from the docs",
    allowPathPlaceholder: "skills/*/docs/**",
    allowAdd: "Add",
    allowRemove: "Delete exception",
    allowSave: "Save",
    testTitle: "Test",
    testHelp: "The sample is not stored or recorded on the server.",
    testSampleLabel: "Sample text",
    testPathLabel: "Path (optional)",
    testRun: "Test",
    testNoMatch: "No matches.",
    testResult: (count, truncated) =>
      `${count} match${count === 1 ? "" : "es"}${truncated ? " (first 200 shown)" : ""}.`,
    testAllowed: "Exception",
    lineLabel: (line) => `Line ${line}`,
    actionTitle: "Change Action",
    actionDesc: (name, from, to) => `Changes the action of ${name} from ${from} to ${to}.`,
    lowerWarning: "This lowers protection. Content of this kind may be distributed.",
    createTitle: "Add Rule",
    createDesc: (name) => `Adds the rule ${name}.`,
    updateTitle: "Edit Rule",
    updateDesc: (name) => `Changes the rule ${name}.`,
    allowConfirmTitle: "Change Exceptions",
    allowConfirmDesc: (name, count) =>
      `Sets the exceptions of ${name} to ${count} entr${count === 1 ? "y" : "ies"}.`,
    deleteTitle: "Delete Rule",
    deleteDesc: (name) => `Deletes the rule ${name}. Later finalizations no longer check it.`,
    confirm: "Apply",
    deleteConfirm: "Delete",
    loadFailed: "Could not load the filter rules.",
    changeFailed: (name) => `Could not change the rule ${name}.`,
    createFailed: "Could not add the rule.",
    deleteFailed: (name) => `Could not delete the rule ${name}.`,
    testFailed: "Could not run the test.",
  },
  retention: {
    approvalsTitle: "Approval Records",
    autoDeleteLabel: "Automatic Deletion",
    autoDeleteHelp:
      "Deletes rejected and unprocessed signups, and rejected or withdrawn account deletion requests and skill requests (sharing and deletion), once the retention period below passes. Pending requests, approved users and skill versions, and audit logs are never deleted.",
    userApprovalLabel: "User Approval Retention Period",
    userApprovalHelp: "Applies to signups and account deletion requests. Enter a value from 1 to 365 days.",
    skillApprovalLabel: "Skill Approval Retention Period",
    skillApprovalHelp: "Applies to skill sharing and deletion requests. Enter a value from 1 to 365 days.",
    notificationsTitle: "User Notifications (Always Applied)",
    notificationsHelp:
      "Deleted whatever the automatic deletion setting says. They cannot be switched off, because they would keep piling up with every user.",
    readLabel: "Read Notifications",
    readHelp: "Counted from when they were read. Enter a value from 1 to 365 days.",
    unreadLabel: "Unread Notifications",
    unreadHelp: "Counted from when they were received. Enter a value from 1 to 365 days.",
    daysSuffix: "days",
    afterDaysSuffix: "days, then deleted",
    confirmTitle: "Widen Deletion",
    confirmDesc: (w) => {
      const parts: string[] = [];
      if (w.enabled) {
        parts.push(
          `Turning automatic deletion on deletes rejected, unprocessed or withdrawn records older than ${w.enabled.userDays} days (user approval) and ${w.enabled.skillDays} days (skill approval) on the next pass.`
        );
      }
      if (w.userDays !== undefined) {
        parts.push(
          `Rejected or unprocessed signups and rejected or withdrawn account deletion requests older than ${w.userDays} days are deleted on the next pass.`
        );
      }
      if (w.skillDays !== undefined) {
        parts.push(
          `Rejected or withdrawn skill requests older than ${w.skillDays} days are deleted on the next pass.`
        );
      }
      if (w.readDays !== undefined) {
        parts.push(`Notifications read more than ${w.readDays} days ago are deleted on the next pass.`);
      }
      if (w.unreadDays !== undefined) {
        parts.push(`Unread notifications received more than ${w.unreadDays} days ago are deleted on the next pass.`);
      }
      return `Saving applies this: ${parts.join(" ")} Deleted data cannot be recovered.`;
    },
    confirmButton: "Confirm Save",
  },
  tempPassword: {
    title: "Temporary Password",
    description: (loginId) =>
      `Reset the password of ${loginId} and ended every session. It must be changed at the next sign-in.`,
    onceOnly: (expiresAt) => `It cannot be shown again once this is closed. Expires ${expiresAt}`,
    copied: "Copied.",
    copyFailed: "Could not copy. Select the password and copy it yourself.",
  },
  modal: {
    reasonLabel: "Reason (Required)",
    reasonPlaceholder: "Enter the reason recorded in audit logs",
    reauthLabel: "Admin Password Re-verification (Required)",
    reauthPlaceholder: "Current admin password",
  },
  terms: {
    label: "Terms Agreed",
    view: "View",
    viewAria: (version) => `View terms ${version}`,
    heading: (version) => `Terms ${version}`,
    closeAria: "Close terms",
    notKept: "The terms text was not kept when this agreement was recorded.",
  },
  pending: {
    periodLabel: "Period",
    periodAria: "Period filter",
    searchAria: "Search applicant ID or name",
    searchPlaceholder: "Search ID or name",
    title: "Account & Group Approvals",
    subtitle:
      "Review signup and deletion requests alongside group creation and deletion requests before approving or rejecting.",
    bulkApprove: (count) => `Approve Selected (${count})`,
    inspectorResizeLabel: "Resize account & group approval detail panel",
    colSelect: "Select",
    colLoginId: "ID",
    colName: "Name",
    colRequestedAt: "Requested At",
    selectAria: (loginId) => `Select ${loginId}`,
    empty: "No pending signup requests.",
    requestedAt: "Requested At",
    department: "Department",
    purposeLabel: "Purpose",
    approveConfirm: "Confirm Approval",
    rejectReasonBtn: "Enter Rejection Reason",
    approveFailed: (loginId) => `Could not approve the signup of ${loginId}.`,
    bulkRefused: (refused, total) => `Could not approve ${refused} of ${total} signups.`,
    bulkRefusedList: (ids) =>
      `Affected: ${ids.slice(0, 3).join(", ")}${ids.length > 3 ? ` and ${ids.length - 3} more` : ""}`,
    bulkMixedReason: "The signups were refused for different reasons.",
    bulkAction: "Check the list and retry.",
    bulkApproveFailed: (count) => `Could not bulk approve the ${count} selected signups.`,
    bulkDeletionTitle: "Approve Selected, Including Deletions",
    bulkDeletionDesc: (deletions, others) =>
      `Approving ${deletions} account deletion request(s) deletes those accounts at once. This cannot be undone. ` +
      "Owned skills and artifacts are deleted with them; to transfer them, approve one request at a time." +
      (others > 0 ? ` ${others} signup(s) are approved as well.` : ""),
    bulkDeletionConfirm: "Confirm Approval",
    bulkRefusedAny: (refused, total) => `Could not approve ${refused} of the ${total} selected requests.`,
    rejectModalTitle: "Reject Signup Request",
    rejectModalDesc: (loginId) => `Reject signup request from ${loginId}.`,
    rejectModalConfirm: "Confirm Rejection",
    kindFilterLabel: "Kind",
    kindAria: "Request kind filter",
    kindAll: "All",
    kindSignup: "New",
    kindResubmit: "Resubmission",
    kindDeletion: "Deletion",
    kindGroupCreate: "Group Creation",
    kindGroupDelete: "Group Deletion",
    kindReactivation: "Activation",
    reactivationReasonLabel: "Reason",
    reactivationLastActive: "Last used",
    reactivationNotice:
      "Approving activates the account at once and starts its inactivity period over.",
    reactivationApprove: "Approve Activation",
    reactivationReject: "Reject (with reason)",
    reactivationRejectTitle: "Reject Activation Request",
    reactivationRejectDesc: (loginId) =>
      `Rejects the activation request of ${loginId}. The reason is shown at their next sign-in.`,
    reactivationRejectConfirm: "Confirm Rejection",
    reactivationApproveFailed: (loginId) => `Could not approve the activation of ${loginId}.`,
    reactivationRejectFailed: (loginId) => `Could not reject the activation of ${loginId}.`,
    kindDeviceReset: "Device reset",
    deviceResetReasonLabel: "Reason",
    deviceResetDeviceLabel: "Registered device",
    deviceResetNotice:
      "Before approving, confirm outside this system (a phone call, in person) that the applicant is who they say. Approving removes the registered device and ends every app sign-in of the account. The applicant signs in again on the new PC and registers it.",
    deviceResetOwnRequest:
      "You cannot decide your own request. Another system administrator decides it.",
    deviceResetNeedsSystemAdmin:
      "Only a system administrator can decide the request of an account with an administrator role.",
    deviceResetApprove: "Approve Reset",
    deviceResetApproveTitle: "Approve Device Reset",
    deviceResetApproveDesc: (loginId) =>
      `Removes the registered device of ${loginId} and ends all of its app sign-ins. Make sure the applicant's identity has been verified.`,
    deviceResetApproveConfirm: "Approve Reset",
    deviceResetReject: "Reject (with reason)",
    deviceResetRejectTitle: "Reject Device Reset Request",
    deviceResetRejectDesc: (loginId) =>
      `Rejects the device reset request of ${loginId}. The reason is shown when they sign in from another PC.`,
    deviceResetRejectConfirm: "Confirm Rejection",
    deviceResetApproveFailed: (loginId) => `Could not approve the device reset of ${loginId}.`,
    deviceResetRejectFailed: (loginId) => `Could not reject the device reset of ${loginId}.`,
    kindRecovery: "Recovery",
    recoveryKindPassword: "Password",
    recoveryKindLoginId: "Login ID",
    recoveryAskedLabel: "Asked for",
    recoveryNoticePassword:
      "This request came from the open page, without signing in. A matching name and login ID do not show that the person asking is the account holder. Before approving, confirm outside this system (a phone call, in person) who is asking. Approving replaces the password with a temporary one and ends every session of the account. The server does not send it to the applicant; you hand it over yourself.",
    recoveryNoticeLoginId:
      "This request came from the open page, without signing in. A matching name (and department) does not show that the person asking is the account holder. Before approving, confirm outside this system (a phone call, in person) who is asking. Approving shows the login ID once; you hand it over yourself.",
    recoveryOwnRequest: "You cannot decide your own request. Another administrator decides it.",
    recoveryNeedsSystemAdmin:
      "Only a system administrator can decide the request of a group leader or a deputy approver.",
    recoveryApprovePassword: "Issue Temporary Password",
    recoveryApproveLoginId: "Show Login ID",
    recoveryApproveTitlePassword: "Issue a Temporary Password",
    recoveryApproveTitleLoginId: "Hand Over the Login ID",
    recoveryApproveDescPassword: (loginId) =>
      `Replaces the password of ${loginId} with a temporary one and ends all of its sessions. Make sure the applicant's identity has been verified.`,
    recoveryApproveDescLoginId: (loginId) =>
      `Shows the login ID of ${loginId} once. Make sure the applicant's identity has been verified.`,
    recoveryApproveConfirmPassword: "Issue",
    recoveryApproveConfirmLoginId: "Show",
    recoveryReject: "Reject (with reason)",
    recoveryRejectTitle: "Reject Recovery Request",
    recoveryRejectDesc: (loginId) =>
      `Rejects the recovery request of ${loginId}. The account does not change, and the server does not tell the applicant.`,
    recoveryRejectConfirm: "Confirm Rejection",
    recoveryApproveFailed: (loginId) => `Could not approve the recovery request of ${loginId}.`,
    recoveryRejectFailed: (loginId) => `Could not reject the recovery request of ${loginId}.`,
    recoveryLoginIdTitle: "Login ID",
    recoveryLoginIdDesc: (loginId) =>
      `The login ID of ${loginId}. Hand it to the applicant yourself, outside this system.`,
    recoveryLoginIdOnce: "Closing this removes the request from the list; the login ID stays in the account list.",
    recoveryLoginIdClose: "Close",
    colKind: "Kind",
    colTarget: "Target",
    colInfo: "Details",
    requestedGroupLabel: "Requested Group",
    requestedGroupNone: "Unassigned",
    groupRequesterLabel: "Requester",
    groupDescriptionLabel: "Description",
    groupLeaderWantedLabel: "Leader Request",
    groupLeaderWantedYes: "Requester asked to be initial leader",
    groupLeaderWantedNo: "Leave leader unassigned",
    groupLeaderAssignLabel: "Initial Leader",
    groupLeaderUnassigned: "Unassigned (assign later)",
    groupReasonLabel: "Reason",
    groupCurrentLeaderLabel: "Current Leader",
    groupImpactLabel: "Impact",
    groupImpactSummary: (members, skills, pendingSignups) =>
      `${members} members · ${skills} skills · ${pendingSignups} pending signups`,
    groupDeleteWarning:
      "Deleting this group moves pending signups to unassigned and halts deployment of skills restricted solely to this group.",
    groupApproveCreate: "Approve Creation",
    groupApproveDelete: "Approve Deletion",
    groupApproveDeleteTitle: "Approve Group Deletion",
    groupApproveDeleteDesc: (name) =>
      `Deletes group '${name}'. This cannot be undone, so the administrator password is checked again.`,
    groupApproveDeleteConfirm: "Confirm Deletion",
    groupApproveFailed: (name) => `Could not approve group request '${name}'.`,
    groupRejectTitle: "Reject Group Request",
    groupRejectDesc: (name) =>
      `Rejects group request '${name}'. The reason is sent to the requester as a notification.`,
    groupRejectConfirm: "Confirm Rejection",
    groupRejectFailed: (name) => `Could not reject group request '${name}'.`,
    groupRequesterInactiveNote: "The requester is not active and cannot be assigned as leader automatically.",
    deletionEmpty: "No account deletion requests are waiting.",
    deletionColReason: "Reason",
    deletionStatusLabel: "Account status",
    deletionRolesLabel: "Admin roles",
    deletionOwnedLabel: "Owns",
    deletionOwned: (skills, artifacts) =>
      `${skills} skill${skills === 1 ? "" : "s"}, ${artifacts} artifact${artifacts === 1 ? "" : "s"}`,
    deletionReasonLabel: "Reason for deletion",
    deletionAdminNote:
      "This account holds admin roles. Approving removes them and any deputy appointment too.",
    deletionNotice:
      "Approving deletes the account for good. Its name, department and contact details are erased, and the ID cannot be registered again.",
    deletionApprove: "Approve Deletion",
    deletionApproveTitle: "Approve Account Deletion",
    deletionApproveDesc: (loginId) =>
      `Delete the account ${loginId} and end all of its sessions. This cannot be undone.`,
    deletionApproveConfirm: "Confirm Deletion",
    deletionApproveFailed: (loginId) => `Could not approve the deletion request of ${loginId}.`,
    dispositionLabel: "Owned skills and artifacts",
    dispositionDispose: "Delete them too",
    dispositionTransfer: "Transfer to another user",
    transferTargetLabel: "User to transfer to",
    transferSelf: "The requester",
    deletionRejectTitle: "Reject Deletion Request",
    deletionRejectDesc: (loginId) =>
      `Reject the account deletion request of ${loginId}. The reason is sent to the requester as a notification.`,
    deletionRejectFailed: (loginId) => `Could not reject the deletion request of ${loginId}.`,
    deletionLoadFailed: "Could not load the waiting account deletion requests.",
    deletionAlreadyDecided: "The request was already decided or withdrawn. The list was reloaded.",
  },
  users: {
    skillAccessFilterLabel: "Skill access",
    skillAccessFilterAria: "Skill access filter",
    skillAccessFilterAll: "All",
    searchAria: "Search user ID or name",
    title: "Users",
    subtitle: "Inspect user states and admin roles, or revoke access and sessions.",
    inspectorResizeLabel: "Resize user detail panel",
    summaryTotalLabel: "Total",
    summaryTotalCount: (count) => String(count),
    summaryActive: "Active",
    summaryInactive: "Inactive",
    summaryDeleted: "Disposed",
    lockedBannerBadge: (count) => `Locked ${count}`,
    lockedBannerHelp: "Some accounts are temporarily locked after repeated failed sign-ins.",
    searchPlaceholder: "Search by ID or name",
    statusFilterAria: "Status filter",
    statusFilterLabel: "Status",
    statusAll: "All",
    colLoginId: "ID",
    colName: "Name",
    colStatus: "Status",
    colRoles: "Roles",
    colLastLogin: "Last Seen",
    empty: "No matching users found.",
    deptLabel: "Department",
    groupsLabel: "Groups",
    twoFactorDeviceLabel: "Second-factor device",
    twoFactorDeviceNone: "Not registered",
    twoFactorDeviceLocked: "Approving locked",
    twoFactorReset: "Reset Second-Factor Device",
    twoFactorResetModalTitle: "Reset Second-Factor Device",
    twoFactorResetModalDesc: (loginId) =>
      `Removes the registered device of ${loginId} and ends the verification requests waiting. Use it when the device was lost or the client was reinstalled; the user then registers a new device in the client settings. Confirm it is really them first.`,
    twoFactorResetModalConfirm: "Reset",
    requestedGroupLabel: "Requested Group",
    leaderBadge: "Leader",
    sessionsLabel: "Active Sessions",
    purposeLabel: "Purpose",
    emailLabel: "Email",
    phoneLabel: "Phone",
    reinstate: "Activate",
    reinstateFailed: (loginId) => `Could not activate ${loginId}.`,
    resetPassword: "Reset Password",
    resetPasswordFailed: (loginId) => `Could not reset the password of ${loginId}.`,
    revokeSessions: "Terminate Sessions",
    revokeSessionsFailed: (loginId) => `Could not terminate the sessions of ${loginId}.`,
    unlock: "Unlock",
    unlockFailed: (loginId) => `Could not unlock ${loginId}.`,
    revoke: "Deactivate",
    delete: "Delete",
    skillAccessLabel: "Skill access",
    skillAccessAllowed: "Allowed",
    skillAccessBlocked: "Blocked",
    skillAccessReason: "Reason",
    skillAccessOff: "Block Skill Access",
    skillAccessOn: "Allow Skill Access",
    skillAccessOffModalTitle: "Block Skill Access",
    skillAccessOffModalDesc: (loginId) =>
      `Blocks skill search, download and publishing for ${loginId}. Sign-in and artifacts keep working, and files already downloaded are not recalled.`,
    skillAccessOffModalConfirm: "Confirm Block",
    skillAccessOnModalTitle: "Allow Skill Access",
    skillAccessOnModalDesc: (loginId) => `Allows ${loginId} to use skills again.`,
    skillAccessOnModalConfirm: "Confirm Allow",
    skillAccessBadge: "Skills blocked",
    revokedReasonLabel: "Inactive by",
    revokedReasonAdmin: "Administrator",
    revokedReasonInactivity: "Long period without use (automatic)",
    lastActiveLabel: "Last used",
    adminRolesHeading: "Admin Roles",
    revokeModalTitle: "Deactivate User",
    revokeModalDesc: (loginId) => `All active sessions for ${loginId} will be terminated immediately.`,
    revokeModalConfirm: "Confirm Deactivation",
    deleteModalTitle: "Permanently Delete User",
    deleteModalDesc: (loginId) =>
      `Deletes ${loginId} and wipes personal data. This cannot be undone.`,
    deleteModalConfirm: "Delete Permanently",
    rolesModalTitle: "Update Admin Roles",
    rolesModalDesc: (loginId, nextRolesText) =>
      `Change admin roles for ${loginId} to [${nextRolesText}].`,
    rolesModalConfirm: "Save Roles",
  },
  skills: {
    statusFilterLabel: "Status",
    title: "Skills",
    subtitle: "Audit encrypted skill bundles in plaintext, block unsafe versions, or transfer ownership.",
    inspectorResizeLabel: "Resize skill detail panel",
    summaryTotalLabel: "Total",
    summaryTotalCount: (count) => String(count),
    summaryActive: "Active",
    summaryInactive: "Inactive",
    summaryDeleted: "Disposed",
    blockedBannerBadge: (count) => `Blocked ${count}`,
    blockedBannerHelp: "Includes skill versions blocked from deployment for policy or security reasons.",
    searchPlaceholder: "Search skill name",
    searchAria: "Search skill name",
    statusFilterAria: "Skill status filter",
    filterAll: "All",
    filterActive: "Active",
    filterDisabled: "Inactive",
    filterDeleted: "Disposed",
    colName: "Skill name",
    colOwner: "Owner",
    colVersion: "Versions",
    scopeLabel: "Deployment Scope",
    scopeOrg: "All users",
    scopeGroups: "Selected groups",
    scopeNoneDeployed: "No target groups (hidden)",
    scopeEdit: "Edit Scope",
    scopeSave: "Save Scope",
    scopeCancel: "Cancel",
    scopeLeaderExclude: (groupName) => `Exclude ${groupName}`,
    scopeLeaderInclude: (groupName) => `Include ${groupName}`,
    scopeEmptyGroupsError: "Select at least one group.",
    scopeUpdateFailed: (name) => `Could not update deployment scope of ${name}.`,
    scopeGroupsLoadFailed: "Could not load group list.",
    empty: "No skills to display.",
    deletedBadge: "Disposed",
    disabledBadge: "Inactive",
    disabledNotice:
      "This skill is inactive. It takes no new installs, uploads or approvals; whoever already installed it can keep using it.",
    disableSkill: "Deactivate",
    enableSkill: "Activate",
    disableFailed: (name) => `Could not deactivate skill ${name}.`,
    enableFailed: (name) => `Could not activate skill ${name}.`,
    modalDisableTitle: "Deactivate Skill",
    modalDisableDesc: (name) =>
      `Stops new installs and version approvals of ${name}. Files already installed are not recalled.`,
    modalDisableConfirm: "Confirm Deactivation",
    modalEnableTitle: "Activate Skill",
    modalEnableDesc: (name) => `Lets ${name} be installed again.`,
    modalEnableConfirm: "Confirm Activation",
    blockedBadge: (count) => `Blocked ${count}`,
    packageIdLabel: "Package ID",
    ownerLabel: "Owner",
    ownerInactiveWarning: (statusText) =>
      `Owner is not active (${statusText}). Transfer ownership or block versions.`,
    policyLabel: "Contribution policy",
    policyValue: (policy) => (policy === "open" ? "Others may propose new versions" : "Owner only"),
    statsLabel: "Downloads",
    statsValue: (downloads, installers, recentInstallers, rank) =>
      `${downloads} downloads · ${installers} users (${recentInstallers} in the last 30 days)${rank ? ` · popularity #${rank}` : ""}`,
    versionNumber: (n) => `v${n}`,
    versionPublisher: (loginId) => `Published by ${loginId}`,
    contributionBadge: "Version from someone other than the owner",
    autoRejectionTitle: (rulesVersion, total) =>
      `Rejected automatically by the secret scan (rules v${rulesVersion}, ${total} finding${total === 1 ? "" : "s"}). Matched values are never stored.`,
    autoRejectionMore: (hidden) => `and ${hidden} more`,
    newOwnerPlaceholder: "New owner ID",
    newOwnerAria: "New owner ID",
    changeOwner: "Transfer Owner",
    deleteSkill: "Delete Skill",
    deletedSkillNotice: (deletedAt) =>
      `Deleted at ${deletedAt}. File viewing and changes are disabled.`,
    versionAria: (id) => `Version ${id}`,
    pendingChip: (count) => `${count} ${count === 1 ? "change" : "changes"} pending`,
    pendingChipTip: (count) =>
      `The current version stays in use. ${count} ${count === 1 ? "change awaits" : "changes await"} review in Skill Approvals.`,
    pendingNotice: "Decide it under Approvals, Skill Approvals.",
    unapprovedChip: "Unapproved",
    rejectionReasonPrefix: (reason) => `Rejection reason: ${reason}`,
    unblockVersion: "Unblock Version",
    blockVersion: "Block Version",
    blockReasonPrefix: (reason) => `Block reason: ${reason}`,
    executableBadge: "Executable",
    binaryBadge: "Binary",
    viewFile: "Inspect",
    viewFileAria: (skillName, path) => `Inspect ${skillName}/${path}`,
    closeFileAria: "Close file",
    fileViewAuditNotice: "This plaintext view has been recorded in audit logs.",
    binaryHidden: "Binary file contents are not displayed.",
    listLoadFailed: "Failed to load skills.",
    detailLoadFailed: "Failed to load skill details.",
    fileLoadFailed: "Failed to inspect file.",
    blockFailed: (name, versionId) => `Could not block version ${versionId} of ${name}.`,
    unblockFailed: (name, versionId) => `Could not unblock version ${versionId} of ${name}.`,
    ownerFailed: (name) => `Could not transfer ownership of ${name}.`,
    deleteFailed: (name) => `Could not delete skill ${name}.`,
    modalBlockTitle: "Block Version",
    modalBlockDesc: (name, versionId) =>
      `Immediately blocks new downloads and key issuance for ${name} ${versionId}. Already copied plaintext cannot be recalled.`,
    modalBlockConfirm: "Confirm Block",
    modalUnblockTitle: "Unblock Version",
    modalUnblockDesc: (name, versionId) => `Allows ${name} ${versionId} to be downloaded again.`,
    modalUnblockConfirm: "Confirm Unblock",
    modalOwnerTitle: "Transfer Skill Ownership",
    modalOwnerDesc: (name, fromLogin, toLogin) =>
      `Transfer ownership of ${name} from ${fromLogin} to ${toLogin}.`,
    modalOwnerConfirm: "Confirm Transfer",
    modalDeleteTitle: "Delete Skill",
    modalDeleteDesc: (name) =>
      `Deletes ${name}. This cannot be undone.`,
    modalDeleteConfirm: "Confirm Deletion",
  },
  groups: {
    title: "Groups",
    subtitle: "Organize groups, assign group leaders, manage members, and inspect deployed skills.",
    summaryTotal: (count) => String(count),
    summaryActive: "Active",
    summaryInactive: "Inactive",
    unassignedBannerBadge: (count) => `No leader ${count}`,
    unassignedBannerHelp:
      "While unassigned, administrators handle sign-up and skill approvals for these groups.",
    summaryLoadFailed: "Could not load group summary.",
    inspectorResizeLabel: "Resize group detail panel",
    createButton: "Create Group",
    requestCreateButton: "Request New Group",
    viewFilterLabel: "View",
    viewFilterAria: "Group view filter",
    viewAll: "All groups",
    viewMine: "My groups",
    viewLeading: "Groups I lead",
    viewMyRequests: "My requests",
    leaderFilterLabel: "Leader",
    leaderFilterAria: "Leader filter",
    leaderAll: "All",
    leaderAssigned: "Has leader",
    leaderUnassigned: "Unassigned",
    searchPlaceholder: "Search group name or description",
    searchAria: "Search groups",
    colName: "Group",
    colLeader: "Leader",
    colMembers: "Members",
    colSkills: "Skills",
    colCreatedAt: "Created",
    colReqKind: "Kind",
    colReqTarget: "Group",
    colReqStatus: "Status",
    colReqDate: "Requested",
    colReqAction: "Action",
    empty: "No groups to display.",
    emptyRequests: "You have not submitted any group requests.",
    leaderBadge: "Leader",
    leaderAssignedBadge: "Leader assigned",
    leaderUnassignedBadge: "No leader",
    leaderUnassignedText: "Unassigned",
    leaderUnassignedHelp:
      "While unassigned, administrators handle sign-up and skill approvals for this group.",
    deletionPendingBadge: "Deletion requested",
    leaderSectionTitle: "Group Leader",
    assignLeader: "Assign Leader",
    changeLeader: "Change Leader",
    assignLeaderHelp: "Each group has one leader, automatically included in its members.",
    leaderSearchLabel: "Search user to assign as leader",
    membersSectionTitle: (count) => `Members (${count})`,
    addMemberLabel: "Search user to add",
    addMemberButton: "Add",
    removeMember: "Remove member",
    removeMemberAria: (name, loginId) => `Remove ${name} (${loginId})`,
    emptyMembers: "No members yet.",
    skillsSectionTitle: (count) => `Deployed Skills (${count})`,
    emptySkills: "No skills are deployed to this group.",
    editGroup: "Edit Group",
    deleteGroup: "Delete Group",
    requestDeleteGroup: "Request Deletion",
    withdrawRequest: "Withdraw",
    reqKindCreate: "Create",
    reqKindDelete: "Delete",
    reqStatusPending: "Pending",
    reqStatusApproved: "Approved",
    reqStatusRejected: "Rejected",
    reqStatusWithdrawn: "Withdrawn",
    createModalTitle: "Create Group",
    requestModalTitle: "Request New Group",
    editModalTitle: "Edit Group",
    nameLabel: "Group Name",
    namePlaceholder: "e.g. Frontend Team",
    descriptionLabel: "Description (optional)",
    descriptionPlaceholder: "Briefly describe the group's role or purpose",
    initialLeaderLabel: "Group Leader (optional)",
    initialLeaderOptionalHint:
      "Leave empty to create without a leader; administrators handle sign-up and skill approvals for this group until a leader is assigned.",
    requestLeaderLabel: "Request to be assigned as initial leader upon approval",
    reasonLabel: "Reason (required)",
    reasonPlaceholder: "Explain why this group is needed",
    save: "Save",
    submitRequest: "Submit Request",
    deleteModalTitle: "Delete Group",
    deleteModalDesc: (name) =>
      `Deletes group '${name}'. Pending signups move to unassigned and skills restricted solely to this group stop deploying. This cannot be undone.`,
    deleteModalConfirm: "Confirm Deletion",
    deleteRequestModalTitle: "Request Group Deletion",
    deleteRequestModalDesc: (name) =>
      `Asks an administrator to delete group '${name}'. The group stays active until approved.`,
    deleteRequestModalConfirm: "Submit Request",
    loadFailed: "Could not load groups.",
    detailLoadFailed: (name) => `Could not load details of group '${name}'.`,
    updateFailed: (name) => `Could not update group '${name}'.`,
    deleteFailed: (name) => `Could not delete group '${name}'.`,
    leaderUpdateFailed: (name) => `Could not update the leader of group '${name}'.`,
    memberAddFailed: "Could not add the member.",
    memberRemoveFailed: (loginId) => `Could not remove ${loginId} from the group.`,
    requestDeleteFailed: (name) => `Could not submit deletion request for '${name}'.`,
    requestWithdrawFailed: "Could not withdraw the group request.",
    requestsLoadFailed: "Could not load group requests.",
    candidateSearchPlaceholder: "Search by name or ID",
    candidateSearching: "Searching...",
    candidateEmpty: "No matching active users.",
    candidateFailed: "Could not search users.",
    descriptionEmpty: "No description",
    statusFilterLabel: "Status",
    statusFilterAria: "Group status filter",
    statusAll: "All",
    statusActive: "Active",
    statusDisabled: "Inactive",
    statusDeleted: "Disposed",
    summaryDeleted: "Disposed",
    disabledNotice:
      "This group is inactive. Its group skills are not offered to members, its leader cannot decide requests, and it cannot be chosen at sign-up. Members and leader are kept.",
    deletedNotice: "This group was disposed of. Only its record can be read.",
    disableGroup: "Deactivate",
    enableGroup: "Activate",
    disableFailed: (name) => `Could not deactivate group '${name}'.`,
    enableFailed: (name) => `Could not activate group '${name}'.`,
    disableModalTitle: "Deactivate Group",
    disableModalDesc: (name) =>
      `Stops group '${name}'. Administrators decide its pending requests. It can be activated again.`,
    disableModalConfirm: "Confirm Deactivation",
    enableModalTitle: "Activate Group",
    enableModalDesc: (name) => `Restores deployment and leader approvals of group '${name}'.`,
    enableModalConfirm: "Confirm Activation",
  },
  audit: {
    outcomeLabel: "Result",
    outcomeAria: "Result filter",
    outcomeAll: "All",
    outcomeSuccess: "Success",
    outcomeOther: "Other than success",
    periodLabel: "Period",
    periodAria: "Period filter",
    searchAria: "Search actor ID or target",
    searchPlaceholder: "Search actor ID or target ID",
    title: "Audit Logs",
    subtitle: "Chronological log of logins, approvals, key issuance, plaintext inspection, and revocations.",
    inspectorResizeLabel: "Resize audit log detail panel",
    colTime: "Timestamp",
    colAction: "Action",
    colActor: "Actor",
    colTarget: "Target",
    colResult: "Result",
    empty: "No audit logs found.",
    logIdLabel: "Log ID",
    actorLabel: "Actor",
    targetLabel: "Target",
    resultLabel: "Result",
    appendOnlyNotice:
      "Audit logs are append-only; passwords, tokens, and decryption keys are never recorded.",
  },
  settings: {
    title: "Settings",
    backToConsole: "Back to console",
    close: "Close settings",
    navAriaLabel: "Settings menu",
    sections: {
      account: { title: "Account" },
      display: { title: "Console Display" },
      policy: { title: "Access Policy" },
      session: { title: "Sign-in Session" },
      retention: { title: "Data Retention" },
      delegates: { title: "Deputy Approval" },
      terms: { title: "Terms" },
      filterRules: { title: "Filter Rules" },
      server: { title: "Server Information" },
      inactivity: { title: "Account Inactivity" },
      twoFactor: { title: "Authentication" },
      integrations: { title: "Integrations" },
    },
    languageLabel: "Language",
    languageHelp: "Select the display language for console UI and error messages. (Default: Korean)",
    languageAria: "Language",
    languageKo: "한국어",
    languageEn: "English",
    themeLabel: "Appearance Mode",
    themeHelp: "Choose light or dark theme for the console. (Default: Light mode)",
    themeAria: "Appearance Mode",
    themeLight: "Light mode",
    themeDark: "Dark mode",
    signupEnabledLabel: "Allow New Signups",
    signupEnabledHelp: "When disabled, new signup requests are blocked.",
    invalidRetention: "Enter a whole number of days from 1 to 365. Not saved.",
    loadFailed: "Could not load the policy settings.",
    unsentNote: (count) => `${count} later change(s) were not sent either.`,
    signupFailed: "Could not change new signups.",
    autoDeleteFailed: "Could not change automatic deletion.",
    retentionFailed: "Could not change the retention period.",
    sessionIdleLabel: "Session timeout",
    sessionIdleHelp:
      "Signs out after this long without clicks, typing, scrolling or pointer movement. (Default: 30 minutes)",
    sessionIdleAria: "Session timeout",
    durationLabel: enDuration,
    sessionIdleFailed: "Could not change the session timeout.",
    sessionLoadFailed: "Could not load the session timeout.",
    inactivityLabel: "Deactivate unused accounts after",
    inactivityHelp:
      "An account is made inactive this long after its last sign-in (app or console) or app token refresh. The last system administrator and group leaders are exempt. (Default: 30 days)",
    inactivityAria: "Inactivity period",
    inactivityDays: (days) => `${days} days`,
    inactivityModalTitle: "Change Inactivity Period",
    inactivityModalDesc: (days) =>
      `Accounts unused for ${days} days are made inactive. This applies to existing accounts within an hour.`,
    inactivityModalConfirm: "Confirm Change",
    inactivityLoadFailed: "Could not load the inactivity period.",
    inactivitySaveFailed: "Could not change the inactivity period.",
    twoFactorAppLabel: "App number matching",
    twoFactorAppHelp:
      "The person types the 4-digit number shown on the web page into the linked client to prove who they are. It is used for changing one's own details and for finding a forgotten password or ID, not for signing in. Administrator accounts are not covered. The number must be entered within 2 minutes, 3 wrong numbers close that request, and 5 wrong in a row block approving for 15 minutes. (Default: on)",
    twoFactorUnavailable: "Set up the integration first.",
    twoFactorOffTitle: "Turn Off App Number Matching",
    twoFactorOffDesc:
      "No new verification requests are made and the ones waiting end. Registered devices stay, so turning it back on works at once. The find screens show only the administrator route.",
    twoFactorOffConfirm: "Turn Off",
    twoFactorOnTitle: "Turn On App Number Matching",
    twoFactorOnDesc: "Turning it on again lets people with a registered device verify at once.",
    twoFactorOnConfirm: "Turn On",
    twoFactorDeviceSection: "Device",
    twoFactorMethodSection: "Verification methods",
    deviceRequiredLabel: "Require a registered device",
    deviceRequiredHelp: (registered, unregistered) =>
      `The linked client signs in and refreshes its token only from a registered device. One device per account; the registration dialog appears at the first sign-in. ${registered} registered / ${unregistered} not registered. (Default: on)`,
    deviceRequiredOffNote:
      "Requiring a registered device is off, so the password alone signs in from any PC.",
    deviceRequiredOffTitle: "Turn Off the Device Requirement",
    deviceRequiredOffDesc:
      "App sign-in and token refresh stop checking the device, so the password alone signs in from any PC. Registered devices are kept, and registering becomes a choice in the client's settings.",
    deviceRequiredOffConfirm: "Turn Off",
    deviceRequiredOnTitle: "Turn On the Device Requirement",
    deviceRequiredOnDesc: (unregistered) =>
      `${unregistered} account(s) without a device meet the registration dialog at their next sign-in or token refresh. Apps already signed in stop at their next refresh.`,
    deviceRequiredOnConfirm: "Turn On",
    twoFactorLoadFailed: "Could not load the second-factor settings.",
    twoFactorSaveFailed: "Could not change the second-factor settings.",
    mail: {
      heading: "Mail (SMTP)",
      help: "The mail server this server sends mail through. Every feature works without it, and features that need mail go through an administrator request instead. The connection becomes available only after a test send succeeds.",
      statusNone: "Not set up",
      statusUntested: "Saved, not tested yet",
      statusAvailable: "Available",
      testedAt: "Last test send passed",
      serverRow: "Server",
      securityRow: "Encryption",
      accountRow: "Account",
      fromRow: "Sender",
      caRow: "Private CA",
      caSaved: "Saved",
      noAccount: "No sign-in",
      passwordSaved: "password saved",
      securityNames: {
        TLS: "TLS (encrypted from the start)",
        STARTTLS: "STARTTLS (encrypted after connecting)",
        NONE: "No encryption",
      },
      register: "Set up mail server",
      edit: "Edit",
      test: "Send test",
      remove: "Delete mail connection",
      smsHeading: "Text messages (SMS)",
      smsHelp: "Not available yet. Text message integration comes after mail.",
      registerTitle: "Set Up Mail Server",
      editTitle: "Edit Mail Server",
      editDesc: "Saving clears the test result; a new test send must pass before the connection is available.",
      editConfirm: "Save",
      hostLabel: "Server address",
      portLabel: "Port",
      securityLabel: "Encryption",
      securityNoneWarning:
        "Without encryption the message is readable on the network. Use it only on a trusted segment such as an internal relay. An account and password cannot be used with it.",
      usernameLabel: "Account (optional)",
      usernameHelp: "Leave empty to send without signing in.",
      passwordLabel: "Password",
      passwordKeepPlaceholder: "Keep the saved password (type only to change it)",
      fromAddressLabel: "Sender address",
      fromNameLabel: "Sender name (optional)",
      caLabel: "Private CA certificate (optional)",
      caHelp: "When the mail server's certificate was issued by your own authority, paste that certificate as PEM text. Certificate checking cannot be turned off.",
      testTitle: "Send Test",
      testDesc: "Sends one test message through the saved connection. The recipient is neither stored nor logged.",
      testToLabel: "Recipient address",
      testConfirm: "Send",
      testFailures: {
        connect_failed: "Could not connect to the mail server. Check the address and port.",
        timeout: "The mail server did not answer in time.",
        tls_failed: "Could not make the encrypted connection. Check the encryption and the private CA.",
        auth_failed: "The mail server did not accept the account or password.",
        rejected: "The mail server refused the sender or the recipient.",
        send_failed: "The message could not be sent.",
      },
      removeTitle: "Delete Mail Connection",
      removeDesc:
        "Removes the saved server details and password. Features that need mail go back to administrator requests only.",
      removeConfirm: "Delete",
      loadFailed: "Could not load the mail connection.",
      saveFailed: "Could not save the mail connection.",
      removeFailed: "Could not delete the mail connection.",
      testFailed: "Could not send the test.",
      outboxRow: "Sending",
      outboxText: (queued, sent, failed) =>
        `${queued} waiting · last 24 hours: ${sent} sent, ${failed} failed`,
      outboxLastFailure: "Last failure",
      outboxFailures: {
        connect_failed: "Could not reach the mail server",
        timeout: "The mail server did not answer in time",
        tls_failed: "Could not make the encrypted connection",
        auth_failed: "The account or password was refused",
        rejected: "The recipient was refused",
        send_failed: "Could not send",
        expired: "Not sent: its time ran out",
        not_configured: "Not sent: no mail connection",
        account_changed: "Not sent: the address changed",
      },
    },
    passwordCurrentLabel: "Current password",
    passwordNewLabel: "New password",
    passwordConfirmLabel: "Confirm new password",
    passwordPolicyHelp:
      "Use 10 to 128 characters. Passwords containing your ID and common passwords are not allowed.",
    passwordMismatch: "The new password and its confirmation do not match.",
    passwordSubmit: "Change password",
    passwordChangeFailed: "Could not change the password.",
    serverVersionLabel: "Version",
    serverVersionHelp: "The version of the running server.",
    masterKeyLabel: "Master key",
    masterKeyHelp: "The identifier of the master key that encrypts stored data.",
    storageLabel: "Storage",
    storageHelp: "The database the server keeps its data in.",
    clientAddressLabel: "Client address",
    clientAddressHelp:
      "How the server reads where a request came from, to count sign-up and sign-in attempts per address. Change it with the server's environment setting SYNAPSE_LAB_TRUSTED_PROXIES.",
    clientAddressDirect: "Connecting address only (forwarding header not read)",
    clientAddressProxies: (list) => `Trusted proxies: ${list}`,
    clientAddressIgnored:
      "A forwarding header (X-Forwarded-For) from a sender outside the trusted list was ignored. If a proxy sits in front of the server, add it to the list.",
    serverInfoLoadFailed: "Could not load the server information.",
    passwordCurrentWrong: "The current password is incorrect. Enter it again.",
    passwordShow: (field) => `Show ${field.toLowerCase()}`,
    passwordHide: (field) => `Hide ${field.toLowerCase()}`,
  },
  account: {
    profileTitle: "Profile",
    nameLabel: "Name",
    emailLabel: "Email",
    phoneLabel: "Phone",
    departmentLabel: "Department",
    passwordLabel: "Password",
    notRegistered: "Not registered",
    avatarChange: "Change avatar",
    avatarHelp: "The default is the first character of your ID, or pick by category.",
    avatarDialogTitle: "Change avatar",
    avatarCategoryLabel: "Avatar category",
    avatarCategories: {
      human: "People",
      critter: "Animals",
      geo: "Geometric",
      pixel: "Retro",
    },
    avatarDefaultName: "Default (first character of ID)",
    avatarFaceName: (n) => `Face ${n}`,
    avatarCritterName: (n) => `Animal ${n}`,
    avatarGeoName: (n) => `Geometric ${n}`,
    avatarPixelName: (n) => `Retro ${n}`,
    avatarSave: "Save",
    avatarSaveFailed: "Could not change the avatar.",
    profileEdit: "Edit profile",
    profileSave: "Save",
    profileSaveFailed: "Could not change the account details.",
    profileEditPasswordHelp: "Enter your current password to save.",
    passwordChangeButton: "Change password",
    passwordDialogTitle: "Change Password",
    passwordSessionsEndNote:
      "Once the password changes, sign in again in the linked client. Your other console sessions also end.",
    emailVerification: {
      verified: "Verified",
      unverified: "Not verified",
      verifyButton: "Verify",
      title: "Verify Email",
      desc: (address) =>
        `A six-digit code is sent to ${address}. It is valid for 10 minutes and five wrong tries use it up. If you change the email address, you have to verify it again.`,
      sendButton: "Send code",
      resendButton: "Send again",
      resendWait: (seconds) => `You can send it again in ${seconds} seconds.`,
      queued: "The code was queued and is being sent to the mail server.",
      sent: "The mail server accepted the code. Check your inbox; if it does not arrive, look in the spam folder or send it again in a moment.",
      failed: "The code could not be sent. Send it again in a moment, and tell an administrator if this keeps happening.",
      codeLabel: "Verification code (6 digits)",
      confirmButton: "Verify",
      close: "Close",
      wrongCode: (left) => `The code is wrong or has expired. ${left} tries left.`,
      wrongCodeNoneLeft: "The code is wrong or has expired. Ask for a new code.",
      requestFailed: "Could not ask for a verification code.",
      confirmFailed: "Could not check the verification code.",
      loadFailed: "Could not load the verification state.",
    },
    permissionsTitle: "Permissions",
    permissionsNone: "No permissions granted.",
    groupsTitle: "Groups",
    groupsEmpty: "You do not belong to any group.",
    activityTitle: "Activity Stream",
    activityEmpty: "No activity recorded yet.",
    activityShowMore: "Show more",
    activityLoadFailed: "Could not load the activity list.",
    activityMoreFailed: "Could not load the next activity.",
    activityFailedResult: "Failed",
    activityFallback: "Other action",
    logoutFailed: "Could not sign out.",
    today: "Today",
    yesterday: "Yesterday",
    weekdays: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    detail: {
      changedLabel: "Changed",
      changeLabel: "Change",
      reasonLabel: "Reason",
      endedSessionsLabel: "Ended sessions",
      fields: {
        name: "Name",
        email: "Email",
        phone: "Phone",
        department: "Department",
        groupName: "Group name",
        groupDescription: "Description",
        groupLeader: "Group leader",
      },
      avatarDefault: "Default",
      endedSessions: (consoleCount, appCount) =>
        `${consoleCount} console, ${appCount} app`,
    },
    loadFailed: "Could not load the account details.",
    actions: {
        "admin.login": "Signed in to the console",
        "admin.logout": "Signed out of the console",
        "admin.password_change": "Changed own password",
        "admin.password_check": "Current password check failed",
        "admin.idle_timeout.update": "Changed session timeout",
        "admin.avatar.update": "Changed avatar",
        "admin.account.update": "Changed account details",
        "account.email_verification_request": "Asked for an email verification code",
        "account.email_verified": "Verified the email address",
        "account.email_verification_failed": "Email code check failed",
        "auth.login": "Signed in",
        "auth.logout": "Signed out",
        "auth.password_change": "Changed own password",
        "user.approve": "Approved a user",
        "user.bulk_approve": "Approved selected users",
        "user.reject": "Rejected a user",
        "user.revoke": "Deactivated a user",
        "user.reinstate": "Activated a user",
        "user.auto_deactivate": "Deactivated a user automatically",
        "user.reactivation_request": "Requested account activation",
        "user.reactivation_approve": "Approved an account activation",
        "user.reactivation_reject": "Rejected an account activation",
        "user.update": "Edited a user",
        "user.unlock": "Unlocked a user",
        "user.delete": "Deleted a user",
        "user.password_reset": "Reset a password",
        "user.password_recovery": "Password recovery (app approval)",
        "user.login_id_recovery": "Login ID recovery (app approval)",
        "user.roles_update": "Changed admin roles",
        "user.session_revoke": "Ended a user session",
        "user.sessions_revoke_all": "Ended all sessions of a user",
        "user.skill_access_revoke": "Blocked skill access",
        "user.skill_access_grant": "Allowed skill access",
        "user.contact_view": "Viewed contact details",
        "user.delete_approve": "Approved a user disposal",
        "user.delete_reject": "Rejected a user disposal",
        "user.delete_bulk_approve": "Approved selected user disposals",
        "user.delete_request": "Requested disposal of an account",
        "user.delete_withdraw": "Withdrew a disposal request",
        "skill.publish": "Published a skill",
        "skill.version_approve": "Approved a skill version",
        "skill.version_bulk_approve": "Approved selected skill versions",
        "skill.version_reject": "Rejected a skill version",
        "skill.version_block": "Blocked a skill version",
        "skill.version_unblock": "Unblocked a skill version",
        "skill.version_withdraw": "Withdrew a skill version",
        "skill.owner_change": "Changed a skill owner",
        "skill.admin_delete": "Deleted a skill",
        "skill.delete_request": "Requested skill disposal",
        "skill.delete_approve": "Approved a skill disposal",
        "skill.delete_reject": "Rejected a skill disposal",
        "skill.delete_bulk_approve": "Approved selected skill disposals",
        "skill.delete_withdraw": "Withdrew a skill disposal request",
        "skill.plaintext_view": "Viewed skill contents",
        "skill.file_view": "Viewed a skill file",
        "skill.download": "Downloaded a skill",
        "skill.policy_change": "Changed a skill policy",
        "settings.update": "Changed operating settings",
        "settings.inactivity_update": "Changed the inactivity period",
        "settings.two_factor_update": "Changed the second-factor settings",
        "settings.mail_create": "Set up the mail connection",
        "settings.mail_update": "Changed the mail connection",
        "settings.mail_delete": "Deleted the mail connection",
        "settings.mail_test": "Sent a mail test",
        "entry.limit_reached": "Entry limit reached",
        "two_factor.device_registered": "Registered a second-factor device",
        "two_factor.device_released": "Released a second-factor device",
        "two_factor.device_reset": "Reset a second-factor device",
        "two_factor.device_reset_requested": "Requested a device reset",
        "two_factor.device_reset_rejected": "Rejected a device reset request",
        "two_factor.device_reset_withdrawn": "Withdrew a device reset request",
        "user.recovery_requested": "Recovery help requested",
        "user.recovery_request_approved": "Approved a recovery request",
        "user.recovery_request_rejected": "Rejected a recovery request",
        "two_factor.challenge_issued": "Issued a second-factor request",
        "two_factor.challenge_approved": "Approved a second-factor request",
        "two_factor.challenge_denied": "Denied a second-factor request",
        "two_factor.challenge_failed": "Closed a second-factor request after wrong numbers",
        "two_factor.locked": "Locked second-factor approving",
        "scan_rule.create": "Added a filter rule",
        "scan_rule.update": "Edited a filter rule",
        "scan_rule.delete": "Deleted a filter rule",
        "scan_rule.action_change": "Changed a filter rule action",
        "scan_rule.allowlist_change": "Changed a filter rule exception",
        "terms.create": "Drafted terms",
        "terms.update": "Edited terms",
        "terms.publish": "Published terms",
        "terms.delete": "Deleted terms",
        "approval_history.delete": "Deleted decision history",
        "approval_delegate.grant": "Appointed a deputy approver",
        "approval_delegate.revoke": "Released a deputy approver",
        "user.signup": "Requested an account",
        "user.resubmit": "Resubmitted an account request",
        "auth.refresh_reuse_detected": "Sessions ended after a sign-in token was reused",
        "two_factor.challenge_used": "Completed the second factor",
        "skill.secret_scan_timeout": "Secret scan timed out",
        "artifact.create": "Created an artifact",
        "artifact.update": "Updated an artifact",
        "artifact.delete": "Deleted an artifact",
        "artifact.download": "Downloaded an artifact",
        "group.create": "Created a group",
        "group.update": "Updated a group",
        "group.delete": "Deleted a group",
        "group.leader_update": "Changed a group leader",
        "group.member_add": "Added a group member",
        "group.member_remove": "Removed a group member",
        "group.create_request": "Requested group creation",
        "group.delete_request": "Requested group deletion",
        "group.create_request_approve": "Approved a group creation request",
        "group.delete_request_approve": "Approved a group deletion request",
        "group.request_reject": "Rejected a group request",
        "group.request_withdraw": "Withdrew a group request",
        "skill.scope_update": "Changed skill deployment scope",
        "skill.disable": "Deactivated a skill",
        "skill.enable": "Activated a skill",
        "group.disable": "Deactivated a group",
        "group.enable": "Activated a group",
      },
  },
};

export function getMessages(lang: ConsoleLanguage): ConsoleMessages {
  return lang === "en" ? EN_MESSAGES : KO_MESSAGES;
}
