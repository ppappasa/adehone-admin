//! Requests to remove an account's registered device, administrator side (issue #94, ADR-0050
//! decision 5). The person makes the request from the client with the token of a refused sign-in
//! (`handlers::two_factor`); a system or user administrator or a user deputy approves or rejects
//! it. Group leaders do not decide them. Nobody decides a request for their own account.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use sqlx::FromRow;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, DelegateKind, DomainError};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::delegation::require_may_modify_tx;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::admin::load_user_roles_tx;
use crate::handlers::approvals::QueueQuery;
use crate::pagination::{merge_pages, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::state::AppState;
use crate::two_factor::{close_waiting_for_user_tx, end_app_sessions_tx};

fn request_closed() -> ApiError {
    ApiError::conflict(
        "device_reset_request_closed",
        "The device reset request has already been decided or withdrawn",
    )
}

/// Whether the caller may list and decide these requests: a system or user administrator or a
/// user deputy.
pub(crate) fn decides_device_resets(admin: &AdminAuth) -> bool {
    admin.decides(DelegateKind::User)
}

#[derive(Debug, FromRow)]
struct QueueRow {
    id: String,
    user_id: String,
    version: i64,
    reason: String,
    created_at: String,
    device_name: String,
    device_registered_at: i64,
    login_id: String,
    name: String,
    department: Option<String>,
    requester_is_admin: bool,
}

const FILTERS: &str = r#"r.status = 'PENDING' AND u.status = 'ACTIVE'
    AND (?1 IS NULL OR LOWER(u.login_id) LIKE ?1 OR LOWER(COALESCE(u.name, '')) LIKE ?1)
    AND (?2 IS NULL OR r.created_at >= ?2)
    AND (?3 IS NULL OR r.created_at <= ?3)"#;

/// Pending requests past the search's cursor, newest first, for the list and the account queue.
/// The caller checks the role.
pub(crate) async fn pending_device_resets_page(
    state: &AppState,
    search: &QueueSearch<'_>,
) -> Result<KeyedPage<AdminDeviceResetRequestDto>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let rows = sqlx::query_as::<_, QueueRow>(&format!(
        r#"SELECT r.id, r.user_id, r.version, r.reason, r.created_at,
                  r.device_name, r.device_registered_at,
                  u.login_id, COALESCE(u.name, '') AS name, u.department,
                  EXISTS(SELECT 1 FROM admin_roles ar WHERE ar.user_id = r.user_id) AS requester_is_admin
           FROM device_reset_requests r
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
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list device reset requests"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM device_reset_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count device reset requests"))?;

    Ok(KeyedPage {
        rows: rows
            .into_iter()
            .map(|row| Keyed {
                created_at: row.created_at.clone(),
                id: row.id.clone(),
                item: AdminDeviceResetRequestDto {
                    id: row.id,
                    user_id: row.user_id,
                    version: row.version,
                    login_id: row.login_id,
                    name: row.name,
                    department: row.department,
                    reason: row.reason,
                    device_name: row.device_name,
                    device_registered_at: format_unix_utc(row.device_registered_at),
                    requested_at: row.created_at,
                    requester_is_admin: row.requester_is_admin,
                },
            })
            .collect(),
        total: total.max(0) as u64,
    })
}

/// How many requests wait, for the approval summary.
pub(crate) async fn pending_device_resets_count(state: &AppState) -> Result<u64, ApiError> {
    let (count,): (i64,) = sqlx::query_as(
        r#"SELECT COUNT(*) FROM device_reset_requests r
           JOIN users u ON u.id = r.user_id
           WHERE r.status = 'PENDING' AND u.status = 'ACTIVE'"#,
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count pending device resets"))?;
    Ok(count.max(0) as u64)
}

/// Pending requests to remove a registered device, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/users/device-reset-requests",
    tag = "admin-users",
    params(
        ("q" = Option<String>, Query, description = "Login ID or name contains this text"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending requests", body = AdminDeviceResetRequestListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, UserAdmin or a user deputy", body = ErrorBody)
    )
)]
pub async fn admin_device_reset_requests_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<QueueQuery>,
) -> Result<Json<AdminDeviceResetRequestListResponse>, ApiError> {
    if !decides_device_resets(&admin) {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let search = query.search()?;
    let page = pending_device_resets_page(&state, &search).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminDeviceResetRequestListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Approves or rejects one pending request inside one transaction.
async fn decide(
    state: &AppState,
    admin: &AdminAuth,
    request_id: &str,
    version: i64,
    comment: Option<String>,
    approve: bool,
) -> Result<(), ApiError> {
    if !decides_device_resets(admin) {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let now_unix = state.clock.now_unix();
    if approve {
        admin.require_recent_reauth(now_unix)?;
    }
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin device reset decision tx"))?;
    // Writing first takes the write lock, so two decisions cannot both see the request pending.
    sqlx::query("UPDATE device_reset_requests SET version = version WHERE id = ?")
        .bind(request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock device reset request"))?;
    let row: Option<(String, String, i64)> =
        sqlx::query_as("SELECT user_id, status, version FROM device_reset_requests WHERE id = ?")
            .bind(request_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load device reset request"))?;
    let Some((user_id, status, current_version)) = row else {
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

    sqlx::query(
        r#"UPDATE device_reset_requests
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
    .map_err(|_| ApiError::internal("close device reset request"))?;

    if approve {
        // What the direct reset does, and the sessions end because a signed-in client would
        // otherwise keep its session (ADR-0050 decision 5).
        let removed = sqlx::query("DELETE FROM two_factor_devices WHERE user_id = ?")
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("remove device on approval"))?;
        if removed.rows_affected() == 0 {
            return Err(request_closed());
        }
        close_waiting_for_user_tx(&mut tx, &user_id).await?;
        end_app_sessions_tx(&mut tx, &user_id, now_unix).await?;
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if approve {
            "two_factor.device_reset"
        } else {
            "two_factor.device_reset_rejected"
        },
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "via": "request", "requestId": request_id, "reason": comment })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit device reset decision"))?;
    Ok(())
}

/// Approves a request: the device is removed, waiting requests end, the lock clears and every app
/// session of the account ends. The person then signs in again and registers. Needs a recent
/// password re-authentication; `reason` is an optional comment.
#[utoipa::path(
    post,
    path = "/admin/api/users/device-reset-requests/{request_id}/approve",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminDeviceResetDecision,
    responses(
        (status = 204, description = "Device removed"),
        (status = 400, description = "Comment longer than 500 characters", body = ErrorBody),
        (status = 403, description = "Not allowed to decide this account, or no recent reauth", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided or changed meanwhile", body = ErrorBody)
    )
)]
pub async fn admin_device_reset_request_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminDeviceResetDecision>,
) -> Result<StatusCode, ApiError> {
    let comment = match req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        Some(raw) => Some(validate_mandatory_reason(Some(raw))?),
        None => None,
    };
    decide(&state, &admin, &request_id, req.version, comment, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Rejects a request with a reason, which the person reads at the next sign-in from another
/// computer.
#[utoipa::path(
    post,
    path = "/admin/api/users/device-reset-requests/{request_id}/reject",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminDeviceResetDecision,
    responses(
        (status = 204, description = "Request rejected"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Not allowed to decide this account", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided or changed meanwhile", body = ErrorBody)
    )
)]
pub async fn admin_device_reset_request_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminDeviceResetDecision>,
) -> Result<StatusCode, ApiError> {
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
    Ok(StatusCode::NO_CONTENT)
}
