//! Account deletion requests, administrator side (`docs/user-approval.md` 9; ADR-0027).
//!
//! Only a system administrator lists and decides them, as only a system administrator deletes
//! accounts. Deputy approvers (ADR-0009) and user administrators are refused: these handlers
//! check the role, not `require_decider`. Nobody decides a request for their own account.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use sqlx::{FromRow, Sqlite, Transaction};
use synapse_lab_domain::{
    format_unix_utc, validate_mandatory_reason, AdminRole, DomainError, UserStatus,
};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::admin::{delete_user_tx, remove_disposed_blobs, UserDeletion};
use crate::handlers::notifications::notify_tx;
use crate::handlers::user_deletion::closed_request;
use crate::pagination::{merge_pages, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::state::AppState;

fn require_system_admin(admin: &AdminAuth) -> Result<(), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])
}

#[derive(Debug, Deserialize)]
pub struct UserDeletionQueueQuery {
    pub q: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Debug, FromRow)]
struct QueueRow {
    id: String,
    version: i64,
    user_id: String,
    login_id: String,
    name: Option<String>,
    department: Option<String>,
    user_status: String,
    reason: String,
    owned_skill_count: i64,
    owned_artifact_count: i64,
    created_at: String,
}

const QUEUE_FILTERS: &str = r#"r.status = 'PENDING' AND u.status <> 'DELETED'
    AND (?1 IS NULL OR LOWER(u.login_id) LIKE ?1 OR LOWER(COALESCE(u.name, '')) LIKE ?1)
    AND (?2 IS NULL OR r.created_at >= ?2)
    AND (?3 IS NULL OR r.created_at <= ?3)"#;

/// Lists account deletion requests waiting for a decision, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/approvals/user-deletions",
    tag = "admin-approvals",
    params(
        ("q" = Option<String>, Query, description = "Login ID or name contains this text, ignoring case"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending account deletion requests", body = AdminUserDeletionRequestListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin; deputies and user administrators are refused", body = ErrorBody)
    )
)]
pub async fn admin_user_deletions_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<UserDeletionQueueQuery>,
) -> Result<Json<AdminUserDeletionRequestListResponse>, ApiError> {
    require_system_admin(&admin)?;
    let search = QueueSearch::parse(
        query.q.as_deref(),
        query.from.as_deref(),
        query.to.as_deref(),
        query.cursor.as_deref(),
    )?;
    let page = pending_user_deletions(&state, &search).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminUserDeletionRequestListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Whether the caller may list and decide account deletion requests: system administrators only.
pub(crate) fn decides_user_deletions(admin: &AdminAuth) -> bool {
    require_system_admin(admin).is_ok()
}

/// Account deletion requests waiting for a decision past the search's cursor, newest first, for
/// the deletion queue and the merged user queue. The caller checks the role.
pub(crate) async fn pending_user_deletions(
    state: &AppState,
    search: &QueueSearch<'_>,
) -> Result<KeyedPage<AdminUserDeletionRequestDto>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let rows = sqlx::query_as::<_, QueueRow>(&format!(
        r#"SELECT r.id, r.version, r.user_id, u.login_id, u.name, u.department,
                  u.status AS user_status, r.reason,
                  (SELECT COUNT(*) FROM skills s
                   WHERE s.owner_id = u.id AND s.deleted_at IS NULL) AS owned_skill_count,
                  (SELECT COUNT(*) FROM artifacts a
                   WHERE a.owner_id = u.id AND a.deleted_at IS NULL) AS owned_artifact_count,
                  r.created_at
           FROM user_deletion_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {QUEUE_FILTERS}
             AND (?4 IS NULL OR r.created_at < ?4 OR (r.created_at = ?4 AND r.id < ?5))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?6"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list user deletion requests"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*)
           FROM user_deletion_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {QUEUE_FILTERS}"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count user deletion requests"))?;

    let mut keyed = Vec::with_capacity(rows.len());
    for row in rows {
        let roles =
            sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
                .bind(&row.user_id)
                .fetch_all(&state.db)
                .await
                .map_err(|_| ApiError::internal("list requester roles"))?
                .into_iter()
                .filter_map(|(r,)| AdminRole::from_db_str(&r).map(ApiAdminRole::from))
                .collect();
        keyed.push(Keyed {
            created_at: row.created_at.clone(),
            id: row.id.clone(),
            item: AdminUserDeletionRequestDto {
                id: row.id,
                version: row.version,
                user_id: row.user_id,
                login_id: row.login_id,
                name: row.name.unwrap_or_default(),
                department: row.department,
                user_status: UserStatus::from_db_str(&row.user_status)
                    .unwrap_or(UserStatus::Deleted)
                    .into(),
                roles,
                reason: row.reason,
                owned_skill_count: row.owned_skill_count.max(0) as u64,
                owned_artifact_count: row.owned_artifact_count.max(0) as u64,
                requested_at: row.created_at,
            },
        });
    }
    Ok(KeyedPage {
        rows: keyed,
        total: total.max(0) as u64,
    })
}

