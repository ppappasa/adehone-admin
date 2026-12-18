use serde::{Deserialize, Serialize};
use serde_json::Value;
use synapse_lab_domain::{AdminRole, UserStatus};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReadyzResponse {
    pub status: String,
    pub db: String,
    pub blob_store: String,
    pub master_key_kid: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiUserStatus {
    Pending,
    Active,
    Rejected,
    Revoked,
    Deleted,
}

impl From<UserStatus> for ApiUserStatus {
    fn from(value: UserStatus) -> Self {
        match value {
            UserStatus::Pending => Self::Pending,
            UserStatus::Active => Self::Active,
            UserStatus::Rejected => Self::Rejected,
            UserStatus::Revoked => Self::Revoked,
            UserStatus::Deleted => Self::Deleted,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiAdminRole {
    SystemAdmin,
    UserAdmin,
    SkillAdmin,
    Auditor,
}

impl From<AdminRole> for ApiAdminRole {
    fn from(value: AdminRole) -> Self {
        match value {
            AdminRole::SystemAdmin => Self::SystemAdmin,
            AdminRole::UserAdmin => Self::UserAdmin,
            AdminRole::SkillAdmin => Self::SkillAdmin,
            AdminRole::Auditor => Self::Auditor,
        }
    }
}

impl From<ApiAdminRole> for AdminRole {
    fn from(value: ApiAdminRole) -> Self {
        match value {
            ApiAdminRole::SystemAdmin => Self::SystemAdmin,
            ApiAdminRole::UserAdmin => Self::UserAdmin,
            ApiAdminRole::SkillAdmin => Self::SkillAdmin,
            ApiAdminRole::Auditor => Self::Auditor,
        }
    }
}

/// Minimal group reference (`id` and `name` only). Safe for unauthenticated signup settings
/// and skill scope summaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRefDto {
    pub id: String,
    pub name: String,
}

/// Values the signup web page and the client's signup link need from the server. The page draws
/// the form from the contract; only values an administrator or the installation sets come from
/// here (ADR-0015, ADR-0035).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupSettingsResponse {
    /// `false` while an administrator has paused new signups.
    pub signup_enabled: bool,
    /// Version of the privacy terms to show. Send it back unchanged with the signup.
    pub terms_version: String,
    /// Text of the privacy terms the user agrees to.
    pub terms_text: String,
    /// Active groups available to pick at signup (id and name only, sorted by name).
    #[serde(default)]
    pub groups: Vec<GroupRefDto>,
    /// Addresses of the open account pages, for the links under the client's sign-in. `null`
    /// until the installation sets `SYNAPSE_LAB_PUBLIC_URL` (ADR-0042, ADR-0044). A link carries
    /// only the address and the path, never a login ID, password or reason.
    pub links: Option<SignupLinks>,
    /// Ways the recovery pages can confirm who is asking, in the order `app`, `sms`, `email`:
    /// only methods that an administrator has on and that can work. `app` is the number
    /// matching of ADR-0049. The administrator request is always possible and is not listed.
    #[serde(default)]
    pub recovery_channels: Vec<String>,
}

/// Links to the open account pages. Independent of `signupEnabled`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupLinks {
    /// The new signup page.
    pub signup: String,
    /// The page where a rejected applicant sends the request again.
    pub resubmit: String,
    /// Help with a forgotten password.
    pub recovery_password: String,
    /// Help with a forgotten login ID.
    pub recovery_login_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupRequest {
    pub login_id: String,
    pub password: String,
    pub name: String,
    /// Department name as the user writes it. Optional, at most 100 characters after trimming.
    /// Informational only; administrators group users on the server (ADR-0015).
    #[serde(default)]
    pub department: Option<String>,
    /// Email address. Optional (ADR-0043): absent or blank means none. When given: at most 254
    /// characters, stored as written after trimming, and not required to be unique (ADR-0026).
    #[serde(default)]
    pub email: Option<String>,
    /// Phone number. Optional (ADR-0043): absent or blank means none. When given: digits,
    /// hyphens, spaces and parentheses with an optional leading `+`, holding 7 to 15 digits, at
    /// most 30 characters, stored as written after trimming (ADR-0026).
    #[serde(default)]
    pub phone: Option<String>,
    /// Purpose of use. Required: 10 to 500 characters after trimming.
    pub purpose: String,
    /// Optional single group ID selected at signup (`null` or absent means unassigned).
    #[serde(default)]
    pub group_id: Option<String>,
    pub terms_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupResubmitRequest {
    pub login_id: String,
    pub current_password: String,
    #[serde(default)]
    pub new_password: Option<String>,
    pub name: String,
    /// Department name as the user writes it. Optional, at most 100 characters after trimming.
    /// Informational only; administrators group users on the server (ADR-0015).
    #[serde(default)]
    pub department: Option<String>,
    /// Email address. Optional (ADR-0043): absent or blank means none. When given: at most 254
    /// characters, stored as written after trimming, and not required to be unique (ADR-0026).
    #[serde(default)]
    pub email: Option<String>,
    /// Phone number. Optional (ADR-0043): absent or blank means none. When given: digits,
    /// hyphens, spaces and parentheses with an optional leading `+`, holding 7 to 15 digits, at
    /// most 30 characters, stored as written after trimming (ADR-0026).
    #[serde(default)]
    pub phone: Option<String>,
    /// Purpose of use. Required: 10 to 500 characters after trimming.
    pub purpose: String,
    /// Optional single group ID selected at resubmission (`null` or absent means unassigned).
    #[serde(default)]
    pub group_id: Option<String>,
    pub terms_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupAcceptedResponse {
    pub status: ApiUserStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub login_id: String,
    pub password: String,
    /// The client's own device ID (32 random bytes, URL-safe base64, 43 characters; ADR-0050).
    /// Required while the server requires a registered device (`400 validation_error` when
    /// missing or malformed); ignored while an administrator has switched the requirement off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionDto {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserMeResponse {
    pub id: String,
    pub login_id: String,
    pub name: String,
    #[serde(default)]
    pub department: Option<String>,
    /// Absent for accounts made before email was collected, or by `bootstrap-admin` (ADR-0026).
    #[serde(default)]
    pub email: Option<String>,
    /// Absent for accounts made before the phone number was collected, or by `bootstrap-admin`.
    #[serde(default)]
    pub phone: Option<String>,
    pub status: ApiUserStatus,
    #[serde(default)]
    pub approved_at: Option<String>,
    /// `false` while an administrator has switched the user's skill access off (ADR-0011).
    pub skill_access: bool,
    /// Active groups the user belongs to.
    #[serde(default)]
    pub groups: Vec<AdminAccountGroupDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuthLoginResponse {
    pub session: SessionDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PasswordChangeRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionStatusResponse {
    pub status: ApiUserStatus,
    pub next_check_seconds: u32,
    /// Number of the caller's unread notifications (`GET /notifications`). Added in S0.
    pub unread_notifications: u32,
    /// Number of second-factor requests waiting for this account's client to approve
    /// (`GET /two-factor/challenges`); 0 without a registered device or while the method is
    /// off (ADR-0049 decision 5).
    pub pending_two_factor: u32,
}

/// What a notification points at, so the client can open the matching screen.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationRefDto {
    /// Target kind. Currently `skill`, `group` or `device_reset`; clients ignore unknown values.
    #[serde(rename = "type")]
    pub ref_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationDto {
    pub id: String,
    /// Event kind. Currently `skill.version_approved`, `skill.version_rejected` (also the
    /// system's automatic rejection), `skill.version_blocked`, `skill.contribution_approved`,
    /// `skill.deletion_approved`, `skill.deletion_rejected`, `skill.deleted_by_admin` and
    /// `skill.owner_changed` and `device.reset_requested` (a request to reset the registered device); `admin.message` is reserved. The set grows over time; clients show
    /// unknown kinds with `title` and `body` and never fail on them. Read notifications are
    /// deleted after 30 days and unread ones after 90 days, regardless of the retention settings.
    pub kind: String,
    /// Plain text made by the server. Never interpret as markup.
    pub title: String,
    /// Plain text made by the server. Never interpret as markup.
    pub body: String,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<NotificationRefDto>,
    pub created_at: String,
    /// `null` while unread.
    #[serde(default)]
    pub read_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationListResponse {
    pub items: Vec<NotificationDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Mark notifications read. Send exactly one of `ids` (1–100) or `all: true`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationsReadRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub refresh_token: String,
    /// As in `LoginRequest`. A refresh from another device answers `403 device_mismatch` and
    /// leaves the session alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefreshResponse {
    pub session: SessionDto,
}

/// A user as other users see them: login ID and name only.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillPersonDto {
    pub id: String,
    pub login_id: String,
    pub name: String,
}

/// Who may publish new versions of a skill besides its owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApiContributionPolicy {
    /// Only the owner publishes new versions.
    OwnerOnly,
    /// Any user with skill access may propose a new version; an administrator approves it.
    Open,
}

/// Download statistics (`docs/skill-registry-design.md` 6). The owner's own downloads are not
/// counted.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatsDto {
    /// Archive deliveries so far, repeated downloads by one user included.
    pub download_count: u64,
    /// Distinct users who downloaded so far.
    pub installer_count: u64,
    /// Distinct users who downloaded in the last 30 days (UTC dates).
    pub recent_installer_count: u64,
    /// Rank among skills with an approved version, 1 = most popular. Absent without one.
    #[serde(default)]
    pub popularity_rank: Option<u32>,
}

/// One file of a version's bundle, listed before installing.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileDto {
    /// Full path inside the bundle, `skills/<skill name>/<path>`. Pass it as `path` to read the
    /// file.
    pub path: String,
    pub size: u64,
    pub executable: bool,
    /// `text` or `binary`. Only text files can be read.
    pub classification: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillBundledSkillFilesDto {
    pub name: String,
    pub files: Vec<SkillFileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillFilesResponse {
    pub version_id: String,
    pub skills: Vec<SkillBundledSkillFilesDto>,
}

/// One installed skill version the client asks about.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatusQueryItem {
    pub skill_id: String,
    pub version_id: String,
}

/// Up to 200 items.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatusRequest {
    pub items: Vec<SkillStatusQueryItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillState {
    Active,
    /// Removed by an administrator (deleted or withdrawn after approval).
    Deleted,
    /// Inactive: not offered for new installation. An installed copy stays in use.
    Disabled,
    /// Unknown, or never approved, so it cannot be told apart from a missing one.
    NotFound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillVersionState {
    Active,
    Blocked,
    /// Unknown, or not approved, so it cannot be told apart from a missing one.
    NotFound,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatusItem {
    pub skill_id: String,
    pub version_id: String,
    pub skill_state: ApiSkillState,
    pub version_status: ApiSkillVersionState,
    /// Newest approved version of the skill, when it is still shared.
    #[serde(default)]
    pub latest_version_id: Option<String>,
    #[serde(default)]
    pub latest_version_number: Option<u32>,
    /// A newer `ACTIVE` version exists.
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillStatusResponse {
    pub items: Vec<SkillStatusItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummaryDto {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    /// Owner's login ID and name (no department).
    pub owner: SkillPersonDto,
    pub contribution_policy: ApiContributionPolicy,
    pub visibility: String,
    /// Groups this skill is deployed to when `visibility == "groups"`.
    #[serde(default)]
    pub allowed_groups: Vec<GroupRefDto>,
    /// Newest `ACTIVE` version, if any.
    #[serde(default)]
    pub latest_version_id: Option<String>,
    /// Sequence number of the newest `ACTIVE` version (1, 2, 3, ...).
    #[serde(default)]
    pub latest_version_number: Option<u32>,
    #[serde(default)]
    pub description: Option<String>,
    pub created_at: String,
    /// When the newest `ACTIVE` version was approved; `createdAt` if there is none.
    pub updated_at: String,
    pub stats: SkillStatsDto,
    /// The newest version's share request. Present only for `mine=true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_request: Option<SkillRequestDto>,
}

/// Where the owner's newest share request stands.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillRequestDto {
    pub version_id: String,
    pub status: ApiSkillVersionStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillListResponse {
    pub items: Vec<SkillSummaryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// One place where the secret scan found something. The matched value is never part of a
/// response, a history entry, an audit record, a notification or a log: only where it is and which
/// rule found it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanFindingDto {
    /// Full path inside the bundle, `skills/<skill name>/<path>`.
    pub path: String,
    /// 1-based line of the match.
    pub line: u32,
    /// Stable rule ID, for example `aws_access_key_id`.
    pub rule_id: String,
    /// Display name of the rule, for example `AWS 액세스 키 ID`.
    pub rule_name: String,
}

/// Why the system rejected a version at finalization (`docs/skill-registry-design.md` 5.12,
/// ADR-0021). The version is `REJECTED`, never reaches the approval queue and does not block a new
/// upload of the same skill.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillAutoRejectionDto {
    /// Always `secret_detected` for now; clients show unknown codes with `message` and the findings.
    pub code: String,
    /// Version of the rule set that was applied; it grows with every rule change.
    pub rules_version: u32,
    /// Number of findings, which can exceed the 50 listed.
    pub total_findings: u32,
    /// At most 50 findings, in bundle order.
    pub findings: Vec<SkillScanFindingDto>,
}

/// Findings of rules whose action is `WARN` (`docs/skill-registry-design.md` 5.13). The version is
/// still `PENDING` and can be approved; the approval screen shows these as a warning. Only paths,
/// lines and rules, never the matched values.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillScanWarningsDto {
    /// Version of the rule set that was applied.
    pub rules_version: u32,
    /// Number of findings, which can exceed the 50 listed.
    pub total_findings: u32,
    /// At most 50 findings, in bundle order.
    pub findings: Vec<SkillScanFindingDto>,
}

/// Who rejected a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiRejectSource {
    /// An administrator decided.
    Admin,
    /// The server rejected it on its own (secret scan).
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillVersionDto {
    pub id: String,
    pub skill_id: String,
    pub bundle_digest: String,
    pub archive_sha256: String,
    pub compressed_bytes: u64,
    pub manifest: Value,
    #[serde(default)]
    pub release_notes: Option<String>,
    /// Sequence number among the skill's approved versions. Absent until approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_number: Option<u32>,
    /// Who published this version. Differs from the owner for a contribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<SkillPersonDto>,
    /// The version this one was made from, when the publisher said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version_id: Option<String>,
    pub status: ApiSkillVersionStatus,
    /// Why the share request was rejected. Shown to the version's publisher only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
    /// Present when the system rejected the version (`rejectionReason` then summarizes it).
    /// Shown to the version's publisher only; the finalize response carries it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_rejection: Option<SkillAutoRejectionDto>,
    /// Present when rules set to `WARN` matched; the version stays `PENDING`. Shown to the
    /// version's publisher only, until it is approved; the finalize response carries it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_warnings: Option<SkillScanWarningsDto>,
    /// Deployment scope requested for this version (`org` or `groups`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_scope: Option<ApiSkillScope>,
    /// Per-group review status when `targetScope == "groups"`. Shown to publisher/owner.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub group_reviews: Vec<SkillVersionGroupReviewDto>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillDetailResponse {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub owner: SkillPersonDto,
    pub contribution_policy: ApiContributionPolicy,
    pub stats: SkillStatsDto,
    pub visibility: String,
    /// Groups this skill is deployed to when `visibility == "groups"`.
    #[serde(default)]
    pub allowed_groups: Vec<GroupRefDto>,
    pub can_manage: bool,
    pub created_at: String,
    /// The skill is inactive. Only its owner, publishers and earlier downloaders still see it.
    #[serde(default)]
    pub disabled: bool,
    pub versions: Vec<SkillVersionDto>,
    /// Owner only: the most recent deletion request, whatever its state. Absent when there is
    /// none, and for everyone else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletion_request: Option<SkillDeletionRequestDto>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillUploadReserveRequest {
    /// The skill to add a version to. Absent for a new skill.
    #[serde(default)]
    pub skill_id: Option<String>,
    pub name: String,
    /// The version this one was made from, usually the installed one. Stored for the approval
    /// screen, which warns when it is not the newest approved version. Must be a version of
    /// `skillId` (`422 invalid_base_version`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version_id: Option<String>,
    /// Who may contribute new versions. Only read for a new skill (`skillId` absent), default
    /// `owner_only`; ignored otherwise (change it with `PATCH /skills/{id}/policy`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contribution_policy: Option<ApiContributionPolicy>,
    /// Deployment scope requested for this upload (`org` or `groups`). Defaults to `org` for new
    /// skills, or inherits the existing skill's scope when omitted for a new version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_scope: Option<ApiSkillScope>,
    /// Target group IDs when `targetScope == "groups"`. Every ID must be an active group the
    /// caller belongs to. Non-owner contributors cannot expand or alter an existing skill's scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_group_ids: Option<Vec<String>>,
}

/// Change a skill's contribution policy. Owner only.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillPolicyUpdateRequest {
    pub contribution_policy: ApiContributionPolicy,
}

/// State of a deletion request (ADR-0018). Only `PENDING` can still change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiDeletionRequestStatus {
    Pending,
    /// An administrator approved it and the skill or account is deleted.
    Approved,
    /// An administrator rejected it; the skill or account stays (`decisionReason` says why).
    Rejected,
    /// The owner or account holder withdrew it.
    Withdrawn,
}

/// Asks an administrator to delete a skill. Owner only.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillDeletionRequestCreate {
    /// 1 to 500 characters after trimming.
    pub reason: String,
}

/// A deletion request as its owner sees it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillDeletionRequestDto {
    pub id: String,
    pub status: ApiDeletionRequestStatus,
    pub reason: String,
    /// The administrator's reason, present on a `REJECTED` request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_reason: Option<String>,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillDeletionRequestResponse {
    pub request: SkillDeletionRequestDto,
}

/// Asks an administrator to delete one's own account (ADR-0027).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserDeletionRequestCreate {
    /// 1 to 500 characters after trimming.
    pub reason: String,
}

/// An account deletion request as its holder sees it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserDeletionRequestDto {
    pub id: String,
    /// `APPROVED` is never returned: an approved request deletes the account that would read it.
    pub status: ApiDeletionRequestStatus,
    pub reason: String,
    /// The administrator's reason, present on a `REJECTED` request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_reason: Option<String>,
    pub requested_at: String,
    /// When the request was rejected or withdrawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserDeletionRequestResponse {
    pub request: UserDeletionRequestDto,
}

