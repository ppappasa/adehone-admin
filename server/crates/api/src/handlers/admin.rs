use std::collections::HashSet;
use std::sync::Arc;

use adehone_crypto::{
    generate_opaque_token, generate_prefixed_id, generate_temporary_password, hash_password,
    hash_token, hmac_login_id, verify_password,
};
use adehone_domain::{
    check_admin_target_mutation, format_unix_utc, validate_mandatory_reason, validate_name,
    validate_status_transition, AdminRole, DelegateKind, DomainError, UserStatus,
};
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderValue, SET_COOKIE};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Sqlite, Transaction};

use crate::auth_extractors::{
    load_settings, record_audit_tx, AdminAuth, ADMIN_COOKIE_NAME, ADMIN_SESSION_IDLE_SECONDS,
    MAX_RETENTION_DAYS,
};
use crate::delegation::{active_delegations, release_all_tx, require_may_modify_tx};
use crate::dto::*;
use crate::error::ApiError;
use crate::pagination::{decode_cursor, encode_cursor};
use crate::skill_review::{record_skill_deletion_tx, ReviewAction};
use crate::state::AppState;
use crate::SERVER_VERSION;

const TEMP_PASSWORD_TTL_SECONDS: i64 = 24 * 3600; // 24 hours

fn build_admin_cookie(token: &str, clear: bool) -> HeaderValue {
    let raw = if clear {
        format!(
            "{ADMIN_COOKIE_NAME}=; Path=/admin/api; HttpOnly; Secure; SameSite=Strict; Max-Age=0"
        )
    } else {
        format!(
            "{ADMIN_COOKIE_NAME}={token}; Path=/admin/api; HttpOnly; Secure; SameSite=Strict; Max-Age={ADMIN_SESSION_IDLE_SECONDS}"
        )
    };
    HeaderValue::from_str(&raw).expect("valid Set-Cookie header")
}

/// Deputy kinds in a stable order.
fn delegation_list(delegations: &HashSet<DelegateKind>) -> Vec<ApiApprovalTargetType> {
    [DelegateKind::User, DelegateKind::Skill]
        .into_iter()
        .filter(|kind| delegations.contains(kind))
        .map(Into::into)
        .collect()
}

async fn load_user_roles_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
) -> Result<HashSet<AdminRole>, ApiError> {
    let rows = sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
        .bind(user_id)
        .fetch_all(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("load target roles"))?;
    Ok(rows
        .into_iter()
        .filter_map(|(r,)| AdminRole::from_db_str(&r))
        .collect())
}

async fn count_other_active_system_admins_tx(
    tx: &mut Transaction<'_, Sqlite>,
    exclude_user_id: &str,
) -> Result<usize, ApiError> {
    let (count,): (i64,) = sqlx::query_as(
        r#"SELECT COUNT(DISTINCT ar.user_id)
           FROM admin_roles ar
           JOIN users u ON u.id = ar.user_id
           WHERE ar.role = 'SYSTEM_ADMIN' AND u.status = 'ACTIVE' AND ar.user_id != ?"#,
    )
    .bind(exclude_user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("count system admins"))?;
    Ok(count.max(0) as usize)
}

