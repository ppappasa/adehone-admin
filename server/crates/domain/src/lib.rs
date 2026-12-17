//! Core domain state machines, validation rules, and authorization invariants for `synapse-lab-console`.
//!
//! Only the `account` module mutates [`UserStatus`].

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Injectable UTC epoch-seconds clock for deterministic testing of expiries and grace windows.
pub trait Clock: Send + Sync {
    fn now_unix(&self) -> i64;
}

/// Real wall-clock implementation.
#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

/// Controllable clock for unit and contract integration tests.
#[derive(Debug)]
pub struct ManualClock {
    now: AtomicI64,
}

impl ManualClock {
    pub fn new(initial_unix: i64) -> Self {
        Self {
            now: AtomicI64::new(initial_unix),
        }
    }

    pub fn advance(&self, delta_seconds: i64) {
        self.now.fetch_add(delta_seconds, Ordering::SeqCst);
    }

    pub fn set(&self, unix_seconds: i64) {
        self.now.store(unix_seconds, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_unix(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// Formats a Unix timestamp as a simple sortable RFC-3339-like UTC string (`YYYY-MM-DDTHH:MM:SSZ`)
/// without external date crates.
pub fn format_unix_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// The timestamp format of [`format_unix_utc`], read back. Anything that is not exactly a real
/// date and time in that format is rejected.
pub fn parse_utc_timestamp(raw: &str) -> Option<i64> {
    const SHAPE: &[u8] = b"0000-00-00T00:00:00Z";
    let matches_shape = raw.len() == SHAPE.len()
        && raw.bytes().zip(SHAPE).all(|(c, &s)| match s {
            b'0' => c.is_ascii_digit(),
            literal => c == literal,
        });
    if !matches_shape {
        return None;
    }
    let number = |range: std::ops::Range<usize>| raw[range].parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);

    // Howard Hinnant's days_from_civil algorithm (Gregorian calendar).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let unix = days * 86_400 + hour * 3_600 + minute * 60 + second;

    // Out-of-range fields would roll over into a different date.
    (format_unix_utc(unix) == raw).then_some(unix)
}

/// What a deputy approver may decide (`docs/user-approval.md` §9, ADR-0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DelegateKind {
    User,
    Skill,
}

impl DelegateKind {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Skill => "skill",
        }
    }

    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "user" => Some(Self::User),
            "skill" => Some(Self::Skill),
            _ => None,
        }
    }

    /// Roles that decide this kind in their own right.
    pub fn deciding_roles(self) -> [AdminRole; 2] {
        match self {
            Self::User => [AdminRole::SystemAdmin, AdminRole::UserAdmin],
            Self::Skill => [AdminRole::SystemAdmin, AdminRole::SkillAdmin],
        }
    }
}

/// Account approval lifecycle (`docs/user-approval.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UserStatus {
    Pending,
    Active,
    Rejected,
    Revoked,
    Deleted,
}

