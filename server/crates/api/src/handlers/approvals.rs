//! Approval inbox: pending counts, the skill share queue and the decision history of users and
//! skills (`docs/user-approval.md` §9).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, Sqlite, Transaction};
use synapse_lab_domain::{
    validate_mandatory_reason, AdminRole, DelegateKind, DomainError, UserStatus,
};
use synapse_lab_skill_package::BundleManifest;

use crate::auth_extractors::{record_audit_tx, AdminAuth, PassiveAdminAuth};
use crate::contact;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::admin::{list_users_page, UserFilter};
use crate::handlers::admin_skill_deletions::{decides_skill_deletions, pending_skill_deletions};
use crate::handlers::admin_user_deletions::{decides_user_deletions, pending_user_deletions};
use crate::handlers::groups::pending_group_requests_page;
use crate::handlers::reactivation::pending_reactivations_page;
use crate::pagination::{
    decode_cursor, encode_cursor, merge_pages, parse_choice, parse_timestamp, Keyed, KeyedPage,
    QueueSearch, PAGE_SIZE,
};
use crate::retention::{purge_signup_tx, purge_skill_tx, purge_skill_version_tx, remove_blobs};
use crate::skill_review::{
    has_approved_version, has_pending_deletion_request, has_pending_version,
};
use crate::state::AppState;

/// Roles that may read user decision history. Auditors read but never decide.
const USER_HISTORY_ROLES: [AdminRole; 3] = [
    AdminRole::SystemAdmin,
    AdminRole::UserAdmin,
    AdminRole::Auditor,
];
const SKILL_HISTORY_ROLES: [AdminRole; 3] = [
    AdminRole::SystemAdmin,
    AdminRole::SkillAdmin,
    AdminRole::Auditor,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    User,
    Skill,
    Group,
}

impl Target {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "user" => Some(Self::User),
            "skill" => Some(Self::Skill),
            "group" => Some(Self::Group),
            _ => None,
        }
    }

    fn has_global_read(self, admin: &AdminAuth) -> bool {
        match self {
            Self::User => {
                admin.has_any_role(&USER_HISTORY_ROLES)
                    || admin.delegations.contains(&DelegateKind::User)
            }
            Self::Skill => {
                admin.has_any_role(&SKILL_HISTORY_ROLES)
                    || admin.delegations.contains(&DelegateKind::Skill)
            }
            Self::Group => admin.has_any_role(&USER_HISTORY_ROLES),
        }
    }

    /// Readers by role, deputy, or group leader (scoped to leader groups).
    fn is_readable_by(self, admin: &AdminAuth) -> bool {
        self.has_global_read(admin) || admin.is_group_leader()
    }

    fn require_readable_by(self, admin: &AdminAuth) -> Result<(), ApiError> {
        if self.is_readable_by(admin) {
            Ok(())
        } else {
            Err(ApiError::forbidden("forbidden", "Insufficient admin role"))
        }
    }

    fn history_source(self) -> &'static str {
        match self {
            Self::User => USER_HISTORY_SOURCE,
            Self::Skill => SKILL_HISTORY_SOURCE,
            Self::Group => GROUP_HISTORY_SOURCE,
        }
    }
}

/// `user_status_history` records transitions; the decision is derived from them in one place so
/// that filtering and display cannot disagree. Skill access switches (ADR-0011) come from
/// `user_skill_access_history`, and the account holder's deletion requests with their rejection
/// or withdrawal from `user_deletion_requests` (ADR-0027; an approval is the `DELETED` step). A deleted account keeps only a tombstone login ID, which is never
/// shown as an identity. `group_id` is read only by the leader scope filter of the history query.
const USER_HISTORY_SOURCE: &str = r#"
    SELECT h.id, 'user' AS target_type, h.user_id AS target_id, NULL AS version_id, h.reason,
           h.actor_id, h.created_at,
           CASE
             WHEN h.to_status = 'REJECTED' THEN 'REJECTED'
             WHEN h.to_status = 'REVOKED' AND h.actor_id IS NULL THEN 'AUTO_DEACTIVATED'
             WHEN h.to_status = 'REVOKED' THEN 'REVOKED'
             WHEN h.to_status = 'DELETED' THEN 'DELETED'
             WHEN h.to_status = 'ACTIVE' AND h.from_status = 'REVOKED' THEN 'REINSTATED'
             WHEN h.to_status = 'ACTIVE' THEN 'APPROVED'
             WHEN h.from_status = 'REJECTED' THEN 'RESUBMITTED'
             ELSE 'REQUESTED'
           END AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           0 AS src, h.rowid AS seq
    FROM user_status_history h
    JOIN users u ON u.id = h.user_id
    LEFT JOIN users a ON a.id = h.actor_id
    UNION ALL
    SELECT h.id, 'user' AS target_type, h.user_id AS target_id, NULL AS version_id, h.reason,
           h.actor_id, h.created_at, h.action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           1 AS src, h.rowid AS seq
    FROM user_skill_access_history h
    JOIN users u ON u.id = h.user_id
    LEFT JOIN users a ON a.id = h.actor_id
    UNION ALL
    SELECT r.id, 'user' AS target_type, r.user_id AS target_id, NULL AS version_id, r.reason,
           r.user_id AS actor_id, r.created_at, 'DELETE_REQUESTED' AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS actor_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS actor_name,
           2 AS src, r.rowid AS seq
    FROM user_deletion_requests r
    JOIN users u ON u.id = r.user_id
    UNION ALL
    SELECT r.id || ':closed', 'user' AS target_type, r.user_id AS target_id, NULL AS version_id,
           CASE WHEN r.status = 'REJECTED' THEN r.decision_reason END AS reason,
           CASE WHEN r.status = 'REJECTED' THEN r.decided_by ELSE r.user_id END AS actor_id,
           r.closed_at AS created_at,
           CASE WHEN r.status = 'REJECTED' THEN 'DELETE_REQUEST_REJECTED'
                ELSE 'DELETE_REQUEST_WITHDRAWN' END AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           2 AS src, r.rowid AS seq
    FROM user_deletion_requests r
    JOIN users u ON u.id = r.user_id
    LEFT JOIN users a
      ON a.id = CASE WHEN r.status = 'REJECTED' THEN r.decided_by ELSE r.user_id END
    WHERE r.status IN ('REJECTED', 'WITHDRAWN')
    UNION ALL
    SELECT r.id, 'user' AS target_type, r.user_id AS target_id, NULL AS version_id, r.reason,
           r.user_id AS actor_id, r.created_at, 'REACTIVATION_REQUESTED' AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS actor_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS actor_name,
           3 AS src, r.rowid AS seq
    FROM user_reactivation_requests r
    JOIN users u ON u.id = r.user_id
    UNION ALL
    SELECT r.id || ':closed', 'user' AS target_type, r.user_id AS target_id, NULL AS version_id,
           r.decision_reason AS reason, r.decided_by AS actor_id, r.closed_at AS created_at,
           'REACTIVATION_REJECTED' AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           3 AS src, r.rowid AS seq
    FROM user_reactivation_requests r
    JOIN users u ON u.id = r.user_id
    LEFT JOIN users a ON a.id = r.decided_by
    WHERE r.status = 'REJECTED'
    UNION ALL
    SELECT r.id, 'user' AS target_type, r.user_id AS target_id, NULL AS version_id, r.reason,
           r.user_id AS actor_id, r.created_at, 'DEVICE_RESET_REQUESTED' AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS actor_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS actor_name,
           4 AS src, r.rowid AS seq
    FROM device_reset_requests r
    JOIN users u ON u.id = r.user_id
    UNION ALL
    SELECT r.id || ':closed', 'user' AS target_type, r.user_id AS target_id, NULL AS version_id,
           r.decision_reason AS reason, r.decided_by AS actor_id, r.closed_at AS created_at,
           CASE WHEN r.status = 'APPROVED' THEN 'DEVICE_RESET_APPROVED'
                ELSE 'DEVICE_RESET_REJECTED' END AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           4 AS src, r.rowid AS seq
    FROM device_reset_requests r
    JOIN users u ON u.id = r.user_id
    LEFT JOIN users a ON a.id = r.decided_by
    WHERE r.status IN ('APPROVED', 'REJECTED')
    UNION ALL
    -- The person asking is not signed in, so the opening step has no actor (ADR-0053).
    SELECT r.id, 'user' AS target_type, r.user_id AS target_id, NULL AS version_id,
           NULL AS reason, NULL AS actor_id, r.created_at,
           CASE r.kind WHEN 'PASSWORD' THEN 'PASSWORD_RECOVERY_REQUESTED'
                       ELSE 'LOGIN_ID_RECOVERY_REQUESTED' END AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           NULL AS actor_login_id,
           NULL AS actor_name,
           5 AS src, r.rowid AS seq
    FROM recovery_requests r
    JOIN users u ON u.id = r.user_id
    UNION ALL
    SELECT r.id || ':closed', 'user' AS target_type, r.user_id AS target_id, NULL AS version_id,
           r.decision_reason AS reason, r.decided_by AS actor_id, r.closed_at AS created_at,
           CASE r.kind
                WHEN 'PASSWORD' THEN
                    CASE r.status WHEN 'APPROVED' THEN 'PASSWORD_RECOVERY_APPROVED'
                                  ELSE 'PASSWORD_RECOVERY_REJECTED' END
                ELSE
                    CASE r.status WHEN 'APPROVED' THEN 'LOGIN_ID_RECOVERY_APPROVED'
                                  ELSE 'LOGIN_ID_RECOVERY_REJECTED' END
           END AS action,
           (u.status = 'DELETED') AS target_deleted,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS target_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS target_name,
           NULL AS publisher_login_id,
           NULL AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           5 AS src, r.rowid AS seq
    FROM recovery_requests r
    JOIN users u ON u.id = r.user_id
    LEFT JOIN users a ON a.id = r.decided_by
    WHERE r.status IN ('APPROVED', 'REJECTED')
"#;