/// Logs an administrator into the console, setting an `HttpOnly; Secure; SameSite=Strict` cookie.
#[utoipa::path(
    post,
    path = "/admin/api/auth/login",
    tag = "admin-auth",
    request_body = AdminLoginRequest,
    responses(
        (status = 200, description = "Admin cookie session established", body = AdminMeResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 403, description = "Account lacks admin role or is not ACTIVE", body = ErrorBody)
    )
)]
pub async fn admin_auth_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<AdminLoginRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    let row = sqlx::query_as::<_, (String, Option<String>, Option<String>, String)>(
        "SELECT id, password_hash, name, status FROM users WHERE login_id = ?",
    )
    .bind(&normalized_login)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin login lookup"))?;

    let Some((user_id, pw_hash_opt, name_opt, status_str)) = row else {
        let _ = verify_password(&req.password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    };

    if status_str == "DELETED" {
        let _ = verify_password(&req.password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    let hash_ref = pw_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.password, hash_ref) {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    if status_str != "ACTIVE" {
        return Err(ApiError::forbidden(
            "account_inactive",
            "Administrator account is not active",
        ));
    }

    let role_rows =
        sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
            .bind(&user_id)
            .fetch_all(&state.db)
            .await
            .map_err(|_| ApiError::internal("admin login roles"))?;

    let roles: Vec<ApiAdminRole> = role_rows
        .into_iter()
        .filter_map(|(r,)| AdminRole::from_db_str(&r).map(ApiAdminRole::from))
        .collect();
    let delegations = active_delegations(&state.db, &user_id, now_unix).await?;
    if roles.is_empty() && delegations.is_empty() {
        return Err(ApiError::forbidden(
            "forbidden",
            "Account has no administrator role",
        ));
    }

    let session_id = generate_prefixed_id("adm");
    let cookie_token = generate_opaque_token();
    let csrf_token = generate_opaque_token();
    let expires_str = (now_unix + ADMIN_SESSION_IDLE_SECONDS).to_string();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin admin login tx"))?;

    sqlx::query(
        r#"INSERT INTO admin_sessions (id, user_id, token_hash, csrf_hash, reauth_at, expires_at)
           VALUES (?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&session_id)
    .bind(&user_id)
    .bind(hash_token(&cookie_token))
    .bind(hash_token(&csrf_token))
    .bind(now_unix.to_string())
    .bind(&expires_str)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert admin session"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "admin.login",
        "admin_session",
        Some(&session_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit admin login"))?;

    let body = AdminMeResponse {
        id: user_id,
        login_id: normalized_login,
        name: name_opt.unwrap_or_default(),
        roles,
        delegations: delegation_list(&delegations),
        csrf_token,
    };

    Ok((
        [(SET_COOKIE, build_admin_cookie(&cookie_token, false))],
        Json(body),
    ))
}

/// Logs out the current admin session and clears the session cookie.
#[utoipa::path(
    post,
    path = "/admin/api/auth/logout",
    tag = "admin-auth",
    responses(
        (status = 204, description = "Admin cookie session cleared"),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn admin_auth_logout(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin admin logout tx"))?;

    sqlx::query("DELETE FROM admin_sessions WHERE id = ?")
        .bind(&admin.session_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete admin session"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "admin.logout",
        "admin_session",
        Some(&admin.session_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit admin logout"))?;

    Ok((
        StatusCode::NO_CONTENT,
        [(SET_COOKIE, build_admin_cookie("", true))],
    ))
}

/// Returns current admin profile, roles, and a fresh CSRF token bound to the session.
#[utoipa::path(
    get,
    path = "/admin/api/auth/me",
    tag = "admin-auth",
    responses(
        (status = 200, description = "Current admin profile and CSRF token", body = AdminMeResponse),
        (status = 401, description = "Not authenticated", body = ErrorBody)
    )
)]
pub async fn admin_auth_me(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminMeResponse>, ApiError> {
    let csrf_token = generate_opaque_token();
    sqlx::query("UPDATE admin_sessions SET csrf_hash = ? WHERE id = ?")
        .bind(hash_token(&csrf_token))
        .bind(&admin.session_id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("rotate csrf token"))?;

    let mut roles: Vec<ApiAdminRole> = admin.roles.into_iter().map(ApiAdminRole::from).collect();
    roles.sort_by_key(|r| format!("{r:?}"));

    Ok(Json(AdminMeResponse {
        id: admin.user_id,
        login_id: admin.login_id,
        name: admin.name,
        roles,
        delegations: delegation_list(&admin.delegations),
        csrf_token,
    }))
}

/// Re-authenticates the admin's password for 5 minutes before destructive actions.
#[utoipa::path(
    post,
    path = "/admin/api/auth/reauth",
    tag = "admin-auth",
    request_body = AdminReauthRequest,
    responses(
        (status = 204, description = "Re-authentication verified for 5 minutes"),
        (status = 401, description = "Invalid password", body = ErrorBody)
    )
)]
pub async fn admin_auth_reauth(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<AdminReauthRequest>,
) -> Result<StatusCode, ApiError> {
    let (pw_hash_opt,): (Option<String>,) =
        sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
            .bind(&admin.user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("reauth user lookup"))?;

    let hash_ref = pw_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.password, hash_ref) {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Password verification failed",
        ));
    }

    let now_unix = state.clock.now_unix();
    sqlx::query("UPDATE admin_sessions SET reauth_at = ? WHERE id = ?")
        .bind(now_unix.to_string())
        .bind(&admin.session_id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("update reauth_at"))?;

    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
pub struct AdminUsersQuery {
    pub status: Option<String>,
    #[serde(rename = "departmentId")]
    pub department_id: Option<String>,
    pub q: Option<String>,
    pub cursor: Option<String>,
}

/// Lists users with optional status, department, and search query filters.
#[utoipa::path(
    get,
    path = "/admin/api/users",
    tag = "admin-users",
    responses(
        (status = 200, description = "Paginated users list", body = AdminUserListResponse),
        (status = 403, description = "Forbidden", body = ErrorBody)
    )
)]
pub async fn admin_users_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<AdminUsersQuery>,
) -> Result<Json<AdminUserListResponse>, ApiError> {
    admin.require_decider(DelegateKind::User)?;
    if !admin.manages(DelegateKind::User) && query.status.as_deref() != Some("PENDING") {
        return Err(deputy_pending_only());
    }
    let now_unix = state.clock.now_unix();
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            i64,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT id, login_id, name, department_id, status, version, locked_until, last_login_at, created_at,
                  skill_access_revoked_at
           FROM users
           WHERE (?1 IS NULL OR status = ?1)
             AND (?2 IS NULL OR department_id = ?2)
             AND (?3 IS NULL OR LOWER(login_id) LIKE ?3 OR LOWER(COALESCE(name, '')) LIKE ?3)
             AND (?4 IS NULL OR created_at < ?4 OR (created_at = ?4 AND id < ?5))
           ORDER BY created_at DESC, id DESC
           LIMIT 51"#,
    )
    .bind(&query.status)
    .bind(&query.department_id)
    .bind(&q_like)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list users"))?;

    let has_more = rows.len() > 50;
    let mut items = Vec::with_capacity(rows.len().min(50));
    for (
        id,
        login_id,
        name,
        dept,
        status_str,
        version,
        locked_until,
        last_login_at,
        created_at,
        skill_access_revoked_at,
    ) in rows.into_iter().take(50)
    {
        let role_rows =
            sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
                .bind(&id)
                .fetch_all(&state.db)
                .await
                .map_err(|_| ApiError::internal("list user roles"))?;
        let roles = role_rows
            .into_iter()
            .filter_map(|(r,)| AdminRole::from_db_str(&r).map(ApiAdminRole::from))
            .collect();

        let locked = locked_until
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .map(|ts| ts > now_unix)
            .unwrap_or(false);

        items.push(AdminUserListItemDto {
            id,
            login_id,
            name: name.unwrap_or_default(),
            department_id: dept.unwrap_or_default(),
            status: UserStatus::from_db_str(&status_str)
                .unwrap_or(UserStatus::Deleted)
                .into(),
            version,
            locked,
            skill_access: skill_access_revoked_at.is_none(),
            roles,
            last_login_at,
            created_at,
        });
    }

    let next_cursor = if has_more {
        items.last().map(|u| encode_cursor(&u.created_at, &u.id))
    } else {
        None
    };

    Ok(Json(AdminUserListResponse { items, next_cursor }))
}

