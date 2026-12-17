//! Requests to activate an account the server made inactive (issue #88, ADR-0047).
//!
//! The holder cannot sign in, so the request is made with the login ID and password, like a
//! resubmission. A system or user administrator, a user deputy, or the leader of an active group
//! the account belongs to approves or rejects it. An account an administrator made inactive has
//! no such request.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use sqlx::FromRow;
use synapse_lab_crypto::{generate_prefixed_id, verify_password};
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, DelegateKind, DomainError};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::delegation::require_may_modify_tx;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::admin::load_user_roles_tx;
use crate::handlers::approvals::QueueQuery;
use crate::handlers::user_auth::{record_failed_login_attempt, refuse_while_locked};
use crate::lifecycle::touch_activity_tx;
use crate::pagination::{merge_pages, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::state::AppState;

fn request_closed() -> ApiError {
    ApiError::conflict(
        "reactivation_request_closed",
        "The reactivation request has already been decided or withdrawn",
    )
}

/// Asks for an account the server made inactive to be activated again. Answers
/// `401 invalid_credentials` like a sign-in, and counts wrong passwords toward the same lock.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/reactivation-requests",
    tag = "synapse-lab-auth",
    request_body = ReactivationRequestCreate,
    responses(
        (status = 202, description = "Request waiting for a decision", body = ReactivationRequestAccepted),
        (status = 400, description = "Reason missing or too long (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 409, description = "The account is not inactive from disuse (`invalid_status_transition`), or a request is already waiting (`reactivation_request_pending`)", body = ErrorBody),
        (status = 429, description = "Account temporarily locked", body = ErrorBody)
    )
)]
pub async fn v1_reactivation_request_create(
    State(state): State<Arc<AppState>>,
    ApiJson(req): ApiJson<ReactivationRequestCreate>,
) -> Result<(StatusCode, Json<ReactivationRequestAccepted>), ApiError> {
    let now_unix = state.clock.now_unix();
    let login_id = req.login_id.trim().to_ascii_lowercase();
    let invalid = || ApiError::unauthorized("invalid_credentials", "Invalid login ID or password");

    let row = sqlx::query_as::<_, (String, Option<String>, String, Option<String>)>(
        "SELECT id, password_hash, status, locked_until FROM users WHERE login_id = ?",
    )
    .bind(&login_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("reactivation user lookup"))?;
    let Some((user_id, password_hash, status, locked_until)) =
        row.filter(|(_, _, status, _)| status != "DELETED")
    else {
        let _ = verify_password(&req.password, &state.dummy_password_hash);
        return Err(invalid());
    };
    refuse_while_locked(locked_until.as_deref(), now_unix)?;
    let hash = password_hash
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.password, hash) {
        record_failed_login_attempt(&state, &user_id, now_unix).await?;
        return Err(invalid());
    }
    // An account unused long enough may not have been swept yet.
    if status == "ACTIVE" {
        crate::lifecycle::deactivate_if_stale(&state, &user_id).await?;
    }
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin reactivation request tx"))?;
    let locked = sqlx::query(
        r#"UPDATE users SET failed_count = 0, locked_until = NULL
           WHERE id = ? AND status = 'REVOKED' AND revoked_reason = 'INACTIVITY'"#,
    )
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lock user for reactivation request"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Only an account made inactive from disuse can ask to be activated",
        ));
    }
    let (pending,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM user_reactivation_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(&user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending reactivation request"))?;
    if pending {
        return Err(ApiError::conflict(
            "reactivation_request_pending",
            "A request for this account is already waiting for a decision",
        ));
    }
    let request_id = generate_prefixed_id("urr");
    sqlx::query(
        "INSERT INTO user_reactivation_requests (id, user_id, reason, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&request_id)
    .bind(&user_id)
    .bind(&reason)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert reactivation request"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "user.reactivation_request",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit reactivation request"))?;

    Ok((
        StatusCode::ACCEPTED,
        Json(ReactivationRequestAccepted {
            requested_at: now_iso,
        }),
    ))
}

#[derive(Debug, FromRow)]
struct QueueRow {
    id: String,
    user_id: String,
    version: i64,
    reason: String,
    created_at: String,
    login_id: String,
    name: String,
    department: Option<String>,
    last_active_at: Option<String>,
}

/// Which requests the caller may see: all of them for a user decider, otherwise those of members
/// of the groups they lead.
fn leader_scope(admin: &AdminAuth) -> Result<Option<String>, ApiError> {
    if admin.decides(DelegateKind::User) {
        return Ok(None);
    }
    let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
    ids.sort_unstable();
    serde_json::to_string(&ids)
        .map(Some)
        .map_err(|_| ApiError::internal("encode leader groups"))
}

const FILTERS: &str = r#"r.status = 'PENDING' AND u.status = 'REVOKED'
    AND (?1 IS NULL OR LOWER(u.login_id) LIKE ?1 OR LOWER(COALESCE(u.name, '')) LIKE ?1)
    AND (?2 IS NULL OR r.created_at >= ?2)
    AND (?3 IS NULL OR r.created_at <= ?3)
    AND (?4 IS NULL OR EXISTS(
        SELECT 1 FROM group_members gm
        WHERE gm.user_id = r.user_id AND gm.group_id IN (SELECT value FROM json_each(?4))))"#;