/// The publisher of a version is whoever asked for it to be shared; steps on the whole skill are
/// attributed to its owner.
const SKILL_HISTORY_SOURCE: &str = r#"
    SELECT h.id, 'skill' AS target_type, h.skill_id AS target_id, h.version_id, h.reason,
           h.actor_id, h.created_at, h.action,
           (s.deleted_at IS NOT NULL) AS target_deleted,
           NULL AS target_login_id,
           s.name AS target_name,
           CASE WHEN p.status = 'DELETED' THEN NULL ELSE p.login_id END AS publisher_login_id,
           h.group_id AS group_id,
           h.group_name AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           0 AS src, h.rowid AS seq
    FROM skill_review_history h
    JOIN skills s ON s.id = h.skill_id
    LEFT JOIN skill_versions v ON v.id = h.version_id
    LEFT JOIN users p
      ON p.id = CASE WHEN h.version_id IS NULL THEN s.owner_id ELSE v.published_by END
    LEFT JOIN users a ON a.id = h.actor_id
"#;

/// Group create/delete request lifecycle derived from `group_requests`.
const GROUP_HISTORY_SOURCE: &str = r#"
    SELECT r.id, 'group' AS target_type, COALESCE(r.group_id, r.id) AS target_id,
           NULL AS version_id, r.reason,
           r.requester_id AS actor_id, r.created_at,
           CASE WHEN r.kind = 'DELETE' THEN 'DELETE_REQUESTED' ELSE 'REQUESTED' END AS action,
           COALESCE(g.deleted_at IS NOT NULL, 0) AS target_deleted,
           NULL AS target_login_id,
           COALESCE(g.name, r.requested_name) AS target_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS publisher_login_id,
           r.group_id AS group_id,
           NULL AS group_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS actor_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS actor_name,
           0 AS src, r.rowid AS seq
    FROM group_requests r
    LEFT JOIN groups g ON g.id = r.group_id
    LEFT JOIN users u ON u.id = r.requester_id
    UNION ALL
    SELECT r.id || ':closed', 'group' AS target_type, COALESCE(r.group_id, r.id) AS target_id,
           NULL AS version_id, r.decision_reason AS reason,
           CASE WHEN r.status = 'WITHDRAWN' THEN r.requester_id ELSE r.decided_by END AS actor_id,
           COALESCE(r.closed_at, r.decided_at, r.created_at) AS created_at,
           CASE
             WHEN r.kind = 'CREATE' AND r.status = 'APPROVED' THEN 'APPROVED'
             WHEN r.kind = 'CREATE' AND r.status = 'REJECTED' THEN 'REJECTED'
             WHEN r.kind = 'CREATE' AND r.status = 'WITHDRAWN' THEN 'WITHDRAWN'
             WHEN r.kind = 'DELETE' AND r.status = 'APPROVED' THEN 'DELETED'
             WHEN r.kind = 'DELETE' AND r.status = 'REJECTED' THEN 'DELETE_REQUEST_REJECTED'
             ELSE 'DELETE_REQUEST_WITHDRAWN'
           END AS action,
           COALESCE(g.deleted_at IS NOT NULL, 0) AS target_deleted,
           NULL AS target_login_id,
           COALESCE(g.name, r.requested_name) AS target_name,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS publisher_login_id,
           r.group_id AS group_id,
           NULL AS group_name,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END AS actor_login_id,
           CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END AS actor_name,
           1 AS src, r.rowid AS seq
    FROM group_requests r
    LEFT JOIN groups g ON g.id = r.group_id
    LEFT JOIN users u ON u.id = r.requester_id
    LEFT JOIN users a
      ON a.id = CASE WHEN r.status = 'WITHDRAWN' THEN r.requester_id ELSE r.decided_by END
    WHERE r.status IN ('APPROVED', 'REJECTED', 'WITHDRAWN')
"#;

#[derive(Debug, FromRow)]
struct HistoryRow {
    id: String,
    target_type: String,
    target_id: String,
    version_id: Option<String>,
    reason: Option<String>,
    actor_id: Option<String>,
    created_at: String,
    action: String,
    target_deleted: bool,
    target_login_id: Option<String>,
    target_name: Option<String>,
    publisher_login_id: Option<String>,
    group_name: Option<String>,
    actor_login_id: Option<String>,
    actor_name: Option<String>,
}

impl HistoryRow {
    fn into_item(self) -> Result<ApprovalHistoryItemDto, ApiError> {
        let target_type = match Target::parse(&self.target_type) {
            Some(Target::User) => ApiApprovalTargetType::User,
            Some(Target::Skill) => ApiApprovalTargetType::Skill,
            Some(Target::Group) => ApiApprovalTargetType::Group,
            None => return Err(ApiError::internal("unknown history target type")),
        };
        Ok(ApprovalHistoryItemDto {
            action: row_action(&self.action)?,
            id: self.id,
            target_type,
            target_id: self.target_id,
            target_deleted: self.target_deleted,
            target_login_id: self.target_login_id,
            target_name: self.target_name,
            version_id: self.version_id,
            publisher_login_id: self.publisher_login_id,
            group_name: self.group_name,
            actor_id: self.actor_id,
            actor_login_id: self.actor_login_id,
            actor_name: self.actor_name,
            reason: self.reason,
            created_at: self.created_at,
        })
    }

    fn into_entry(self) -> Result<ApprovalHistoryEntryDto, ApiError> {
        Ok(ApprovalHistoryEntryDto {
            action: row_action(&self.action)?,
            id: self.id,
            version_id: self.version_id,
            actor_id: self.actor_id,
            actor_login_id: self.actor_login_id,
            actor_name: self.actor_name,
            reason: self.reason,
            group_name: self.group_name,
            created_at: self.created_at,
            application: None,
        })
    }
}

fn parse_action(raw: &str) -> Option<ApiApprovalAction> {
    Some(match raw {
        "REQUESTED" => ApiApprovalAction::Requested,
        "RESUBMITTED" => ApiApprovalAction::Resubmitted,
        "CREATED" => ApiApprovalAction::Created,
        "APPROVED" => ApiApprovalAction::Approved,
        "REJECTED" => ApiApprovalAction::Rejected,
        "REVOKED" => ApiApprovalAction::Revoked,
        "REINSTATED" => ApiApprovalAction::Reinstated,
        "DELETED" => ApiApprovalAction::Deleted,
        "BLOCKED" => ApiApprovalAction::Blocked,
        "UNBLOCKED" => ApiApprovalAction::Unblocked,
        "WITHDRAWN" => ApiApprovalAction::Withdrawn,
        "OWNER_DELETED" => ApiApprovalAction::OwnerDeleted,
        "DELETE_REQUESTED" => ApiApprovalAction::DeleteRequested,
        "DELETE_REQUEST_REJECTED" => ApiApprovalAction::DeleteRequestRejected,
        "DELETE_REQUEST_WITHDRAWN" => ApiApprovalAction::DeleteRequestWithdrawn,
        "AUTO_REJECTED" => ApiApprovalAction::AutoRejected,
        "SKILL_ACCESS_REVOKED" => ApiApprovalAction::SkillAccessRevoked,
        "SKILL_ACCESS_GRANTED" => ApiApprovalAction::SkillAccessGranted,
        "AUTO_DEACTIVATED" => ApiApprovalAction::AutoDeactivated,
        "REACTIVATION_REQUESTED" => ApiApprovalAction::ReactivationRequested,
        "REACTIVATION_REJECTED" => ApiApprovalAction::ReactivationRejected,
        "DEVICE_RESET_REQUESTED" => ApiApprovalAction::DeviceResetRequested,
        "DEVICE_RESET_APPROVED" => ApiApprovalAction::DeviceResetApproved,
        "DEVICE_RESET_REJECTED" => ApiApprovalAction::DeviceResetRejected,
        "DEVICE_REGISTERED" => ApiApprovalAction::DeviceRegistered,
        "DEVICE_RELEASED" => ApiApprovalAction::DeviceReleased,
        "DEVICE_RESET_DIRECT" => ApiApprovalAction::DeviceResetDirect,
        "DEVICE_RESET_WITHDRAWN" => ApiApprovalAction::DeviceResetWithdrawn,
        "PASSWORD_RECOVERY_REQUESTED" => ApiApprovalAction::PasswordRecoveryRequested,
        "PASSWORD_RECOVERY_APPROVED" => ApiApprovalAction::PasswordRecoveryApproved,
        "PASSWORD_RECOVERY_REJECTED" => ApiApprovalAction::PasswordRecoveryRejected,
        "LOGIN_ID_RECOVERY_REQUESTED" => ApiApprovalAction::LoginIdRecoveryRequested,
        "LOGIN_ID_RECOVERY_APPROVED" => ApiApprovalAction::LoginIdRecoveryApproved,
        "LOGIN_ID_RECOVERY_REJECTED" => ApiApprovalAction::LoginIdRecoveryRejected,
        "DISABLED" => ApiApprovalAction::Disabled,
        "ENABLED" => ApiApprovalAction::Enabled,
        _ => return None,
    })
}

fn row_action(raw: &str) -> Result<ApiApprovalAction, ApiError> {
    parse_action(raw).ok_or_else(|| ApiError::internal("unknown history action"))
}