/// Returns detailed user info, status history, devices, and active sessions.
#[utoipa::path(
    get,
    path = "/admin/api/users/{id}",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    responses(
        (status = 200, description = "User detail", body = AdminUserDetailResponse),
        (status = 404, description = "User not found", body = ErrorBody)
    )
)]
pub async fn admin_user_detail(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
) -> Result<Json<AdminUserDetailResponse>, ApiError> {
    admin.require_decider(DelegateKind::User)?;
    let detail = load_user_detail(&state, &user_id).await?;
    if !admin.manages(DelegateKind::User) && detail.status != ApiUserStatus::Pending {
        return Err(deputy_pending_only());
    }
    Ok(Json(detail))
}

fn deputy_pending_only() -> ApiError {
    ApiError::forbidden("forbidden", "A deputy approver sees pending signups only")
}

async fn load_user_detail(
    state: &AppState,
    user_id: &str,
) -> Result<AdminUserDetailResponse, ApiError> {
    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            i64,
            i64,
            i64,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        r#"SELECT id, login_id, name, department_id, purpose, extra_json, status, version,
                  must_change_password, failed_count, locked_until, approved_by, approved_at,
                  last_login_at, created_at
           FROM users WHERE id = ?"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load user detail"))?;

    let Some((
        id,
        login_id,
        name,
        dept,
        purpose,
        extra_json,
        status_str,
        version,
        must_change_pw,
        failed_count,
        locked_until,
        approved_by,
        approved_at,
        last_login_at,
        created_at,
    )) = row
    else {
        return Err(ApiError::not_found());
    };

    let role_rows =
        sqlx::query_as::<_, (String,)>("SELECT role FROM admin_roles WHERE user_id = ?")
            .bind(user_id)
            .fetch_all(&state.db)
            .await
            .map_err(|_| ApiError::internal("detail roles"))?;
    let roles = role_rows
        .into_iter()
        .filter_map(|(r,)| AdminRole::from_db_str(&r).map(ApiAdminRole::from))
        .collect();

    let hist_rows = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        r#"SELECT id, from_status, to_status, reason, actor_id, created_at
           FROM user_status_history WHERE user_id = ? ORDER BY created_at DESC"#,
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail status history"))?;
    let status_history = hist_rows
        .into_iter()
        .map(
            |(id, from_status, to_status, reason, actor_id, created_at)| UserStatusHistoryItemDto {
                id,
                from_status,
                to_status,
                reason,
                actor_id,
                created_at,
            },
        )
        .collect();

    let dev_rows = sqlx::query_as::<_, (String, String, String, String, String, Option<String>)>(
        "SELECT id, name, os, app_version, last_seen_at, revoked_at FROM devices WHERE user_id = ?",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail devices"))?;
    let devices = dev_rows
        .into_iter()
        .map(
            |(id, name, os, app_version, last_seen_at, revoked_at)| DeviceSummaryDto {
                id,
                name,
                os,
                app_version,
                last_seen_at,
                revoked_at,
            },
        )
        .collect();

    let now_unix = state.clock.now_unix();
    let sess_rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT id, device_id, expires_at FROM app_sessions WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail sessions"))?;
    let active_sessions = sess_rows
        .into_iter()
        .filter(|(_, _, exp)| exp.parse::<i64>().unwrap_or(0) > now_unix)
        .map(|(id, device_id, expires_at)| SessionSummaryDto {
            id,
            device_id,
            expires_at,
        })
        .collect();

    let (skill_access_changed_at, skill_access_reason): (Option<String>, Option<String>) =
        sqlx::query_as(
            "SELECT skill_access_revoked_at, skill_access_revoked_reason FROM users WHERE id = ?",
        )
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("detail skill access"))?;

    let extra = extra_json.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    Ok(AdminUserDetailResponse {
        id,
        login_id,
        name: name.unwrap_or_default(),
        department_id: dept.unwrap_or_default(),
        purpose: purpose.unwrap_or_default(),
        extra,
        status: UserStatus::from_db_str(&status_str)
            .unwrap_or(UserStatus::Deleted)
            .into(),
        version,
        must_change_password: must_change_pw != 0,
        failed_count,
        locked_until,
        approved_by,
        approved_at,
        last_login_at,
        created_at,
        skill_access: skill_access_changed_at.is_none(),
        skill_access_reason,
        skill_access_changed_at,
        roles,
        status_history,
        devices,
        active_sessions,
    })
}

/// Updates a user's name, department, or extra profile fields while preserving sessions and ownership.
#[utoipa::path(
    patch,
    path = "/admin/api/users/{id}",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminUserUpdateRequest,
    responses(
        (status = 200, description = "User updated", body = AdminUserDetailResponse),
        (status = 403, description = "Forbidden or privilege escalation blocked", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_user_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminUserUpdateRequest>,
) -> Result<Json<AdminUserDetailResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();

    let valid_name = match req.name.as_deref() {
        Some(n) => Some(validate_name(n)?),
        None => None,
    };

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin update user tx"))?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    if let Some(ref dept_id) = req.department_id {
        let dept_exists =
            sqlx::query_as::<_, (i64,)>("SELECT active FROM departments WHERE id = ?")
                .bind(dept_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("check department"))?;
        if dept_exists != Some((1,)) {
            return Err(ApiError::bad_request(
                "invalid_department",
                "Department does not exist or is inactive",
            ));
        }
    }

    let extra_str = req.extra.as_ref().map(|v| v.to_string());
    let updated = sqlx::query(
        r#"UPDATE users
           SET name = COALESCE(?, name),
               department_id = COALESCE(?, department_id),
               extra_json = COALESCE(?, extra_json),
               version = version + 1
           WHERE id = ? AND version = ? AND status != 'DELETED'"#,
    )
    .bind(&valid_name)
    .bind(&req.department_id)
    .bind(&extra_str)
    .bind(&user_id)
    .bind(req.version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update user profile"))?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "version_conflict",
            "User version mismatch or user does not exist",
        ));
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.update",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "departmentId": req.department_id })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit user update"))?;

    load_user_detail(&state, &user_id).await.map(Json)
}