/// Locks the account, checks that the request is still pending at the version the administrator
/// saw, and closes it with the decision. Runs inside the caller's transaction.
async fn close_request_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    admin: &AdminAuth,
    (user_id, request_id): (&str, &str),
    version: i64,
    (status, decision_reason): (&str, Option<&str>),
) -> Result<(), ApiError> {
    // Writing first takes the write lock, so what is checked below cannot change before the
    // decision is stored.
    let locked =
        sqlx::query("UPDATE users SET version = version WHERE id = ? AND status <> 'DELETED'")
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lock user for deletion decision"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT status, version FROM user_deletion_requests WHERE id = ? AND user_id = ?",
    )
    .bind(request_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("lookup user deletion request"))?;
    match row {
        None => return Err(ApiError::not_found()),
        Some((current, _)) if current != "PENDING" => return Err(closed_request()),
        Some((_, current_version)) if current_version != version => {
            return Err(DomainError::VersionConflict.into())
        }
        Some(_) => {}
    }
    // Nobody decides about their own account (CLAUDE.md, admin roles).
    if user_id == admin.user_id {
        return Err(DomainError::SelfActionForbidden.into());
    }
    let now_iso = format_unix_utc(now_unix);
    sqlx::query(
        r#"UPDATE user_deletion_requests
           SET status = ?, decided_by = ?, decision_reason = ?, decided_at = ?, closed_at = ?,
               version = version + 1
           WHERE id = ?"#,
    )
    .bind(status)
    .bind(&admin.user_id)
    .bind(decision_reason)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(request_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("decide user deletion request"))?;
    Ok(())
}

/// Approves an account deletion request: the account is deleted exactly as by a direct deletion
/// (`DELETE /admin/api/users/{id}`), with the owned skills and artifacts transferred or disposed
/// of as chosen here. The request, the deletion, its `DELETED` step and the audit record
/// (`user.delete_approve`) are written in one transaction.
///
/// Needs a recent password re-authentication. `reason` is optional here.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/deletion-requests/{request_id}/approve",
    tag = "admin-users",
    params(
        ("id" = String, Path, description = "User ID"),
        ("request_id" = String, Path, description = "Deletion request ID")
    ),
    request_body = AdminUserDeletionApproveRequest,
    responses(
        (status = 204, description = "Request approved and account deleted"),
        (status = 400, description = "Reason longer than 500 characters, transfer target missing (`validation_error`) or not `ACTIVE` (`invalid_transfer_target`)", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (deputies are refused), CSRF failure, recent re-authentication missing (`reauth_required`), or one's own account (`self_action_forbidden`)", body = ErrorBody),
        (status = 404, description = "Account or request not found", body = ErrorBody),
        (status = 409, description = "Version conflict, the request is no longer pending (`deletion_request_closed`), or the last SystemAdmin is protected", body = ErrorBody)
    )
)]
pub async fn admin_user_deletion_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((user_id, request_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminUserDeletionApproveRequest>,
) -> Result<StatusCode, ApiError> {
    require_system_admin(&admin)?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = match req.reason.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(_) => Some(validate_mandatory_reason(req.reason.as_deref())?),
    };
    approve_one(
        &state,
        &admin,
        (&user_id, &request_id),
        req.version,
        UserDeletion {
            reason: reason.as_deref(),
            asset_disposition: req.asset_disposition,
            transfer_to_user_id: req.transfer_to_user_id.as_deref(),
        },
        false,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Approves several account deletion requests at once (ADR-0028): each exactly like a single
/// approval that disposes of the owned skills and artifacts, in its own transaction, with one
/// outcome per item. A transfer needs the single approval. The recent re-authentication is
/// checked once, for the whole request; one's own account is refused per item.
#[utoipa::path(
    post,
    path = "/admin/api/users/deletion-requests/bulk-approve",
    tag = "admin-users",
    request_body = AdminUserDeletionBulkApproveRequest,
    responses(
        (status = 200, description = "Per-request approval outcomes", body = AdminUserDeletionBulkApproveResponse),
        (status = 400, description = "More than 50 items", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (deputies are refused), CSRF failure, or recent re-authentication missing (`reauth_required`)", body = ErrorBody)
    )
)]
pub async fn admin_user_deletions_bulk_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminUserDeletionBulkApproveRequest>,
) -> Result<Json<AdminUserDeletionBulkApproveResponse>, ApiError> {
    require_system_admin(&admin)?;
    admin.require_recent_reauth(state.clock.now_unix())?;
    if req.items.len() > PAGE_SIZE {
        return Err(ApiError::bad_request(
            "validation_error",
            "At most 50 deletion requests can be approved at once",
        ));
    }
    let mut results = Vec::with_capacity(req.items.len());
    for item in req.items {
        let outcome = approve_one(
            &state,
            &admin,
            (&item.user_id, &item.request_id),
            item.version,
            UserDeletion {
                reason: None,
                asset_disposition: AssetDisposition::Dispose,
                transfer_to_user_id: None,
            },
            true,
        )
        .await;
        results.push(AdminUserDeletionBulkApproveResultItemDto {
            user_id: item.user_id,
            request_id: item.request_id,
            ok: outcome.is_ok(),
            error_code: outcome.err().map(|e| e.body.code),
        });
    }
    Ok(Json(AdminUserDeletionBulkApproveResponse { results }))
}