/// The account holder's latest deletion request, absent when there is none.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserDeletionRequestStateResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<UserDeletionRequestDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillUploadReserveResponse {
    pub upload_id: String,
    pub skill_id: String,
    pub version_id: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillUploadFinalizeRequest {
    pub archive_sha256: String,
    pub compressed_bytes: u64,
    #[serde(default)]
    pub release_notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactCreateRequest {
    pub content: String,
    pub content_type: String,
    pub file_name: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactUpdateRequest {
    pub expected_revision: i64,
    pub content: String,
    pub content_type: String,
    pub file_name: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactMetadataDto {
    pub id: String,
    pub owner_id: String,
    #[serde(default)]
    pub title: Option<String>,
    pub file_name: String,
    pub content_type: String,
    pub revision: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactListResponse {
    pub items: Vec<ArtifactMetadataDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminLoginRequest {
    pub login_id: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMeResponse {
    pub id: String,
    pub login_id: String,
    pub name: String,
    pub roles: Vec<ApiAdminRole>,
    /// Deputy approver appointments in effect; they are not roles.
    pub delegations: Vec<ApiApprovalTargetType>,
    /// Active groups where this account is the designated leader.
    #[serde(default)]
    pub leader_groups: Vec<AdminAccountGroupDto>,
    /// Total number of active groups this account belongs to.
    #[serde(default)]
    pub member_group_count: u64,
    pub csrf_token: String,
    /// The account's avatar (`initial`, or `01` to `23` in `face-`, `critter-`, `geo-`, `pixel-`),
    /// for the console's sidebar. The server always sends it; a missing value reads as `initial`.
    #[serde(default = "default_avatar")]
    pub avatar: String,
}

fn default_avatar() -> String {
    "initial".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminReauthRequest {
    pub password: String,
}

/// The caller's console session, which the console uses to sign out on its own once the session
/// has gone unused for the configured idle timeout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSessionResponse {
    /// The account's own idle timeout in minutes, chosen by the account holder (default 30).
    pub idle_minutes: u32,
    /// Seconds until the session ends unless it is used. Relative to the server's clock, so a
    /// browser whose clock is off still counts down correctly.
    pub remaining_seconds: i64,
}

/// The idle timeout the signed-in account chooses for its own console sessions.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminIdleTimeoutUpdateRequest {
    /// One of 15, 30, 60, 180 or 360. There is no unlimited choice.
    pub idle_minutes: u32,
}

/// The signed-in account changing its own password from the console.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminPasswordChangeRequest {
    pub current_password: String,
    /// 10–128 characters, without the login ID, not a common password. The console compares the
    /// confirmation on screen and never sends it.
    pub new_password: String,
}

/// The signed-in account's own details for its account page (issue #62). Email and phone are
/// shown in full to the account holder, without an audit entry, as `GET /v1/synapse-lab/me` does
/// (ADR-0026).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAccountResponse {
    pub id: String,
    pub login_id: String,
    pub name: String,
    /// Absent for accounts made before email was collected, or by `bootstrap-admin` (ADR-0026).
    #[serde(default)]
    pub email: Option<String>,
    /// Absent for accounts made before the phone number was collected, or by `bootstrap-admin`.
    #[serde(default)]
    pub phone: Option<String>,
    /// The department typed at signup or set by an administrator; absent when none.
    #[serde(default)]
    pub department: Option<String>,
    /// `initial` (the first character of the login ID) or `01` to `23` in one of `face-`,
    /// `critter-`, `geo-`, or `pixel-`. The console draws them; the server stores only the ID.
    pub avatar: String,
    /// Groups the account belongs to. Always empty until groups exist (architecture D20).
    pub groups: Vec<AdminAccountGroupDto>,
    /// Seconds left of the lock that five wrong current passwords in a row put on the console's
    /// password checks (ADR-0033); absent when there is none. The console disables the buttons
    /// that would ask for the password until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_check_locked_seconds: Option<u64>,
    /// Whether the email address on file is proven, and where a code stands (ADR-0054).
    pub email_verification: AccountEmailVerificationDto,
}

/// The proof of an account's own email address, as the account screen needs it (ADR-0054).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountEmailVerificationDto {
    /// The address on file now is the one a code was entered for. Any change of the address drops
    /// this.
    pub verified: bool,
    /// A code can be asked for: an address is on file and the mail connection is usable.
    pub available: bool,
    /// The code that was asked for and not yet used up; absent when none is waiting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<EmailVerificationPendingDto>,
}

/// A code that was sent (or is being sent) to the address on file.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailVerificationPendingDto {
    /// `QUEUED` (not sent yet or being retried), `SENT` (the mail server accepted it) or `FAILED`
    /// (it could not be sent; ask again later or tell an administrator).
    pub delivery: String,
    /// When the code stops working.
    pub expires_at: String,
    /// Seconds until another code may be asked for; `0` when it may be asked for now.
    pub resend_after_seconds: u64,
}

/// A code was queued for the address on file. Nothing says whether it was sent yet.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailVerificationRequestResponse {
    pub expires_at: String,
    pub resend_after_seconds: u64,
}