async fn transition_user_status(
    state: &AppState,
    admin: &AdminAuth,
    user_id: &str,
    target_status: UserStatus,
    version: i64,
    reason: Option<String>,
    action_name: &str,
) -> Result<(), ApiError> {
    let full = admin.manages(DelegateKind::User);
    if !full {
        // Only the actions that decide a pending signup are open to deputy approvers.
        if !matches!(
            action_name,
            "user.approve" | "user.reject" | "user.bulk_approve"
        ) {
            return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
        }
        admin.require_decider(DelegateKind::User)?;
    }
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin transition tx"))?;

    // Writing first takes the write lock: of two concurrent decisions the second then reads the
    // committed state and gets a version conflict, instead of failing to upgrade its snapshot.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock user for transition"))?;
    let row = sqlx::query_as::<_, (String, i64)>("SELECT status, version FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("fetch user for transition"))?;

    let Some((current_status_str, current_version)) = row else {
        return Err(ApiError::not_found());
    };
    let current_status = UserStatus::from_db_str(&current_status_str)
        .ok_or_else(|| ApiError::internal("invalid db status"))?;

    if current_version != version {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently; reload and retry",
        ));
    }
    if !full && current_status != UserStatus::Pending {
        return Err(deputy_pending_only());
    }
    validate_status_transition(current_status, target_status)?;

    let target_roles = load_user_roles_tx(&mut tx, user_id).await?;
    let removes_sysadmin = target_status == UserStatus::Revoked;
    let other_sysadmins = if removes_sysadmin {
        count_other_active_system_admins_tx(&mut tx, user_id).await?
    } else {
        1
    };
    if full {
        check_admin_target_mutation(
            &admin.user_id,
            &admin.roles,
            user_id,
            &target_roles,
            removes_sysadmin,
            other_sysadmins,
        )?;
    } else if user_id == admin.user_id {
        return Err(DomainError::SelfActionForbidden.into());
    }
    require_may_modify_tx(&mut tx, admin, user_id, &target_roles, now_unix).await?;

    let (approved_by, approved_at, rejection_reason) = match target_status {
        UserStatus::Active => (Some(admin.user_id.as_str()), Some(now_iso.as_str()), None),
        UserStatus::Rejected => (None, None, reason.as_deref()),
        _ => (None, None, None),
    };

    let updated = sqlx::query(
        r#"UPDATE users
           SET status = ?,
               approved_by = COALESCE(?, approved_by),
               approved_at = COALESCE(?, approved_at),
               rejection_reason = ?,
               version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(target_status.as_db_str())
    .bind(approved_by)
    .bind(approved_at)
    .bind(rejection_reason)
    .bind(user_id)
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update user status"))?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently",
        ));
    }

    if target_status == UserStatus::Revoked {
        let now_str = now_unix.to_string();
        sqlx::query(
            "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'account_revoked', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
        )
        .bind(&now_str)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("revoke app sessions"))?;

        sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("revoke admin sessions"))?;

        release_all_tx(
            &mut tx,
            now_unix,
            &admin.user_id,
            user_id,
            "account_revoked",
        )
        .await?;
    }

    let hist_id = generate_prefixed_id("ush");
    sqlx::query(
        r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&hist_id)
    .bind(user_id)
    .bind(current_status.as_db_str())
    .bind(target_status.as_db_str())
    .bind(&reason)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert user_status_history"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        action_name,
        "user",
        Some(user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "from": current_status.as_db_str(),
            "to": target_status.as_db_str(),
            "reason": reason,
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit status transition"))?;
    Ok(())
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/approve",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User approved"),
        (status = 409, description = "Version or transition conflict", body = ErrorBody)
    )
)]
pub async fn admin_user_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    transition_user_status(
        &state,
        &admin,
        &user_id,
        UserStatus::Active,
        req.version,
        req.reason,
        "user.approve",
    )
    .await?;
    Ok(StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/reject",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User rejected"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 409, description = "Version or transition conflict", body = ErrorBody)
    )
)]
pub async fn admin_user_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    transition_user_status(
        &state,
        &admin,
        &user_id,
        UserStatus::Rejected,
        req.version,
        Some(reason),
        "user.reject",
    )
    .await?;
    Ok(StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/revoke",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User revoked and sessions terminated"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 409, description = "Version, transition, or guard conflict", body = ErrorBody)
    )
)]
pub async fn admin_user_revoke(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    transition_user_status(
        &state,
        &admin,
        &user_id,
        UserStatus::Revoked,
        req.version,
        Some(reason),
        "user.revoke",
    )
    .await?;
    Ok(StatusCode::OK)
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/reinstate",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User reinstated"),
        (status = 409, description = "Version or transition conflict", body = ErrorBody)
    )
)]
pub async fn admin_user_reinstate(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    transition_user_status(
        &state,
        &admin,
        &user_id,
        UserStatus::Active,
        req.version,
        req.reason,
        "user.reinstate",
    )
    .await?;
    Ok(StatusCode::OK)
}

/// Approves multiple pending users with per-item optimistic lock outcomes.
#[utoipa::path(
    post,
    path = "/admin/api/users/bulk-approve",
    tag = "admin-users",
    request_body = BulkApproveRequest,
    responses(
        (status = 200, description = "Per-user approval outcomes", body = BulkApproveResponse)
    )
)]
pub async fn admin_users_bulk_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<BulkApproveRequest>,
) -> Result<Json<BulkApproveResponse>, ApiError> {
    admin.require_decider(DelegateKind::User)?;
    let mut results = Vec::with_capacity(req.items.len());
    for item in req.items {
        match transition_user_status(
            &state,
            &admin,
            &item.user_id,
            UserStatus::Active,
            item.version,
            None,
            "user.bulk_approve",
        )
        .await
        {
            Ok(()) => results.push(BulkApproveResultItemDto {
                user_id: item.user_id,
                ok: true,
                error_code: None,
            }),
            Err(err) => results.push(BulkApproveResultItemDto {
                user_id: item.user_id,
                ok: false,
                error_code: Some(err.body.code),
            }),
        }
    }
    Ok(Json(BulkApproveResponse { results }))
}