impl UserStatus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Pending => "PENDING",
            Self::Active => "ACTIVE",
            Self::Rejected => "REJECTED",
            Self::Revoked => "REVOKED",
            Self::Deleted => "DELETED",
        }
    }

    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "PENDING" => Some(Self::Pending),
            "ACTIVE" => Some(Self::Active),
            "REJECTED" => Some(Self::Rejected),
            "REVOKED" => Some(Self::Revoked),
            "DELETED" => Some(Self::Deleted),
            _ => None,
        }
    }

    /// Returns true iff transitioning from `self` to `target` is valid.
    pub fn can_transition_to(self, target: Self) -> bool {
        matches!(
            (self, target),
            (Self::Pending, Self::Active | Self::Rejected | Self::Deleted)
                | (Self::Rejected, Self::Pending | Self::Deleted)
                | (Self::Active, Self::Revoked | Self::Deleted)
                | (Self::Revoked, Self::Active | Self::Deleted)
        )
    }

    pub fn can_use_api(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Administrative RBAC roles (`docs/user-approval.md` §9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdminRole {
    SystemAdmin,
    UserAdmin,
    SkillAdmin,
    Auditor,
}

impl AdminRole {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::SystemAdmin => "SYSTEM_ADMIN",
            Self::UserAdmin => "USER_ADMIN",
            Self::SkillAdmin => "SKILL_ADMIN",
            Self::Auditor => "AUDITOR",
        }
    }

    pub fn from_db_str(s: &str) -> Option<Self> {
        match s {
            "SYSTEM_ADMIN" => Some(Self::SystemAdmin),
            "USER_ADMIN" => Some(Self::UserAdmin),
            "SKILL_ADMIN" => Some(Self::SkillAdmin),
            "AUDITOR" => Some(Self::Auditor),
            _ => None,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DomainError {
    #[error("invalid status transition from {from:?} to {to:?}")]
    InvalidStatusTransition { from: UserStatus, to: UserStatus },
    #[error("optimistic lock conflict")]
    VersionConflict,
    #[error("cannot perform this action on your own account")]
    SelfActionForbidden,
    #[error("user admin cannot modify an account that holds an admin role")]
    PrivilegeEscalationForbidden,
    #[error("cannot remove, revoke, or delete the last system admin")]
    LastSystemAdminProtected,
    #[error("insufficient admin role")]
    ForbiddenRole,
    #[error("validation error ({field}): {reason}")]
    Validation {
        field: &'static str,
        reason: &'static str,
    },
}

/// Enforces `docs/user-approval.md` §3 state transitions.
pub fn validate_status_transition(from: UserStatus, to: UserStatus) -> Result<(), DomainError> {
    if !from.can_transition_to(to) {
        return Err(DomainError::InvalidStatusTransition { from, to });
    }
    Ok(())
}

/// Enforces `docs/user-approval.md` §9 admin safety guards:
/// - No self-approval, self-revocation, self-deletion, or self-role-change
/// - `UserAdmin` cannot modify accounts holding any admin role
/// - Last `SystemAdmin` cannot be revoked, deleted, or stripped of `SystemAdmin`
pub fn check_admin_target_mutation(
    actor_id: &str,
    actor_roles: &HashSet<AdminRole>,
    target_id: &str,
    target_roles: &HashSet<AdminRole>,
    removes_system_admin_capability: bool,
    remaining_active_system_admins_excluding_target: usize,
) -> Result<(), DomainError> {
    if actor_id == target_id {
        return Err(DomainError::SelfActionForbidden);
    }

    let actor_is_system_admin = actor_roles.contains(&AdminRole::SystemAdmin);
    let actor_is_user_admin = actor_roles.contains(&AdminRole::UserAdmin);
    if !actor_is_system_admin && !actor_is_user_admin {
        return Err(DomainError::ForbiddenRole);
    }

    if !actor_is_system_admin && !target_roles.is_empty() {
        return Err(DomainError::PrivilegeEscalationForbidden);
    }

    if removes_system_admin_capability
        && target_roles.contains(&AdminRole::SystemAdmin)
        && remaining_active_system_admins_excluding_target == 0
    {
        return Err(DomainError::LastSystemAdminProtected);
    }

    Ok(())
}

/// Normalizes and validates `loginId` (`^[a-z][a-z0-9._-]{3,31}$`).
pub fn normalize_and_validate_login_id(raw: &str) -> Result<String, DomainError> {
    let normalized = raw.trim().to_ascii_lowercase();
    let bytes = normalized.as_bytes();
    if bytes.len() < 4 || bytes.len() > 32 || !bytes[0].is_ascii_lowercase() {
        return Err(DomainError::Validation {
            field: "loginId",
            reason: "must be 4-32 chars starting with a lowercase letter",
        });
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(DomainError::Validation {
            field: "loginId",
            reason: "contains forbidden characters",
        });
    }
    Ok(normalized)
}

const COMMON_PASSWORDS: &[&str] = &[
    "password123",
    "password1234",
    "1234567890",
    "123456789012",
    "qwerty12345",
    "qwertyuiop",
    "admin12345",
    "administrator",
    "welcome1234",
    "letmein1234",
    "changeme123",
    "iloveyou123",
    "adehone1234",
    "synapselab1234",
];

/// Validates password against `docs/user-approval.md` §5 rules:
/// 10..=128 chars, cannot contain `loginId`, and blocked against common password list.
pub fn validate_password(password: &str, normalized_login_id: &str) -> Result<(), DomainError> {
    let len = password.chars().count();
    if !(10..=128).contains(&len) {
        return Err(DomainError::Validation {
            field: "password",
            reason: "must be between 10 and 128 characters",
        });
    }
    let lower = password.to_ascii_lowercase();
    if !normalized_login_id.is_empty() && lower.contains(normalized_login_id) {
        return Err(DomainError::Validation {
            field: "password",
            reason: "must not contain loginId",
        });
    }
    if COMMON_PASSWORDS.contains(&lower.as_str()) {
        return Err(DomainError::Validation {
            field: "password",
            reason: "password is too common",
        });
    }
    Ok(())
}

/// Validates signup/profile display name (1..=100 chars).
pub fn validate_name(name: &str) -> Result<String, DomainError> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if !(1..=100).contains(&count) {
        return Err(DomainError::Validation {
            field: "name",
            reason: "must be 1 to 100 characters",
        });
    }
    Ok(trimmed.to_owned())
}

/// Validates the optional department text a user writes (ADR-0015). A missing, empty or blank
/// value means no department; otherwise at most 100 characters after trimming.
pub fn validate_department(department: Option<&str>) -> Result<Option<String>, DomainError> {
    let Some(trimmed) = department.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > 100 {
        return Err(DomainError::Validation {
            field: "department",
            reason: "must be at most 100 characters",
        });
    }
    Ok(Some(trimmed.to_owned()))
}

/// Validates the email address a user gives at signup (issue #42). Required; stored as written
/// after trimming, and not required to be unique. At most 254 characters, no whitespace or control
/// characters, exactly one `@`, a local part of 1 to 64 characters and a domain of at least two
/// dot-separated labels, each 1 to 63 letters, digits or hyphens and not starting or ending with a
/// hyphen.
pub fn validate_email(email: &str) -> Result<String, DomainError> {
    const INVALID: DomainError = DomainError::Validation {
        field: "email",
        reason: "must be an email address of at most 254 characters",
    };
    let trimmed = email.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 254
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(INVALID);
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return Err(INVALID);
    };
    if local.is_empty() || local.chars().count() > 64 || domain.contains('@') {
        return Err(INVALID);
    }
    let labels: Vec<&str> = domain.split('.').collect();
    let label_ok = |label: &&str| {
        (1..=63).contains(&label.chars().count())
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    if labels.len() < 2 || !labels.iter().all(label_ok) {
        return Err(INVALID);
    }
    Ok(trimmed.to_owned())
}

/// Validates the phone number a user gives at signup (issue #42). Required; stored as written
/// after trimming so international and local styles both survive. At most 30 characters of
/// digits, hyphens, spaces and parentheses, with an optional leading `+`, holding 7 to 15 digits
/// (the E.164 maximum).
pub fn validate_phone(phone: &str) -> Result<String, DomainError> {
    const INVALID: DomainError = DomainError::Validation {
        field: "phone",
        reason: "must be a phone number of 7 to 15 digits",
    };
    let trimmed = phone.trim();
    let body = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if trimmed.chars().count() > 30
        || !body
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | '(' | ')'))
    {
        return Err(INVALID);
    }
    let digits = body.chars().filter(char::is_ascii_digit).count();
    if !(7..=15).contains(&digits) {
        return Err(INVALID);
    }
    Ok(trimmed.to_owned())
}