/// The six-digit code from the mail.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailVerificationConfirmRequest {
    pub code: String,
}

/// The account holder changes their own name, email, phone number or department (issues #62 and
/// #74). Leave out what stays; at least one must change. Email and phone follow the signup rules
/// and cannot be cleared; the department can.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAccountUpdateRequest {
    /// The account's current password, checked before anything changes.
    pub current_password: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
    /// New department text. An empty or blank value clears it (ADR-0015); leave it out to keep it.
    #[serde(default)]
    pub department: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAccountGroupDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub is_leader: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAvatarUpdateRequest {
    /// `initial` or `01` to `23` in one of `face-`, `critter-`, `geo-`, or `pixel-`.
    pub avatar: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAvatarResponse {
    pub avatar: String,
}

/// One thing the signed-in account did, from the audit log. Only what the account page needs:
/// never the audit entry's metadata, which can hold other accounts' details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminActivityItemDto {
    pub id: String,
    pub created_at: String,
    /// The audit action, e.g. `skill.version_approve`. The console words it.
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    /// The target's login ID (users) or skill name (skills and skill versions), when it still
    /// exists. Plain text.
    pub target_label: Option<String>,
    /// `SUCCESS`, or the audit result of a refusal.
    pub result: String,
    /// What the console shows under the entry, from a fixed list of keys per action. Never the
    /// audit entry's metadata as such, which can name other accounts or hold their values.
    pub details: Vec<AdminActivityDetailDto>,
}

/// One line of an activity entry's detail: a stable `key` the console words, and a plain-text
/// `value`. Only keys the server chose for that action are ever sent (see `AdminActivityItemDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminActivityDetailDto {
    /// `changed` (field names, comma-separated: `name`, `email`, `phone`, `department`), `from`
    /// and `to` (the value before and after), `reason` (the text the account typed),
    /// `endedConsoleSessions` and `endedAppSessions` (counts).
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminActivityListResponse {
    /// Newest first, at most 10.
    pub items: Vec<AdminActivityItemDto>,
    /// Pass it as `cursor` for the next 10; absent on the last page.
    pub next_cursor: Option<String>,
}

/// When the signed-in account last changed its own password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminPasswordStatusResponse {
    /// `YYYY-MM-DDTHH:MM:SSZ` of the latest change through the console or the app; `null` if the
    /// account holder never changed it. A password reset by an administrator does not count.
    pub changed_at: Option<String>,
}

/// Who made a `REVOKED` (inactive) account inactive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiRevokedReason {
    Admin,
    /// The server, after the inactivity period. The holder may ask to be activated again.
    Inactivity,
}

impl ApiRevokedReason {
    pub fn from_db_str(raw: Option<&str>) -> Option<Self> {
        match raw? {
            "ADMIN" => Some(Self::Admin),
            "INACTIVITY" => Some(Self::Inactivity),
            _ => None,
        }
    }
}

/// Asks to activate an account the server made inactive.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReactivationRequestCreate {
    pub login_id: String,
    pub password: String,
    /// 1 to 500 characters.
    pub reason: String,
}

impl std::fmt::Debug for ReactivationRequestCreate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReactivationRequestCreate")
            .field("login_id", &self.login_id)
            .field("password", &"[redacted]")
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReactivationRequestAccepted {
    pub requested_at: String,
}

/// One pending request to activate an account.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminReactivationRequestDto {
    pub id: String,
    pub user_id: String,
    /// Optimistic lock to send back with the decision.
    pub version: i64,
    pub login_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_active_at: Option<String>,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminReactivationRequestListResponse {
    pub items: Vec<AdminReactivationRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminReactivationDecision {
    /// The request's `version`.
    pub version: i64,
    /// Required to reject, ignored to approve.
    #[serde(default)]
    pub reason: Option<String>,
}

/// How long an account may go unused before it becomes inactive (ADR-0047).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InactivitySettingsDto {
    pub version: i64,
    /// 15, 30, 60 or 90; 30 until changed.
    pub days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InactivitySettingsUpdateRequest {
    pub version: i64,
    pub days: u32,
    pub reason: String,
}

/// Makes a skill or group inactive, or active again.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminEntityStateRequest {
    /// The skill's or group's `version`.
    pub version: i64,
    pub reason: String,
}

/// State of a group: in use, stopped, or removed (kept for the record).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiGroupStatus {
    Active,
    Disabled,
    Deleted,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserListItemDto {
    pub id: String,
    pub login_id: String,
    pub name: String,
    #[serde(default)]
    pub department: Option<String>,
    pub status: ApiUserStatus,
    /// Why a `REVOKED` account is inactive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_reason: Option<ApiRevokedReason>,
    pub version: i64,
    pub locked: bool,
    /// `false` while skill access is switched off.
    pub skill_access: bool,
    pub roles: Vec<ApiAdminRole>,
    #[serde(default)]
    pub last_login_at: Option<String>,
    pub created_at: String,
    /// The account was resubmitted after a rejection. On a `PENDING` row the request waiting
    /// for a decision is a resubmission rather than a first signup.
    #[serde(default)]
    pub resubmitted: bool,
    /// Requested group chosen at signup/resubmission (when active and set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_group: Option<GroupRefDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserListResponse {
    pub items: Vec<AdminUserListItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, so the console can show `51–100 of 128`.
    pub total: u64,
}