fn invalid(message: &str) -> ApiError {
    ApiError::bad_request("validation_error", message)
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// Counts requests waiting for a decision. The console polls this, so it never extends the
/// admin session's idle timeout.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/summary",
    tag = "admin-approvals",
    responses(
        (status = 200, description = "Pending counts allowed for the caller", body = ApprovalSummaryResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody)
    )
)]
pub async fn admin_approvals_summary(
    State(state): State<Arc<AppState>>,
    PassiveAdminAuth(admin): PassiveAdminAuth,
) -> Result<Json<ApprovalSummaryResponse>, ApiError> {
    let mut summary = ApprovalSummaryResponse::default();
    let leader_ids_json = if admin.is_group_leader() {
        let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
        ids.sort();
        Some(serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode leader groups"))?)
    } else {
        None
    };

    if admin.decides(DelegateKind::User) {
        let (pending,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM users WHERE status = 'PENDING'")
                .fetch_one(&state.db)
                .await
                .map_err(|_| ApiError::internal("count pending users"))?;
        summary.pending_users = Some(pending.max(0) as u64);
    } else if let Some(ref ids_json) = leader_ids_json {
        let (pending,): (i64,) = sqlx::query_as(
            r#"SELECT COUNT(*) FROM users
               WHERE status = 'PENDING'
                 AND requested_group_id IN (SELECT value FROM json_each(?))"#,
        )
        .bind(ids_json)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count leader pending users"))?;
        summary.pending_users = Some(pending.max(0) as u64);
    }

    if admin.is_group_admin() {
        let (pending,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM group_requests WHERE status = 'PENDING'")
                .fetch_one(&state.db)
                .await
                .map_err(|_| ApiError::internal("count pending group requests"))?;
        summary.pending_group_requests = Some(pending.max(0) as u64);
    }

    if admin.can_decide_skills() {
        let mut pending_total: i64 = 0;
        if admin.decides(DelegateKind::Skill) {
            let (org_pending,): (i64,) = sqlx::query_as(
                r#"SELECT COUNT(*) FROM skill_versions v
                   JOIN skills s ON s.id = v.skill_id
                   WHERE v.status = 'PENDING' AND v.target_scope = 'org' AND s.deleted_at IS NULL"#,
            )
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("count pending org skills"))?;
            pending_total += org_pending.max(0);
        }

        let (group_pending,): (i64,) = if admin.manages(DelegateKind::Skill) {
            sqlx::query_as(
                r#"SELECT COUNT(*)
                   FROM skill_version_group_reviews r
                   JOIN skill_versions v ON v.id = r.version_id
                   JOIN skills s ON s.id = v.skill_id
                   JOIN groups g ON g.id = r.group_id
                   WHERE r.status = 'PENDING'
                     AND v.status IN ('PENDING', 'ACTIVE')
                     AND s.deleted_at IS NULL AND g.deleted_at IS NULL"#,
            )
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("count pending group skill reviews"))?
        } else if admin.delegations.contains(&DelegateKind::Skill) {
            sqlx::query_as(
                r#"SELECT COUNT(*)
                   FROM skill_version_group_reviews r
                   JOIN skill_versions v ON v.id = r.version_id
                   JOIN skills s ON s.id = v.skill_id
                   JOIN groups g ON g.id = r.group_id
                   WHERE r.status = 'PENDING'
                     AND v.status IN ('PENDING', 'ACTIVE')
                     AND s.deleted_at IS NULL AND g.deleted_at IS NULL
                     AND (g.leader_id IS NULL OR g.disabled_at IS NOT NULL
                          OR (?1 IS NOT NULL AND r.group_id IN (SELECT value FROM json_each(?1))))"#,
            )
            .bind(&leader_ids_json)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("count deputy group skill reviews"))?
        } else {
            sqlx::query_as(
                r#"SELECT COUNT(*)
                   FROM skill_version_group_reviews r
                   JOIN skill_versions v ON v.id = r.version_id
                   JOIN skills s ON s.id = v.skill_id
                   JOIN groups g ON g.id = r.group_id
                   WHERE r.status = 'PENDING'
                     AND v.status IN ('PENDING', 'ACTIVE')
                     AND s.deleted_at IS NULL AND g.deleted_at IS NULL
                     AND r.group_id IN (SELECT value FROM json_each(?1))"#,
            )
            .bind(&leader_ids_json)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("count leader group skill reviews"))?
        };
        pending_total += group_pending.max(0);
        summary.pending_skills = Some(pending_total as u64);
    }

    // Deputies and group leaders decide versions only; deletion requests belong to skill administrators.
    if admin.manages(DelegateKind::Skill) {
        let (pending,): (i64,) = sqlx::query_as(
            r#"SELECT COUNT(*) FROM skill_deletion_requests r
               JOIN skills s ON s.id = r.skill_id
               WHERE r.status = 'PENDING' AND s.deleted_at IS NULL"#,
        )
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count pending skill deletions"))?;
        summary.pending_skill_deletions = Some(pending.max(0) as u64);
    }
    if admin.can_decide_users() {
        let search = QueueSearch::parse(None, None, None, None)?;
        let page = pending_reactivations_page(&state, &admin, &search).await?;
        summary.pending_user_reactivations = Some(page.total);
    }
    if crate::handlers::device_reset::decides_device_resets(&admin) {
        summary.pending_device_resets =
            Some(crate::handlers::device_reset::pending_device_resets_count(&state).await?);
    }
    if crate::handlers::recovery_request::decides_recovery_requests(&admin) {
        summary.pending_recovery_requests =
            Some(crate::handlers::recovery_request::pending_recovery_requests_count(&state).await?);
    }
    // Only a system administrator deletes accounts, so only they see these (ADR-0027).
    if admin.has_any_role(&[AdminRole::SystemAdmin]) {
        let (pending,): (i64,) = sqlx::query_as(
            r#"SELECT COUNT(*) FROM user_deletion_requests r
               JOIN users u ON u.id = r.user_id
               WHERE r.status = 'PENDING' AND u.status <> 'DELETED'"#,
        )
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count pending user deletions"))?;
        summary.pending_user_deletions = Some(pending.max(0) as u64);
    }
    Ok(Json(summary))
}

#[derive(Debug, FromRow)]
struct ReviewRow {
    skill_id: String,
    skill_name: String,
    version_id: String,
    version: i64,
    owner_id: String,
    owner_login_id: String,
    owner_name: String,
    owner_status: String,
    publisher_id: Option<String>,
    publisher_login_id: Option<String>,
    publisher_name: Option<String>,
    publisher_status: Option<String>,
    base_version_id: Option<String>,
    base_version_number: Option<i64>,
    latest_version_id: Option<String>,
    latest_version_number: Option<i64>,
    approved_before: bool,
    manifest_json: String,
    release_notes: Option<String>,
    created_at: String,
    /// Warnings of `warn` rules; a pending version is never a system rejection (5.13).
    scan_findings_json: Option<String>,
    target_scope: String,
    group_id: Option<String>,
    group_name: Option<String>,
    group_review_version: Option<i64>,
}

impl ReviewRow {
    fn into_item(
        self,
        target_groups: Vec<GroupRefDto>,
    ) -> Result<AdminSkillReviewItemDto, ApiError> {
        let manifest: BundleManifest = serde_json::from_str(&self.manifest_json)
            .map_err(|_| ApiError::internal("parse stored manifest"))?;
        let target_scope =
            ApiSkillScope::from_db_str(&self.target_scope).unwrap_or(ApiSkillScope::Org);
        Ok(AdminSkillReviewItemDto {
            is_contribution: self
                .publisher_id
                .as_deref()
                .is_some_and(|p| p != self.owner_id),
            base_outdated: self.base_version_id.is_some()
                && self.base_version_id != self.latest_version_id,
            publisher_status: self.publisher_status.as_deref().map(|status| {
                UserStatus::from_db_str(status)
                    .unwrap_or(UserStatus::Deleted)
                    .into()
            }),
            publisher_id: self.publisher_id,
            publisher_login_id: self.publisher_login_id,
            publisher_name: self.publisher_name,
            base_version_id: self.base_version_id,
            base_version_number: self.base_version_number.map(|n| n.max(0) as u32),
            latest_version_id: self.latest_version_id,
            latest_version_number: self.latest_version_number.map(|n| n.max(0) as u32),
            has_scripts: manifest
                .skills
                .iter()
                .any(|skill| skill.files.iter().any(|file| file.executable)),
            request_kind: if self.approved_before {
                ApiSkillRequestKind::NewVersion
            } else {
                ApiSkillRequestKind::NewSkill
            },
            scan_warning_count: self
                .scan_findings_json
                .as_deref()
                .and_then(|json| serde_json::from_str::<SkillScanWarningsDto>(json).ok())
                .map_or(0, |warnings| warnings.total_findings),
            owner_status: UserStatus::from_db_str(&self.owner_status)
                .unwrap_or(UserStatus::Deleted)
                .into(),
            skill_id: self.skill_id,
            skill_name: self.skill_name,
            version_id: self.version_id,
            version: self.version,
            owner_id: self.owner_id,
            owner_login_id: self.owner_login_id,
            owner_name: self.owner_name,
            release_notes: self.release_notes,
            target_scope,
            group_id: self.group_id,
            group_name: self.group_name,
            group_review_version: self.group_review_version,
            target_groups,
            requested_at: self.created_at,
        })
    }
}