/// Hides an email address for display (ADR-0026): the first character of the local part, `***`,
/// and the domain, e.g. `j***@corp.example.com`. The full value is shown only through an audited
/// reveal.
pub fn mask_email(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain)) => {
            let first: String = local.chars().take(1).collect();
            format!("{first}***@{domain}")
        }
        None => "***".to_owned(),
    }
}

/// Hides a phone number for display (ADR-0026): every digit but the last four becomes `*`, and
/// the separators stay, e.g. `***-****-5678`.
pub fn mask_phone(phone: &str) -> String {
    let digits = phone.chars().filter(char::is_ascii_digit).count();
    let mut seen = 0;
    phone
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                seen += 1;
                if seen + 4 <= digits {
                    return '*';
                }
            }
            c
        })
        .collect()
}

/// Validates signup purpose (10..=500 chars).
pub fn validate_purpose(purpose: &str) -> Result<String, DomainError> {
    let trimmed = purpose.trim();
    let count = trimmed.chars().count();
    if !(10..=500).contains(&count) {
        return Err(DomainError::Validation {
            field: "purpose",
            reason: "must be 10 to 500 characters",
        });
    }
    Ok(trimmed.to_owned())
}

/// Validates group display name (1..=80 chars after trimming, no control characters).
pub fn validate_group_name(name: &str) -> Result<String, DomainError> {
    let trimmed = name.trim();
    let count = trimmed.chars().count();
    if !(1..=80).contains(&count) || trimmed.chars().any(char::is_control) {
        return Err(DomainError::Validation {
            field: "name",
            reason: "must be 1 to 80 characters without control characters",
        });
    }
    Ok(trimmed.to_owned())
}

