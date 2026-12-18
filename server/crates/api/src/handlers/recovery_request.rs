//! Help with a forgotten password or login ID from an administrator, administrator side
//! (ADR-0044 decision 6, ADR-0053). The person asks on the open recovery pages without signing in
//! (`handlers::recovery`); a system or user administrator approves or rejects the request in the
//! account queue. Deputies do not decide them: approving hands out a way into the account.
//!
//! Approving a password request is the administrator's own password reset (temporary password,
//! change forced, sessions ended), returned once to the approver, who hands it over outside the
//! server. Approving a login ID request shows the ID to the approver for the same reason; the
//! server never sends either to the person.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use serde_json::json;
use sqlx::FromRow;
use synapse_lab_crypto::{generate_temporary_password, hash_password};
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, AdminRole, DomainError};

use super::admin::{apply_password_reset_tx, load_user_roles_tx, TEMP_PASSWORD_TTL_SECONDS};
use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::delegation::require_may_modify_tx;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::approvals::QueueQuery;
use crate::pagination::{merge_pages, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::state::AppState;

fn request_closed() -> ApiError {
    ApiError::conflict(
        "recovery_request_closed",
        "The request has already been decided, or the account can no longer receive it",
    )
}

/// Whether the caller may list and decide these requests: those who may reset a password
/// directly. A deputy may not.
pub(crate) fn decides_recovery_requests(admin: &AdminAuth) -> bool {
    admin.has_any_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])
}

fn kind_dto(raw: &str) -> ApiRecoveryKind {
    if raw == "PASSWORD" {
        ApiRecoveryKind::Password
    } else {
        ApiRecoveryKind::LoginId
    }
}

#[derive(Debug, FromRow)]
struct QueueRow {
    id: String,
    user_id: String,
    version: i64,
    kind: String,
    created_at: String,
    login_id: String,
    name: String,
    department: Option<String>,
    account_is_protected: bool,
}

/// Only an account that can still receive help: active and without an administrator role (such an
/// account is helped by another system administrator directly).
const FILTERS: &str = r#"r.status = 'PENDING' AND u.status = 'ACTIVE'
    AND NOT EXISTS (SELECT 1 FROM admin_roles ar WHERE ar.user_id = r.user_id)
    AND (?1 IS NULL OR LOWER(u.login_id) LIKE ?1 OR LOWER(COALESCE(u.name, '')) LIKE ?1)
    AND (?2 IS NULL OR r.created_at >= ?2)
    AND (?3 IS NULL OR r.created_at <= ?3)"#;

/// Pending requests past the search's cursor, newest first, for the list and the account queue.
/// The caller checks the role.
pub(crate) async fn pending_recovery_requests_page(
    state: &AppState,
    search: &QueueSearch<'_>,
) -> Result<KeyedPage<AdminRecoveryRequestDto>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let now_iso = format_unix_utc(state.clock.now_unix());
    let rows = sqlx::query_as::<_, QueueRow>(&format!(
        r#"SELECT r.id, r.user_id, r.version, r.kind, r.created_at,
                  u.login_id, COALESCE(u.name, '') AS name, u.department,
                  (EXISTS(SELECT 1 FROM groups g WHERE g.leader_id = r.user_id AND g.deleted_at IS NULL)
                   OR EXISTS(SELECT 1 FROM approval_delegates d
                             WHERE d.user_id = r.user_id
                               AND (d.expires_at IS NULL OR d.expires_at > ?7))) AS account_is_protected
           FROM recovery_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}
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
    .bind(&now_iso)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list recovery requests"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM recovery_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count recovery requests"))?;

    Ok(KeyedPage {
        rows: rows
            .into_iter()
            .map(|row| Keyed {
                created_at: row.created_at.clone(),
                id: row.id.clone(),
                item: AdminRecoveryRequestDto {
                    id: row.id,
                    user_id: row.user_id,
                    version: row.version,
                    kind: kind_dto(&row.kind),
                    login_id: row.login_id,
                    name: row.name,
                    department: row.department,
                    requested_at: row.created_at,
                    account_is_protected: row.account_is_protected,
                },
            })
            .collect(),
        total: total.max(0) as u64,
    })
}

/// How many requests wait, for the approval summary.
pub(crate) async fn pending_recovery_requests_count(state: &AppState) -> Result<u64, ApiError> {
    let (count,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM recovery_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}"#
    ))
    .bind(None::<String>)
    .bind(None::<String>)
    .bind(None::<String>)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count pending recovery requests"))?;
    Ok(count.max(0) as u64)
}