/// Permanently deletes a user (SystemAdmin + recent reauth required), handling skill/artifact
/// transfer or disposal, wiping PII, and reserving the login ID via HMAC.
#[utoipa::path(
    delete,
    path = "/admin/api/users/{id}",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminUserDeleteRequest,
    responses(
        (status = 204, description = "User deleted"),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 409, description = "Version conflict or last SystemAdmin protected", body = ErrorBody)
    )
)]
pub async fn admin_user_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminUserDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let now_iso = format_unix_utc(now_unix);
    let now_str = now_unix.to_string();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin delete user tx"))?;

    let row = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT login_id, status, version FROM users WHERE id = ?",
    )
    .bind(&user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("delete user lookup"))?;

    let Some((login_id, current_status_str, current_version)) = row else {
        return Err(ApiError::not_found());
    };
    let current_status = UserStatus::from_db_str(&current_status_str)
        .ok_or_else(|| ApiError::internal("invalid db status"))?;
    if current_version != req.version {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently",
        ));
    }
    validate_status_transition(current_status, UserStatus::Deleted)?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    let other_sysadmins = count_other_active_system_admins_tx(&mut tx, &user_id).await?;
    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &target_roles,
        true,
        other_sysadmins,
    )?;

    // Ciphertext of disposed artifacts is removed once the deletion commits.
    let mut disposed_blobs: Vec<String> = Vec::new();

    // Apply explicit skill & artifact disposition before deleting user.
    match req.asset_disposition {
        AssetDisposition::Transfer => {
            let transfer_to = req.transfer_to_user_id.as_deref().ok_or_else(|| {
                ApiError::bad_request(
                    "validation_error",
                    "transferToUserId is required when assetDisposition is 'transfer'",
                )
            })?;
            if transfer_to == user_id {
                return Err(ApiError::bad_request(
                    "validation_error",
                    "Cannot transfer assets to the deleted user",
                ));
            }
            let target_active =
                sqlx::query_as::<_, (String,)>("SELECT status FROM users WHERE id = ?")
                    .bind(transfer_to)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("check transfer target"))?;
            if target_active.as_ref().map(|(s,)| s.as_str()) != Some("ACTIVE") {
                return Err(ApiError::bad_request(
                    "invalid_transfer_target",
                    "Asset transfer target must be an ACTIVE user",
                ));
            }
            sqlx::query("UPDATE skills SET owner_id = ?, version = version + 1 WHERE owner_id = ? AND deleted_at IS NULL")
                .bind(transfer_to)
                .bind(&user_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("transfer skills"))?;
            sqlx::query(
                "UPDATE artifacts SET owner_id = ? WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(transfer_to)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("transfer artifacts"))?;
        }
        AssetDisposition::Dispose => {
            sqlx::query(
                r#"UPDATE skill_shares SET revoked_at = ?, version = version + 1
                   WHERE revoked_at IS NULL
                     AND skill_id IN (SELECT id FROM skills WHERE owner_id = ? AND deleted_at IS NULL)"#,
            )
            .bind(&now_iso)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("revoke shares of disposed skills"))?;
            let disposed_skills = sqlx::query_as::<_, (String,)>(
                "SELECT id FROM skills WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&user_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("list skills to dispose"))?;
            for (skill_id,) in disposed_skills {
                record_skill_deletion_tx(
                    &mut tx,
                    now_unix,
                    &skill_id,
                    &admin.user_id,
                    ReviewAction::Deleted,
                    Some(&reason),
                )
                .await?;
            }
            sqlx::query(
                "UPDATE skills SET status = 'DELETED', deleted_at = ?, version = version + 1 WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&now_iso)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("dispose skills"))?;
            disposed_blobs = sqlx::query_as::<_, (String,)>(
                "SELECT blob_sha256 FROM artifacts WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&user_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("list artifact blobs to dispose"))?
            .into_iter()
            .map(|(sha,)| sha)
            .collect();
            sqlx::query(
                "UPDATE artifacts SET deleted_at = ? WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&now_iso)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("dispose artifacts"))?;
        }
    }

    // Reserve login_id HMAC so the same login ID can never be re-registered.
    let login_hmac = hmac_login_id(state.hmac_secret.as_ref(), &login_id)
        .map_err(|_| ApiError::internal("hmac login_id on delete"))?;
    sqlx::query(
        "INSERT OR IGNORE INTO reserved_login_ids (login_id_hmac, deleted_at) VALUES (?, ?)",
    )
    .bind(&login_hmac)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert reserved_login_ids"))?;

    // Wipe PII and credentials; keep internal user_id for immutable audit trail.
    let tombstone_login = format!("deleted_{user_id}");
    sqlx::query(
        r#"UPDATE users
           SET login_id = ?,
               password_hash = NULL,
               name = NULL,
               department_id = NULL,
               purpose = NULL,
               extra_json = NULL,
               rejection_reason = NULL,
               status = 'DELETED',
               must_change_password = 0,
               temp_password_expires_at = NULL,
               deleted_at = ?,
               version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(&tombstone_login)
    .bind(&now_iso)
    .bind(&user_id)
    .bind(req.version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("tombstone user"))?;

    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete admin_roles"))?;
    release_all_tx(
        &mut tx,
        now_unix,
        &admin.user_id,
        &user_id,
        "account_deleted",
    )
    .await?;

    sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete admin_sessions"))?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'account_deleted', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&now_str)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke sessions on delete"))?;

    let hist_id = generate_prefixed_id("ush");
    sqlx::query(
        r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
           VALUES (?, ?, ?, 'DELETED', ?, ?, ?)"#,
    )
    .bind(&hist_id)
    .bind(&user_id)
    .bind(current_status.as_db_str())
    .bind(&reason)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert delete history"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.delete",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "reason": reason,
            "assetDisposition": req.asset_disposition,
            "transferToUserId": req.transfer_to_user_id,
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit delete user"))?;

    for blob_sha256 in disposed_blobs {
        let _ = state.blobs.delete_ciphertext(&blob_sha256).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Resets a user's password to a 24h temporary password (displayed once), forces password change,
/// and terminates all active sessions. Never writes the temporary password to logs/audit.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/password-reset",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    responses(
        (status = 200, description = "One-time temporary password issued", body = AdminPasswordResetResponse),
        (status = 403, description = "Forbidden", body = ErrorBody)
    )
)]
pub async fn admin_user_password_reset(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
) -> Result<Json<AdminPasswordResetResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let expires_unix = now_unix + TEMP_PASSWORD_TTL_SECONDS;
    let temp_password = generate_temporary_password();
    let pw_hash =
        hash_password(&temp_password).map_err(|_| ApiError::internal("hash temp password"))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin pw reset tx"))?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &target_roles,
        false,
        1,
    )?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    let updated = sqlx::query(
        r#"UPDATE users
           SET password_hash = ?,
               must_change_password = 1,
               temp_password_expires_at = ?,
               failed_count = 0,
               locked_until = NULL,
               version = version + 1
           WHERE id = ? AND status != 'DELETED'"#,
    )
    .bind(&pw_hash)
    .bind(expires_unix.to_string())
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update temp password"))?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_reset', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke app sessions on pw reset"))?;

    sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("revoke admin sessions on pw reset"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.password_reset",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None, // NEVER record temporary password in audit logs
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit pw reset"))?;

    Ok(Json(AdminPasswordResetResponse {
        temporary_password: temp_password,
        expires_at: format_unix_utc(expires_unix),
    }))
}