/// Validates optional group description (at most 500 chars after trimming, no NUL/control chars
/// except newline). Blank becomes `None`.
pub fn validate_group_description(
    description: Option<&str>,
) -> Result<Option<String>, DomainError> {
    let Some(trimmed) = description.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > 500
        || trimmed
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(DomainError::Validation {
            field: "description",
            reason: "must be at most 500 characters",
        });
    }
    Ok(Some(trimmed.to_owned()))
}

/// Validates mandatory reason for reject/revoke/delete/block (1..=500 chars).
pub fn validate_mandatory_reason(reason: Option<&str>) -> Result<String, DomainError> {
    let Some(raw) = reason else {
        return Err(DomainError::Validation {
            field: "reason",
            reason: "reason is required",
        });
    };
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if !(1..=500).contains(&count) {
        return Err(DomainError::Validation {
            field: "reason",
            reason: "must be 1 to 500 characters",
        });
    }
    Ok(trimmed.to_owned())
}

/// Maximum artifact content size in bytes (`docs/content-sharing.md` §3).
pub const MAX_ARTIFACT_BYTES: usize = 10 * 1024 * 1024;

/// Content types an artifact may have.
pub const ARTIFACT_CONTENT_TYPES: [&str; 2] = ["text/html", "text/markdown"];

/// Validates artifact content type, display name, title, and size.
pub fn validate_artifact_content_type(content_type: &str) -> Result<(), DomainError> {
    if ARTIFACT_CONTENT_TYPES.contains(&content_type) {
        Ok(())
    } else {
        Err(DomainError::Validation {
            field: "contentType",
            reason: "must be text/html or text/markdown",
        })
    }
}

/// A file name is a single path segment: no separators, control characters, or dot names.
pub fn validate_artifact_file_name(file_name: &str) -> Result<(), DomainError> {
    let count = file_name.chars().count();
    let valid = (1..=255).contains(&count)
        && file_name != "."
        && file_name != ".."
        && !file_name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'));
    if valid {
        Ok(())
    } else {
        Err(DomainError::Validation {
            field: "fileName",
            reason: "must be 1 to 255 characters without path separators or control characters",
        })
    }
}

/// Normalizes an optional title: blank becomes `None`, otherwise at most 200 characters.
pub fn validate_artifact_title(title: Option<&str>) -> Result<Option<String>, DomainError> {
    let Some(trimmed) = title.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if trimmed.chars().count() > 200 || trimmed.chars().any(char::is_control) {
        return Err(DomainError::Validation {
            field: "title",
            reason: "must be at most 200 characters without control characters",
        });
    }
    Ok(Some(trimmed.to_owned()))
}