/// Account counts for the user screen's summary, over the accounts approved at least once that
/// are not deleted, and independent of the list's filters and pages.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserSummaryResponse {
    /// Every account approved at least once that is not deleted; pending and rejected signups,
    /// which were never approved, are not counted.
    pub total: u64,
    /// Accounts in `ACTIVE`, locked or not.
    pub active: u64,
    /// Accounts in `REVOKED`.
    pub revoked: u64,
    /// `ACTIVE` accounts locked right now after repeated sign-in failures; part of `active`.
    pub locked: u64,
    /// Accounts in `DELETED` that had been approved at least once (`managed=true&status=DELETED`).
    #[serde(default)]
    pub deleted: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserStatusHistoryItemDto {
    pub id: String,
    #[serde(default)]
    pub from_status: Option<String>,
    pub to_status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub actor_id: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummaryDto {
    pub id: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDetailResponse {
    pub id: String,
    pub login_id: String,
    pub name: String,
    #[serde(default)]
    pub department: Option<String>,
    /// The email address hidden for display (`j***@corp.example.com`). The full value comes only
    /// from the audited `POST /admin/api/users/{id}/contact` (ADR-0026). Absent for accounts made
    /// before email was collected, or by `bootstrap-admin`.
    #[serde(default)]
    pub email_masked: Option<String>,
    /// The phone number hidden for display (`***-****-5678`); see `emailMasked`.
    #[serde(default)]
    pub phone_masked: Option<String>,
    pub purpose: String,
    pub status: ApiUserStatus,
    /// Why a `REVOKED` account is inactive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_reason: Option<ApiRevokedReason>,
    /// What the inactivity period is counted from: the latest app or console sign-in, token
    /// refresh, approval or activation.
    #[serde(default)]
    pub last_active_at: Option<String>,
    pub version: i64,
    pub must_change_password: bool,
    pub failed_count: i64,
    #[serde(default)]
    pub locked_until: Option<String>,
    #[serde(default)]
    pub approved_by: Option<String>,
    #[serde(default)]
    pub approved_at: Option<String>,
    #[serde(default)]
    pub last_login_at: Option<String>,
    pub created_at: String,
    /// Terms version the user agreed to with the latest signup or resubmission. Absent for an
    /// account that never signed up, such as the bootstrap administrator.
    #[serde(default)]
    pub terms_version: Option<String>,
    /// The terms text the user agreed to, as it read then. Absent when no copy was kept: agreements
    /// recorded before copies were kept, under terms that have changed since.
    #[serde(default)]
    pub terms_text: Option<String>,
    /// When the user agreed to `termsVersion`.
    #[serde(default)]
    pub terms_agreed_at: Option<String>,
    /// `false` while skill access is switched off.
    pub skill_access: bool,
    /// Why skill access was switched off. Administrators only; the user is not told.
    #[serde(default)]
    pub skill_access_reason: Option<String>,
    /// When skill access was switched off.
    #[serde(default)]
    pub skill_access_changed_at: Option<String>,
    pub roles: Vec<ApiAdminRole>,
    /// Requested group selected at signup/resubmission, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_group: Option<GroupRefDto>,
    /// Active groups this user currently belongs to.
    #[serde(default)]
    pub groups: Vec<AdminAccountGroupDto>,
    pub status_history: Vec<UserStatusHistoryItemDto>,
    pub active_sessions: Vec<SessionSummaryDto>,
    /// The registered second-factor device (ADR-0049). Absent when none is registered. The device
    /// identifier itself is never stored or shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub two_factor_device: Option<AdminTwoFactorDeviceDto>,
}

/// What an administrator may see of an account's registered second-factor device.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorDeviceDto {
    /// The display name the client sent, as plain text.
    pub name: String,
    pub registered_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
    /// Set while approving is locked after repeated wrong numbers.
    #[serde(default)]
    pub locked_until: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserUpdateRequest {
    pub version: i64,
    #[serde(default)]
    pub name: Option<String>,
    /// New department text. An empty or blank value clears it; leave it out to keep it.
    #[serde(default)]
    pub department: Option<String>,
    /// New email address, under the signup rule. It cannot be cleared; leave it out to keep it.
    #[serde(default)]
    pub email: Option<String>,
    /// New phone number, under the signup rule. It cannot be cleared; leave it out to keep it.
    #[serde(default)]
    pub phone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminStateTransitionRequest {
    pub version: i64,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Switches a user's skill access on or off (ADR-0011).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillAccessRequest {
    pub version: i64,
    /// `false` switches skill access off and needs a reason of 1 to 500 characters.
    pub allowed: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AssetDisposition {
    Transfer,
    Dispose,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeleteRequest {
    pub version: i64,
    pub reason: String,
    pub asset_disposition: AssetDisposition,
    #[serde(default)]
    pub transfer_to_user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminPasswordResetResponse {
    pub temporary_password: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminRoleUpdateRequest {
    pub version: i64,
    pub roles: Vec<ApiAdminRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkApproveItemDto {
    pub user_id: String,
    pub version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkApproveRequest {
    pub items: Vec<BulkApproveItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkApproveResultItemDto {
    pub user_id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BulkApproveResponse {
    pub results: Vec<BulkApproveResultItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSettingsDto {
    pub version: i64,
    pub signup_enabled: bool,
    pub max_pending_signups: u32,
    /// Whether approval records are deleted once their retention period passes: rejected and
    /// unprocessed signups, rejected or withdrawn account deletion requests, rejected or withdrawn
    /// skill versions and skill deletion requests. Pending requests, approved users and versions,
    /// and audit logs are never deleted. Notifications are not affected by this switch.
    pub auto_delete_enabled: bool,
    /// Retention period of user approval records (signups and account deletion requests), in
    /// days (1 to 365).
    pub user_approval_retention_days: u32,
    /// Retention period of skill approval records (skill versions and skill deletion requests),
    /// in days (1 to 365).
    pub skill_approval_retention_days: u32,
    /// Days after which a read notification is deleted, counted from reading (1 to 365). Applies
    /// whatever `autoDeleteEnabled` says.
    pub read_notification_retention_days: u32,
    /// Days after which an unread notification is deleted, counted from creation (1 to 365).
    /// Applies whatever `autoDeleteEnabled` says.
    pub unread_notification_retention_days: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSettingsUpdateRequest {
    pub version: i64,
    pub signup_enabled: bool,
    pub max_pending_signups: u32,
    pub auto_delete_enabled: bool,
    pub user_approval_retention_days: u32,
    pub skill_approval_retention_days: u32,
    pub read_notification_retention_days: u32,
    pub unread_notification_retention_days: u32,
}

/// Where privacy terms stand. The status only moves forward: `UNPUBLISHED`, `PUBLISHED`, `RETIRED`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiTermsStatus {
    /// Never published. The name and text can still be edited, and the terms can be deleted.
    Unpublished,
    /// In force: signups show these terms. Exactly one version is in force; it cannot be edited or
    /// deleted.
    Published,
    /// Was in force and has been replaced. Cannot be edited or published again; can be deleted.
    Retired,
}

/// One version of the privacy terms (ADR-0029).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsVersionDto {
    pub id: String,
    /// Name typed by the administrator, unique ignoring case. It carries no order; `seq` does.
    pub version: String,
    /// The terms text, shown as plain text.
    pub text: String,
    /// Publication order, given when the version is published (highest + 1). `null` until then.
    pub seq: Option<i64>,
    pub status: ApiTermsStatus,
    pub created_at: String,
    /// Login ID of the author; `null` for terms made by the server itself (migration).
    pub created_by_login_id: Option<String>,
    /// Name of the author's account, shown as `name(loginId)`; `null` with the login ID.
    pub created_by_name: Option<String>,
    pub updated_at: String,
    pub published_at: Option<String>,
    pub retired_at: Option<String>,
    /// Grows with every change. Send it back with an edit, a publish or a delete.
    pub revision: i64,
}

/// Every terms version: the one in force, the unpublished ones (newest first), then the retired
/// ones (highest `seq` first).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsListResponse {
    pub items: Vec<TermsVersionDto>,
}

/// Adds terms as unpublished (`SYSTEM_ADMIN`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsCreateRequest {
    /// 1 to 40 characters, not used by other terms (ignoring case).
    pub version: String,
    /// 1 to 10,000 characters.
    pub text: String,
}

/// Edits unpublished terms (`SYSTEM_ADMIN`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsUpdateRequest {
    pub version: String,
    pub text: String,
    /// The `revision` the editor saw.
    pub revision: i64,
}

/// Publishes unpublished terms (`SYSTEM_ADMIN`). The terms in force are retired in the same step.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsPublishRequest {
    /// The `revision` the administrator saw when deciding to publish.
    pub revision: i64,
}

/// Deletes unpublished or retired terms (`SYSTEM_ADMIN`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsDeleteRequest {
    /// The `revision` the administrator saw.
    pub revision: i64,
    /// 1 to 500 characters; recorded in the audit log.
    pub reason: String,
}

/// Whether a secret scan rule ships with the server or was added by an administrator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSecretScanRuleKind {
    /// Seeded by the server. Name, pattern and description cannot change; it cannot be deleted.
    Builtin,
    /// Added by an administrator.
    Custom,
}

/// What a match of the rule does at finalization (`docs/skill-registry-design.md` 5.13). The
/// console shows the three as `차단`, `경고` and `해제`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSecretScanAction {
    /// Block: the version is rejected by the system. Default of built-in rules.
    Reject,
    /// Warn: the version stays `PENDING`; the publisher and the approver see the findings and an
    /// administrator decides. Default of custom rules.
    Warn,
    /// Off: the rule is not checked.
    Off,
}

/// How a rule's `pattern` is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSecretScanMatchType {
    /// The text as typed: a line containing it matches. Special characters have no meaning.
    /// Default of custom rules.
    Text,
    /// A regular expression for the linear-time engine. Every built-in rule is one.
    Regex,
}

/// How an allow-list entry is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSecretScanAllowKind {
    /// The matched text equals `value` exactly (for example a documented example key).
    Value,
    /// The bundle path matches the glob `value`: `*` stays within a segment, `**` crosses `/`,
    /// `?` is one character.
    Path,
}

/// One false-positive filter of a rule. A finding it covers is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanAllowEntryDto {
    pub kind: ApiSecretScanAllowKind,
    /// 1 to 500 characters.
    pub value: String,
}

/// A rule of the secret scan. Rules are not secret: the pattern and the allow-list are shown as is.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanRuleDto {
    /// Fixed for built-in rules (for example `aws_access_key_id`); `custom_…` for custom rules.
    pub id: String,
    pub name: String,
    pub kind: ApiSecretScanRuleKind,
    /// Text or regular expression, as `matchType` says.
    pub pattern: String,
    pub match_type: ApiSecretScanMatchType,
    /// Letters match regardless of case.
    pub case_insensitive: bool,
    pub description: String,
    pub action: ApiSecretScanAction,
    /// At most 50 entries.
    pub allow: Vec<SecretScanAllowEntryDto>,
    pub created_at: String,
    pub updated_at: String,
    /// Login ID of the administrator who changed the rule last. Absent for an unchanged built-in
    /// rule or a deleted account.
    #[serde(default)]
    pub updated_by_login_id: Option<String>,
    /// Optimistic lock value, required to change or delete the rule.
    pub version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanRuleListResponse {
    /// Grows by one with every rule change; finalization records the value it applied.
    pub rules_version: u32,
    /// Most rules allowed, built-in rules included (100).
    pub max_rules: u32,
    /// Built-in rules first, then custom rules in the order they were added.
    pub items: Vec<SecretScanRuleDto>,
}

/// Adds a custom rule (`SYSTEM_ADMIN`, recent re-authentication).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanRuleCreateRequest {
    /// 1 to 100 characters.
    pub name: String,
    /// 1 to 500 characters; a `REGEX` pattern must compile (`422 invalid_pattern`).
    pub pattern: String,
    /// `TEXT` when absent.
    #[serde(default)]
    pub match_type: Option<ApiSecretScanMatchType>,
    /// `true` when absent.
    #[serde(default)]
    pub case_insensitive: Option<bool>,
    /// Up to 500 characters.
    #[serde(default)]
    pub description: Option<String>,
    /// `WARN` when absent: try the rule before making it block.
    #[serde(default)]
    pub action: Option<ApiSecretScanAction>,
    #[serde(default)]
    pub allow: Vec<SecretScanAllowEntryDto>,
    /// 1 to 500 characters; recorded in the audit log.
    pub reason: String,
}

/// Changes a rule (`SYSTEM_ADMIN`, recent re-authentication). Only the fields sent change. A
/// built-in rule takes only `action` and `allow` (`422 builtin_rule_readonly` otherwise).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanRuleUpdateRequest {
    pub version: i64,
    /// 1 to 500 characters; recorded in the audit log.
    pub reason: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub match_type: Option<ApiSecretScanMatchType>,
    #[serde(default)]
    pub case_insensitive: Option<bool>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub action: Option<ApiSecretScanAction>,
    /// Replaces the whole allow-list.
    #[serde(default)]
    pub allow: Option<Vec<SecretScanAllowEntryDto>>,
}

/// Deletes a custom rule (`SYSTEM_ADMIN`, recent re-authentication).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanRuleDeleteRequest {
    pub version: i64,
    /// 1 to 500 characters; recorded in the audit log.
    pub reason: String,
}

/// Tries a pattern on sample text. The sample is used in memory only: it is not stored, audited or
/// logged.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanTestRequest {
    /// The pattern to try, saved or not (1 to 500 characters).
    pub pattern: String,
    /// `REGEX` when absent.
    #[serde(default)]
    pub match_type: Option<ApiSecretScanMatchType>,
    /// `false` when absent.
    #[serde(default)]
    pub case_insensitive: Option<bool>,
    #[serde(default)]
    pub allow: Vec<SecretScanAllowEntryDto>,
    /// Up to 64 KiB of text.
    pub sample: String,
    /// Bundle path the sample stands for, so `PATH` allow entries can be tried.
    #[serde(default)]
    pub path: Option<String>,
}