/// Lists share requests waiting for a decision, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/skills",
    tag = "admin-approvals",
    params(
        ("q" = Option<String>, Query, description = "Bundle name or owner login ID contains this text"),
        ("kind" = Option<String>, Query, description = "`new_skill` or `new_version`"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending share requests", body = AdminSkillReviewListResponse),
        (status = 400, description = "Invalid cursor", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_approvals_skills(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<SkillQueueQuery>,
) -> Result<Json<AdminSkillReviewListResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let kind = parse_choice(query.kind.as_deref(), &["new_skill", "new_version"], "kind")?;
    let search = QueueSearch::parse(
        query.q.as_deref(),
        query.from.as_deref(),
        query.to.as_deref(),
        query.cursor.as_deref(),
    )?;
    let pages = pending_skill_versions(&state, &admin, &search, kind).await?;
    let (items, next_cursor, total) = merge_pages(pages);
    Ok(Json(AdminSkillReviewListResponse {
        items,
        next_cursor,
        total,
    }))
}

#[derive(Debug, Deserialize)]
pub struct QueueQuery {
    pub q: Option<String>,
    /// Earliest and latest request time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

impl QueueQuery {
    pub(crate) fn search(&self) -> Result<QueueSearch<'_>, ApiError> {
        QueueSearch::parse(
            self.q.as_deref(),
            self.from.as_deref(),
            self.to.as_deref(),
            self.cursor.as_deref(),
        )
    }
}

/// Lists everything waiting in the skill queue, newest first: share requests and, for those who
/// decide them, deletion requests (issue #61). Deputy approvers get share requests only, as
/// deletion requests are not theirs to decide (ADR-0009, ADR-0018).
#[utoipa::path(
    get,
    path = "/admin/api/approvals/skill-queue",
    tag = "admin-approvals",
    params(
        ("q" = Option<String>, Query, description = "Skill name or owner login ID contains this text"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending share and deletion requests", body = AdminSkillQueueListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, SkillAdmin or a skill deputy", body = ErrorBody)
    )
)]
pub async fn admin_approvals_skill_queue(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<QueueQuery>,
) -> Result<Json<AdminSkillQueueListResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let search = query.search()?;
    let version_pages = pending_skill_versions(&state, &admin, &search, None).await?;
    let mut pages: Vec<KeyedPage<AdminSkillQueueEntryDto>> = version_pages
        .into_iter()
        .map(|page| {
            map_page(page, |item| AdminSkillQueueEntryDto {
                kind: ApiSkillQueueEntryKind::Version,
                requested_at: item.requested_at.clone(),
                version_request: Some(item),
                deletion_request: None,
            })
        })
        .collect();
    if decides_skill_deletions(&admin) {
        let deletions = pending_skill_deletions(&state, &search).await?;
        pages.push(map_page(deletions, |item| AdminSkillQueueEntryDto {
            kind: ApiSkillQueueEntryKind::Deletion,
            requested_at: item.requested_at.clone(),
            version_request: None,
            deletion_request: Some(item),
        }));
    }
    let (items, next_cursor, total) = merge_pages(pages);
    Ok(Json(AdminSkillQueueListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Lists everything waiting in the account & group queue, newest first: pending sign-ups and
/// resubmissions, group create/delete requests (`SYSTEM_ADMIN`/`USER_ADMIN`), and account deletion
/// requests (`SYSTEM_ADMIN`). Group leaders see only pending sign-ups for groups they lead.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/user-queue",
    tag = "admin-approvals",
    params(
        ("q" = Option<String>, Query, description = "Login ID, name, or group name contains this text, ignoring case"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending sign-ups, account deletion requests, and group requests", body = AdminUserQueueListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, UserAdmin, user deputy, or group leader", body = ErrorBody)
    )
)]
pub async fn admin_approvals_user_queue(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<QueueQuery>,
) -> Result<Json<AdminUserQueueListResponse>, ApiError> {
    if !admin.can_decide_users() && !admin.is_group_admin() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let search = query.search()?;
    let requested_group_ids = if admin.decides(DelegateKind::User) {
        None
    } else {
        let mut ids: Vec<String> = admin.leader_group_ids.iter().cloned().collect();
        ids.sort();
        Some(ids)
    };
    let filter = UserFilter {
        status: Some("PENDING"),
        skill_access: None,
        kind: None,
        managed: false,
        requested_group_ids,
    };
    let signups = list_users_page(&state, &search, &filter).await?;
    let mut pages = vec![map_page(signups, |user| AdminUserQueueEntryDto {
        kind: ApiUserQueueEntryKind::Signup,
        requested_at: user.created_at.clone(),
        user: Some(user),
        deletion_request: None,
        group_request: None,
        reactivation_request: None,
        device_reset_request: None,
        recovery_request: None,
    })];
    if decides_user_deletions(&admin) {
        let deletions = pending_user_deletions(&state, &search).await?;
        pages.push(map_page(deletions, |item| AdminUserQueueEntryDto {
            kind: ApiUserQueueEntryKind::Deletion,
            requested_at: item.requested_at.clone(),
            user: None,
            deletion_request: Some(item),
            group_request: None,
            reactivation_request: None,
            device_reset_request: None,
            recovery_request: None,
        }));
    }
    if admin.can_decide_users() {
        let reactivations = pending_reactivations_page(&state, &admin, &search).await?;
        pages.push(map_page(reactivations, |item| AdminUserQueueEntryDto {
            kind: ApiUserQueueEntryKind::Reactivation,
            requested_at: item.requested_at.clone(),
            user: None,
            deletion_request: None,
            group_request: None,
            reactivation_request: Some(item),
            device_reset_request: None,
            recovery_request: None,
        }));
    }
    if crate::handlers::device_reset::decides_device_resets(&admin) {
        let resets =
            crate::handlers::device_reset::pending_device_resets_page(&state, &search).await?;
        pages.push(map_page(resets, |item| AdminUserQueueEntryDto {
            kind: ApiUserQueueEntryKind::DeviceReset,
            requested_at: item.requested_at.clone(),
            user: None,
            deletion_request: None,
            group_request: None,
            reactivation_request: None,
            device_reset_request: Some(item),
            recovery_request: None,
        }));
    }
    if crate::handlers::recovery_request::decides_recovery_requests(&admin) {
        let recoveries =
            crate::handlers::recovery_request::pending_recovery_requests_page(&state, &search)
                .await?;
        pages.push(map_page(recoveries, |item| AdminUserQueueEntryDto {
            kind: ApiUserQueueEntryKind::Recovery,
            requested_at: item.requested_at.clone(),
            user: None,
            deletion_request: None,
            group_request: None,
            reactivation_request: None,
            device_reset_request: None,
            recovery_request: Some(item),
        }));
    }
    if admin.is_group_admin() {
        let group_reqs = pending_group_requests_page(&state.db, &search, None).await?;
        pages.push(map_page(group_reqs, |item| AdminUserQueueEntryDto {
            kind: match item.kind {
                ApiGroupRequestKind::Create => ApiUserQueueEntryKind::GroupCreate,
                ApiGroupRequestKind::Delete => ApiUserQueueEntryKind::GroupDelete,
            },
            requested_at: item.created_at.clone(),
            user: None,
            deletion_request: None,
            group_request: Some(item),
            reactivation_request: None,
            device_reset_request: None,
            recovery_request: None,
        }));
    }
    let (items, next_cursor, total) = merge_pages(pages);
    Ok(Json(AdminUserQueueListResponse {
        items,
        next_cursor,
        total,
    }))
}

fn map_page<T, U>(page: KeyedPage<T>, f: impl Fn(T) -> U) -> KeyedPage<U> {
    KeyedPage {
        rows: page
            .rows
            .into_iter()
            .map(|r| Keyed {
                created_at: r.created_at,
                id: r.id,
                item: f(r.item),
            })
            .collect(),
        total: page.total,
    }
}

async fn load_version_target_groups(
    state: &AppState,
    version_id: &str,
) -> Result<Vec<GroupRefDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT g.id, g.name
           FROM skill_version_group_reviews r
           JOIN groups g ON g.id = r.group_id
           WHERE r.version_id = ?
           ORDER BY LOWER(g.name) ASC, g.id ASC"#,
    )
    .bind(version_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load version target groups"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| GroupRefDto { id, name })
        .collect())
}