/// Pending requests past the search's cursor, newest first, for the list and the account queue.
pub(crate) async fn pending_reactivations_page(
    state: &AppState,
    admin: &AdminAuth,
    search: &QueueSearch<'_>,
) -> Result<KeyedPage<AdminReactivationRequestDto>, ApiError> {
    let scope = leader_scope(admin)?;
    let (cursor_created_at, cursor_id) = &search.cursor;
    let rows = sqlx::query_as::<_, QueueRow>(&format!(
        r#"SELECT r.id, r.user_id, r.version, r.reason, r.created_at,
                  u.login_id, COALESCE(u.name, '') AS name, u.department, u.last_active_at
           FROM user_reactivation_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}
             AND (?5 IS NULL OR r.created_at < ?5 OR (r.created_at = ?5 AND r.id < ?6))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?7"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(&scope)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list reactivation requests"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM user_reactivation_requests r
           JOIN users u ON u.id = r.user_id
           WHERE {FILTERS}"#
    ))
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(&scope)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count reactivation requests"))?;

    Ok(KeyedPage {
        rows: rows
            .into_iter()
            .map(|row| Keyed {
                created_at: row.created_at.clone(),
                id: row.id.clone(),
                item: AdminReactivationRequestDto {
                    id: row.id,
                    user_id: row.user_id,
                    version: row.version,
                    login_id: row.login_id,
                    name: row.name,
                    department: row.department,
                    reason: row.reason,
                    last_active_at: row.last_active_at,
                    requested_at: row.created_at,
                },
            })
            .collect(),
        total: total.max(0) as u64,
    })
}

/// Pending requests to activate an account, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/users/reactivation-requests",
    tag = "admin-users",
    params(
        ("q" = Option<String>, Query, description = "Login ID or name contains this text"),
        ("from" = Option<String>, Query, description = "Earliest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest request time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Pending requests", body = AdminReactivationRequestListResponse),
        (status = 400, description = "Invalid cursor or time", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, UserAdmin, user deputy, or group leader", body = ErrorBody)
    )
)]
pub async fn admin_reactivation_requests_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<QueueQuery>,
) -> Result<Json<AdminReactivationRequestListResponse>, ApiError> {
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let search = query.search()?;
    let page = pending_reactivations_page(&state, &admin, &search).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminReactivationRequestListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// Approves or rejects one pending request inside one transaction. A request outside the
/// caller's groups is as unknown as a missing one.
async fn decide(
    state: &AppState,
    admin: &AdminAuth,
    request_id: &str,
    version: i64,
    rejection: Option<String>,
) -> Result<(), ApiError> {
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let scope = leader_scope(admin)?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin reactivation decision tx"))?;
    // Writing first takes the write lock, so two decisions cannot both see the request pending.
    sqlx::query("UPDATE user_reactivation_requests SET version = version WHERE id = ?")
        .bind(request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock reactivation request"))?;
    let row: Option<(String, String, i64)> = sqlx::query_as(
        r#"SELECT r.user_id, r.status, r.version FROM user_reactivation_requests r
           WHERE r.id = ?1 AND (?2 IS NULL OR EXISTS(
               SELECT 1 FROM group_members gm
               WHERE gm.user_id = r.user_id AND gm.group_id IN (SELECT value FROM json_each(?2))))"#,
    )
    .bind(request_id)
    .bind(&scope)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load reactivation request"))?;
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

    let approved = rejection.is_none();
    sqlx::query(
        r#"UPDATE user_reactivation_requests
           SET status = ?, decided_by = ?, decision_reason = ?, decided_at = ?, closed_at = ?,
               version = version + 1
           WHERE id = ?"#,
    )
    .bind(if approved { "APPROVED" } else { "REJECTED" })
    .bind(&admin.user_id)
    .bind(&rejection)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("close reactivation request"))?;

    if approved {
        let updated = sqlx::query(
            r#"UPDATE users
               SET status = 'ACTIVE', revoked_reason = NULL, approved_by = ?, approved_at = ?,
                   version = version + 1
               WHERE id = ? AND status = 'REVOKED'"#,
        )
        .bind(&admin.user_id)
        .bind(&now_iso)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("activate account"))?;
        if updated.rows_affected() == 0 {
            return Err(request_closed());
        }
        touch_activity_tx(&mut tx, &user_id, now_unix).await?;
        sqlx::query(
            r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
               VALUES (?, ?, 'REVOKED', 'ACTIVE', NULL, ?, ?)"#,
        )
        .bind(generate_prefixed_id("ush"))
        .bind(&user_id)
        .bind(&admin.user_id)
        .bind(&now_iso)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("insert reactivation history"))?;
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if approved {
            "user.reactivation_approve"
        } else {
            "user.reactivation_reject"
        },
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "reason": rejection })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit reactivation decision"))?;
    Ok(())
}

/// Approves a request: the account is active again and its inactivity period starts over.
#[utoipa::path(
    post,
    path = "/admin/api/users/reactivation-requests/{request_id}/approve",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminReactivationDecision,
    responses(
        (status = 204, description = "Account activated"),
        (status = 403, description = "Not allowed to decide this account", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided or changed meanwhile", body = ErrorBody)
    )
)]
pub async fn admin_reactivation_request_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminReactivationDecision>,
) -> Result<StatusCode, ApiError> {
    decide(&state, &admin, &request_id, req.version, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Rejects a request with a reason, which the holder reads at the next sign-in.
#[utoipa::path(
    post,
    path = "/admin/api/users/reactivation-requests/{request_id}/reject",
    tag = "admin-users",
    params(("request_id" = String, Path, description = "Request ID")),
    request_body = AdminReactivationDecision,
    responses(
        (status = 204, description = "Request rejected"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Not allowed to decide this account", body = ErrorBody),
        (status = 404, description = "Unknown request", body = ErrorBody),
        (status = 409, description = "Already decided or changed meanwhile", body = ErrorBody)
    )
)]
pub async fn admin_reactivation_request_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<AdminReactivationDecision>,
) -> Result<StatusCode, ApiError> {
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    decide(&state, &admin, &request_id, req.version, Some(reason)).await?;
    Ok(StatusCode::NO_CONTENT)
}