/// Where the pattern matched. The matched text is not returned; the console reads it from its own
/// sample.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanTestMatchDto {
    /// 1-based line of the sample.
    pub line: u32,
    /// Start of the match within the line, in UTF-16 code units (JavaScript string index).
    pub start: u32,
    /// End of the match within the line (exclusive), in UTF-16 code units.
    pub end: u32,
    /// An allow-list entry covers the match, so the scan would ignore it.
    pub allowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanTestResponse {
    /// At most 200 matches, in sample order.
    pub matches: Vec<SecretScanTestMatchDto>,
    /// More matches exist than the 200 listed.
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogItemDto {
    pub id: String,
    pub created_at: String,
    #[serde(default)]
    pub actor_id: Option<String>,
    pub action: String,
    pub target_type: String,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub client_ip: Option<String>,
    pub result: String,
    #[serde(default)]
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogListResponse {
    pub items: Vec<AuditLogItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, so the console can show `51–100 of 128`.
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSystemStatusResponse {
    pub server_version: String,
    pub db_engine: String,
    pub master_key_kid: String,
    pub uptime_seconds: u64,
    /// Proxies whose `X-Forwarded-For` is believed when attempts are counted per address
    /// (`SYNAPSE_LAB_TRUSTED_PROXIES`, default loopback). Empty: the header is never read.
    pub trusted_proxies: Vec<String>,
    /// True once a request carried `X-Forwarded-For` from an address that is not a trusted proxy
    /// since the server started: the usual sign that a reverse proxy is not listed.
    pub forwarded_header_ignored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillStatus {
    Active,
    /// Not offered for new installation; those who already installed it keep it.
    Disabled,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillVersionStatus {
    /// Waiting for an administrator's decision; shared with nobody.
    Pending,
    Active,
    Rejected,
    /// The share request was cancelled before a decision.
    Withdrawn,
    Blocked,
}

impl ApiSkillVersionStatus {
    pub fn from_db_str(raw: &str) -> Option<Self> {
        Some(match raw {
            "PENDING" => Self::Pending,
            "ACTIVE" => Self::Active,
            "REJECTED" => Self::Rejected,
            "WITHDRAWN" => Self::Withdrawn,
            "BLOCKED" => Self::Blocked,
            _ => return None,
        })
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Active => "ACTIVE",
            Self::Rejected => "REJECTED",
            Self::Withdrawn => "WITHDRAWN",
            Self::Blocked => "BLOCKED",
        }
    }
}

/// Sharing scope: `org` deploys to every approved user; `groups` restricts deployment to the
/// approved target groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ApiSkillScope {
    Org,
    Groups,
}

impl ApiSkillScope {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Org => "org",
            Self::Groups => "groups",
        }
    }

    pub fn from_db_str(raw: &str) -> Option<Self> {
        match raw {
            "org" => Some(Self::Org),
            "groups" => Some(Self::Groups),
            _ => None,
        }
    }
}

fn default_org_visibility() -> String {
    "org".to_owned()
}

fn default_org_scope() -> ApiSkillScope {
    ApiSkillScope::Org
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillVersionGroupReviewStatus {
    Pending,
    Approved,
    Rejected,
    Withdrawn,
}

impl ApiSkillVersionGroupReviewStatus {
    pub fn from_db_str(raw: &str) -> Option<Self> {
        Some(match raw {
            "PENDING" => Self::Pending,
            "APPROVED" => Self::Approved,
            "REJECTED" => Self::Rejected,
            "WITHDRAWN" => Self::Withdrawn,
            _ => return None,
        })
    }

    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
            Self::Withdrawn => "WITHDRAWN",
        }
    }
}