/// Share requests waiting for a decision past the search's cursor, newest first, for the version
/// queue and the merged skill queue. Returns separate pages for `org`-scoped versions and
/// per-group review entries so `merge_pages` interleaves them deterministically.
pub(crate) async fn pending_skill_versions(
    state: &AppState,
    admin: &AdminAuth,
    search: &QueueSearch<'_>,
    kind: Option<&str>,
) -> Result<Vec<KeyedPage<AdminSkillReviewItemDto>>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let mut pages = Vec::new();

    if admin.decides(DelegateKind::Skill) {
        let rows = sqlx::query_as::<_, ReviewRow>(&format!(
            r#"SELECT s.id AS skill_id, s.name AS skill_name, v.id AS version_id, v.version,
                      s.owner_id, u.login_id AS owner_login_id, COALESCE(u.name, '') AS owner_name,
                      u.status AS owner_status,
                      v.published_by AS publisher_id, pu.login_id AS publisher_login_id,
                      pu.name AS publisher_name, pu.status AS publisher_status,
                      v.base_version_id,
                      (SELECT b.version_number FROM skill_versions b
                       WHERE b.id = v.base_version_id AND b.skill_id = s.id) AS base_version_number,
                      (SELECT l.id FROM skill_versions l
                       WHERE l.skill_id = s.id AND l.status = 'ACTIVE'
                       ORDER BY l.version_number DESC, l.created_at DESC, l.id DESC LIMIT 1) AS latest_version_id,
                      (SELECT l.version_number FROM skill_versions l
                       WHERE l.skill_id = s.id AND l.status = 'ACTIVE'
                       ORDER BY l.version_number DESC, l.created_at DESC, l.id DESC LIMIT 1) AS latest_version_number,
                      EXISTS(SELECT 1 FROM skill_versions a
                             WHERE a.skill_id = s.id AND a.status IN ('ACTIVE', 'BLOCKED'))
                        AS approved_before,
                      v.manifest_json, v.release_notes, v.created_at, v.scan_findings_json,
                      v.target_scope,
                      NULL AS group_id,
                      NULL AS group_name,
                      NULL AS group_review_version
               FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               JOIN users u ON u.id = s.owner_id
               LEFT JOIN users pu ON pu.id = v.published_by
               WHERE v.target_scope = 'org' AND {QUEUE_FILTERS}
                 AND (?5 IS NULL OR v.created_at < ?5 OR (v.created_at = ?5 AND v.id < ?6))
               ORDER BY v.created_at DESC, v.id DESC
               LIMIT ?7"#
        ))
        .bind(&search.q_like)
        .bind(kind)
        .bind(search.from)
        .bind(search.to)
        .bind(cursor_created_at)
        .bind(cursor_id)
        .bind(PAGE_SIZE as i64 + 1)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("list pending org skills"))?;

        let (total,): (i64,) = sqlx::query_as(&format!(
            r#"SELECT COUNT(*)
               FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               JOIN users u ON u.id = s.owner_id
               WHERE v.target_scope = 'org' AND {QUEUE_FILTERS}"#
        ))
        .bind(&search.q_like)
        .bind(kind)
        .bind(search.from)
        .bind(search.to)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count pending org skills"))?;

        let keyed = rows
            .into_iter()
            .map(|row| {
                let (created_at, id) = (row.created_at.clone(), row.version_id.clone());
                row.into_item(Vec::new()).map(|item| Keyed {
                    created_at,
                    id,
                    item,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        pages.push(KeyedPage {
            rows: keyed,
            total: total.max(0) as u64,
        });
    }

    // Per-group pending reviews visible to the caller.
    let leader_ids_json = if admin.is_group_leader() {
        let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
        ids.sort();
        Some(serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode leader groups"))?)
    } else {
        None
    };
    let group_scope_clause = if admin.manages(DelegateKind::Skill) {
        "1 = 1"
    } else if admin.delegations.contains(&DelegateKind::Skill) {
        "(g.leader_id IS NULL OR g.disabled_at IS NOT NULL OR (?5 IS NOT NULL AND r.group_id IN (SELECT value FROM json_each(?5))))"
    } else {
        "(?5 IS NOT NULL AND r.group_id IN (SELECT value FROM json_each(?5)))"
    };

    let group_filters = format!(
        r#"r.status = 'PENDING' AND v.status IN ('PENDING', 'ACTIVE')
           AND s.deleted_at IS NULL AND g.deleted_at IS NULL
           AND {group_scope_clause}
           AND (?1 IS NULL OR LOWER(s.name) LIKE ?1 OR LOWER(u.login_id) LIKE ?1 OR LOWER(g.name) LIKE ?1)
           AND (?2 IS NULL OR (?2 = 'new_version') = EXISTS(
                SELECT 1 FROM skill_versions a
                WHERE a.skill_id = s.id AND a.status IN ('ACTIVE', 'BLOCKED')))
           AND (?3 IS NULL OR r.created_at >= ?3)
           AND (?4 IS NULL OR r.created_at <= ?4)"#
    );

    let group_rows = sqlx::query_as::<_, ReviewRow>(&format!(
        r#"SELECT s.id AS skill_id, s.name AS skill_name, v.id AS version_id, v.version,
                  s.owner_id, u.login_id AS owner_login_id, COALESCE(u.name, '') AS owner_name,
                  u.status AS owner_status,
                  v.published_by AS publisher_id, pu.login_id AS publisher_login_id,
                  pu.name AS publisher_name, pu.status AS publisher_status,
                  v.base_version_id,
                  (SELECT b.version_number FROM skill_versions b
                   WHERE b.id = v.base_version_id AND b.skill_id = s.id) AS base_version_number,
                  (SELECT l.id FROM skill_versions l
                   WHERE l.skill_id = s.id AND l.status = 'ACTIVE'
                   ORDER BY l.version_number DESC, l.created_at DESC, l.id DESC LIMIT 1) AS latest_version_id,
                  (SELECT l.version_number FROM skill_versions l
                   WHERE l.skill_id = s.id AND l.status = 'ACTIVE'
                   ORDER BY l.version_number DESC, l.created_at DESC, l.id DESC LIMIT 1) AS latest_version_number,
                  EXISTS(SELECT 1 FROM skill_versions a
                         WHERE a.skill_id = s.id AND a.status IN ('ACTIVE', 'BLOCKED'))
                    AS approved_before,
                  v.manifest_json, v.release_notes, r.created_at AS created_at, v.scan_findings_json,
                  v.target_scope,
                  r.group_id AS group_id,
                  g.name AS group_name,
                  r.version AS group_review_version
           FROM skill_version_group_reviews r
           JOIN skill_versions v ON v.id = r.version_id
           JOIN skills s ON s.id = v.skill_id
           JOIN groups g ON g.id = r.group_id
           JOIN users u ON u.id = s.owner_id
           LEFT JOIN users pu ON pu.id = v.published_by
           WHERE {group_filters}
             AND (?6 IS NULL OR r.created_at < ?6
                  OR (r.created_at = ?6 AND (v.id || ':' || r.group_id) < ?7))
           ORDER BY r.created_at DESC, (v.id || ':' || r.group_id) DESC
           LIMIT ?8"#
    ))
    .bind(&search.q_like)
    .bind(kind)
    .bind(search.from)
    .bind(search.to)
    .bind(&leader_ids_json)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list pending group skill reviews"))?;

    let (group_total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*)
           FROM skill_version_group_reviews r
           JOIN skill_versions v ON v.id = r.version_id
           JOIN skills s ON s.id = v.skill_id
           JOIN groups g ON g.id = r.group_id
           JOIN users u ON u.id = s.owner_id
           WHERE {group_filters}"#
    ))
    .bind(&search.q_like)
    .bind(kind)
    .bind(search.from)
    .bind(search.to)
    .bind(&leader_ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count pending group skill reviews"))?;

    let mut group_keyed = Vec::with_capacity(group_rows.len());
    for row in group_rows {
        let target_groups = load_version_target_groups(state, &row.version_id).await?;
        let created_at = row.created_at.clone();
        let key_id = format!(
            "{}:{}",
            row.version_id,
            row.group_id.as_deref().unwrap_or_default()
        );
        let item = row.into_item(target_groups)?;
        group_keyed.push(Keyed {
            created_at,
            id: key_id,
            item,
        });
    }
    pages.push(KeyedPage {
        rows: group_keyed,
        total: group_total.max(0) as u64,
    });

    Ok(pages)
}

/// Lists administrator decisions, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/history",
    tag = "admin-approvals",
    params(
        ("targetType" = Option<ApiApprovalTargetType>, Query, description = "Limit to one target type; all readable types when omitted"),
        ("action" = Option<ApiApprovalAction>, Query, description = "Limit to one decision; applicants' and publishers' own steps are rejected"),
        ("q" = Option<String>, Query, description = "User login ID or name, or skill bundle name, contains this text"),
        ("from" = Option<String>, Query, description = "Earliest decision time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest decision time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Paginated decision history", body = ApprovalHistoryListResponse),
        (status = 400, description = "Invalid filter or cursor", body = ErrorBody),
        (status = 403, description = "No readable target type for the caller's roles", body = ErrorBody)
    )
)]
pub async fn admin_approvals_history(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<ApprovalHistoryQuery>,
) -> Result<Json<ApprovalHistoryListResponse>, ApiError> {
    let targets = match non_empty(query.target_type.as_deref()) {
        Some(raw) => {
            let target = Target::parse(raw).ok_or_else(|| invalid("Unknown targetType"))?;
            target.require_readable_by(&admin)?;
            vec![target]
        }
        None => {
            let readable: Vec<Target> = [Target::User, Target::Skill, Target::Group]
                .into_iter()
                .filter(|t| t.is_readable_by(&admin))
                .collect();
            if readable.is_empty() {
                admin.require_role(&[])?;
            }
            readable
        }
    };
    let action = non_empty(query.action.as_deref());
    if let Some(raw) = action {
        match parse_action(raw) {
            Some(
                ApiApprovalAction::Requested
                | ApiApprovalAction::Resubmitted
                | ApiApprovalAction::Created
                | ApiApprovalAction::Withdrawn
                | ApiApprovalAction::OwnerDeleted
                | ApiApprovalAction::DeleteRequested
                | ApiApprovalAction::DeleteRequestWithdrawn
                | ApiApprovalAction::ReactivationRequested
                | ApiApprovalAction::DeviceResetRequested
                | ApiApprovalAction::PasswordRecoveryRequested
                | ApiApprovalAction::LoginIdRecoveryRequested,
            )
            | None => return Err(invalid("action must name an administrator decision")),
            Some(_) => {}
        }
    }
    let q_like = non_empty(query.q.as_deref()).map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let from = parse_timestamp(query.from.as_deref())?;
    let to = parse_timestamp(query.to.as_deref())?;
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    let leader_ids_json = if admin.is_group_leader() {
        let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
        ids.sort();
        Some(serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode leader groups"))?)
    } else {
        None
    };
    let user_global = i64::from(Target::User.has_global_read(&admin));
    let skill_global = i64::from(Target::Skill.has_global_read(&admin));
    let group_global = i64::from(Target::Group.has_global_read(&admin));

    let source = targets
        .iter()
        .map(|t| t.history_source())
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let leader_scope_filter = r#"(
        (d.target_type = 'group' AND (?11 = 1 OR (
            ?7 IS NOT NULL AND d.group_id IN (SELECT value FROM json_each(?7))
        )))
        OR (d.target_type = 'user' AND (?5 = 1 OR (
            d.action IN ('APPROVED', 'REJECTED')
            AND ?7 IS NOT NULL
            AND (
                EXISTS(SELECT 1 FROM users tu WHERE tu.id = d.target_id
                       AND tu.requested_group_id IN (SELECT value FROM json_each(?7)))
                OR EXISTS(SELECT 1 FROM signup_applications sa WHERE sa.user_id = d.target_id
                          AND sa.requested_group_id IN (SELECT value FROM json_each(?7)))
            )
        )))
        OR (d.target_type = 'skill' AND (?6 = 1 OR (
            ?7 IS NOT NULL AND d.group_id IN (SELECT value FROM json_each(?7))
        )))
    )"#;
    let sql = format!(
        r#"SELECT * FROM ({source}) AS d
           WHERE d.action NOT IN ('REQUESTED', 'RESUBMITTED', 'WITHDRAWN', 'OWNER_DELETED',
                                'DELETE_REQUESTED', 'DELETE_REQUEST_WITHDRAWN',
                                'REACTIVATION_REQUESTED', 'DEVICE_RESET_REQUESTED',
                                'PASSWORD_RECOVERY_REQUESTED', 'LOGIN_ID_RECOVERY_REQUESTED')
             AND {leader_scope_filter}
             AND (?1 IS NULL OR d.action = ?1)
             AND (?2 IS NULL OR LOWER(COALESCE(d.target_login_id, '')) LIKE ?2
                  OR LOWER(COALESCE(d.target_name, '')) LIKE ?2)
             AND (?3 IS NULL OR d.created_at >= ?3)
             AND (?4 IS NULL OR d.created_at <= ?4)
             AND (?8 IS NULL OR d.created_at < ?8 OR (d.created_at = ?8 AND d.id < ?9))
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT ?10"#
    );
    let mut rows = sqlx::query_as::<_, HistoryRow>(&sql)
        .bind(action)
        .bind(&q_like)
        .bind(from)
        .bind(to)
        .bind(user_global)
        .bind(skill_global)
        .bind(&leader_ids_json)
        .bind(&cursor_created_at)
        .bind(&cursor_id)
        .bind(PAGE_SIZE as i64 + 1)
        .bind(group_global)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("list decision history"))?;
    let count_sql = format!(
        r#"SELECT COUNT(*) FROM ({source}) AS d
           WHERE d.action NOT IN ('REQUESTED', 'RESUBMITTED', 'WITHDRAWN', 'OWNER_DELETED',
                                'DELETE_REQUESTED', 'DELETE_REQUEST_WITHDRAWN',
                                'REACTIVATION_REQUESTED', 'DEVICE_RESET_REQUESTED',
                                'PASSWORD_RECOVERY_REQUESTED', 'LOGIN_ID_RECOVERY_REQUESTED')
             AND {leader_scope_filter}
             AND (?1 IS NULL OR d.action = ?1)
             AND (?2 IS NULL OR LOWER(COALESCE(d.target_login_id, '')) LIKE ?2
                  OR LOWER(COALESCE(d.target_name, '')) LIKE ?2)
             AND (?3 IS NULL OR d.created_at >= ?3)
             AND (?4 IS NULL OR d.created_at <= ?4)"#
    );
    let (total,): (i64,) = sqlx::query_as(&count_sql)
        .bind(action)
        .bind(&q_like)
        .bind(from)
        .bind(to)
        .bind(user_global)
        .bind(skill_global)
        .bind(&leader_ids_json)
        .bind::<Option<String>>(None)
        .bind::<Option<String>>(None)
        .bind(0_i64)
        .bind(group_global)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count decision history"))?;

    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|r| encode_cursor(&r.created_at, &r.id));
    let items = rows
        .into_iter()
        .map(HistoryRow::into_item)
        .collect::<Result<Vec<_>, ApiError>>()?;

    Ok(Json(ApprovalHistoryListResponse {
        items,
        next_cursor,
        total: total.max(0) as u64,
    }))
}