/// Pending requests for help with a forgotten password or login ID, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/users/recovery-requests",
    tag = "admin-users",
    params(
        ("q" = Option<String>, Query, description = "Login ID or name contains this text"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending requests", body = AdminRecoveryRequestListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody)
    )
)]
pub async fn admin_recovery_requests_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<QueueQuery>,
) -> Result<Json<AdminRecoveryRequestListResponse>, ApiError> {
    if !decides_recovery_requests(&admin) {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let search = query.search()?;
    let page = pending_recovery_requests_page(&state, &search).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminRecoveryRequestListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Approves or rejects one pending request inside one transaction. An approval returns what the
/// approver must hand over.
async fn decide(
    state: &AppState,
    admin: &AdminAuth,
    request_id: &str,
    version: i64,
    comment: Option<String>,
    approve: bool,
) -> Result<Option<AdminRecoveryApproveResponse>, ApiError> {
    if !decides_recovery_requests(admin) {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let now_unix = state.clock.now_unix();
    if approve {
        admin.require_recent_reauth(now_unix)?;
    }
    let now_iso = format_unix_utc(now_unix);
    // The hash takes a while, so it is made before the transaction holds the write lock. A
    // request for a login ID has no use for it.
    let prepared = if approve {
        let temp_password = generate_temporary_password();
        let pw_hash =
            hash_password(&temp_password).map_err(|_| ApiError::internal("hash temp password"))?;
        Some((temp_password, pw_hash))
    } else {
        None
    };

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin recovery decision tx"))?;
    // Writing first takes the write lock, so two decisions cannot both see the request pending.
    sqlx::query("UPDATE recovery_requests SET version = version WHERE id = ?")
        .bind(request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock recovery request"))?;
    let row: Option<(String, String, String, i64)> =
        sqlx::query_as("SELECT user_id, kind, status, version FROM recovery_requests WHERE id = ?")
            .bind(request_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load recovery request"))?;
    let Some((user_id, kind, status, current_version)) = row else {
        return Err(ApiError::not_found());
    };
    if status != "PENDING" {
        return Err(request_closed());
    }
    if current_version != version {
        return Err(DomainError::VersionConflict.into());
    }
    if user_id == admin.user_id {
        return Err(DomainError::SelfActionForbidden.into());
    }
    let roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, admin, &user_id, &roles, now_unix).await?;

    let (account_status, login_id): (String, String) =
        sqlx::query_as("SELECT status, login_id FROM users WHERE id = ?")
            .bind(&user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load recovery account"))?;
    if approve && (account_status != "ACTIVE" || !roles.is_empty()) {
        return Err(request_closed());
    }

    sqlx::query(
        r#"UPDATE recovery_requests
           SET status = ?, decided_by = ?, decision_reason = ?, decided_at = ?, closed_at = ?,
               version = version + 1
           WHERE id = ?"#,
    )
    .bind(if approve { "APPROVED" } else { "REJECTED" })
    .bind(&admin.user_id)
    .bind(&comment)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("close recovery request"))?;

    let is_password = kind == "PASSWORD";
    let mut response = None;
    if approve {
        if is_password {
            let (temp_password, pw_hash) = prepared.ok_or_else(|| ApiError::internal("prepare"))?;
            let expires_unix = now_unix + TEMP_PASSWORD_TTL_SECONDS;
            apply_password_reset_tx(&mut tx, &user_id, &pw_hash, expires_unix, now_unix).await?;
            // The reset is also an ordinary password reset for anyone reading the audit log.
            record_audit_tx(
                &mut tx,
                now_unix,
                Some(&admin.user_id),
                "user.password_reset",
                "user",
                Some(&user_id),
                None,
                "SUCCESS",
                // NEVER the temporary password.
                Some(&json!({ "via": "recovery_request", "requestId": request_id })),
            )
            .await?;
            response = Some(AdminRecoveryApproveResponse {
                kind: ApiRecoveryKind::Password,
                temporary_password: Some(temp_password),
                expires_at: Some(format_unix_utc(expires_unix)),
                login_id: None,
            });
        } else {
            response = Some(AdminRecoveryApproveResponse {
                kind: ApiRecoveryKind::LoginId,
                temporary_password: None,
                expires_at: None,
                login_id: Some(login_id),
            });
        }
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if approve {
            "user.recovery_request_approved"
        } else {
            "user.recovery_request_rejected"
        },
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        // Never the login ID, never the password.
        Some(&json!({
            "kind": kind_dto(&kind),
            "requestId": request_id,
            "reason": comment,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit recovery decision"))?;
    Ok(response)
}

/// Approves a request after the approver is satisfied that the person asking is the account
/// holder. A password request resets the password as the direct reset does and returns the
/// temporary password once; a login ID request returns the ID once. Both are handed over outside
/// the server. Needs a recent password re-authentication; `reason` is an optional comment.
#[utoipa::path(
    post,
    path = "/admin/api/users/recovery-requests/{request_id}/approve",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminRecoveryDecision,
    responses(
        (status = 200, description = "What to hand over, shown once", body = AdminRecoveryApproveResponse),
        (status = 400, description = "Comment longer than 500 characters", body = ErrorBody),
        (status = 403, description = "Not allowed to decide this account, or no recent reauth", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided, changed meanwhile, or the account can no longer receive it", body = ErrorBody)
    )
)]
pub async fn admin_recovery_request_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminRecoveryDecision>,
) -> Result<Json<AdminRecoveryApproveResponse>, ApiError> {
    let comment = match req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        Some(raw) => Some(validate_mandatory_reason(Some(raw))?),
        None => None,
    };
    let response = decide(&state, &admin, &request_id, req.version, comment, true)
        .await?
        .ok_or_else(|| ApiError::internal("approval without a result"))?;
    Ok(Json(response))
}

/// Rejects a request with a reason. Nothing about the account changes, and the person is not
/// told by the server.
#[utoipa::path(
    post,
    path = "/admin/api/users/recovery-requests/{request_id}/reject",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminRecoveryDecision,
    responses(
        (status = 204, description = "Request rejected"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Not allowed to decide this account", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided or changed meanwhile", body = ErrorBody)
    )
)]
pub async fn admin_recovery_request_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminRecoveryDecision>,
) -> Result<axum::http::StatusCode, ApiError> {
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    decide(
        &state,
        &admin,
        &request_id,
        req.version,
        Some(reason),
        false,
    )
    .await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