/// Per-group independent approval state for a skill version (`targetScope == "groups"`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillVersionGroupReviewDto {
    pub group_id: String,
    pub group_name: String,
    pub status: ApiSkillVersionGroupReviewStatus,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by_login_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
    /// Whether the current console caller may approve/reject this group's review.
    #[serde(default)]
    pub can_decide: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillSummaryDto {
    pub id: String,
    pub name: String,
    pub owner_id: String,
    pub owner_login_id: String,
    pub owner_name: String,
    pub owner_status: ApiUserStatus,
    pub status: ApiSkillStatus,
    /// `org` (all approved users) or `groups` (restricted to `allowedGroups`).
    #[serde(default = "default_org_visibility")]
    pub visibility: String,
    /// Active groups this skill is currently deployed to when `visibility == "groups"`.
    #[serde(default)]
    pub allowed_groups: Vec<GroupRefDto>,
    /// Optimistic lock counter for owner change, scope change, and deletion.
    pub version: i64,
    pub version_count: i64,
    pub pending_version_count: i64,
    /// Versions that were approved, whether or not they are blocked now.
    pub approved_version_count: i64,
    pub blocked_version_count: i64,
    pub contribution_policy: ApiContributionPolicy,
    /// Downloads and rank, as in the app catalog (the owner's own downloads are not counted).
    pub stats: SkillStatsDto,
    /// The pending deletion request, if any. It is decided in the approval queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_deletion_request_id: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

/// Counts for the skill screen's summary over the skills that have an approved version and are not
/// deleted, independent of the list's filters and pages.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillCountsResponse {
    /// Skills that are not deleted and have had an approved version (`ACTIVE` or `BLOCKED`).
    pub total: u64,
    /// Of those, skills with at least one version in `ACTIVE`, that is, not blocked throughout.
    pub approved: u64,
    /// Versions of those skills, in any status.
    pub versions: u64,
    /// Versions of those skills in `BLOCKED`.
    pub blocked_versions: u64,
    /// Deleted skills that had an approved version (`managed=true&status=DELETED`).
    #[serde(default)]
    pub deleted: u64,
    /// Of `total`, skills that are inactive.
    #[serde(default)]
    pub disabled: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillListResponse {
    pub items: Vec<AdminSkillSummaryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, so the console can show `51–100 of 128`.
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillFileDto {
    pub path: String,
    pub size: u64,
    pub executable: bool,
    /// `text` or `binary`.
    pub classification: String,
    /// Content digest, used to tell which files changed between versions.
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminBundledSkillDto {
    pub name: String,
    pub description: String,
    pub files: Vec<AdminSkillFileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillVersionDto {
    pub id: String,
    pub status: ApiSkillVersionStatus,
    /// Optimistic lock counter for approval, rejection, block and unblock.
    pub version: i64,
    #[serde(default)]
    pub block_reason: Option<String>,
    #[serde(default)]
    pub rejection_reason: Option<String>,
    /// Absent unless the version was rejected.
    #[serde(default)]
    pub reject_source: Option<ApiRejectSource>,
    /// Present when `rejectSource` is `SYSTEM`: the rules, files and lines (never the values).
    #[serde(default)]
    pub auto_rejection: Option<SkillAutoRejectionDto>,
    /// Present when rules set to `WARN` matched at finalization (never the values).
    #[serde(default)]
    pub scan_warnings: Option<SkillScanWarningsDto>,
    /// Who asked for this version to be shared. Absent for deleted accounts.
    #[serde(default)]
    pub published_by_login_id: Option<String>,
    /// The publisher is not the skill's current owner.
    pub is_contribution: bool,
    /// Sequence number among approved versions; absent until approved.
    #[serde(default)]
    pub version_number: Option<u32>,
    #[serde(default)]
    pub base_version_id: Option<String>,
    pub bundle_digest: String,
    pub archive_sha256: String,
    pub compressed_bytes: u64,
    pub description: String,
    pub skills: Vec<AdminBundledSkillDto>,
    #[serde(default)]
    pub release_notes: Option<String>,
    /// Deployment scope requested for this version (`org` or `groups`).
    #[serde(default = "default_org_scope")]
    pub target_scope: ApiSkillScope,
    /// Per-group independent approval statuses when `targetScope == "groups"`.
    #[serde(default)]
    pub group_reviews: Vec<SkillVersionGroupReviewDto>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDetailResponse {
    pub skill: AdminSkillSummaryDto,
    pub versions: Vec<AdminSkillVersionDto>,
}

/// Plaintext of one bundled file. Every successful response is audit logged.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillFileContentResponse {
    pub skill_name: String,
    pub path: String,
    pub size: u64,
    pub executable: bool,
    /// `text` or `binary`.
    pub classification: String,
    pub sha256: String,
    /// Absent for binary files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillApproveRequest {
    /// Optimistic lock value of the version (or of the group review when `groupId` is given).
    pub version: i64,
    /// Optional scope override for global administrators (`org` or `groups`).
    #[serde(default)]
    #[schema(value_type = Option<ApiSkillScope>)]
    pub scope: Option<String>,
    /// Target group ID when approving a single group's independent review.
    #[serde(default)]
    pub group_id: Option<String>,
    /// Optional replacement list of target group IDs when a global administrator overrides scope
    /// to `groups` at approval time.
    #[serde(default)]
    pub target_group_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillRejectRequest {
    pub version: i64,
    #[serde(default)]
    pub reason: Option<String>,
    /// Target group ID when rejecting a single group's independent review.
    #[serde(default)]
    pub group_id: Option<String>,
}

/// Updates a deployed skill's visibility and group deployment scope (`PATCH /admin/api/skills/{id}/scope`).
/// Global administrators (`SYSTEM_ADMIN`, `SKILL_ADMIN`) supply `visibility` and (for `groups`)
/// `groupIds`. Group leaders supply only `addGroupId` or `removeGroupId` for a group they lead.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillScopeUpdateRequest {
    pub version: i64,
    #[serde(default)]
    pub visibility: Option<ApiSkillScope>,
    #[serde(default)]
    pub group_ids: Option<Vec<String>>,
    #[serde(default)]
    pub add_group_id: Option<String>,
    #[serde(default)]
    pub remove_group_id: Option<String>,
}

/// One pending version (or per-group version review) to approve in a bulk approval.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillBulkApproveItemDto {
    pub skill_id: String,
    pub version_id: String,
    /// Optimistic lock value of the version (or of the group review when `groupId` is set).
    pub version: i64,
    /// When approving a per-group review item, keeps that group's scope instead of widening to `org`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
}

/// Approves several pending versions or per-group reviews at once while preserving each item's
/// requested scope.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillBulkApproveRequest {
    /// At most 50 versions, one page of the review queue.
    pub items: Vec<AdminSkillBulkApproveItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillBulkApproveResultItemDto {
    pub skill_id: String,
    pub version_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    pub ok: bool,
    /// The error code the single approval would have answered with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillBulkApproveResponse {
    /// One outcome per requested item, in request order.
    pub results: Vec<AdminSkillBulkApproveResultItemDto>,
}

/// One deletion request to approve in a bulk decision, at the lock value the administrator saw.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionBulkApproveItemDto {
    pub skill_id: String,
    pub request_id: String,
    pub version: i64,
}

/// Approves several skill deletion requests at once (ADR-0028). Needs a recent password
/// re-authentication, checked once for the whole request.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionBulkApproveRequest {
    /// At most 50 requests, one page of the queue.
    pub items: Vec<AdminSkillDeletionBulkApproveItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionBulkApproveResultItemDto {
    pub skill_id: String,
    pub request_id: String,
    pub ok: bool,
    /// The error code the single approval would have answered with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionBulkApproveResponse {
    /// One outcome per requested item, in request order.
    pub results: Vec<AdminSkillDeletionBulkApproveResultItemDto>,
}

/// One account deletion request to approve in a bulk decision.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionBulkApproveItemDto {
    pub user_id: String,
    pub request_id: String,
    pub version: i64,
}

/// Approves several account deletion requests at once (ADR-0028). Owned skills and artifacts
/// are disposed of; a transfer needs the single approval. Needs a recent password
/// re-authentication, checked once for the whole request.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionBulkApproveRequest {
    /// At most 50 requests, one page of the queue.
    pub items: Vec<AdminUserDeletionBulkApproveItemDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionBulkApproveResultItemDto {
    pub user_id: String,
    pub request_id: String,
    pub ok: bool,
    /// The error code the single approval would have answered with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionBulkApproveResponse {
    /// One outcome per requested item, in request order.
    pub results: Vec<AdminUserDeletionBulkApproveResultItemDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillRequestKind {
    /// The skill has no approved version yet.
    NewSkill,
    NewVersion,
}

/// One share request waiting for a decision.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillReviewItemDto {
    pub skill_id: String,
    pub skill_name: String,
    pub version_id: String,
    /// Optimistic lock value of the version, required to decide it.
    pub version: i64,
    pub owner_id: String,
    pub owner_login_id: String,
    pub owner_name: String,
    /// The owner's status, for information. Approval needs an `ACTIVE` publisher (see
    /// `publisherStatus`); when the publisher is unknown, an `ACTIVE` owner.
    pub owner_status: ApiUserStatus,
    /// Who published this version. Absent when the account no longer exists.
    #[serde(default)]
    pub publisher_id: Option<String>,
    #[serde(default)]
    pub publisher_login_id: Option<String>,
    #[serde(default)]
    pub publisher_name: Option<String>,
    #[serde(default)]
    pub publisher_status: Option<ApiUserStatus>,
    /// The publisher is not the skill's owner ("a version from someone other than the owner").
    pub is_contribution: bool,
    /// The version the publisher based this one on.
    #[serde(default)]
    pub base_version_id: Option<String>,
    #[serde(default)]
    pub base_version_number: Option<u32>,
    /// Newest approved version now; absent when none is approved.
    #[serde(default)]
    pub latest_version_id: Option<String>,
    #[serde(default)]
    pub latest_version_number: Option<u32>,
    /// A base version was given and it is not the newest approved version: the screen warns.
    pub base_outdated: bool,
    pub request_kind: ApiSkillRequestKind,
    pub has_scripts: bool,
    /// Findings of `WARN` rules at finalization; `0` when none. The detail lists them.
    pub scan_warning_count: u32,
    #[serde(default)]
    pub release_notes: Option<String>,
    /// Deployment scope of this version (`org` or `groups`).
    #[serde(default = "default_org_scope")]
    pub target_scope: ApiSkillScope,
    /// When this row represents a specific group's pending review, that group's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    /// Optimistic lock version of the per-group review row when `groupId` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_review_version: Option<i64>,
    /// All target groups requested for this version (for display badges).
    #[serde(default)]
    pub target_groups: Vec<GroupRefDto>,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillReviewListResponse {
    pub items: Vec<AdminSkillReviewItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, so the console can show `51–100 of 128`.
    pub total: u64,
}

/// One deletion request waiting for a decision (ADR-0018). Deletion requests are not versions,
/// so they have their own queue; the skill screen shows both under one list.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionRequestDto {
    pub id: String,
    pub skill_id: String,
    pub skill_name: String,
    /// Optimistic lock value of the request, required to decide it.
    pub version: i64,
    /// The current owner. The requester can differ if ownership changed after the request.
    pub owner_id: String,
    pub owner_login_id: String,
    pub owner_name: String,
    pub owner_status: ApiUserStatus,
    /// Absent when the requester's account no longer exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_by_login_id: Option<String>,
    pub reason: String,
    pub latest_version_number: Option<u32>,
    /// Downloads and installers, to judge who a deletion affects.
    pub stats: SkillStatsDto,
    /// A version is waiting for review; approving the deletion withdraws it.
    pub has_pending_version: bool,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillDeletionRequestListResponse {
    pub items: Vec<AdminSkillDeletionRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages.
    pub total: u64,
}

/// An account deletion request waiting for a system administrator (ADR-0027).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionRequestDto {
    pub id: String,
    /// Optimistic lock value of the request, required to decide it.
    pub version: i64,
    pub user_id: String,
    pub login_id: String,
    pub name: String,
    #[serde(default)]
    pub department: Option<String>,
    /// The account's current status; a request stays pending if the account is revoked.
    pub user_status: ApiUserStatus,
    /// Admin roles the account holds. Deleting such an account follows the admin protections.
    pub roles: Vec<ApiAdminRole>,
    pub reason: String,
    /// Skills and artifacts the account owns, which the approval transfers or disposes of.
    pub owned_skill_count: u64,
    pub owned_artifact_count: u64,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionRequestListResponse {
    pub items: Vec<AdminUserDeletionRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages.
    pub total: u64,
}

/// What a row of the merged skill queue holds (issue #61).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiSkillQueueEntryKind {
    /// A version waiting for share approval; `versionRequest` is set.
    Version,
    /// A skill deletion request (ADR-0018); `deletionRequest` is set.
    Deletion,
}

/// One row of the merged skill queue: a share request or a deletion request.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillQueueEntryDto {
    pub kind: ApiSkillQueueEntryKind,
    /// The row's request time, which orders the queue.
    pub requested_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_request: Option<AdminSkillReviewItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deletion_request: Option<AdminSkillDeletionRequestDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillQueueListResponse {
    pub items: Vec<AdminSkillQueueEntryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, both kinds together.
    pub total: u64,
}

/// What a row of the merged account & group queue holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiUserQueueEntryKind {
    /// A pending sign-up or resubmission; `user` is set.
    Signup,
    /// An account deletion request (ADR-0027); `deletionRequest` is set.
    Deletion,
    /// A group creation request; `groupRequest` is set.
    GroupCreate,
    /// A group deletion request; `groupRequest` is set.
    GroupDelete,
    /// A request to activate an account again; `reactivationRequest` is set.
    Reactivation,
    /// A request to remove an account's registered device (ADR-0050); `deviceResetRequest` is set.
    DeviceReset,
    /// A forgotten password or login ID asked of an administrator (ADR-0044 decision 6,
    /// ADR-0053); `recoveryRequest` is set.
    Recovery,
}

/// One row of the merged account & group queue: a pending sign-up, account deletion request, or
/// group create/delete request.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserQueueEntryDto {
    pub kind: ApiUserQueueEntryKind,
    /// The row's request time, which orders the queue.
    pub requested_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<AdminUserListItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deletion_request: Option<AdminUserDeletionRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_request: Option<GroupRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reactivation_request: Option<AdminReactivationRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_reset_request: Option<AdminDeviceResetRequestDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_request: Option<AdminRecoveryRequestDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserQueueListResponse {
    pub items: Vec<AdminUserQueueEntryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, both kinds together.
    pub total: u64,
}

/// Approves an account deletion request. The owned skills and artifacts are handled as in a
/// direct deletion (`AdminUserDeleteRequest`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDeletionApproveRequest {
    /// The request's `version`.
    pub version: i64,
    /// Optional, up to 500 characters; recorded on the `DELETED` step.
    #[serde(default)]
    pub reason: Option<String>,
    pub asset_disposition: AssetDisposition,
    #[serde(default)]
    pub transfer_to_user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminSkillOwnerUpdateRequest {
    pub version: i64,
    /// Login ID of the new owner, who must be an `ACTIVE` user.
    pub owner_login_id: String,
}

// ---------------------------------------------------------------------------
// Deputy approvers (ADR-0009)

impl From<synapse_lab_domain::DelegateKind> for ApiApprovalTargetType {
    fn from(kind: synapse_lab_domain::DelegateKind) -> Self {
        match kind {
            synapse_lab_domain::DelegateKind::User => Self::User,
            synapse_lab_domain::DelegateKind::Skill => Self::Skill,
        }
    }
}