/// Clears login failure lockout on a user account.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/unlock",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    responses(
        (status = 200, description = "User unlocked"),
        (status = 403, description = "Forbidden", body = ErrorBody)
    )
)]
pub async fn admin_user_unlock(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin unlock tx"))?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    let updated = sqlx::query(
        "UPDATE users SET failed_count = 0, locked_until = NULL WHERE id = ? AND status != 'DELETED'",
    )
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("unlock user"))?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.unlock",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit unlock"))?;
    Ok(StatusCode::OK)
}

/// Switches a user's skill access on or off (ADR-0011). Switching it off needs a reason.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/skill-access",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminSkillAccessRequest,
    responses(
        (status = 200, description = "Skill access updated"),
        (status = 400, description = "A reason of 1 to 500 characters is required to switch it off", body = ErrorBody),
        (status = 403, description = "Forbidden, own account, or privilege escalation blocked", body = ErrorBody),
        (status = 404, description = "User not found", body = ErrorBody),
        (status = 409, description = "Version conflict, user not active, or already in that state", body = ErrorBody)
    )
)]
pub async fn admin_user_skill_access(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminSkillAccessRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let reason = if req.allowed {
        match req.reason.as_deref().map(str::trim) {
            Some(r) if !r.is_empty() => Some(validate_mandatory_reason(Some(r))?),
            _ => None,
        }
    } else {
        Some(validate_mandatory_reason(req.reason.as_deref())?)
    };

    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill access tx"))?;

    // Writing first takes the write lock, as in status transitions.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock user for skill access"))?;
    let row = sqlx::query_as::<_, (String, i64, Option<String>)>(
        "SELECT status, version, skill_access_revoked_at FROM users WHERE id = ?",
    )
    .bind(&user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("fetch user for skill access"))?;
    let Some((status, current_version, revoked_at)) = row else {
        return Err(ApiError::not_found());
    };

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &target_roles,
        false,
        1,
    )?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    if current_version != req.version {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently; reload and retry",
        ));
    }
    if status != "ACTIVE" {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Skill access can be changed only for an active user",
        ));
    }
    if revoked_at.is_none() == req.allowed {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Skill access is already in that state",
        ));
    }

    let (revoked_at_value, reason_value) = if req.allowed {
        (None, None)
    } else {
        (Some(format_unix_utc(now_unix)), reason.clone())
    };
    let updated = sqlx::query(
        r#"UPDATE users
           SET skill_access_revoked_at = ?, skill_access_revoked_reason = ?, version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(revoked_at_value)
    .bind(reason_value)
    .bind(&user_id)
    .bind(req.version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update skill access"))?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently",
        ));
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if req.allowed {
            "user.skill_access_grant"
        } else {
            "user.skill_access_revoke"
        },
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill access"))?;
    Ok(StatusCode::OK)
}