/// Approves one account deletion request and deletes the account, in one transaction with its
/// `DELETED` step and audit record (`user.delete_approve`, or `user.delete_bulk_approve` in a
/// bulk decision). The caller checks the role and the re-authentication.
async fn approve_one(
    state: &AppState,
    admin: &AdminAuth,
    (user_id, request_id): (&str, &str),
    version: i64,
    deletion: UserDeletion<'_>,
    bulk: bool,
) -> Result<(), ApiError> {
    let now_unix = state.clock.now_unix();
    let (reason, asset_disposition, transfer_to_user_id) = (
        deletion.reason.map(str::to_owned),
        deletion.asset_disposition,
        deletion.transfer_to_user_id.map(str::to_owned),
    );
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin user deletion approve tx"))?;
    close_request_tx(
        &mut tx,
        now_unix,
        admin,
        (user_id, request_id),
        version,
        ("APPROVED", reason.as_deref()),
    )
    .await?;
    let disposed_blobs =
        delete_user_tx(&mut tx, state, admin, now_unix, user_id, None, deletion).await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if bulk {
            "user.delete_bulk_approve"
        } else {
            "user.delete_approve"
        },
        "user",
        Some(user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "requestId": request_id,
            "reason": reason,
            "assetDisposition": asset_disposition,
            "transferToUserId": transfer_to_user_id,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit user deletion approve"))?;
    remove_disposed_blobs(state, disposed_blobs).await;
    Ok(())
}

/// Rejects an account deletion request with a reason the account holder can read; the account
/// stays. The request, the audit record (`user.delete_reject`) and the account holder's
/// `user.deletion_rejected` notification are written in one transaction.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/deletion-requests/{request_id}/reject",
    tag = "admin-users",
    params(
        ("id" = String, Path, description = "User ID"),
        ("request_id" = String, Path, description = "Deletion request ID")
    ),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 204, description = "Request rejected"),
        (status = 400, description = "Reason missing (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin (deputies are refused), CSRF failure, or one's own account (`self_action_forbidden`)", body = ErrorBody),
        (status = 404, description = "Account or request not found", body = ErrorBody),
        (status = 409, description = "Version conflict, or the request is no longer pending (`deletion_request_closed`)", body = ErrorBody)
    )
)]
pub async fn admin_user_deletion_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((user_id, request_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    require_system_admin(&admin)?;
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    let now_unix = state.clock.now_unix();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin user deletion reject tx"))?;
    close_request_tx(
        &mut tx,
        now_unix,
        &admin,
        (&user_id, &request_id),
        req.version,
        ("REJECTED", Some(&reason)),
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.delete_reject",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "reason": reason })),
    )
    .await?;
    notify_tx(
        &mut tx,
        now_unix,
        &user_id,
        "user.deletion_rejected",
        "계정 폐기 신청이 반려되었습니다",
        &format!("계정 폐기 신청이 반려되었습니다. 사유: {reason}"),
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit user deletion reject"))?;
    Ok(StatusCode::NO_CONTENT)
}