/// One deputy appointment in effect.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DelegateDto {
    pub id: String,
    pub kind: ApiApprovalTargetType,
    pub user_id: String,
    pub login_id: String,
    pub name: String,
    pub user_status: ApiUserStatus,
    /// Absent when the appointment lasts until released.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_by_login_id: Option<String>,
    pub granted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DelegateListResponse {
    pub items: Vec<DelegateDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DelegateCreateRequest {
    #[schema(value_type = ApiApprovalTargetType)]
    pub kind: String,
    /// Login ID of an `ACTIVE` user.
    pub login_id: String,
    /// End time as `YYYY-MM-DDTHH:MM:SSZ`; omitted lasts until released.
    #[serde(default)]
    pub expires_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Approval inbox (stage 6): pending counts and decision history
// ---------------------------------------------------------------------------

/// Requests waiting for a decision. A field is absent when the caller's roles do not allow
/// that queue.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalSummaryResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_users: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_skills: Option<u64>,
    /// Pending skill deletion requests. Absent for deputy approvers, who cannot decide them
    /// (ADR-0009, ADR-0018). The approval badge is `pendingSkills + pendingSkillDeletions`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_skill_deletions: Option<u64>,
    /// Pending account deletion requests. Present for system administrators only, who alone
    /// decide them (ADR-0027).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_user_deletions: Option<u64>,
    /// Pending group creation/deletion requests. Present for `SYSTEM_ADMIN` and `USER_ADMIN`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_group_requests: Option<u64>,
    /// Pending requests to activate an account, for those who may decide them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_user_reactivations: Option<u64>,
    /// Pending requests to remove an account's registered device, for those who decide users.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_device_resets: Option<u64>,
    /// Pending requests for help with a forgotten password or login ID. Present for system and
    /// user administrators only; deputies do not decide them (ADR-0053).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_recovery_requests: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ApiApprovalTargetType {
    User,
    Skill,
    Group,
}

/// `REQUESTED`, `RESUBMITTED`, `WITHDRAWN`, `OWNER_DELETED`, `DELETE_REQUESTED` and
/// `DELETE_REQUEST_WITHDRAWN` are the applicant's, publisher's, owner's or account holder's own steps and appear only in a target's timeline; the history list holds administrator
/// decisions. Users: `APPROVED`, `REJECTED`, `REVOKED`, `REINSTATED`, `DELETED` (a direct
/// deletion, or an approved account deletion request), `DELETE_REQUEST_REJECTED` (ADR-0027),
/// `SKILL_ACCESS_REVOKED`, `SKILL_ACCESS_GRANTED`. Skills: `APPROVED`, `REJECTED`, `BLOCKED`,
/// `UNBLOCKED`, `DELETED` (a direct deletion, or an approved deletion request), `DELETE_REQUEST_REJECTED`, and `AUTO_REJECTED`, the system's own decision at finalization (the
/// item has no actor; the console shows `시스템`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiApprovalAction {
    Requested,
    Resubmitted,
    Created,
    Approved,
    Rejected,
    Revoked,
    Reinstated,
    Deleted,
    Blocked,
    Unblocked,
    Withdrawn,
    /// Historical: the owner's direct deletion, which ADR-0018 removed. Old rows keep it.
    OwnerDeleted,
    /// The server rejected a version because the secret scan found something (ADR-0021).
    AutoRejected,
    /// The owner asked for the skill to be deleted (ADR-0018). Timeline only.
    DeleteRequested,
    /// An administrator rejected a deletion request; the skill stays.
    DeleteRequestRejected,
    /// The owner withdrew a deletion request. Timeline only.
    DeleteRequestWithdrawn,
    /// A user's skill access was switched off (ADR-0011).
    SkillAccessRevoked,
    /// A user's skill access was switched back on.
    SkillAccessGranted,
    /// The server made an account inactive after a period without use (ADR-0047).
    AutoDeactivated,
    /// The holder of an inactive account asked to be activated. Timeline only.
    ReactivationRequested,
    /// The request to activate was rejected; an approval is `REINSTATED`.
    ReactivationRejected,
    /// The holder asked an administrator to remove the registered device. Timeline only.
    DeviceResetRequested,
    /// The request was approved: the device was removed.
    DeviceResetApproved,
    /// The request was rejected; the device stays.
    DeviceResetRejected,
    /// The account's device was registered, at sign-in or from the client's settings
    /// (ADR-0050). Timeline only, read from the audit log.
    DeviceRegistered,
    /// The account holder released the device from the client. Timeline only.
    DeviceReleased,
    /// An administrator removed the device directly, with no request. Timeline only.
    DeviceResetDirect,
    /// The registered device withdrew a waiting reset request ("I did not ask for this",
    /// ADR-0050 decision 10). Timeline only, read from the audit log.
    DeviceResetWithdrawn,
    /// A person asked an administrator for a new password from the open page (ADR-0053).
    /// Timeline only.
    PasswordRecoveryRequested,
    /// The request was approved: a temporary password was issued.
    PasswordRecoveryApproved,
    /// The request was rejected; the password stays.
    PasswordRecoveryRejected,
    /// A person asked an administrator for a forgotten login ID. Timeline only.
    LoginIdRecoveryRequested,
    /// The request was approved: the administrator hands the login ID over.
    LoginIdRecoveryApproved,
    /// The request was rejected.
    LoginIdRecoveryRejected,
    /// A skill or group was made inactive.
    Disabled,
    /// A skill or group was made active again.
    Enabled,
}

/// One administrator decision. Identity fields of a deleted account are omitted.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryItemDto {
    pub id: String,
    pub target_type: ApiApprovalTargetType,
    pub target_id: String,
    /// The account or skill has been deleted.
    pub target_deleted: bool,
    /// Users only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_login_id: Option<String>,
    /// The user's name, or the skill's bundle name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_name: Option<String>,
    /// Skills only: the version decided on. Absent for steps on the whole skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    /// Skills only: who published it. Absent for deleted accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_login_id: Option<String>,
    /// Optional group name for per-group skill review decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    pub action: ApiApprovalAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_login_id: Option<String>,
    /// The actor's display name, shown as `name(loginId)`; absent like `actorLoginId` once the
    /// actor's account is deleted, and for automatic decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryListResponse {
    pub items: Vec<ApprovalHistoryItemDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Rows matching the filters across all pages, so the console can show `51–100 of 128`.
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryEntryDto {
    pub id: String,
    pub action: ApiApprovalAction,
    /// Skills only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_login_id: Option<String>,
    /// The actor's display name, shown as `name(loginId)` in the flow. Absent like `actorLoginId`
    /// once the actor's account is deleted, and for automatic decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Optional group name for per-group skill review decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    pub created_at: String,
    /// Users only. On a `REQUESTED` or `RESUBMITTED` step, what the applicant submitted with it;
    /// on `APPROVED` or `REJECTED`, the submission that decision was about. Absent when the
    /// account is deleted or the submission predates its recording (ADR-0016).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<SignupApplicationDto>,
}

/// One signup or resubmission as the applicant sent it (ADR-0016).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignupApplicationDto {
    /// ID of the `REQUESTED` or `RESUBMITTED` history entry that carried it.
    pub request_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    /// The submitted email hidden for display. The full value comes only from the audited
    /// `POST .../applications/{requestId}/contact` (ADR-0026). Absent for submissions recorded
    /// before email was collected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email_masked: Option<String>,
    /// The submitted phone number hidden for display; see `emailMasked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phone_masked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_group_name: Option<String>,
    pub purpose: String,
    pub submitted_at: String,
}

/// Full contact details, returned by the audited reveal endpoints only (ADR-0026). Responses
/// carry `Cache-Control: no-store` like every API response.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ContactRevealResponse {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub phone: Option<String>,
}

/// A target's whole flow, oldest first. Auditors and deputies may read it, so the target omits
/// the account's current contact details and sessions; signup submissions are included on purpose,
/// with the email and phone number they carried hidden until an audited reveal (ADR-0016,
/// ADR-0026).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryDetailResponse {
    pub target_type: ApiApprovalTargetType,
    pub target_id: String,
    pub target_deleted: bool,
    /// The user's name (absent once deleted), or the skill's bundle name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Optimistic lock value of the target, required to delete its history.
    pub version: i64,
    /// Present when `targetType` is `user`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<ApprovalUserTargetDto>,
    /// Present when `targetType` is `skill`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<ApprovalSkillTargetDto>,
    /// Present when `targetType` is `group`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ApprovalGroupTargetDto>,
    /// Decisions and direct lifecycle steps (`CREATED` for a directly created group), oldest first.
    pub entries: Vec<ApprovalHistoryEntryDto>,
    /// Changes to an account's profile details or a group's name, description or leader, oldest
    /// first, from the audit log (ADR-0034). They are not decisions, so they are not in
    /// `entries` and do not count as the target's latest decision or as history to delete.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile_changes: Vec<ApprovalProfileChangeDto>,
}

/// A detail an account or group change touched. Names only, never the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApiProfileField {
    Name,
    Email,
    Phone,
    Department,
    GroupName,
    GroupDescription,
    GroupLeader,
}