/// Force-terminates all active app sessions for a user.
#[utoipa::path(
    delete,
    path = "/admin/api/users/{id}/sessions",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    responses((status = 204, description = "All user sessions terminated"))
)]
pub async fn admin_user_revoke_all_sessions(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin revoke sessions tx"))?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'admin_force_logout', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke user sessions"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.sessions_revoke_all",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit revoke sessions"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Force-terminates a specific app session for a user.
#[utoipa::path(
    delete,
    path = "/admin/api/users/{id}/sessions/{session_id}",
    tag = "admin-users",
    params(
        ("id" = String, Path, description = "User ID"),
        ("session_id" = String, Path, description = "Session ID")
    ),
    responses((status = 204, description = "Session terminated"))
)]
pub async fn admin_user_revoke_session(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((user_id, session_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin revoke single session tx"))?;
    // Writing first takes the write lock before the target's permissions are read.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock target user"))?;
    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'admin_force_logout', grace_response_enc = NULL WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&session_id)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke single session"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.session_revoke",
        "session",
        Some(&session_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit revoke single session"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Revokes a device and terminates all app sessions bound to that device.
#[utoipa::path(
    delete,
    path = "/admin/api/users/{id}/devices/{device_id}",
    tag = "admin-users",
    params(
        ("id" = String, Path, description = "User ID"),
        ("device_id" = String, Path, description = "Device ID")
    ),
    responses((status = 204, description = "Device revoked"))
)]
pub async fn admin_user_revoke_device(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((user_id, device_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin revoke device tx"))?;
    // Writing first takes the write lock before the target's permissions are read.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock target user"))?;
    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    sqlx::query(
        "UPDATE devices SET revoked_at = ? WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
    )
    .bind(&now_iso)
    .bind(&device_id)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke device"))?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'device_revoked', grace_response_enc = NULL WHERE device_id = ? AND user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&device_id)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke device sessions"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.device_revoke",
        "device",
        Some(&device_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit revoke device"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Replaces a user's admin roles (SystemAdmin + recent reauth required; self & last-SystemAdmin protected).
#[utoipa::path(
    put,
    path = "/admin/api/users/{id}/roles",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminRoleUpdateRequest,
    responses(
        (status = 200, description = "Admin roles updated"),
        (status = 403, description = "Forbidden or reauth required", body = ErrorBody),
        (status = 409, description = "Version conflict or last SystemAdmin protected", body = ErrorBody)
    )
)]
pub async fn admin_user_update_roles(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    Json(req): Json<AdminRoleUpdateRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let now_iso = format_unix_utc(now_unix);

    let new_roles: HashSet<AdminRole> = req.roles.into_iter().map(AdminRole::from).collect();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin role update tx"))?;

    let row = sqlx::query_as::<_, (String, i64)>("SELECT status, version FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("role update user lookup"))?;
    let Some((status_str, current_version)) = row else {
        return Err(ApiError::not_found());
    };
    if status_str != "ACTIVE" {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Admin roles can only be assigned to ACTIVE users",
        ));
    }
    if current_version != req.version {
        return Err(ApiError::conflict(
            "version_conflict",
            "User version mismatch",
        ));
    }

    let current_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    let removes_sysadmin = current_roles.contains(&AdminRole::SystemAdmin)
        && !new_roles.contains(&AdminRole::SystemAdmin);
    let other_sysadmins = if removes_sysadmin {
        count_other_active_system_admins_tx(&mut tx, &user_id).await?
    } else {
        1
    };

    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &current_roles,
        removes_sysadmin,
        other_sysadmins,
    )?;

    sqlx::query("UPDATE users SET version = version + 1 WHERE id = ? AND version = ?")
        .bind(&user_id)
        .bind(req.version)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("bump version for role update"))?;

    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("clear old roles"))?;

    let mut role_names: Vec<&str> = new_roles.iter().map(|r| r.as_db_str()).collect();
    role_names.sort();
    for role_str in &role_names {
        sqlx::query(
            "INSERT INTO admin_roles (user_id, role, granted_by, granted_at) VALUES (?, ?, ?, ?)",
        )
        .bind(&user_id)
        .bind(role_str)
        .bind(&admin.user_id)
        .bind(&now_iso)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("insert role"))?;
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.roles_update",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "roles": role_names })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit role update"))?;
    Ok(StatusCode::OK)
}

#[utoipa::path(
    get,
    path = "/admin/api/departments",
    tag = "admin-users",
    responses((status = 200, description = "All departments", body = DepartmentListResponse))
)]
pub async fn admin_departments_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<DepartmentListResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let rows = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT id, name, active FROM departments ORDER BY name ASC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list departments"))?;

    let items = rows
        .into_iter()
        .map(|(id, name, active)| DepartmentDto {
            id,
            name,
            active: active != 0,
        })
        .collect();
    Ok(Json(DepartmentListResponse { items }))
}

#[utoipa::path(
    post,
    path = "/admin/api/departments",
    tag = "admin-users",
    request_body = DepartmentCreateRequest,
    responses(
        (status = 201, description = "Department created", body = DepartmentDto),
        (status = 409, description = "Duplicate department name", body = ErrorBody)
    )
)]
pub async fn admin_departments_create(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<DepartmentCreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let name = validate_name(&req.name)?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let id = generate_prefixed_id("dep");

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin dept create tx"))?;
    let res =
        sqlx::query("INSERT INTO departments (id, name, active, created_at) VALUES (?, ?, 1, ?)")
            .bind(&id)
            .bind(&name)
            .bind(&now_iso)
            .execute(&mut *tx)
            .await;
    if let Err(err) = res {
        if err.to_string().contains("UNIQUE") {
            return Err(ApiError::conflict(
                "department_exists",
                "Department name already exists",
            ));
        }
        return Err(ApiError::internal("insert department"));
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "department.create",
        "department",
        Some(&id),
        None,
        "SUCCESS",
        Some(&json!({ "name": name })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit dept create"))?;

    Ok((
        StatusCode::CREATED,
        Json(DepartmentDto {
            id,
            name,
            active: true,
        }),
    ))
}

#[utoipa::path(
    patch,
    path = "/admin/api/departments/{id}",
    tag = "admin-users",
    params(("id" = String, Path, description = "Department ID")),
    request_body = DepartmentUpdateRequest,
    responses(
        (status = 200, description = "Department updated", body = DepartmentDto),
        (status = 404, description = "Department not found", body = ErrorBody)
    )
)]
pub async fn admin_departments_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(dept_id): Path<String>,
    Json(req): Json<DepartmentUpdateRequest>,
) -> Result<Json<DepartmentDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let valid_name = match req.name.as_deref() {
        Some(n) => Some(validate_name(n)?),
        None => None,
    };
    let active_int = req.active.map(|a| if a { 1i64 } else { 0i64 });
    let now_unix = state.clock.now_unix();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin dept update tx"))?;

    let updated = sqlx::query(
        r#"UPDATE departments
           SET name = COALESCE(?, name),
               active = COALESCE(?, active)
           WHERE id = ?"#,
    )
    .bind(&valid_name)
    .bind(active_int)
    .bind(&dept_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            ApiError::conflict("department_exists", "Department name already exists")
        } else {
            ApiError::internal("update department")
        }
    })?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }

    let (id, name, active): (String, String, i64) =
        sqlx::query_as("SELECT id, name, active FROM departments WHERE id = ?")
            .bind(&dept_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reload department"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "department.update",
        "department",
        Some(&id),
        None,
        "SUCCESS",
        Some(&json!({ "name": name, "active": active != 0 })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit dept update"))?;

    Ok(Json(DepartmentDto {
        id,
        name,
        active: active != 0,
    }))
}

#[utoipa::path(
    get,
    path = "/admin/api/settings",
    tag = "admin-system",
    responses((status = 200, description = "Server policy settings", body = AdminSettingsDto))
)]
pub async fn admin_settings_get(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    load_settings(&state.db).await.map(Json)
}