async fn load_entries(
    state: &AppState,
    target: Target,
    target_id: &str,
) -> Result<Vec<ApprovalHistoryEntryDto>, ApiError> {
    // Steps recorded within one second keep their insertion order. Insertion order is per table,
    // so a skill access switch, which needs an active account, goes after status steps of the
    // same second.
    let sql = format!(
        r#"SELECT * FROM ({}) AS d
           WHERE d.target_id = ?
           ORDER BY d.created_at ASC, d.src ASC, d.seq ASC"#,
        target.history_source()
    );
    sqlx::query_as::<_, HistoryRow>(&sql)
        .bind(target_id)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("load target history"))?
        .into_iter()
        .map(HistoryRow::into_entry)
        .collect()
}

/// Returns one target's whole flow, oldest first.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/history/{target_type}/{target_id}",
    tag = "admin-approvals",
    params(
        ("target_type" = ApiApprovalTargetType, Path, description = "Target type"),
        ("target_id" = String, Path, description = "Target ID")
    ),
    responses(
        (status = 200, description = "Target flow", body = ApprovalHistoryDetailResponse),
        (status = 403, description = "Caller's roles cannot read this target type", body = ErrorBody),
        (status = 404, description = "Unknown target type or target", body = ErrorBody)
    )
)]
pub async fn admin_approvals_history_detail(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((target_type, target_id)): Path<(String, String)>,
) -> Result<Json<ApprovalHistoryDetailResponse>, ApiError> {
    let target = Target::parse(&target_type).ok_or_else(ApiError::not_found)?;
    target.require_readable_by(&admin)?;
    match target {
        Target::User => {
            if !Target::User.has_global_read(&admin) {
                require_leader_user_history_scope(&state, &admin, &target_id).await?;
            }
            user_history_detail(&state, target_id).await
        }
        Target::Skill => {
            if !Target::Skill.has_global_read(&admin) {
                require_leader_skill_history_scope(&state, &admin, &target_id).await?;
            }
            skill_history_detail(&state, target_id).await
        }
        Target::Group => {
            if !Target::Group.has_global_read(&admin) {
                require_leader_group_history_scope(&state, &admin, &target_id).await?;
            }
            group_history_detail(&state, target_id).await
        }
    }
    .map(Json)
}

async fn require_leader_user_history_scope(
    state: &AppState,
    admin: &AdminAuth,
    user_id: &str,
) -> Result<(), ApiError> {
    let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
    ids.sort();
    let ids_json = serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode groups"))?;
    let (allowed,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(
             SELECT 1 FROM users WHERE id = ?1 AND requested_group_id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT 1 FROM signup_applications WHERE user_id = ?1
               AND requested_group_id IN (SELECT value FROM json_each(?2))
           )"#,
    )
    .bind(user_id)
    .bind(&ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check leader user history scope"))?;
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only view history of applicants for groups they lead",
        ));
    }
    Ok(())
}

async fn require_leader_skill_history_scope(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
) -> Result<(), ApiError> {
    let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
    ids.sort();
    let ids_json = serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode groups"))?;
    let (allowed,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(
             SELECT 1 FROM skill_review_history
              WHERE skill_id = ?1 AND group_id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT 1 FROM skill_group_scopes
              WHERE skill_id = ?1 AND group_id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT 1 FROM skill_version_group_reviews r
              JOIN skill_versions v ON v.id = r.version_id
              WHERE v.skill_id = ?1 AND r.group_id IN (SELECT value FROM json_each(?2))
           )"#,
    )
    .bind(skill_id)
    .bind(&ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check leader skill history scope"))?;
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only view history of skills targeting groups they lead",
        ));
    }
    Ok(())
}

/// Returns the full email and phone number of one signup submission, recording the view in the
/// audit log in the same transaction (ADR-0026). Readable by whoever may read user history.
#[utoipa::path(
    post,
    path = "/admin/api/approvals/history/user/{user_id}/applications/{request_id}/contact",
    tag = "admin-approvals",
    params(
        ("user_id" = String, Path, description = "User ID"),
        ("request_id" = String, Path, description = "ID of the signup or resubmission step")
    ),
    responses(
        (status = 200, description = "Contact details (`Cache-Control: no-store`), view audited as `user.contact_view`", body = ContactRevealResponse),
        (status = 403, description = "Caller's roles cannot read user history", body = ErrorBody),
        (status = 404, description = "Unknown submission", body = ErrorBody)
    )
)]
pub async fn admin_application_contact_reveal(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((user_id, request_id)): Path<(String, String)>,
) -> Result<Json<ContactRevealResponse>, ApiError> {
    Target::User.require_readable_by(&admin)?;
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin contact view tx"))?;
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT contact_sealed, requested_group_id FROM signup_applications WHERE history_id = ? AND user_id = ?",
    )
    .bind(&request_id)
    .bind(&user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load submission contact"))?;
    let Some((sealed, requested_group_id)) = row else {
        return Err(ApiError::not_found());
    };
    if !Target::User.has_global_read(&admin)
        && !requested_group_id
            .as_deref()
            .is_some_and(|gid| admin.leads_group(gid))
    {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only reveal contacts for applications targeting groups they lead",
        ));
    }
    let revealed = contact::open(
        &state,
        &contact::application_aad(&request_id),
        sealed.as_deref(),
    )?
    .unwrap_or_default();
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.contact_view",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "source": "application", "requestId": request_id })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit contact view"))?;
    Ok(Json(super::admin::reveal_response(&revealed)))
}

async fn user_history_detail(
    state: &AppState,
    target_id: String,
) -> Result<ApprovalHistoryDetailResponse, ApiError> {
    let target = sqlx::query_as::<_, (String, Option<String>, String, Option<String>, i64)>(
        r#"SELECT u.login_id, u.name, u.status, u.department, u.version
           FROM users u
           WHERE u.id = ?"#,
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load history target"))?;
    let Some((login_id, name, status, department, version)) = target else {
        return Err(ApiError::not_found());
    };
    let deleted = status == "DELETED";
    let mut entries = load_entries(state, Target::User, &target_id).await?;
    attach_applications(state, &target_id, &mut entries).await?;
    let device_events = load_device_events(state, &target_id).await?;
    if !device_events.is_empty() {
        entries.extend(device_events);
        // A stable sort on the time alone: steps of the same second keep the order they were
        // written in (the audit rows come in write order), where an ID would shuffle them.
        entries.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    }
    let profile_changes = load_profile_changes(state, &target_id).await?;

    Ok(ApprovalHistoryDetailResponse {
        target_type: ApiApprovalTargetType::User,
        target_id,
        target_deleted: deleted,
        name: name.filter(|_| !deleted),
        version,
        user: Some(ApprovalUserTargetDto {
            login_id: (!deleted).then_some(login_id),
            department: department.filter(|_| !deleted),
            status: UserStatus::from_db_str(&status)
                .unwrap_or(UserStatus::Deleted)
                .into(),
        }),
        skill: None,
        group: None,
        entries,
        profile_changes,
    })
}

/// The registered device's own steps, from the audit log (ADR-0050): registered, released by the
/// account holder, removed directly by an administrator. A reset that went through a request is
/// already a step of its own (`DEVICE_RESET_APPROVED`), so the audit row of that decision (`via:
/// request`) is not repeated. The entries hold no device name or ID. `audit_logs` is never
/// deleted, so these stay when the account's decision history is deleted by hand.
async fn load_device_events(
    state: &AppState,
    user_id: &str,
) -> Result<Vec<ApprovalHistoryEntryDto>, ApiError> {
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT l.id, l.action, l.created_at, l.actor_id, l.metadata_json,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END
           FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE l.target_type = 'user' AND l.target_id = ?
             AND l.action IN ('two_factor.device_registered', 'two_factor.device_released',
                              'two_factor.device_reset', 'two_factor.device_reset_withdrawn')
             AND l.result = 'SUCCESS'
           ORDER BY l.created_at ASC, l.rowid ASC"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load device events"))?;
    let mut out = Vec::new();
    for (id, action, created_at, actor_id, metadata, actor_login_id, actor_name) in rows {
        let meta = metadata
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok());
        let via = meta
            .as_ref()
            .and_then(|v| v.get("via"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let (parsed_action, reason) = match action.as_str() {
            "two_factor.device_registered" => (ApiApprovalAction::DeviceRegistered, None),
            "two_factor.device_released" => (ApiApprovalAction::DeviceReleased, None),
            "two_factor.device_reset_withdrawn" => (ApiApprovalAction::DeviceResetWithdrawn, None),
            "two_factor.device_reset" if via.as_deref() == Some("direct") => (
                ApiApprovalAction::DeviceResetDirect,
                meta.as_ref()
                    .and_then(|v| v.get("reason"))
                    .and_then(|r| r.as_str())
                    .map(str::to_owned),
            ),
            _ => continue,
        };
        out.push(ApprovalHistoryEntryDto {
            id,
            action: parsed_action,
            version_id: None,
            actor_id,
            actor_login_id,
            actor_name,
            reason,
            group_name: None,
            created_at,
            application: None,
        });
    }
    Ok(out)
}