/// One change to an account's own details, made by the account holder or by an administrator.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalProfileChangeDto {
    /// The audit entry's ID.
    pub id: String,
    pub created_at: String,
    /// Which details changed, never their values.
    pub fields: Vec<ApiProfileField>,
    /// Who changed them; the account itself when the holder did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    /// Absent once the actor's account is deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_login_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalUserTargetDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    pub status: ApiUserStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalSkillTargetDto {
    pub status: ApiSkillStatus,
    /// Current owner. Identity fields are absent for deleted accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_login_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    /// Versions the server still holds, newest first.
    pub versions: Vec<ApprovalSkillVersionDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalSkillVersionDto {
    pub version_id: String,
    pub status: ApiSkillVersionStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalGroupTargetDto {
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leader_login_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryDeleteRequest {
    pub version: i64,
    pub reason: String,
}

// ---------------------------------------------------------------------------
// Group management & group requests (#96)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupPersonDto {
    pub id: String,
    pub login_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberDto {
    pub user_id: String,
    pub login_id: String,
    pub name: String,
    pub is_leader: bool,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupSkillSummaryDto {
    pub id: String,
    pub name: String,
    pub visibility: String,
    pub owner_login_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version_number: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummaryDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub leader: Option<GroupPersonDto>,
    pub member_count: u64,
    pub skill_count: u64,
    pub version: i64,
    pub status: ApiGroupStatus,
    pub is_member: bool,
    pub is_leader: bool,
    pub has_pending_deletion_request: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummaryCountsResponse {
    /// Active groups visible to the signed-in console user.
    pub total: u64,
    /// Enabled groups visible to the caller (currently equals `total`).
    pub active: u64,
    /// Disabled groups visible to the caller.
    pub inactive: u64,
    /// Removed groups, for those who see every group; 0 for everyone else.
    #[serde(default)]
    pub deleted: u64,
    /// Visible active groups that currently have a leader assigned.
    pub leader_assigned: u64,
    /// Visible active groups without a leader assigned.
    pub leader_unassigned: u64,
    /// Visible active groups with a pending deletion request.
    pub deletion_pending: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupListResponse {
    pub items: Vec<GroupSummaryDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiGroupRequestKind {
    Create,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiGroupRequestStatus {
    Pending,
    Approved,
    Rejected,
    Withdrawn,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRequestDto {
    pub id: String,
    pub kind: ApiGroupRequestKind,
    pub status: ApiGroupRequestStatus,
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    pub requested_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_description: Option<String>,
    pub request_leader: bool,
    pub reason: String,
    pub requester_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester_login_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requester_status: Option<ApiUserStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_leader: Option<GroupPersonDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_signup_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by_login_id: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRequestListResponse {
    pub items: Vec<GroupRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupDetailResponse {
    pub group: GroupSummaryDto,
    pub members: Vec<GroupMemberDto>,
    pub skills: Vec<GroupSkillSummaryDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_deletion_request: Option<GroupRequestDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupCreateRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub leader_user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupUpdateRequest {
    pub version: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupDeleteRequest {
    pub version: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupLeaderUpdateRequest {
    pub version: i64,
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberAddRequest {
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupCandidateDto {
    pub id: String,
    pub login_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupCandidateListResponse {
    pub items: Vec<GroupCandidateDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupCreateRequestBody {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub request_leader: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupDeleteRequestBody {
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRequestApproveRequest {
    pub version: i64,
    /// Optional leader user ID when approving a `CREATE` request (`null` leaves leader unassigned).
    #[serde(default)]
    pub leader_user_id: Option<String>,
    /// Optional reason recorded on the approval audit entry.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GroupRequestRejectRequest {
    pub version: i64,
    pub reason: String,
}

// ---- App number-matching second factor (issue #94, ADR-0049) ----

/// Whether the method is on and which device, if any, approves.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorDeviceStateResponse {
    /// `false` while an administrator has switched the number match off.
    pub enabled: bool,
    /// `true` while the server requires a registered device to sign in (ADR-0050). While it is
    /// `false`, registering is a choice made from the client's settings.
    pub required: bool,
    pub registered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<String>,
    /// Present while a request to reset this device waits for an administrator (ADR-0050
    /// decision 5). The registered device can withdraw it with
    /// `POST /two-factor/device/reset-request/withdraw`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset_request: Option<TwoFactorResetRequestState>,
}

/// A waiting request to reset the registered device, as the registered device sees it. The
/// reason and the computer that asked are not part of it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorResetRequestState {
    pub id: String,
    pub requested_at: String,
}

/// Registers the client's own `deviceId` as the account's second-factor device.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorDeviceRegisterRequest {
    /// 32 random bytes made by the client, URL-safe base64 without padding (43 characters).
    pub device_id: String,
    /// Display text, 1 to 100 characters after trimming. Identifies nothing.
    pub device_name: String,
    pub current_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorDeviceRegisterResponse {
    pub registered: bool,
    pub device_name: String,
    pub registered_at: String,
}

/// Registers this computer from the dialog a sign-in asked for (ADR-0050 decision 4).
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRegistrationRequest {
    /// The one-time token from `device_registration_required`.
    pub registration_token: String,
    pub device_id: String,
    /// Display text, 1 to 100 characters after trimming. Identifies nothing.
    pub device_name: String,
}

impl std::fmt::Debug for DeviceRegistrationRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceRegistrationRequest")
            .field("device_name", &self.device_name)
            .finish_non_exhaustive()
    }
}

/// Asks an administrator to remove the registered device because it cannot be used any more.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceResetRequestCreate {
    /// The one-time token from `device_mismatch`.
    pub registration_token: String,
    /// 1 to 500 characters.
    pub reason: String,
}

impl std::fmt::Debug for DeviceResetRequestCreate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceResetRequestCreate")
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeviceResetRequestAccepted {
    pub requested_at: String,
}

/// One pending request to remove an account's registered device.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminDeviceResetRequestDto {
    pub id: String,
    pub user_id: String,
    /// Optimistic lock to send back with the decision.
    pub version: i64,
    pub login_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    pub reason: String,
    /// The registered device's display name when the request was made.
    pub device_name: String,
    pub device_registered_at: String,
    pub requested_at: String,
    /// Whether the requesting account holds an administrator role. Only a `SystemAdmin` decides
    /// such a request, and nobody decides their own.
    pub requester_is_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminDeviceResetRequestListResponse {
    pub items: Vec<AdminDeviceResetRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminDeviceResetDecision {
    /// The request's `version`.
    pub version: i64,
    /// Required (1 to 500 characters) to reject; an optional comment to approve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorDeviceReleaseRequest {
    pub device_id: String,
}

/// The registered device withdraws the waiting reset request ("I did not ask for this").
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorResetWithdrawRequest {
    pub device_id: String,
}

/// What a waiting request is about, without any value.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallengeSummary {
    /// Names of the fields a `profile_change` would change (`name`, `email`, `phone`,
    /// `department`); absent for other purposes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

/// One request waiting for approval. The number is never part of it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallengeDto {
    pub id: String,
    /// `profile_change`, `password_recovery` or `login_id_recovery`; clients ignore unknown values.
    pub purpose: String,
    pub summary: TwoFactorChallengeSummary,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorChallengeListResponse {
    pub challenges: Vec<TwoFactorChallengeDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorApproveRequest {
    pub device_id: String,
    /// The four digits shown on the web page, leading zeros included.
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorApproveResponse {
    /// Always `APPROVED`.
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TwoFactorDenyRequest {
    pub device_id: String,
}

/// One verification method on `설정 > 2차 인증`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorMethodDto {
    /// `app` today; `sms` and `email` are added with issue #93.
    pub method: String,
    pub enabled: bool,
    /// Whether the method can work at all; an unavailable method cannot be switched on.
    pub available: bool,
    /// For `app`: how many accounts have a registered device.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_devices: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorSettingsDto {
    pub version: i64,
    pub methods: Vec<AdminTwoFactorMethodDto>,
    /// The device requirement of ADR-0050.
    pub device: AdminDeviceRequirementDto,
}

/// `기기 등록 필수` and how many accounts it concerns.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminDeviceRequirementDto {
    /// On by default.
    pub required: bool,
    /// Active accounts with a registered device.
    pub registered_accounts: i64,
    /// Active accounts without one: they meet the registration dialog at their next sign-in or
    /// refresh while the requirement is on.
    pub unregistered_accounts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorMethodUpdate {
    pub method: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorSettingsUpdateRequest {
    pub version: i64,
    /// Every known method with its new value.
    pub methods: Vec<AdminTwoFactorMethodUpdate>,
    /// The new value of `기기 등록 필수`; absent keeps it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_required: Option<bool>,
    /// Required (1 to 500 characters) when a method or the device requirement is switched off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Removes an account's registered second-factor device (the client was lost or reinstalled).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminTwoFactorResetRequest {
    pub reason: String,
}

/// The mail (SMTP) connection as the settings screen sees it. The password is never returned:
/// `hasPassword` says only whether one is saved (ADR-0051).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailSettingsDto {
    /// Optimistic lock; `0` while nothing has ever been saved. Counts on across a delete.
    pub version: i64,
    /// Whether a connection is saved.
    pub configured: bool,
    /// Saved and its last test send passed, so mail features may use it.
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<i64>,
    /// `TLS`, `STARTTLS` or `NONE`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    pub has_password: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    /// The private CA certificates (PEM, public data), when one is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_pem: Option<String>,
    /// When the settings as they are now last passed a test send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tested_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// What the queue holds and has done lately (ADR-0054). Facts only: no address, no text.
    pub outbox: AdminMailOutboxDto,
}

/// What the mail queue holds and has done in the last 24 hours.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailOutboxDto {
    /// Messages waiting to be sent or being retried.
    pub queued: i64,
    pub sent_last_24_hours: i64,
    pub failed_last_24_hours: i64,
    /// The fixed code of the latest failure (`connect_failed`, `timeout`, `tls_failed`,
    /// `auth_failed`, `rejected`, `send_failed`, `expired`, `not_configured`, `account_changed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<String>,
}

/// Saves the mail connection (`PUT /admin/api/settings/mail`). Every field replaces the saved one;
/// only `password` may be left out to keep the saved password.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailSettingsUpdateRequest {
    pub version: i64,
    pub host: String,
    pub port: i64,
    /// `TLS`, `STARTTLS` or `NONE`.
    pub security: String,
    /// Absent or empty means no sign-in (and removes a saved password).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Absent keeps the saved password; a value replaces it. Needs a username.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub from_address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    /// PEM text of a private CA that signed the mail server's certificate; absent or empty for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_pem: Option<String>,
    /// 1 to 500 characters.
    pub reason: String,
}

/// Removes the mail connection (`DELETE /admin/api/settings/mail`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailSettingsDeleteRequest {
    pub version: i64,
    /// 1 to 500 characters.
    pub reason: String,
}

/// Sends one test message through the saved connection.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailTestRequest {
    /// The saved version being tested; a newer save is `409 version_conflict`.
    pub version: i64,
    /// Where the test message goes. Never stored or logged.
    pub to: String,
}

/// The result of a test send. A failed send is `ok: false` with one fixed code, never the mail
/// server's own text.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMailTestResponse {
    pub ok: bool,
    /// `connect_failed`, `timeout`, `tls_failed`, `auth_failed`, `rejected` or `send_failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// The new settings state after the test (passed tests set `testedAt`).
    pub settings: AdminMailSettingsDto,
}

/// Asks to recover a forgotten password with the number-matching second factor.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryPasswordRequest {
    pub login_id: String,
    pub name: String,
}

/// Asks to find a forgotten login ID with the number-matching second factor.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryLoginIdRequest {
    pub name: String,
    /// The department as written at signup. Narrows the match when given.
    pub department: Option<String>,
}

/// What the recovery page receives once. A request that matched no usable account gets one of the
/// same shape (ADR-0049 decision 7), so the page cannot tell the two apart.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryChallenge {
    pub id: String,
    /// The four digits to show; the person types them in the linked client.
    pub code: String,
    /// Proves the page is the one that asked; sent back with the confirm.
    pub secret: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryChallengeResponse {
    pub challenge: RecoveryChallenge,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryConfirmRequest {
    pub challenge_id: String,
    pub secret: String,
}

/// The temporary password, shown once (24 hours, must be changed at the next sign-in).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryPasswordResult {
    pub temporary_password: String,
    pub expires_at: String,
}

/// The login ID, shown once.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryLoginIdResult {
    pub login_id: String,
}

/// The one answer to a request for an administrator's help, whether or not an account matched
/// (ADR-0044 decision 6). It carries nothing the page could use to tell the cases apart.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryAdminRequestAccepted {
    /// Always `true`.
    pub received: bool,
}

/// What a person asked an administrator for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApiRecoveryKind {
    /// A new temporary password.
    Password,
    /// The forgotten login ID, which the administrator hands over.
    LoginId,
}

/// One pending request for help with a forgotten password or login ID.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminRecoveryRequestDto {
    pub id: String,
    pub user_id: String,
    /// Optimistic lock to send back with the decision.
    pub version: i64,
    pub kind: ApiRecoveryKind,
    pub login_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub department: Option<String>,
    pub requested_at: String,
    /// Whether the account holds a group leadership or a deputy appointment. Only a system
    /// administrator decides such a request, as for a direct password reset.
    pub account_is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminRecoveryRequestListResponse {
    pub items: Vec<AdminRecoveryRequestDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub total: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminRecoveryDecision {
    /// The request's `version`.
    pub version: i64,
    /// Required (1 to 500 characters) to reject; an optional comment to approve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// What approving a request hands the administrator, once.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminRecoveryApproveResponse {
    pub kind: ApiRecoveryKind,
    /// A 24-hour temporary password, for a password request. The next sign-in must change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temporary_password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// The login ID, for a login ID request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_id: Option<String>,
}

impl std::fmt::Debug for AdminRecoveryApproveResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminRecoveryApproveResponse")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