#[utoipa::path(
    put,
    path = "/admin/api/settings",
    tag = "admin-system",
    request_body = AdminSettingsUpdateRequest,
    responses(
        (status = 200, description = "Server policy settings updated", body = AdminSettingsDto),
        (status = 400, description = "Invalid lease TTL or fields", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_settings_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<AdminSettingsUpdateRequest>,
) -> Result<Json<AdminSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    if req.lease_ttl_hours > 168 {
        return Err(ApiError::bad_request(
            "validation_error",
            "leaseTtlHours must be between 0 and 168",
        ));
    }
    if !(1..=MAX_RETENTION_DAYS).contains(&req.retention_days) {
        return Err(ApiError::bad_request(
            "validation_error",
            "retentionDays must be between 1 and 3650",
        ));
    }
    if req.terms_version.trim().is_empty() || req.terms_text.trim().is_empty() {
        return Err(ApiError::bad_request(
            "validation_error",
            "termsVersion and termsText are required",
        ));
    }

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin settings update tx"))?;

    let existing =
        sqlx::query_as::<_, (i64,)>("SELECT version FROM policies WHERE key = 'server_settings'")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check settings version"))?;

    let next_version = match existing {
        Some((cur_ver,)) => {
            if cur_ver != req.version {
                return Err(ApiError::conflict(
                    "version_conflict",
                    "Settings were modified concurrently",
                ));
            }
            cur_ver + 1
        }
        None => {
            if req.version != 1 {
                return Err(ApiError::conflict(
                    "version_conflict",
                    "Initial settings version must be 1",
                ));
            }
            2
        }
    };

    let dto = AdminSettingsDto {
        version: next_version,
        lease_ttl_hours: req.lease_ttl_hours,
        signup_enabled: req.signup_enabled,
        max_pending_signups: req.max_pending_signups.clamp(1, 10_000),
        terms_version: req.terms_version.trim().to_owned(),
        terms_text: req.terms_text.trim().to_owned(),
        auto_delete_enabled: req.auto_delete_enabled,
        retention_days: req.retention_days,
    };
    let val_json =
        serde_json::to_string(&dto).map_err(|_| ApiError::internal("encode settings"))?;

    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at)
           VALUES ('server_settings', ?, ?, ?)
           ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                                          version = excluded.version,
                                          updated_at = excluded.updated_at"#,
    )
    .bind(&val_json)
    .bind(next_version)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("save settings"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "settings.update",
        "policy",
        Some("server_settings"),
        None,
        "SUCCESS",
        Some(&json!({
            "leaseTtlHours": dto.lease_ttl_hours,
            "signupEnabled": dto.signup_enabled,
            "autoDeleteEnabled": dto.auto_delete_enabled,
            "retentionDays": dto.retention_days,
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit settings"))?;
    Ok(Json(dto))
}

#[derive(Debug, Deserialize)]
pub struct AuditLogsQuery {
    pub actor: Option<String>,
    pub target: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

#[utoipa::path(
    get,
    path = "/admin/api/audit-logs",
    tag = "admin-system",
    responses((status = 200, description = "Immutable audit logs", body = AuditLogListResponse))
)]
pub async fn admin_audit_logs_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(q): Query<AuditLogsQuery>,
) -> Result<Json<AuditLogListResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::Auditor])?;
    let (cursor_created_at, cursor_id) = decode_cursor(q.cursor.as_deref())?;

    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json
           FROM audit_logs
           WHERE (?1 IS NULL OR actor_id = ?1)
             AND (?2 IS NULL OR target_id = ?2)
             AND (?3 IS NULL OR created_at >= ?3)
             AND (?4 IS NULL OR created_at <= ?4)
             AND (?5 IS NULL OR created_at < ?5 OR (created_at = ?5 AND id < ?6))
           ORDER BY created_at DESC, id DESC
           LIMIT 51"#,
    )
    .bind(&q.actor)
    .bind(&q.target)
    .bind(&q.from)
    .bind(&q.to)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list audit logs"))?;

    let has_more = rows.len() > 50;
    let items: Vec<AuditLogItemDto> = rows
        .into_iter()
        .take(50)
        .map(
            |(
                id,
                created_at,
                actor_id,
                action,
                target_type,
                target_id,
                client_ip,
                result,
                meta,
            )| {
                AuditLogItemDto {
                    id,
                    created_at,
                    actor_id,
                    action,
                    target_type,
                    target_id,
                    client_ip,
                    result,
                    metadata: meta.and_then(|s| serde_json::from_str(&s).ok()),
                }
            },
        )
        .collect();

    let next_cursor = if has_more {
        items.last().map(|a| encode_cursor(&a.created_at, &a.id))
    } else {
        None
    };

    Ok(Json(AuditLogListResponse { items, next_cursor }))
}

#[utoipa::path(
    get,
    path = "/admin/api/system/status",
    tag = "admin-system",
    responses(
        (status = 200, description = "System runtime status", body = AdminSystemStatusResponse)
    )
)]
pub async fn admin_system_status(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSystemStatusResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::Auditor])?;
    Ok(Json(AdminSystemStatusResponse {
        server_version: SERVER_VERSION.to_owned(),
        db_engine: "sqlite-wal".to_owned(),
        master_key_kid: state.master_keys.active_kid().to_owned(),
        uptime_seconds: state.started_at.elapsed().as_secs(),
    }))
}