/// Changes to an account's own details, from the audit log (ADR-0034): the account holder's
/// (`admin.account.update`) and an administrator's (`user.update`). Only the names of what changed
/// are read from the entry's metadata; it holds no values. `audit_logs` is never deleted, so these
/// stay when the account's decision history is deleted by hand.
async fn load_profile_changes(
    state: &AppState,
    user_id: &str,
) -> Result<Vec<ApprovalProfileChangeDto>, ApiError> {
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT l.id, l.created_at, l.actor_id, l.metadata_json,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END
           FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE l.target_type = 'user' AND l.target_id = ?
             AND l.action IN ('admin.account.update', 'user.update')
             AND l.result = 'SUCCESS'
           ORDER BY l.created_at ASC, l.rowid ASC"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load profile changes"))?;
    Ok(rows
        .into_iter()
        .filter_map(
            |(id, created_at, actor_id, metadata, actor_login_id, actor_name)| {
                let metadata: serde_json::Value =
                    serde_json::from_str(metadata.as_deref()?).ok()?;
                let fields: Vec<ApiProfileField> = [
                    ("nameChanged", ApiProfileField::Name),
                    ("emailChanged", ApiProfileField::Email),
                    ("phoneChanged", ApiProfileField::Phone),
                    ("departmentChanged", ApiProfileField::Department),
                ]
                .into_iter()
                .filter(|(flag, _)| metadata.get(*flag) == Some(&serde_json::Value::Bool(true)))
                .map(|(_, field)| field)
                .collect();
                (!fields.is_empty()).then_some(ApprovalProfileChangeDto {
                    id,
                    created_at,
                    fields,
                    actor_id,
                    actor_login_id,
                    actor_name,
                })
            },
        )
        .collect())
}

/// Puts each submission on its request step and on the decision that followed it (ADR-0016).
/// A decision with no recorded submission before it gets none rather than a later one.
async fn attach_applications(
    state: &AppState,
    user_id: &str,
    entries: &mut [ApprovalHistoryEntryDto],
) -> Result<(), ApiError> {
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            String,
        ),
    >(
        r#"SELECT history_id, name, department, contact_sealed, requested_group_name, purpose, created_at
           FROM signup_applications
           WHERE user_id = ?"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load signup applications"))?;
    let mut submitted: std::collections::HashMap<String, SignupApplicationDto> = rows
        .into_iter()
        .map(
            |(
                request_id,
                name,
                department,
                sealed,
                requested_group_name,
                purpose,
                submitted_at,
            )| {
                // Hidden here; the full values need the audited reveal (ADR-0026).
                let (email_masked, phone_masked) = contact::open_masked(
                    state,
                    &contact::application_aad(&request_id),
                    sealed.as_deref(),
                )?;
                Ok((
                    request_id.clone(),
                    SignupApplicationDto {
                        request_id,
                        name,
                        department,
                        email_masked,
                        phone_masked,
                        requested_group_name,
                        purpose,
                        submitted_at,
                    },
                ))
            },
        )
        .collect::<Result<_, ApiError>>()?;

    let mut latest: Option<SignupApplicationDto> = None;
    for entry in entries.iter_mut() {
        match entry.action {
            ApiApprovalAction::Requested | ApiApprovalAction::Resubmitted => {
                latest = submitted.remove(&entry.id);
                entry.application = latest.clone();
            }
            ApiApprovalAction::Approved | ApiApprovalAction::Rejected => {
                // A decision closes its request; a later decision is about a new one.
                entry.application = latest.take();
            }
            _ => {}
        }
    }
    Ok(())
}

async fn skill_history_detail(
    state: &AppState,
    target_id: String,
) -> Result<ApprovalHistoryDetailResponse, ApiError> {
    let target = sqlx::query_as::<_, (String, i64, bool, String, String, Option<String>, bool)>(
        r#"SELECT s.name, s.version, s.deleted_at IS NOT NULL, u.login_id, u.status, u.department,
                      s.status = 'DISABLED'
               FROM skills s
               JOIN users u ON u.id = s.owner_id
               WHERE s.id = ?"#,
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load skill history target"))?;
    let Some((name, version, deleted, owner_login_id, owner_status, department, disabled)) = target
    else {
        return Err(ApiError::not_found());
    };
    let owner_deleted = owner_status == "DELETED";
    let versions = sqlx::query_as::<_, (String, String)>(
        "SELECT id, status FROM skill_versions WHERE skill_id = ? ORDER BY created_at DESC, rowid DESC",
    )
    .bind(&target_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load skill history versions"))?
    .into_iter()
    .map(|(version_id, status)| {
        Ok(ApprovalSkillVersionDto {
            version_id,
            status: ApiSkillVersionStatus::from_db_str(&status)
                .ok_or_else(|| ApiError::internal("unknown skill version status"))?,
        })
    })
    .collect::<Result<Vec<_>, ApiError>>()?;
    let entries = load_entries(state, Target::Skill, &target_id).await?;

    Ok(ApprovalHistoryDetailResponse {
        target_type: ApiApprovalTargetType::Skill,
        target_id,
        target_deleted: deleted,
        name: Some(name),
        version,
        user: None,
        skill: Some(ApprovalSkillTargetDto {
            status: if deleted {
                ApiSkillStatus::Deleted
            } else if disabled {
                ApiSkillStatus::Disabled
            } else {
                ApiSkillStatus::Active
            },
            owner_login_id: (!owner_deleted).then_some(owner_login_id),
            department: department.filter(|_| !owner_deleted),
            versions,
        }),
        group: None,
        entries,
        profile_changes: Vec::new(),
    })
}

async fn require_leader_group_history_scope(
    state: &AppState,
    admin: &AdminAuth,
    target_id: &str,
) -> Result<(), ApiError> {
    if admin.leader_group_ids.contains(target_id) {
        return Ok(());
    }
    let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
    ids.sort();
    let ids_json = serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode groups"))?;
    let (allowed,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(
             SELECT 1 FROM group_requests
             WHERE id = ?1 AND group_id IN (SELECT value FROM json_each(?2))
           )"#,
    )
    .bind(target_id)
    .bind(&ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check leader group history scope"))?;
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only view history of groups they lead",
        ));
    }
    Ok(())
}

