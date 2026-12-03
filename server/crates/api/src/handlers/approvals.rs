//! Approval inbox: pending counts and the decision history (`docs/user-approval.md` §9).

use std::sync::Arc;

use adehone_domain::{AdminRole, UserStatus};
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use sqlx::FromRow;

use crate::auth_extractors::{AdminAuth, PassiveAdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::pagination::{decode_cursor, encode_cursor, PAGE_SIZE};
use crate::state::AppState;

/// Roles that may decide user signups, and therefore see the user queue.
const USER_QUEUE_ROLES: [AdminRole; 2] = [AdminRole::SystemAdmin, AdminRole::UserAdmin];
/// Roles that may read user decision history. Auditors read but never decide.
const USER_HISTORY_ROLES: [AdminRole; 3] = [
    AdminRole::SystemAdmin,
    AdminRole::UserAdmin,
    AdminRole::Auditor,
];

/// `user_status_history` records transitions; the decision is derived from them in one place so
/// that filtering and display cannot disagree.
const HISTORY_SOURCE: &str = r#"
    SELECT h.id, h.user_id AS target_id, h.reason, h.actor_id, h.created_at,
           CASE
             WHEN h.to_status = 'REJECTED' THEN 'REJECTED'
             WHEN h.to_status = 'REVOKED' THEN 'REVOKED'
             WHEN h.to_status = 'DELETED' THEN 'DELETED'
             WHEN h.to_status = 'ACTIVE' AND h.from_status = 'REVOKED' THEN 'REINSTATED'
             WHEN h.to_status = 'ACTIVE' THEN 'APPROVED'
             WHEN h.from_status = 'REJECTED' THEN 'RESUBMITTED'
             ELSE 'REQUESTED'
           END AS action,
           u.status AS target_status, u.login_id AS target_login_id, u.name AS target_name,
           a.status AS actor_status, a.login_id AS actor_login_id
    FROM user_status_history h
    JOIN users u ON u.id = h.user_id
    LEFT JOIN users a ON a.id = h.actor_id
"#;

#[derive(Debug, FromRow)]
struct HistoryRow {
    id: String,
    target_id: String,
    reason: Option<String>,
    actor_id: Option<String>,
    created_at: String,
    action: String,
    target_status: String,
    target_login_id: String,
    target_name: Option<String>,
    actor_status: Option<String>,
    actor_login_id: Option<String>,
}

impl HistoryRow {
    /// A deleted account keeps only a tombstone login ID, which is not shown as an identity.
    fn actor_login(&self) -> Option<String> {
        match self.actor_status.as_deref() {
            Some("DELETED") | None => None,
            Some(_) => self.actor_login_id.clone(),
        }
    }
}

fn parse_action(raw: &str) -> Option<ApiApprovalAction> {
    Some(match raw {
        "REQUESTED" => ApiApprovalAction::Requested,
        "RESUBMITTED" => ApiApprovalAction::Resubmitted,
        "APPROVED" => ApiApprovalAction::Approved,
        "REJECTED" => ApiApprovalAction::Rejected,
        "REVOKED" => ApiApprovalAction::Revoked,
        "REINSTATED" => ApiApprovalAction::Reinstated,
        "DELETED" => ApiApprovalAction::Deleted,
        _ => return None,
    })
}

fn row_action(row: &HistoryRow) -> Result<ApiApprovalAction, ApiError> {
    parse_action(&row.action).ok_or_else(|| ApiError::internal("unknown history action"))
}

fn invalid(message: &str) -> ApiError {
    ApiError::bad_request("validation_error", message)
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// History timestamps are compared as text, so filters must use the stored format exactly.
fn parse_timestamp(value: Option<&str>) -> Result<Option<&str>, ApiError> {
    const SHAPE: &[u8] = b"0000-00-00T00:00:00Z";
    let Some(raw) = non_empty(value) else {
        return Ok(None);
    };
    let matches_shape = raw.len() == SHAPE.len()
        && raw.bytes().zip(SHAPE).all(|(c, &s)| match s {
            b'0' => c.is_ascii_digit(),
            literal => c == literal,
        });
    if matches_shape {
        Ok(Some(raw))
    } else {
        Err(invalid("Timestamps must look like 2026-12-01T00:00:00Z"))
    }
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
    if admin.has_any_role(&USER_QUEUE_ROLES) {
        let (pending,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM users WHERE status = 'PENDING'")
                .fetch_one(&state.db)
                .await
                .map_err(|_| ApiError::internal("count pending users"))?;
        summary.pending_users = Some(pending.max(0) as u64);
    }
    Ok(Json(summary))
}

/// Lists administrator decisions, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/history",
    tag = "admin-approvals",
    params(
        ("targetType" = Option<ApiApprovalTargetType>, Query, description = "Limit to one target type"),
        ("action" = Option<ApiApprovalAction>, Query, description = "Limit to one decision; REQUESTED and RESUBMITTED are rejected"),
        ("q" = Option<String>, Query, description = "Target login ID or name contains this text"),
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
    admin.require_role(&USER_HISTORY_ROLES)?;
    if !matches!(non_empty(query.target_type.as_deref()), None | Some("user")) {
        return Err(invalid("Unknown targetType"));
    }
    let action = non_empty(query.action.as_deref());
    if let Some(raw) = action {
        match parse_action(raw) {
            Some(ApiApprovalAction::Requested | ApiApprovalAction::Resubmitted) | None => {
                return Err(invalid("action must name an administrator decision"))
            }
            Some(_) => {}
        }
    }
    let q_like = non_empty(query.q.as_deref()).map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let from = parse_timestamp(query.from.as_deref())?;
    let to = parse_timestamp(query.to.as_deref())?;
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    let sql = format!(
        r#"SELECT * FROM ({HISTORY_SOURCE}) AS d
           WHERE d.action NOT IN ('REQUESTED', 'RESUBMITTED')
             AND (?1 IS NULL OR d.action = ?1)
             AND (?2 IS NULL OR LOWER(d.target_login_id) LIKE ?2
                  OR LOWER(COALESCE(d.target_name, '')) LIKE ?2)
             AND (?3 IS NULL OR d.created_at >= ?3)
             AND (?4 IS NULL OR d.created_at <= ?4)
             AND (?5 IS NULL OR d.created_at < ?5 OR (d.created_at = ?5 AND d.id < ?6))
           ORDER BY d.created_at DESC, d.id DESC
           LIMIT ?7"#
    );
    let mut rows = sqlx::query_as::<_, HistoryRow>(&sql)
        .bind(action)
        .bind(&q_like)
        .bind(from)
        .bind(to)
        .bind(&cursor_created_at)
        .bind(&cursor_id)
        .bind(PAGE_SIZE as i64 + 1)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("list decision history"))?;

    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|r| encode_cursor(&r.created_at, &r.id));

    let items = rows
        .into_iter()
        .map(|row| {
            let deleted = row.target_status == "DELETED";
            Ok(ApprovalHistoryItemDto {
                action: row_action(&row)?,
                actor_login_id: row.actor_login(),
                id: row.id,
                target_type: ApiApprovalTargetType::User,
                target_id: row.target_id,
                target_deleted: deleted,
                target_login_id: (!deleted).then_some(row.target_login_id),
                target_name: row.target_name.filter(|_| !deleted),
                actor_id: row.actor_id,
                reason: row.reason,
                created_at: row.created_at,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;

    Ok(Json(ApprovalHistoryListResponse { items, next_cursor }))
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
    if target_type != "user" {
        return Err(ApiError::not_found());
    }
    admin.require_role(&USER_HISTORY_ROLES)?;

    let target = sqlx::query_as::<_, (String, Option<String>, String, Option<String>)>(
        r#"SELECT u.login_id, u.name, u.status, d.name
           FROM users u
           LEFT JOIN departments d ON d.id = u.department_id
           WHERE u.id = ?"#,
    )
    .bind(&target_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load history target"))?;
    let Some((login_id, name, status, department_name)) = target else {
        return Err(ApiError::not_found());
    };
    let deleted = status == "DELETED";

    // Steps recorded within one second keep their insertion order.
    let sql = format!(
        r#"SELECT d.* FROM ({HISTORY_SOURCE}) AS d
           JOIN user_status_history o ON o.id = d.id
           WHERE d.target_id = ?
           ORDER BY d.created_at ASC, o.rowid ASC"#
    );
    let entries = sqlx::query_as::<_, HistoryRow>(&sql)
        .bind(&target_id)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("load target history"))?
        .into_iter()
        .map(|row| {
            Ok(ApprovalHistoryEntryDto {
                action: row_action(&row)?,
                actor_login_id: row.actor_login(),
                id: row.id,
                actor_id: row.actor_id,
                reason: row.reason,
                created_at: row.created_at,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;

    Ok(Json(ApprovalHistoryDetailResponse {
        target_type: ApiApprovalTargetType::User,
        target_id,
        target_deleted: deleted,
        login_id: (!deleted).then_some(login_id),
        name: name.filter(|_| !deleted),
        department_name: department_name.filter(|_| !deleted),
        user_status: UserStatus::from_db_str(&status)
            .unwrap_or(UserStatus::Deleted)
            .into(),
        entries,
    }))
}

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