pub fn validate_artifact_size(content_len: usize) -> Result<(), DomainError> {
    if content_len == 0 {
        return Err(DomainError::Validation {
            field: "content",
            reason: "must not be empty",
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamps_round_trip_and_reject_impossible_dates() {
        for unix in [0, 951_782_399, 1_796_000_000, 4_102_444_800] {
            assert_eq!(parse_utc_timestamp(&format_unix_utc(unix)), Some(unix));
        }
        for bad in [
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-12-20T24:00:00Z",
            "2026-12-20T00:00:00+09:00",
            "2026-12-20",
            "",
        ] {
            assert_eq!(parse_utc_timestamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn artifact_input_rules() {
        assert!(validate_artifact_content_type("text/html").is_ok());
        assert!(validate_artifact_content_type("text/markdown").is_ok());
        for bad in ["text/plain", "application/javascript", "TEXT/HTML", ""] {
            assert!(validate_artifact_content_type(bad).is_err(), "{bad}");
        }

        assert!(validate_artifact_file_name("report 한글.md").is_ok());
        for bad in ["", ".", "..", "a/b.html", "a\\b.html", "a\nb.md", "x\0.md"] {
            assert!(validate_artifact_file_name(bad).is_err(), "{bad:?}");
        }
        assert!(validate_artifact_file_name(&"a".repeat(255)).is_ok());
        assert!(validate_artifact_file_name(&"a".repeat(256)).is_err());

        assert_eq!(validate_artifact_title(None).unwrap(), None);
        assert_eq!(validate_artifact_title(Some("  \t ")).unwrap(), None);
        assert_eq!(
            validate_artifact_title(Some(" 주간 보고 "))
                .unwrap()
                .as_deref(),
            Some("주간 보고")
        );
        assert!(validate_artifact_title(Some(&"t".repeat(201))).is_err());
        assert!(validate_artifact_title(Some("a\nb")).is_err());

        assert!(validate_artifact_size(0).is_err());
        assert!(validate_artifact_size(1).is_ok());
    }

    #[test]
    fn user_status_transition_matrix() {
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Active).is_ok());
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Rejected).is_ok());
        assert!(validate_status_transition(UserStatus::Rejected, UserStatus::Pending).is_ok());
        assert!(validate_status_transition(UserStatus::Active, UserStatus::Revoked).is_ok());
        assert!(validate_status_transition(UserStatus::Revoked, UserStatus::Active).is_ok());
        assert!(validate_status_transition(UserStatus::Revoked, UserStatus::Deleted).is_ok());

        // Illegal transitions
        assert!(validate_status_transition(UserStatus::Pending, UserStatus::Revoked).is_err());
        assert!(validate_status_transition(UserStatus::Rejected, UserStatus::Active).is_err());
        assert!(validate_status_transition(UserStatus::Deleted, UserStatus::Active).is_err());
        assert!(validate_status_transition(UserStatus::Deleted, UserStatus::Pending).is_err());
    }

    #[test]
    fn admin_safety_guards_prevent_self_escalation_and_last_sysadmin_removal() {
        let sys = HashSet::from([AdminRole::SystemAdmin]);
        let user_admin = HashSet::from([AdminRole::UserAdmin]);
        let skill_admin = HashSet::from([AdminRole::SkillAdmin]);
        let empty = HashSet::new();

        assert_eq!(
            check_admin_target_mutation("u1", &sys, "u1", &sys, true, 2),
            Err(DomainError::SelfActionForbidden)
        );
        assert_eq!(
            check_admin_target_mutation("u1", &user_admin, "u2", &skill_admin, false, 1),
            Err(DomainError::PrivilegeEscalationForbidden)
        );
        assert!(check_admin_target_mutation("u1", &user_admin, "u2", &empty, false, 1).is_ok());
        assert_eq!(
            check_admin_target_mutation("u1", &sys, "u2", &sys, true, 0),
            Err(DomainError::LastSystemAdminProtected)
        );
        assert!(check_admin_target_mutation("u1", &sys, "u2", &sys, true, 1).is_ok());
    }

    #[test]
    fn login_id_and_password_policies() {
        assert_eq!(
            normalize_and_validate_login_id("Alice.Kim").unwrap(),
            "alice.kim"
        );
        assert!(normalize_and_validate_login_id("ab").is_err());
        assert!(normalize_and_validate_login_id("1alice").is_err());
        assert!(normalize_and_validate_login_id("alice@corp").is_err());

        assert!(validate_password("StrongPass!2026", "alice.kim").is_ok());
        assert!(validate_password("short", "alice.kim").is_err());
        assert!(validate_password("my-Alice.Kim-999", "alice.kim").is_err());
        assert!(validate_password("password1234", "alice.kim").is_err());
    }

    #[test]
    fn signup_email_rules() {
        assert_eq!(
            validate_email("  Jane.Doe+dev@Corp.example.com ").unwrap(),
            "Jane.Doe+dev@Corp.example.com"
        );
        assert!(validate_email("홍길동@회사.한국").is_ok());
        for bad in [
            "",
            "   ",
            "jane",
            "jane@",
            "@corp.com",
            "jane@corp",
            "jane@@corp.com",
            "jane@corp@example.com",
            "ja ne@corp.com",
            "jane@corp..com",
            "jane@-corp.com",
            "jane@corp-.com",
            "jane@corp_x.com",
        ] {
            assert!(validate_email(bad).is_err(), "{bad:?} must be rejected");
        }
        let long_local = format!("{}@corp.com", "a".repeat(65));
        assert!(validate_email(&long_local).is_err());
        let max_local = format!("{}@corp.com", "a".repeat(64));
        assert!(validate_email(&max_local).is_ok());
        let long = format!("a@{}.com", vec!["b".repeat(63); 4].join("."));
        assert!(long.len() > 254);
        assert!(validate_email(&long).is_err());
        assert!(matches!(
            validate_email("x"),
            Err(DomainError::Validation { field: "email", .. })
        ));
    }

    #[test]
    fn signup_phone_rules() {
        assert_eq!(validate_phone(" 010-1234-5678 ").unwrap(), "010-1234-5678");
        assert!(validate_phone("+82 10 1234 5678").is_ok());
        assert!(validate_phone("+1 (415) 555-0100").is_ok());
        assert!(validate_phone("1234567").is_ok());
        assert!(validate_phone("123456789012345").is_ok());
        for bad in [
            "",
            "123456",
            "1234567890123456",
            "010.1234.5678",
            "010-1234-567x",
            "++82 10 1234 5678",
            "82+10-1234-5678",
            "０１０-1234-5678",
        ] {
            assert!(validate_phone(bad).is_err(), "{bad:?} must be rejected");
        }
        assert!(validate_phone(&format!("1{}", "-".repeat(30))).is_err());
        assert!(matches!(
            validate_phone("1"),
            Err(DomainError::Validation { field: "phone", .. })
        ));
    }

    #[test]
    fn contact_masks_keep_only_a_hint() {
        assert_eq!(
            mask_email("jane.doe@corp.example.com"),
            "j***@corp.example.com"
        );
        assert_eq!(mask_email("홍길동@회사.한국"), "홍***@회사.한국");
        assert_eq!(mask_email("broken"), "***");
        assert_eq!(mask_phone("010-1234-5678"), "***-****-5678");
        assert_eq!(mask_phone("+82 10-1234-5678"), "+** **-****-5678");
        assert_eq!(mask_phone("1234567"), "***4567");
        assert_eq!(mask_phone("(02) 123-4567"), "(**) ***-4567");
    }

    #[test]
    fn group_name_and_description_rules() {
        assert_eq!(
            validate_group_name("  프론트엔드팀 ").unwrap(),
            "프론트엔드팀"
        );
        assert!(validate_group_name("").is_err());
        assert!(validate_group_name("   ").is_err());
        assert!(validate_group_name("a\nb").is_err());
        assert!(validate_group_name(&"a".repeat(80)).is_ok());
        assert!(validate_group_name(&"a".repeat(81)).is_err());

        assert_eq!(validate_group_description(None).unwrap(), None);
        assert_eq!(validate_group_description(Some("  \t ")).unwrap(), None);
        assert_eq!(
            validate_group_description(Some(" 첫 줄\n둘째 줄 "))
                .unwrap()
                .as_deref(),
            Some("첫 줄\n둘째 줄")
        );
        assert!(validate_group_description(Some(&"d".repeat(500))).is_ok());
        assert!(validate_group_description(Some(&"d".repeat(501))).is_err());
        assert!(validate_group_description(Some("bad\0desc")).is_err());
    }

    #[test]
    fn formats_unix_epoch_to_iso8601_utc() {
        assert_eq!(format_unix_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_utc(1_796_000_000), "2026-11-30T00:53:20Z");
    }
}