async fn group_history_detail(
    state: &AppState,
    target_id: String,
) -> Result<ApprovalHistoryDetailResponse, ApiError> {
    let group_row = sqlx::query_as::<_, (String, i64, bool, Option<String>)>(
        r#"SELECT g.name, g.version, g.deleted_at IS NOT NULL,
                  CASE WHEN l.status = 'DELETED' THEN NULL ELSE l.login_id END
           FROM groups g
           LEFT JOIN users l ON l.id = g.leader_id
           WHERE g.id = ?"#,
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load group history target"))?;

    let mut is_group_target = false;
    let (name, version, deleted, leader_login_id) = match group_row {
        Some((name, version, deleted, leader_login_id)) => {
            is_group_target = true;
            (name, version, deleted, leader_login_id)
        }
        None => {
            let req_row: Option<(String, i64)> = sqlx::query_as(
                "SELECT COALESCE(requested_name, ''), version FROM group_requests WHERE id = ?",
            )
            .bind(&target_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("load group request history target"))?;
            let Some((name, version)) = req_row else {
                return Err(ApiError::not_found());
            };
            (name, version, false, None)
        }
    };

    let mut entries = load_entries(state, Target::Group, &target_id).await?;
    let profile_changes = if is_group_target {
        let direct = load_group_direct_lifecycle(state, &target_id, &entries).await?;
        if !direct.is_empty() {
            entries.extend(direct);
            entries.sort_by(|a, b| {
                a.created_at
                    .cmp(&b.created_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        load_group_changes(state, &target_id).await?
    } else {
        Vec::new()
    };
    Ok(ApprovalHistoryDetailResponse {
        target_type: ApiApprovalTargetType::Group,
        target_id,
        target_deleted: deleted,
        name: Some(name),
        version,
        user: None,
        skill: None,
        group: Some(ApprovalGroupTargetDto {
            deleted,
            leader_login_id,
        }),
        entries,
        profile_changes,
    })
}

/// Loads direct creation (`group.create`) or direct deletion (`group.delete`, when not already
/// covered by an approved `DELETE` request) from `audit_logs` so directly managed groups also show
/// a complete lifecycle flow alongside request-based approvals.
async fn load_group_direct_lifecycle(
    state: &AppState,
    group_id: &str,
    existing: &[ApprovalHistoryEntryDto],
) -> Result<Vec<ApprovalHistoryEntryDto>, ApiError> {
    let has_deleted_entry = existing
        .iter()
        .any(|e| e.action == ApiApprovalAction::Deleted);
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        r#"SELECT l.id, l.action, l.actor_id, l.metadata_json,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END,
                  l.created_at
           FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE l.target_type = 'group' AND l.target_id = ?
             AND l.action IN ('group.create', 'group.delete', 'group.disable', 'group.enable')
             AND l.result = 'SUCCESS'
           ORDER BY l.created_at ASC, l.rowid ASC"#,
    )
    .bind(group_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load group direct lifecycle"))?;

    let mut out = Vec::new();
    for (id, action, actor_id, metadata_json, actor_login_id, actor_name, created_at) in rows {
        let parsed_action = match action.as_str() {
            "group.create" => ApiApprovalAction::Created,
            "group.disable" => ApiApprovalAction::Disabled,
            "group.enable" => ApiApprovalAction::Enabled,
            "group.delete" if !has_deleted_entry => ApiApprovalAction::Deleted,
            _ => continue,
        };
        let reason = metadata_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
            .and_then(|v| v.get("reason").and_then(|r| r.as_str()).map(str::to_owned));
        out.push(ApprovalHistoryEntryDto {
            id,
            action: parsed_action,
            version_id: None,
            actor_id,
            actor_login_id,
            actor_name,
            reason,
            group_name: None,
            created_at,
            application: None,
        });
    }
    Ok(out)
}

/// Loads group detail & leader updates (`group.update`, `group.leader_update`) from `audit_logs`,
/// mirroring how `load_profile_changes` records user detail edits for `DecisionTimeline`.
async fn load_group_changes(
    state: &AppState,
    group_id: &str,
) -> Result<Vec<ApprovalProfileChangeDto>, ApiError> {
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT l.id, l.action, l.created_at, l.actor_id, l.metadata_json,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.login_id END,
                  CASE WHEN a.status = 'DELETED' THEN NULL ELSE a.name END
           FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE l.target_type = 'group' AND l.target_id = ?
             AND l.action IN ('group.update', 'group.leader_update')
             AND l.result = 'SUCCESS'
           ORDER BY l.created_at ASC, l.rowid ASC"#,
    )
    .bind(group_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("load group changes"))?;

    Ok(rows
        .into_iter()
        .filter_map(
            |(id, action, created_at, actor_id, metadata, actor_login_id, actor_name)| {
                let fields: Vec<ApiProfileField> = if action == "group.leader_update" {
                    vec![ApiProfileField::GroupLeader]
                } else {
                    let meta = metadata
                        .as_deref()
                        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok());
                    let has_flags = meta.as_ref().is_some_and(|v| {
                        v.get("nameChanged").is_some() || v.get("descriptionChanged").is_some()
                    });
                    if let Some(ref v) = meta.filter(|_| has_flags) {
                        [
                            ("nameChanged", ApiProfileField::GroupName),
                            ("descriptionChanged", ApiProfileField::GroupDescription),
                        ]
                        .into_iter()
                        .filter(|(flag, _)| v.get(*flag) == Some(&serde_json::Value::Bool(true)))
                        .map(|(_, field)| field)
                        .collect()
                    } else {
                        vec![
                            ApiProfileField::GroupName,
                            ApiProfileField::GroupDescription,
                        ]
                    }
                };
                (!fields.is_empty()).then_some(ApprovalProfileChangeDto {
                    id,
                    created_at,
                    fields,
                    actor_id,
                    actor_login_id,
                    actor_name,
                })
            },
        )
        .collect())
}

fn pending_review_exists() -> ApiError {
    ApiError::conflict(
        "pending_review_exists",
        "Decide the pending request before deleting its history",
    )
}

/// Deletes one target's whole decision history. A rejected signup, and a skill that never had an
/// approved version, are removed together with their data; rejected and withdrawn versions of
/// other skills are removed too. Irreversible; `audit_logs` is kept.
#[utoipa::path(
    delete,
    path = "/admin/api/approvals/history/{target_type}/{target_id}",
    tag = "admin-approvals",
    params(
        ("target_type" = ApiApprovalTargetType, Path, description = "Target type"),
        ("target_id" = String, Path, description = "Target ID")
    ),
    request_body = ApprovalHistoryDeleteRequest,
    responses(
        (status = 204, description = "History deleted"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth; not one's own account", body = ErrorBody),
        (status = 404, description = "Unknown target, or no history left", body = ErrorBody),
        (status = 409, description = "Pending request or version conflict", body = ErrorBody)
    )
)]
pub async fn admin_approvals_history_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((target_type, target_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<ApprovalHistoryDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    let target = Target::parse(&target_type).ok_or_else(ApiError::not_found)?;
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin history delete tx"))?;
    let (metadata, blobs) = match target {
        Target::User => (
            delete_user_history_tx(&mut tx, &admin, &target_id, req.version).await?,
            Vec::new(),
        ),
        Target::Skill => delete_skill_history_tx(&mut tx, &target_id, req.version).await?,
        Target::Group => (
            delete_group_history_tx(&mut tx, &target_id).await?,
            Vec::new(),
        ),
    };
    let mut metadata = metadata;
    metadata["reason"] = Value::String(reason);
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "approval_history.delete",
        &target_type,
        Some(&target_id),
        None,
        "SUCCESS",
        Some(&metadata),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit history delete"))?;
    remove_blobs(&state, blobs).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_user_history_tx(
    tx: &mut Transaction<'_, Sqlite>,
    admin: &AdminAuth,
    target_id: &str,
    expected_version: i64,
) -> Result<Value, ApiError> {
    // Writing first takes the write lock, so the checks below hold until commit.
    let locked = sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(target_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("lock history target"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    if target_id == admin.user_id {
        return Err(DomainError::SelfActionForbidden.into());
    }
    let (status, version, approved_at): (String, i64, Option<String>) =
        sqlx::query_as("SELECT status, version, approved_at FROM users WHERE id = ?")
            .bind(target_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("read history target"))?;
    let (pending_deletion,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM user_deletion_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check pending user deletion request"))?;
    let (pending_reactivation,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM user_reactivation_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check pending reactivation request"))?;
    let (pending_device_reset,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM device_reset_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check pending device reset request"))?;
    let (pending_recovery,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM recovery_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check pending recovery request"))?;
    if status == "PENDING"
        || pending_deletion
        || pending_reactivation
        || pending_device_reset
        || pending_recovery
    {
        return Err(pending_review_exists());
    }
    if version != expected_version {
        return Err(DomainError::VersionConflict.into());
    }
    // A request yields one step, and one more once rejected or withdrawn.
    let (entries,): (i64,) = sqlx::query_as(
        r#"SELECT (SELECT COUNT(*) FROM user_status_history WHERE user_id = ?1)
                + (SELECT COUNT(*) FROM user_skill_access_history WHERE user_id = ?1)
                + (SELECT COUNT(*) + COALESCE(SUM(status IN ('REJECTED', 'WITHDRAWN')), 0)
                   FROM user_deletion_requests WHERE user_id = ?1)
                + (SELECT COUNT(*) + COALESCE(SUM(status = 'REJECTED'), 0)
                   FROM user_reactivation_requests WHERE user_id = ?1)
                + (SELECT COUNT(*) + COALESCE(SUM(status IN ('APPROVED', 'REJECTED')), 0)
                   FROM device_reset_requests WHERE user_id = ?1)"#,
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("count history entries"))?;

    // A rejected signup that was never approved is nothing but its application, so it goes too.
    let scope = if status == "REJECTED" && approved_at.is_none() {
        purge_signup_tx(tx, target_id).await?;
        "signup"
    } else {
        if entries == 0 {
            return Err(ApiError::not_found());
        }
        for sql in [
            "DELETE FROM signup_applications WHERE user_id = ?",
            "DELETE FROM user_status_history WHERE user_id = ?",
            "DELETE FROM user_skill_access_history WHERE user_id = ?",
            "DELETE FROM user_deletion_requests WHERE user_id = ?",
            "DELETE FROM user_reactivation_requests WHERE user_id = ?",
            "DELETE FROM device_reset_requests WHERE user_id = ?",
            "DELETE FROM recovery_requests WHERE user_id = ?",
        ] {
            sqlx::query(sql)
                .bind(target_id)
                .execute(&mut **tx)
                .await
                .map_err(|_| ApiError::internal("delete status history"))?;
        }
        "history"
    };
    Ok(json!({ "scope": scope, "status": status, "entries": entries }))
}

/// Returns the audit metadata and the ciphertext to remove once the deletion commits. Own skills
/// are not excluded: the self-action ban covers accounts only (ADR-0007).
async fn delete_skill_history_tx(
    tx: &mut Transaction<'_, Sqlite>,
    skill_id: &str,
    expected_version: i64,
) -> Result<(Value, Vec<String>), ApiError> {
    let locked = sqlx::query("UPDATE skills SET version = version WHERE id = ?")
        .bind(skill_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("lock skill history target"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    if has_pending_version(&mut **tx, skill_id).await?
        || has_pending_deletion_request(&mut **tx, skill_id).await?
    {
        return Err(pending_review_exists());
    }
    let (version,): (i64,) = sqlx::query_as("SELECT version FROM skills WHERE id = ?")
        .bind(skill_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("read skill history target"))?;
    if version != expected_version {
        return Err(DomainError::VersionConflict.into());
    }
    let (entries,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM skill_review_history WHERE skill_id = ?")
            .bind(skill_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("count skill history entries"))?;

    // A skill that was never approved is nothing but its requests, so it goes as a whole.
    if !has_approved_version(&mut **tx, skill_id).await? {
        let blobs = purge_skill_tx(tx, skill_id).await?;
        return Ok((json!({ "scope": "skill", "entries": entries }), blobs));
    }
    if entries == 0 {
        return Err(ApiError::not_found());
    }
    let closed = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM skill_versions WHERE skill_id = ? AND status IN ('REJECTED', 'WITHDRAWN')",
    )
    .bind(skill_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("list closed versions"))?;
    let mut blobs = Vec::new();
    for (version_id,) in &closed {
        blobs.extend(purge_skill_version_tx(tx, version_id).await?);
    }
    sqlx::query("DELETE FROM skill_review_history WHERE skill_id = ?")
        .bind(skill_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete skill history"))?;
    // Rejected and withdrawn deletion requests go with the history that recorded them.
    sqlx::query(
        "DELETE FROM skill_deletion_requests WHERE skill_id = ? AND status IN ('REJECTED', 'WITHDRAWN')",
    )
    .bind(skill_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("delete closed deletion requests"))?;
    sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
        .bind(skill_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("bump skill version"))?;
    Ok((
        json!({ "scope": "history", "entries": entries, "removedVersions": closed.len() }),
        blobs,
    ))
}

async fn delete_group_history_tx(
    tx: &mut Transaction<'_, Sqlite>,
    target_id: &str,
) -> Result<Value, ApiError> {
    let (pending,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM group_requests WHERE (group_id = ?1 OR id = ?1) AND status = 'PENDING')",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check pending group request"))?;
    if pending {
        return Err(pending_review_exists());
    }
    let deleted = sqlx::query(
        "DELETE FROM group_requests WHERE (group_id = ?1 OR id = ?1) AND status <> 'PENDING'",
    )
    .bind(target_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("delete group request history"))?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    Ok(json!({ "scope": "group_history", "entries": deleted.rows_affected() }))
}

#[derive(Debug, Deserialize)]
pub struct SkillQueueQuery {
    pub q: Option<String>,
    /// `new_skill` or `new_version`.
    pub kind: Option<String>,
    /// Earliest and latest request time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

/// The skill queue's filters; the list and its total share them. A request is a new version
/// when the skill already has an approved one.
const QUEUE_FILTERS: &str = r#"v.status = 'PENDING' AND s.deleted_at IS NULL
             AND (?1 IS NULL OR LOWER(s.name) LIKE ?1 OR LOWER(u.login_id) LIKE ?1)
             AND (?2 IS NULL OR (?2 = 'new_version') = EXISTS(
                  SELECT 1 FROM skill_versions a
                  WHERE a.skill_id = s.id AND a.status IN ('ACTIVE', 'BLOCKED')))
             AND (?3 IS NULL OR v.created_at >= ?3)
             AND (?4 IS NULL OR v.created_at <= ?4)"#;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalHistoryQuery {
    pub target_type: Option<String>,
    pub action: Option<String>,
    pub q: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}
