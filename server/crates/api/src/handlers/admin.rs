use std::collections::HashSet;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderValue, SET_COOKIE};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use synapse_lab_crypto::{
    generate_opaque_token, generate_prefixed_id, generate_temporary_password, hash_password,
    hash_token, hmac_login_id, verify_password,
};
use synapse_lab_domain::{
    check_admin_target_mutation, format_unix_utc, validate_department, validate_email,
    validate_mandatory_reason, validate_name, validate_password, validate_phone,
    validate_status_transition, AdminRole, DelegateKind, DomainError, UserStatus,
};

use crate::auth_extractors::{
    load_settings, record_audit_tx, AdminAuth, PassiveAdminAuth, ADMIN_COOKIE_NAME,
    CONSOLE_IDLE_PRESETS_MINUTES, MAX_RETENTION_DAYS,
};
use crate::client_ip::ClientIp;
use crate::contact::{self, Contact};
use crate::delegation::{active_delegations, release_all_tx, require_may_modify_tx};
use crate::dto::*;
use crate::entry_limit::{refuse, Entry};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::groups::{
    ensure_not_active_group_leader_tx, load_group_ref, load_leader_groups, load_user_groups,
};
use crate::handlers::notifications::{notify_tx, skill_ref};
use crate::lifecycle::{
    deactivate_if_stale, dormant_error, load_inactivity_policy, revoked_for_inactivity,
    touch_activity_tx, InactivityPolicy, INACTIVITY_DAY_PRESETS, INACTIVITY_POLICY_KEY,
};
use crate::pagination::{
    decode_cursor, encode_cursor, merge_pages, parse_choice, parse_timestamp, Keyed, KeyedPage,
    QueueSearch, PAGE_SIZE,
};
use crate::password_check::verify_current_password;
use crate::skill_review::{record_skill_deletion_tx, ReviewAction};
use crate::state::AppState;
use crate::SERVER_VERSION;

pub(crate) const TEMP_PASSWORD_TTL_SECONDS: i64 = 24 * 3600; // 24 hours

/// The session cookie carries no `Max-Age`: a lifetime fixed at sign-in would drop the cookie
/// once it passed even while the administrator keeps working. The server alone enforces the
/// sliding idle timeout (the account's `users.console_idle_minutes`) on every request, and
/// sign-out clears it.
fn build_admin_cookie(token: &str, clear: bool) -> HeaderValue {
    let raw = if clear {
        format!(
            "{ADMIN_COOKIE_NAME}=; Path=/admin/api; HttpOnly; Secure; SameSite=Strict; Max-Age=0"
        )
    } else {
        format!("{ADMIN_COOKIE_NAME}={token}; Path=/admin/api; HttpOnly; Secure; SameSite=Strict")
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

pub(crate) async fn load_user_roles_tx(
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

pub(crate) async fn count_other_active_system_admins_tx(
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

/// Signs a user into the console, setting an `HttpOnly; Secure; SameSite=Strict` cookie.
#[utoipa::path(
    post,
    path = "/admin/api/auth/login",
    tag = "admin-auth",
    request_body = AdminLoginRequest,
    responses(
        (status = 200, description = "Admin cookie session established", body = AdminMeResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 403, description = "The password matched but the account is not approved (`account_pending`, `account_rejected` with `details.reason`, `account_revoked`), or it holds no administrator role", body = ErrorBody)
    )
)]
pub async fn admin_auth_login(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<AdminLoginRequest>,
) -> Result<axum::response::Response, ApiError> {
    // An address that failed too often is refused before any password is hashed (#97). Only
    // failures count. There is no per-account lock here: anybody could then keep an
    // administrator out by typing wrong passwords (ADR-0052 decision 4).
    let now_unix = state.clock.now_unix();
    if let Err(blocked) =
        state
            .entry_limiter
            .check_failures(now_unix, Entry::ConsoleLogin, &client.key())
    {
        return Err(refuse(&state, Entry::ConsoleLogin, &client, blocked).await);
    }
    let result = admin_login_checked(state.clone(), req).await;
    if matches!(&result, Err(e) if e.body.code == "invalid_credentials") {
        state.entry_limiter.record_failure(
            state.clock.now_unix(),
            Entry::ConsoleLogin,
            &client.key(),
        );
    }
    result
}

async fn admin_login_checked(
    state: Arc<AppState>,
    req: AdminLoginRequest,
) -> Result<axum::response::Response, ApiError> {
    let now_unix = state.clock.now_unix();
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    let row = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<String>,
            String,
            i64,
            Option<String>,
        ),
    >(
        "SELECT id, password_hash, name, status, console_idle_minutes, rejection_reason \
         FROM users WHERE login_id = ?",
    )
    .bind(&normalized_login)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin login lookup"))?;

    let Some((user_id, pw_hash_opt, name_opt, status_str, idle_minutes, rejection_reason)) = row
    else {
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

    if status_str == "ACTIVE" && deactivate_if_stale(&state, &user_id).await? {
        return Err(dormant_error(&state, &user_id).await);
    }

    // Everyone signs in here, whatever their menus (ADR-0044). Like the linked client's sign-in,
    // the state of an account that is not approved is told only after the password matched.
    match status_str.as_str() {
        "ACTIVE" => {}
        "PENDING" => {
            return Err(ApiError::forbidden(
                "account_pending",
                "Your account is awaiting administrator approval",
            ));
        }
        "REJECTED" => {
            return Err(ApiError::forbidden(
                "account_rejected",
                "Your signup application was rejected",
            )
            .with_details(json!({ "reason": rejection_reason.unwrap_or_default() })));
        }
        "REVOKED" if revoked_for_inactivity(&state.db, &user_id).await? => {
            return Err(dormant_error(&state, &user_id).await);
        }
        "REVOKED" => {
            return Err(ApiError::forbidden(
                "account_revoked",
                "Your access approval has been revoked",
            ));
        }
        _ => {
            return Err(ApiError::forbidden(
                "account_inactive",
                "Administrator account is not active",
            ));
        }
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
    let leader_groups = load_leader_groups(&state.db, &user_id).await?;
    let member_group_count = load_user_groups(&state.db, &user_id).await?.len() as u64;

    let session_id = generate_prefixed_id("adm");
    let cookie_token = generate_opaque_token();
    let csrf_token = generate_opaque_token();
    let expires_str = (now_unix + idle_minutes * 60).to_string();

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

    touch_activity_tx(&mut tx, &user_id, now_unix).await?;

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

    let avatar = own_avatar(&state, &user_id).await?;
    let body = AdminMeResponse {
        id: user_id,
        login_id: normalized_login,
        name: name_opt.unwrap_or_default(),
        roles,
        delegations: delegation_list(&delegations),
        leader_groups,
        member_group_count,
        csrf_token,
        avatar,
    };

    Ok((
        [(SET_COOKIE, build_admin_cookie(&cookie_token, false))],
        Json(body),
    )
        .into_response())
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

    let avatar = own_avatar(&state, &admin.user_id).await?;
    let leader_groups = load_leader_groups(&state.db, &admin.user_id).await?;
    let member_group_count = admin.member_group_ids.len() as u64;
    Ok(Json(AdminMeResponse {
        id: admin.user_id,
        login_id: admin.login_id,
        name: admin.name,
        roles,
        delegations: delegation_list(&admin.delegations),
        leader_groups,
        member_group_count,
        csrf_token,
        avatar,
    }))
}

/// The avatar the account picked on its account page (`initial` until then).
async fn own_avatar(state: &AppState, user_id: &str) -> Result<String, ApiError> {
    let (avatar,): (String,) = sqlx::query_as("SELECT avatar FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("avatar lookup"))?;
    Ok(avatar)
}

/// Re-authenticates the admin's password for 5 minutes before destructive actions.
///
/// Wrong passwords are counted with the other current-password checks (ADR-0033).
#[utoipa::path(
    post,
    path = "/admin/api/auth/reauth",
    tag = "admin-auth",
    request_body = AdminReauthRequest,
    responses(
        (status = 204, description = "Re-authentication verified for 5 minutes"),
        (status = 401, description = "Invalid password", body = ErrorBody),
        (status = 429, description = "Locked for 15 minutes after five wrong current passwords in a row (`too_many_attempts`, `Retry-After`); shared with the other two current-password checks and kept apart from the app's login lock", body = ErrorBody)
    )
)]
pub async fn admin_auth_reauth(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminReauthRequest>,
) -> Result<StatusCode, ApiError> {
    verify_current_password(&state, &admin.user_id, &req.password).await?;

    let now_unix = state.clock.now_unix();
    sqlx::query("UPDATE admin_sessions SET reauth_at = ? WHERE id = ?")
        .bind(now_unix.to_string())
        .bind(&admin.session_id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("update reauth_at"))?;

    Ok(StatusCode::NO_CONTENT)
}

/// The caller's session as the server holds it now.
async fn admin_session_status(
    state: &AppState,
    admin: &AdminAuth,
) -> Result<AdminSessionResponse, ApiError> {
    let (expires_at,): (String,) =
        sqlx::query_as("SELECT expires_at FROM admin_sessions WHERE id = ?")
            .bind(&admin.session_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("admin session lookup"))?;
    let expires_unix = expires_at.parse::<i64>().unwrap_or(0);
    Ok(AdminSessionResponse {
        idle_minutes: admin.idle_minutes,
        remaining_seconds: (expires_unix - state.clock.now_unix()).max(0),
    })
}

/// Reports how long the session lasts if it stays unused. Checking does not count as use, so it
/// never extends the session.
#[utoipa::path(
    get,
    path = "/admin/api/auth/session",
    tag = "admin-auth",
    responses(
        (status = 200, description = "Idle timeout and the time left", body = AdminSessionResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody)
    )
)]
pub async fn admin_auth_session(
    State(state): State<Arc<AppState>>,
    PassiveAdminAuth(admin): PassiveAdminAuth,
) -> Result<Json<AdminSessionResponse>, ApiError> {
    admin_session_status(&state, &admin).await.map(Json)
}

/// Restarts the idle timeout. The console sends it while the administrator works on screen without
/// any other request, such as typing or scrolling, at most about once a minute.
#[utoipa::path(
    post,
    path = "/admin/api/auth/session/extend",
    tag = "admin-auth",
    responses(
        (status = 200, description = "Idle timeout restarted", body = AdminSessionResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody)
    )
)]
pub async fn admin_auth_session_extend(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSessionResponse>, ApiError> {
    // Authenticating as `AdminAuth` already slid the idle timeout.
    admin_session_status(&state, &admin).await.map(Json)
}

/// Sets the idle timeout of the caller's own console sessions. It applies to this account only, in
/// every browser it is signed in to: this session restarts with the new timeout, and the account's
/// other sessions are cut to it if they would outlive it, or take a longer one on their next use.
#[utoipa::path(
    put,
    path = "/admin/api/auth/idle-timeout",
    tag = "admin-auth",
    request_body = AdminIdleTimeoutUpdateRequest,
    responses(
        (status = 200, description = "Idle timeout changed; this session as it now stands", body = AdminSessionResponse),
        (status = 400, description = "Not one of the presets", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody)
    )
)]
pub async fn admin_auth_idle_timeout_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminIdleTimeoutUpdateRequest>,
) -> Result<Json<AdminSessionResponse>, ApiError> {
    if !CONSOLE_IDLE_PRESETS_MINUTES.contains(&req.idle_minutes) {
        return Err(ApiError::bad_request(
            "validation_error",
            "idleMinutes must be one of 15, 30, 60, 180, 360",
        ));
    }
    let now_unix = state.clock.now_unix();
    let latest_expiry = now_unix + i64::from(req.idle_minutes) * 60;
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin idle timeout tx"))?;

    // A preference of the account holder: `version` guards administrators' edits and stays.
    sqlx::query("UPDATE users SET console_idle_minutes = ? WHERE id = ?")
        .bind(i64::from(req.idle_minutes))
        .bind(&admin.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save idle timeout"))?;
    sqlx::query(
        "UPDATE admin_sessions SET expires_at = ? \
         WHERE user_id = ? AND (id = ? OR CAST(expires_at AS INTEGER) > ?)",
    )
    .bind(latest_expiry.to_string())
    .bind(&admin.user_id)
    .bind(&admin.session_id)
    .bind(latest_expiry)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("apply idle timeout"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "admin.idle_timeout.update",
        "user",
        Some(&admin.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "from": admin.idle_minutes, "to": req.idle_minutes })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit idle timeout"))?;

    Ok(Json(AdminSessionResponse {
        idle_minutes: req.idle_minutes,
        remaining_seconds: latest_expiry - now_unix,
    }))
}

/// Reports when the signed-in account last changed its own password, from the console or the app.
#[utoipa::path(
    get,
    path = "/admin/api/auth/password",
    tag = "admin-auth",
    responses(
        (status = 200, description = "When the account holder last changed the password", body = AdminPasswordStatusResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody)
    )
)]
pub async fn admin_auth_password_status(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminPasswordStatusResponse>, ApiError> {
    let (changed_at,): (Option<String>,) =
        sqlx::query_as("SELECT password_changed_at FROM users WHERE id = ?")
            .bind(&admin.user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("password status lookup"))?;
    Ok(Json(AdminPasswordStatusResponse { changed_at }))
}

/// Changes the signed-in account's own password (issue #45). The password is the account's one
/// password, so it also applies to the app. This console session stays; the account's other
/// console sessions and all its app sessions end. A wrong current password is answered like
/// `reauth`: it is counted with the other current-password checks, five in a row lock them for 15
/// minutes (ADR-0033), and it is not counted toward the app's login lock.
#[utoipa::path(
    post,
    path = "/admin/api/auth/password",
    tag = "admin-auth",
    request_body = AdminPasswordChangeRequest,
    responses(
        (status = 200, description = "Password changed; other sessions ended", body = AdminPasswordStatusResponse),
        (status = 400, description = "Password policy violation or unchanged password", body = ErrorBody),
        (status = 401, description = "Wrong current password (`invalid_credentials`), or admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody),
        (status = 429, description = "Locked for 15 minutes after five wrong current passwords in a row (`too_many_attempts`, `Retry-After`); shared with the other two current-password checks and kept apart from the app's login lock", body = ErrorBody)
    )
)]
pub async fn admin_auth_password_change(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminPasswordChangeRequest>,
) -> Result<Json<AdminPasswordStatusResponse>, ApiError> {
    let old_hash = verify_current_password(&state, &admin.user_id, &req.current_password).await?;
    if req.current_password == req.new_password {
        return Err(ApiError::bad_request(
            "validation_error",
            "New password must differ from current password",
        )
        .with_details(json!({ "field": "newPassword" })));
    }
    validate_password(&req.new_password, &admin.login_id)?;
    let new_hash =
        hash_password(&req.new_password).map_err(|_| ApiError::internal("hash new password"))?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin password change tx"))?;

    // Only over the password that was just verified: a change that landed in between wins, and
    // this one is refused as if the current password were wrong.
    let changed = sqlx::query(
        r#"UPDATE users
           SET password_hash = ?, password_changed_at = ?, must_change_password = 0,
               temp_password_expires_at = NULL, failed_count = 0, locked_until = NULL,
               reauth_failed_count = 0, reauth_locked_until = NULL,
               version = version + 1
           WHERE id = ? AND password_hash = ?"#,
    )
    .bind(&new_hash)
    .bind(&now_iso)
    .bind(&admin.user_id)
    .bind(&old_hash)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update password"))?;
    if changed.rows_affected() == 0 {
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Current password is incorrect",
        ));
    }

    let console_sessions = sqlx::query("DELETE FROM admin_sessions WHERE user_id = ? AND id != ?")
        .bind(&admin.user_id)
        .bind(&admin.session_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("end other console sessions"))?
        .rows_affected();
    let app_sessions = sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_changed', \
         grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&admin.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke app sessions"))?
    .rows_affected();

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "admin.password_change",
        "user",
        Some(&admin.user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "endedConsoleSessions": console_sessions,
            "endedAppSessions": app_sessions,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit password change"))?;

    Ok(Json(AdminPasswordStatusResponse {
        changed_at: Some(now_iso),
    }))
}

/// Categories of preset avatars the console draws (`23` presets each: `01` to `23`).
const AVATAR_CATEGORY_PREFIXES: [&str; 4] = ["face-", "critter-", "geo-", "pixel-"];

/// Accepts `initial` or `<category>-01`..`<category>-23` across the four categories (`93` IDs total).
/// The server keeps only the ID; the console draws every avatar as inline SVG.
fn is_valid_avatar_id(id: &str) -> bool {
    if id == "initial" {
        return true;
    }
    AVATAR_CATEGORY_PREFIXES.iter().any(|prefix| {
        let Some(suffix) = id.strip_prefix(prefix) else {
            return false;
        };
        suffix.len() == 2
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && matches!(suffix.parse::<u8>(), Ok(1..=23))
    })
}

/// Activity entries per page of the account page.
const ACTIVITY_PAGE_SIZE: usize = 10;

/// The longest reason an activity entry carries; reasons are capped at this many characters when
/// the audit entry holds more.
const ACTIVITY_REASON_MAX_CHARS: usize = 500;

/// What an activity entry may show beyond the action itself, taken from the audit entry's
/// metadata by an allowlist: field names that changed (never their values), the before and after
/// of the account's own avatar and idle timeout, the account's own sessions ended by a password
/// change, and the reason the account typed. Anything else in the metadata (other accounts' IDs,
/// roles, names, scan findings) stays out.
fn activity_details(action: &str, metadata: Option<&str>) -> Vec<AdminActivityDetailDto> {
    let Some(meta) = metadata.and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok())
    else {
        return Vec::new();
    };
    let detail = |key: &str, value: String| AdminActivityDetailDto {
        key: key.to_owned(),
        value,
    };
    let scalar = |key: &str| match meta.get(key) {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let mut out = Vec::new();
    match action {
        "admin.account.update" | "user.update" => {
            let changed: Vec<&str> = [
                ("nameChanged", "name"),
                ("emailChanged", "email"),
                ("phoneChanged", "phone"),
                ("departmentChanged", "department"),
            ]
            .into_iter()
            .filter(|(flag, _)| meta.get(*flag) == Some(&serde_json::Value::Bool(true)))
            .map(|(_, name)| name)
            .collect();
            if !changed.is_empty() {
                out.push(detail("changed", changed.join(",")));
            }
        }
        "admin.avatar.update" | "admin.idle_timeout.update" => {
            if let (Some(from), Some(to)) = (scalar("from"), scalar("to")) {
                out.push(detail("from", from));
                out.push(detail("to", to));
            }
        }
        "admin.password_change" => {
            for key in ["endedConsoleSessions", "endedAppSessions"] {
                if let Some(count) = meta.get(key).and_then(serde_json::Value::as_u64) {
                    out.push(detail(key, count.to_string()));
                }
            }
        }
        _ => {}
    }
    // The reason the account typed for a decision, on any action that records one.
    if let Some(reason) = meta
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|r| !r.is_empty())
    {
        out.push(detail(
            "reason",
            reason.chars().take(ACTIVITY_REASON_MAX_CHARS).collect(),
        ));
    }
    out
}

/// The signed-in account's own details for its account page (issue #62): name, email and phone in
/// full, the avatar, and the groups it belongs to. Reading one's own details leaves no audit
/// entry, as with the app's `/me` (ADR-0026).
#[utoipa::path(
    get,
    path = "/admin/api/auth/account",
    tag = "admin-auth",
    responses(
        (status = 200, description = "The account's own details", body = AdminAccountResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody)
    )
)]
pub async fn admin_auth_account(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminAccountResponse>, ApiError> {
    load_own_account(&state, &admin.user_id).await.map(Json)
}

/// `login_id, name, department, contact_sealed, avatar, reauth_locked_until, email_verified_mac`
/// of the signed-in account.
type OwnAccountRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
);

pub(crate) async fn load_own_account(
    state: &AppState,
    user_id: &str,
) -> Result<AdminAccountResponse, ApiError> {
    let (login_id, name, department, sealed, avatar, locked_until, verified_mark): OwnAccountRow =
        sqlx::query_as(
            "SELECT login_id, name, department, contact_sealed, avatar, reauth_locked_until, \
                email_verified_mac \
         FROM users WHERE id = ?",
        )
        .bind(user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("account lookup"))?;
    let own =
        contact::open(state, &contact::user_aad(user_id), sealed.as_deref())?.unwrap_or_default();
    let groups = load_user_groups(&state.db, user_id).await?;
    let email_verification =
        super::email_verification::state_of(state, user_id, &own, verified_mark.as_deref()).await?;
    Ok(AdminAccountResponse {
        id: user_id.to_owned(),
        login_id,
        name,
        department,
        email_verification,
        email: own.email.clone(),
        phone: own.phone.clone(),
        avatar,
        groups,
        password_check_locked_seconds: locked_until
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .map(|until| until - state.clock.now_unix())
            .filter(|left| *left > 0)
            .map(|left| left as u64),
    })
}

/// Changes the signed-in account's own name, email, phone number or department (issues #62 and
/// #74). The current password is checked first and counted like `reauth`'s (five wrong in a row
/// lock the check for 15 minutes, ADR-0033), not toward the app's login lock. Values follow the
/// signup rules; email and phone are sealed again together. It bumps `version` so an
/// administrator's concurrent edit is refused, and writes `admin.account.update` with which
/// fields changed, never their values.
#[utoipa::path(
    patch,
    path = "/admin/api/auth/account",
    tag = "admin-auth",
    request_body = AdminAccountUpdateRequest,
    responses(
        (status = 200, description = "Details changed; the account as it now stands", body = AdminAccountResponse),
        (status = 400, description = "A value breaks the signup rules, or nothing changes", body = ErrorBody),
        (status = 401, description = "Wrong current password (`invalid_credentials`), or admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody),
        (status = 409, description = "Changed elsewhere meanwhile", body = ErrorBody),
        (status = 429, description = "Locked for 15 minutes after five wrong current passwords in a row (`too_many_attempts`, `Retry-After`); shared with the other two current-password checks and kept apart from the app's login lock", body = ErrorBody)
    )
)]
pub async fn admin_auth_account_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminAccountUpdateRequest>,
) -> Result<Json<AdminAccountResponse>, ApiError> {
    verify_current_password(&state, &admin.user_id, &req.current_password).await?;

    let valid_name = req.name.as_deref().map(validate_name).transpose()?;
    let valid_email = req.email.as_deref().map(validate_email).transpose()?;
    let valid_phone = req.phone.as_deref().map(validate_phone).transpose()?;
    // `None` keeps the department; a blank value clears it (ADR-0015).
    let valid_department = match req.department.as_deref() {
        Some(d) => Some(validate_department(Some(d))?),
        None => None,
    };

    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin account update tx"))?;
    let (version, current_name, current_department, sealed): (
        i64,
        String,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as("SELECT version, name, department, contact_sealed FROM users WHERE id = ?")
        .bind(&admin.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("account update lookup"))?;
    let aad = contact::user_aad(&admin.user_id);
    let mut merged = contact::open(&state, &aad, sealed.as_deref())?.unwrap_or_default();

    // Only what differs counts as a change.
    let name_change = valid_name.filter(|n| *n != current_name);
    let email_change = valid_email.filter(|e| merged.email.as_deref() != Some(e.as_str()));
    let phone_change = valid_phone.filter(|p| merged.phone.as_deref() != Some(p.as_str()));
    let department_change = valid_department.filter(|d| *d != current_department);
    if name_change.is_none()
        && email_change.is_none()
        && phone_change.is_none()
        && department_change.is_none()
    {
        return Err(ApiError::bad_request(
            "validation_error",
            "Nothing to change",
        ));
    }
    let sealed_contact = if email_change.is_some() || phone_change.is_some() {
        if let Some(email) = &email_change {
            merged.email = Some(email.clone());
        }
        if let Some(phone) = &phone_change {
            merged.phone = Some(phone.clone());
        }
        Some(contact::seal(&state, &aad, &merged)?)
    } else {
        None
    };

    let updated = sqlx::query(
        r#"UPDATE users
           SET name = COALESCE(?, name),
               department = CASE WHEN ? THEN ? ELSE department END,
               contact_sealed = COALESCE(?, contact_sealed),
               version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(&name_change)
    .bind(department_change.is_some())
    .bind(department_change.clone().flatten())
    .bind(&sealed_contact)
    .bind(&admin.user_id)
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update own account"))?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "version_conflict",
            "The account was changed elsewhere; reload and try again",
        ));
    }

    if email_change.is_some() {
        // A code waiting for the old address must not be sent or entered (ADR-0054).
        crate::mail_outbox::discard_for_user_tx(&mut tx, &admin.user_id, now_unix).await?;
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "admin.account.update",
        "user",
        Some(&admin.user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "nameChanged": name_change.is_some(),
            "emailChanged": email_change.is_some(),
            "phoneChanged": phone_change.is_some(),
            "departmentChanged": department_change.is_some(),
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit account update"))?;

    load_own_account(&state, &admin.user_id).await.map(Json)
}

/// Changes the signed-in account's own avatar. Only the listed IDs are accepted. A preference of
/// the account holder: it does not change `version` and is audited like the idle timeout.
#[utoipa::path(
    put,
    path = "/admin/api/auth/avatar",
    tag = "admin-auth",
    request_body = AdminAvatarUpdateRequest,
    responses(
        (status = 200, description = "Avatar changed", body = AdminAvatarResponse),
        (status = 400, description = "Not one of the avatars", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody)
    )
)]
pub async fn admin_auth_avatar_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminAvatarUpdateRequest>,
) -> Result<Json<AdminAvatarResponse>, ApiError> {
    if !is_valid_avatar_id(&req.avatar) {
        return Err(ApiError::bad_request(
            "validation_error",
            "avatar must be one of the listed avatars",
        )
        .with_details(json!({ "field": "avatar" })));
    }
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin avatar tx"))?;
    let (from,): (String,) = sqlx::query_as("SELECT avatar FROM users WHERE id = ?")
        .bind(&admin.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("avatar lookup"))?;
    sqlx::query("UPDATE users SET avatar = ? WHERE id = ?")
        .bind(&req.avatar)
        .bind(&admin.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save avatar"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "admin.avatar.update",
        "user",
        Some(&admin.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "from": from, "to": req.avatar })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit avatar"))?;
    Ok(Json(AdminAvatarResponse { avatar: req.avatar }))
}

#[derive(Debug, Deserialize)]
pub struct AdminActivityQuery {
    pub cursor: Option<String>,
}

/// What the signed-in account has done, newest first, ten at a time. It reads only the account's
/// own audit entries, so every admin role and deputy may call it; unlike `/audit-logs` it returns
/// no metadata and no other accounts' entries.
#[utoipa::path(
    get,
    path = "/admin/api/auth/activity",
    tag = "admin-auth",
    params(("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")),
    responses(
        (status = 200, description = "The account's own activity", body = AdminActivityListResponse),
        (status = 400, description = "Invalid cursor", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody)
    )
)]
pub async fn admin_auth_activity(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(q): Query<AdminActivityQuery>,
) -> Result<Json<AdminActivityListResponse>, ApiError> {
    let (cursor_created_at, cursor_id) = decode_cursor(q.cursor.as_deref())?;
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT l.id, l.created_at, l.action, l.target_type, l.target_id, l.result,
                  COALESCE(tu.login_id, ts.name, tvs.name), l.metadata_json
           FROM audit_logs l
           LEFT JOIN users tu ON l.target_type = 'user' AND tu.id = l.target_id
           LEFT JOIN skills ts ON l.target_type = 'skill' AND ts.id = l.target_id
           LEFT JOIN skill_versions tv ON l.target_type = 'skill_version' AND tv.id = l.target_id
           LEFT JOIN skills tvs ON tvs.id = tv.skill_id
           WHERE l.actor_id = ?1
             AND (?2 IS NULL OR l.created_at < ?2 OR (l.created_at = ?2 AND l.id < ?3))
           ORDER BY l.created_at DESC, l.id DESC
           LIMIT ?4"#,
    )
    .bind(&admin.user_id)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .bind((ACTIVITY_PAGE_SIZE + 1) as i64)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list activity"))?;

    let has_more = rows.len() > ACTIVITY_PAGE_SIZE;
    let items: Vec<AdminActivityItemDto> = rows
        .into_iter()
        .take(ACTIVITY_PAGE_SIZE)
        .map(
            |(id, created_at, action, target_type, target_id, result, target_label, metadata)| {
                AdminActivityItemDto {
                    details: activity_details(&action, metadata.as_deref()),
                    id,
                    created_at,
                    action,
                    target_type,
                    target_id,
                    target_label,
                    result,
                }
            },
        )
        .collect();
    let next_cursor = if has_more {
        items.last().map(|a| encode_cursor(&a.created_at, &a.id))
    } else {
        None
    };
    Ok(Json(AdminActivityListResponse { items, next_cursor }))
}

#[derive(Debug, Deserialize)]
pub struct AdminUsersQuery {
    pub status: Option<String>,
    pub q: Option<String>,
    /// Earliest and latest sign-up time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(rename = "skillAccess")]
    pub skill_access: Option<String>,
    /// `signup` or `resubmit`: a first signup or a resubmission after a rejection.
    pub kind: Option<String>,
    /// Only accounts approved at least once (issue #81, ADR-0039).
    pub managed: Option<bool>,
    pub cursor: Option<String>,
}

/// Whether the account was ever resubmitted after a rejection. A `PENDING` account that was is
/// waiting with a resubmission.
const RESUBMITTED: &str = "EXISTS(SELECT 1 FROM user_status_history rh
                                  WHERE rh.user_id = users.id AND rh.from_status = 'REJECTED')";

/// The user list's filters; the list and its total share them.
///
/// `managed` keeps the accounts approved at least once: it drops pending and rejected signups, and
/// keeps deleted accounts that were approved, so they stay listed for the record.
fn user_filters(managed: bool) -> String {
    let (default_scope, managed_scope) = if managed {
        (
            "(status <> 'DELETED' OR approved_at IS NOT NULL)",
            "approved_at IS NOT NULL",
        )
    } else {
        ("status <> 'DELETED'", "1 = 1")
    };
    format!(
        r#"(status = ?1 OR (?1 IS NULL AND {default_scope}))
             AND {managed_scope}
             AND (?2 IS NULL OR LOWER(login_id) LIKE ?2 OR LOWER(COALESCE(name, '')) LIKE ?2)
             AND (?3 IS NULL OR created_at >= ?3)
             AND (?4 IS NULL OR created_at <= ?4)
             AND (?5 IS NULL OR (?5 = 'blocked') = (skill_access_revoked_at IS NOT NULL))
             AND (?6 IS NULL OR (?6 = 'resubmit') = {RESUBMITTED})
             AND (?7 IS NULL OR requested_group_id IN (SELECT value FROM json_each(?7)))"#
    )
}

/// Lists users with optional status and search query filters, newest first. Deleted accounts are
/// left out unless asked for by status, or unless `managed` is on and they were approved.
#[utoipa::path(
    get,
    path = "/admin/api/users",
    tag = "admin-users",
    params(
        ("status" = Option<String>, Query, description = "`PENDING`, `ACTIVE`, `REJECTED`, `REVOKED` or `DELETED`; every status but `DELETED` when omitted"),
        ("q" = Option<String>, Query, description = "Login ID or name contains this text, ignoring case"),
        ("from" = Option<String>, Query, description = "Earliest sign-up time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest sign-up time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("skillAccess" = Option<String>, Query, description = "`allowed` or `blocked` skill access (ADR-0011)"),
        ("kind" = Option<String>, Query, description = "`signup` (never rejected) or `resubmit` (resubmitted after a rejection); with `status=PENDING`, the kind of request waiting (ADR-0027)"),
        ("managed" = Option<bool>, Query, description = "`true` keeps only accounts approved at least once, so pending and rejected signups are left out; deleted accounts that were approved are then listed too when `status` is omitted (ADR-0039)"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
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
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    if !admin.manages(DelegateKind::User) && query.status.as_deref() != Some("PENDING") {
        return Err(deputy_pending_only());
    }
    let skill_access = parse_choice(
        query.skill_access.as_deref(),
        &["allowed", "blocked"],
        "skillAccess",
    )?;
    let kind = parse_choice(query.kind.as_deref(), &["signup", "resubmit"], "kind")?;
    let search = QueueSearch::parse(
        query.q.as_deref(),
        query.from.as_deref(),
        query.to.as_deref(),
        query.cursor.as_deref(),
    )?;
    let leader_group_filter = if admin.decides(DelegateKind::User) {
        None
    } else {
        let mut ids: Vec<String> = admin.leader_group_ids.iter().cloned().collect();
        ids.sort();
        Some(ids)
    };
    let filter = UserFilter {
        status: query.status.as_deref(),
        skill_access,
        kind,
        managed: query.managed.unwrap_or(false),
        requested_group_ids: leader_group_filter,
    };
    let page = list_users_page(&state, &search, &filter).await?;
    let (items, next_cursor, total) = merge_pages(vec![page]);
    Ok(Json(AdminUserListResponse {
        items,
        next_cursor,
        total,
    }))
}

/// The user list's filters beside the shared search.
pub(crate) struct UserFilter<'a> {
    /// One status; every status but `DELETED` when `None`.
    pub status: Option<&'a str>,
    /// `allowed` or `blocked` skill access.
    pub skill_access: Option<&'a str>,
    /// `signup` or `resubmit`.
    pub kind: Option<&'a str>,
    /// Only accounts approved at least once.
    pub managed: bool,
    /// When set (for group-leader-only callers), restricts rows to signups requesting one of
    /// these active group IDs.
    pub requested_group_ids: Option<Vec<String>>,
}

/// Users past the search's cursor, newest sign-up first, for the user list and the merged user
/// queue (pending sign-ups).
pub(crate) async fn list_users_page(
    state: &AppState,
    search: &QueueSearch<'_>,
    filter: &UserFilter<'_>,
) -> Result<KeyedPage<AdminUserListItemDto>, ApiError> {
    let now_unix = state.clock.now_unix();
    let (cursor_created_at, cursor_id) = &search.cursor;
    let filters = user_filters(filter.managed);
    let group_ids_json = filter
        .requested_group_ids
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| ApiError::internal("encode requested group filter"))?;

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
            bool,
            Option<String>,
            Option<String>,
        ),
    >(&format!(
        r#"SELECT id, login_id, name, department, status, version, locked_until, last_login_at, created_at,
                  skill_access_revoked_at, {RESUBMITTED} AS resubmitted, requested_group_id,
                  revoked_reason
           FROM users
           WHERE {filters}
             AND (?8 IS NULL OR created_at < ?8 OR (created_at = ?8 AND id < ?9))
           ORDER BY created_at DESC, id DESC
           LIMIT ?10"#
    ))
    .bind(filter.status)
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(filter.skill_access)
    .bind(filter.kind)
    .bind(&group_ids_json)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list users"))?;
    let (total,): (i64,) = sqlx::query_as(&format!("SELECT COUNT(*) FROM users WHERE {filters}"))
        .bind(filter.status)
        .bind(&search.q_like)
        .bind(search.from)
        .bind(search.to)
        .bind(filter.skill_access)
        .bind(filter.kind)
        .bind(&group_ids_json)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count users"))?;

    let mut keyed = Vec::with_capacity(rows.len());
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
        resubmitted,
        requested_group_id,
        revoked_reason,
    ) in rows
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

        let requested_group = match requested_group_id.as_deref() {
            Some(gid) => load_group_ref(&state.db, gid).await?,
            None => None,
        };

        let locked = locked_until
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .map(|ts| ts > now_unix)
            .unwrap_or(false);

        keyed.push(Keyed {
            created_at: created_at.clone(),
            id: id.clone(),
            item: AdminUserListItemDto {
                id,
                login_id,
                name: name.unwrap_or_default(),
                department: dept,
                status: UserStatus::from_db_str(&status_str)
                    .unwrap_or(UserStatus::Deleted)
                    .into(),
                revoked_reason: ApiRevokedReason::from_db_str(revoked_reason.as_deref()),
                version,
                locked,
                skill_access: skill_access_revoked_at.is_none(),
                roles,
                last_login_at,
                created_at,
                resubmitted,
                requested_group,
            },
        });
    }
    Ok(KeyedPage {
        rows: keyed,
        total: total.max(0) as u64,
    })
}

/// Counts accounts for the user screen's summary, over accounts approved at least once.
#[utoipa::path(
    get,
    path = "/admin/api/users/summary",
    tag = "admin-users",
    responses(
        (status = 200, description = "Account counts", body = AdminUserSummaryResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody)
    )
)]
pub async fn admin_users_summary(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminUserSummaryResponse>, ApiError> {
    // Deputies decide pending signups only; the summary is for user management.
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    // `locked_until` holds Unix seconds as text, so it is compared as a number.
    let (total, active, revoked, locked, deleted): (i64, i64, i64, i64, i64) = sqlx::query_as(
        r#"SELECT COALESCE(SUM(status <> 'DELETED'), 0),
                  COALESCE(SUM(status = 'ACTIVE'), 0),
                  COALESCE(SUM(status = 'REVOKED'), 0),
                  COALESCE(SUM(status = 'ACTIVE'
                               AND locked_until IS NOT NULL
                               AND CAST(locked_until AS INTEGER) > ?1), 0),
                  COALESCE(SUM(status = 'DELETED'), 0)
           FROM users
           WHERE approved_at IS NOT NULL"#,
    )
    .bind(now_unix)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count users by status"))?;
    let count = |n: i64| n.max(0) as u64;
    Ok(Json(AdminUserSummaryResponse {
        total: count(total),
        active: count(active),
        revoked: count(revoked),
        locked: count(locked),
        deleted: count(deleted),
    }))
}

/// Returns detailed user info, status history, and active sessions.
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
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let detail = load_user_detail(&state, &user_id).await?;
    if !admin.manages(DelegateKind::User) && detail.status != ApiUserStatus::Pending {
        return Err(deputy_pending_only());
    }
    if !admin.decides(DelegateKind::User) {
        let in_led_group = detail
            .requested_group
            .as_ref()
            .is_some_and(|g| admin.leads_group(&g.id));
        if !in_led_group {
            return Err(ApiError::forbidden(
                "forbidden",
                "Group leaders may only view pending applicants for groups they lead",
            ));
        }
    }
    Ok(Json(detail))
}

/// Returns a user's full email and phone number, recording the view in the audit log in the same
/// transaction (ADR-0026). Readable by whoever may read the user detail.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/contact",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    responses(
        (status = 200, description = "Contact details (`Cache-Control: no-store`), view audited as `user.contact_view`", body = ContactRevealResponse),
        (status = 403, description = "Caller may not read this user", body = ErrorBody),
        (status = 404, description = "User not found or deleted", body = ErrorBody)
    )
)]
pub async fn admin_user_contact_reveal(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
) -> Result<Json<ContactRevealResponse>, ApiError> {
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin contact view tx"))?;
    let row: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT status, contact_sealed, requested_group_id FROM users WHERE id = ?")
            .bind(&user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load user contact"))?;
    let Some((status, sealed, requested_group_id)) = row else {
        return Err(ApiError::not_found());
    };
    if status == "DELETED" {
        return Err(ApiError::not_found());
    }
    if !admin.manages(DelegateKind::User) && status != "PENDING" {
        return Err(deputy_pending_only());
    }
    if !admin.decides(DelegateKind::User)
        && !requested_group_id
            .as_deref()
            .is_some_and(|gid| admin.leads_group(gid))
    {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only view contact details of pending applicants for groups they lead",
        ));
    }
    let revealed =
        contact::open(&state, &contact::user_aad(&user_id), sealed.as_deref())?.unwrap_or_default();
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "user.contact_view",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "source": "account" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit contact view"))?;
    Ok(Json(reveal_response(&revealed)))
}

/// The full values, copied out of the zeroizing [`Contact`].
pub(crate) fn reveal_response(contact: &Contact) -> ContactRevealResponse {
    ContactRevealResponse {
        email: contact.email.clone(),
        phone: contact.phone.clone(),
    }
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
        r#"SELECT id, login_id, name, department, contact_sealed, purpose, status, version,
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
        contact_sealed,
        purpose,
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

    let now_unix = state.clock.now_unix();
    let sess_rows = sqlx::query_as::<_, (String, String)>(
        "SELECT id, expires_at FROM app_sessions WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail sessions"))?;
    let active_sessions = sess_rows
        .into_iter()
        .filter(|(_, exp)| exp.parse::<i64>().unwrap_or(0) > now_unix)
        .map(|(id, expires_at)| SessionSummaryDto { id, expires_at })
        .collect();

    let (skill_access_changed_at, skill_access_reason, requested_group_id): (
        Option<String>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT skill_access_revoked_at, skill_access_revoked_reason, requested_group_id FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail skill access"))?;

    let requested_group = match requested_group_id.as_deref() {
        Some(gid) => load_group_ref(&state.db, gid).await?,
        None => None,
    };
    let groups = load_user_groups(&state.db, user_id).await?;
    let (revoked_reason, last_active_at): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT revoked_reason, last_active_at FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("detail activity"))?;

    // A resubmission records a new agreement; the latest one is the one in force. Both can fall
    // in the same second, so insertion order breaks the tie.
    let consent: Option<(String, Option<String>, String)> = sqlx::query_as(
        r#"SELECT terms_version, terms_text, agreed_at FROM user_consents WHERE user_id = ?
           ORDER BY agreed_at DESC, rowid DESC LIMIT 1"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("detail consent"))?;
    // Shown hidden; the full values need the audited reveal below (ADR-0026).
    let (email_masked, phone_masked) =
        contact::open_masked(state, &contact::user_aad(&id), contact_sealed.as_deref())?;
    let (terms_version, terms_text, terms_agreed_at) = match consent {
        Some((version, text, agreed_at)) => (Some(version), text, Some(agreed_at)),
        None => (None, None, None),
    };

    let two_factor_device = sqlx::query_as::<_, (String, i64, Option<i64>, Option<i64>)>(
        "SELECT name, registered_at, last_used_at, locked_until FROM two_factor_devices WHERE user_id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load two-factor device"))?
    .map(|(name, registered_at, last_used_at, locked_until)| {
        let now = state.clock.now_unix();
        AdminTwoFactorDeviceDto {
            name,
            registered_at: format_unix_utc(registered_at),
            last_used_at: last_used_at.map(format_unix_utc),
            locked_until: locked_until.filter(|until| *until > now).map(format_unix_utc),
        }
    });

    Ok(AdminUserDetailResponse {
        id,
        login_id,
        name: name.unwrap_or_default(),
        department: dept,
        email_masked,
        phone_masked,
        purpose: purpose.unwrap_or_default(),
        status: UserStatus::from_db_str(&status_str)
            .unwrap_or(UserStatus::Deleted)
            .into(),
        revoked_reason: ApiRevokedReason::from_db_str(revoked_reason.as_deref()),
        last_active_at,
        version,
        must_change_password: must_change_pw != 0,
        failed_count,
        locked_until,
        approved_by,
        approved_at,
        last_login_at,
        created_at,
        terms_version,
        terms_text,
        terms_agreed_at,
        skill_access: skill_access_changed_at.is_none(),
        skill_access_reason,
        skill_access_changed_at,
        roles,
        requested_group,
        groups,
        status_history,
        active_sessions,
        two_factor_device,
    })
}

/// Updates a user's name, department, email or phone while keeping sessions and ownership.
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
    ApiJson(req): ApiJson<AdminUserUpdateRequest>,
) -> Result<Json<AdminUserDetailResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();

    let valid_name = match req.name.as_deref() {
        Some(n) => Some(validate_name(n)?),
        None => None,
    };
    // `None` keeps the department; a blank value clears it (ADR-0015).
    let department_change = match req.department.as_deref() {
        Some(d) => Some(validate_department(Some(d))?),
        None => None,
    };
    // Email and phone follow the signup rules and cannot be cleared (ADR-0026).
    let valid_email = req.email.as_deref().map(validate_email).transpose()?;
    let valid_phone = req.phone.as_deref().map(validate_phone).transpose()?;
    let contact_changes = valid_email.is_some() || valid_phone.is_some();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin update user tx"))?;

    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now_unix).await?;

    // The sealed pair is replaced as a whole, so a change to one keeps the other (ADR-0026).
    let sealed_contact = if contact_changes {
        let current: Option<(Option<String>,)> =
            sqlx::query_as("SELECT contact_sealed FROM users WHERE id = ?")
                .bind(&user_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("load user contact"))?;
        let aad = contact::user_aad(&user_id);
        let mut merged =
            contact::open(&state, &aad, current.and_then(|(c,)| c).as_deref())?.unwrap_or_default();
        if let Some(email) = &valid_email {
            merged.email = Some(email.clone());
        }
        if let Some(phone) = &valid_phone {
            merged.phone = Some(phone.clone());
        }
        Some(contact::seal(&state, &aad, &merged)?)
    } else {
        None
    };

    let updated = sqlx::query(
        r#"UPDATE users
           SET name = COALESCE(?, name),
               department = CASE WHEN ? THEN ? ELSE department END,
               contact_sealed = COALESCE(?, contact_sealed),
               version = version + 1
           WHERE id = ? AND version = ? AND status != 'DELETED'"#,
    )
    .bind(&valid_name)
    .bind(department_change.is_some())
    .bind(department_change.clone().flatten())
    .bind(&sealed_contact)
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

    if valid_email.is_some() {
        crate::mail_outbox::discard_for_user_tx(&mut tx, &user_id, now_unix).await?;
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
        Some(&json!({
            "nameChanged": valid_name.is_some(),
            "departmentChanged": department_change.is_some(),
            "emailChanged": valid_email.is_some(),
            "phoneChanged": valid_phone.is_some(),
        })),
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
        // Only the actions that decide a pending signup are open to deputy approvers and group leaders.
        if !matches!(
            action_name,
            "user.approve" | "user.reject" | "user.bulk_approve"
        ) {
            return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
        }
        if !admin.can_decide_users() {
            return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
        }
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
    let row = sqlx::query_as::<_, (String, i64, Option<String>)>(
        "SELECT status, version, requested_group_id FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("fetch user for transition"))?;

    let Some((current_status_str, current_version, requested_group_id)) = row else {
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
    if !admin.decides(DelegateKind::User)
        && !requested_group_id
            .as_deref()
            .is_some_and(|gid| admin.leads_group(gid))
    {
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only decide pending applicants for groups they lead",
        ));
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
    if target_status == UserStatus::Revoked {
        ensure_not_active_group_leader_tx(&mut tx, user_id).await?;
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
               revoked_reason = ?,
               version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(target_status.as_db_str())
    .bind(approved_by)
    .bind(approved_at)
    .bind(rejection_reason)
    .bind((target_status == UserStatus::Revoked).then_some("ADMIN"))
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

    if current_status == UserStatus::Pending && target_status == UserStatus::Active {
        if let Some(ref gid) = requested_group_id {
            let group_active: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM groups WHERE id = ? AND deleted_at IS NULL")
                    .bind(gid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("check requested group active"))?;
            if group_active.is_some() {
                sqlx::query(
                    "INSERT OR IGNORE INTO group_members (group_id, user_id, added_by, added_at) VALUES (?, ?, ?, ?)",
                )
                .bind(gid)
                .bind(user_id)
                .bind(&admin.user_id)
                .bind(&now_iso)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("auto-enroll approved user in group"))?;
            }
        }
    }

    if target_status == UserStatus::Active {
        // The inactivity period starts over, and a waiting request for this is fulfilled.
        touch_activity_tx(&mut tx, user_id, now_unix).await?;
        sqlx::query(
            r#"UPDATE user_reactivation_requests
               SET status = 'APPROVED', decided_by = ?, decided_at = ?, closed_at = ?,
                   version = version + 1
               WHERE user_id = ? AND status = 'PENDING'"#,
        )
        .bind(&admin.user_id)
        .bind(&now_iso)
        .bind(&now_iso)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("close reactivation request"))?;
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
            Some(&admin.user_id),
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
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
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
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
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
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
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
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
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
    ApiJson(req): ApiJson<BulkApproveRequest>,
) -> Result<Json<BulkApproveResponse>, ApiError> {
    if !admin.can_decide_users() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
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
    ApiJson(req): ApiJson<AdminUserDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin delete user tx"))?;
    let disposed_blobs = delete_user_tx(
        &mut tx,
        &state,
        &admin,
        now_unix,
        &user_id,
        Some(req.version),
        UserDeletion {
            reason: Some(&reason),
            asset_disposition: req.asset_disposition,
            transfer_to_user_id: req.transfer_to_user_id.as_deref(),
        },
    )
    .await?;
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
    remove_disposed_blobs(&state, disposed_blobs).await;
    Ok(StatusCode::NO_CONTENT)
}

/// How an account is deleted: the decision's reason and what happens to what it owns.
pub(crate) struct UserDeletion<'a> {
    pub reason: Option<&'a str>,
    pub asset_disposition: AssetDisposition,
    pub transfer_to_user_id: Option<&'a str>,
}

/// Removes the ciphertext of disposed artifacts once the deletion has committed.
pub(crate) async fn remove_disposed_blobs(state: &AppState, blobs: Vec<String>) {
    for blob_sha256 in blobs {
        let _ = state.blobs.delete_ciphertext(&blob_sha256).await;
    }
}

/// Deletes an account inside the caller's transaction: transfers or disposes of what it owns,
/// wipes its personal data and credentials, reserves its login ID, ends its sessions, closes a
/// pending deletion request as approved and records the `DELETED` step. The caller writes the
/// audit record. `expected_version` is the account's optimistic lock; an approval passes `None`
/// because the request's version locked the decision instead.
///
/// Returns the ciphertext to remove once the transaction commits.
pub(crate) async fn delete_user_tx(
    tx: &mut Transaction<'_, Sqlite>,
    state: &AppState,
    admin: &AdminAuth,
    now_unix: i64,
    user_id: &str,
    expected_version: Option<i64>,
    deletion: UserDeletion<'_>,
) -> Result<Vec<String>, ApiError> {
    let now_iso = format_unix_utc(now_unix);
    let now_str = now_unix.to_string();
    let reason = deletion.reason;
    let user_id = user_id.to_owned();

    let row = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT login_id, status, version FROM users WHERE id = ?",
    )
    .bind(&user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("delete user lookup"))?;

    let Some((login_id, current_status_str, current_version)) = row else {
        return Err(ApiError::not_found());
    };
    let current_status = UserStatus::from_db_str(&current_status_str)
        .ok_or_else(|| ApiError::internal("invalid db status"))?;
    if expected_version.is_some_and(|expected| expected != current_version) {
        return Err(ApiError::conflict(
            "version_conflict",
            "User was modified concurrently",
        ));
    }
    validate_status_transition(current_status, UserStatus::Deleted)?;

    let target_roles = load_user_roles_tx(tx, &user_id).await?;
    let other_sysadmins = count_other_active_system_admins_tx(tx, &user_id).await?;
    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &target_roles,
        true,
        other_sysadmins,
    )?;
    ensure_not_active_group_leader_tx(tx, &user_id).await?;

    // Ciphertext of disposed artifacts is removed once the deletion commits.
    let mut disposed_blobs: Vec<String> = Vec::new();

    // Apply explicit skill & artifact disposition before deleting user.
    match deletion.asset_disposition {
        AssetDisposition::Transfer => {
            let transfer_to = deletion.transfer_to_user_id.ok_or_else(|| {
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
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(|_| ApiError::internal("check transfer target"))?;
            if target_active.as_ref().map(|(s,)| s.as_str()) != Some("ACTIVE") {
                return Err(ApiError::bad_request(
                    "invalid_transfer_target",
                    "Asset transfer target must be an ACTIVE user",
                ));
            }
            let transferred = sqlx::query_as::<_, (String, String)>(
                "SELECT id, name FROM skills WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&user_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("list skills to transfer"))?;
            sqlx::query("UPDATE skills SET owner_id = ?, version = version + 1 WHERE owner_id = ? AND deleted_at IS NULL")
                .bind(transfer_to)
                .bind(&user_id)
                .execute(&mut **tx)
                .await
                .map_err(|_| ApiError::internal("transfer skills"))?;
            // Only the new owner hears of it; the previous owner's account is being removed.
            for (skill_id, skill_name) in &transferred {
                notify_tx(
                    tx,
                    now_unix,
                    transfer_to,
                    "skill.owner_changed",
                    "스킬 소유자가 변경되었습니다",
                    &format!("{skill_name} 스킬의 소유자로 지정되었습니다."),
                    Some(&skill_ref(skill_id, None)),
                )
                .await?;
            }
            sqlx::query(
                "UPDATE artifacts SET owner_id = ? WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(transfer_to)
            .bind(&user_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("transfer artifacts"))?;
        }
        AssetDisposition::Dispose => {
            let disposed_skills = sqlx::query_as::<_, (String,)>(
                "SELECT id FROM skills WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&user_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("list skills to dispose"))?;
            for (skill_id,) in disposed_skills {
                record_skill_deletion_tx(
                    tx,
                    now_unix,
                    &skill_id,
                    &admin.user_id,
                    ReviewAction::Deleted,
                    reason,
                )
                .await?;
            }
            sqlx::query(
                "UPDATE skills SET status = 'DELETED', deleted_at = ?, version = version + 1 WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&now_iso)
            .bind(&user_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("dispose skills"))?;
            disposed_blobs = sqlx::query_as::<_, (String,)>(
                "SELECT blob_sha256 FROM artifacts WHERE owner_id = ? AND deleted_at IS NULL",
            )
            .bind(&user_id)
            .fetch_all(&mut **tx)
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
            .execute(&mut **tx)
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
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("insert reserved_login_ids"))?;

    // Wipe PII and credentials; keep internal user_id for immutable audit trail.
    let tombstone_login = format!("deleted_{user_id}");
    sqlx::query(
        r#"UPDATE users
           SET login_id = ?,
               password_hash = NULL,
               name = NULL,
               department = NULL,
               contact_sealed = NULL,
               email_verified_mac = NULL,
               email_verified_at = NULL,
               purpose = NULL,
               requested_group_id = NULL,
               rejection_reason = NULL,
               revoked_reason = NULL,
               last_active_at = NULL,
               status = 'DELETED',
               must_change_password = 0,
               temp_password_expires_at = NULL,
               password_changed_at = NULL,
               deleted_at = ?,
               version = version + 1
           WHERE id = ? AND version = ?"#,
    )
    .bind(&tombstone_login)
    .bind(&now_iso)
    .bind(&user_id)
    .bind(current_version)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("tombstone user"))?;

    // A code waiting for the address and a message not yet sent go with the address (ADR-0054).
    crate::mail_outbox::discard_for_user_tx(tx, &user_id, now_unix).await?;

    // The submitted applications are personal data too; the decision steps themselves stay.
    sqlx::query("DELETE FROM signup_applications WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete signup applications"))?;

    sqlx::query("DELETE FROM admin_roles WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete admin_roles"))?;
    // The account row stays as a tombstone, so the second-factor device and its challenges
    // (ADR-0049) are removed here instead of by the foreign key's cascade.
    for sql in [
        "DELETE FROM two_factor_challenges WHERE user_id = ?",
        "DELETE FROM two_factor_devices WHERE user_id = ?",
        "DELETE FROM device_registration_tokens WHERE user_id = ?",
    ] {
        sqlx::query(sql)
            .bind(&user_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("delete two-factor data"))?;
    }
    sqlx::query("DELETE FROM group_members WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete group_members"))?;
    release_all_tx(
        tx,
        now_unix,
        Some(&admin.user_id),
        &user_id,
        "account_deleted",
    )
    .await?;

    sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete admin_sessions"))?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'account_deleted', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&now_str)
    .bind(&user_id)
    .execute(&mut **tx)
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
    .bind(reason)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("insert delete history"))?;

    sqlx::query(
        r#"UPDATE user_reactivation_requests
           SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE user_id = ? AND status = 'PENDING'"#,
    )
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("close reactivation request on delete"))?;
    crate::two_factor::withdraw_pending_reset_tx(tx, &user_id, now_unix).await?;
    sqlx::query(
        r#"UPDATE recovery_requests
           SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE user_id = ? AND status = 'PENDING'"#,
    )
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("close recovery request on delete"))?;

    // A deletion fulfils whatever deletion request the account holder had waiting (ADR-0027).
    sqlx::query(
        r#"UPDATE user_deletion_requests
           SET status = 'APPROVED', decided_by = ?, decision_reason = ?, decided_at = ?,
               closed_at = ?, version = version + 1
           WHERE user_id = ? AND status = 'PENDING'"#,
    )
    .bind(&admin.user_id)
    .bind(reason)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("close deletion request on delete"))?;

    Ok(disposed_blobs)
}

/// What an administrator's password reset does to the account: the temporary password, the forced
/// change, cleared lockouts, and every session ended. Shared by the direct reset and the approval
/// of a recovery request (ADR-0053); the caller audits it in the same transaction.
pub(crate) async fn apply_password_reset_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    pw_hash: &str,
    expires_unix: i64,
    now_unix: i64,
) -> Result<(), ApiError> {
    let updated = sqlx::query(
        r#"UPDATE users
           SET password_hash = ?,
               must_change_password = 1,
               temp_password_expires_at = ?,
               failed_count = 0,
               locked_until = NULL,
               reauth_failed_count = 0,
               reauth_locked_until = NULL,
               version = version + 1
           WHERE id = ? AND status != 'DELETED'"#,
    )
    .bind(pw_hash)
    .bind(expires_unix.to_string())
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("update temp password"))?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_reset', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("revoke app sessions on pw reset"))?;

    sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("revoke admin sessions on pw reset"))?;
    Ok(())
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

    apply_password_reset_tx(&mut tx, &user_id, &pw_hash, expires_unix, now_unix).await?;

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
    ApiJson(req): ApiJson<AdminSkillAccessRequest>,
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

    // The decision history timeline shows the switch next to the account's status steps.
    sqlx::query(
        r#"INSERT INTO user_skill_access_history (id, user_id, action, reason, actor_id, created_at)
           VALUES (?, ?, ?, ?, ?, ?)"#,
    )
    .bind(generate_prefixed_id("usk"))
    .bind(&user_id)
    .bind(if req.allowed {
        "SKILL_ACCESS_GRANTED"
    } else {
        "SKILL_ACCESS_REVOKED"
    })
    .bind(&reason)
    .bind(&admin.user_id)
    .bind(format_unix_utc(now_unix))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill access history"))?;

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
    ApiJson(req): ApiJson<AdminRoleUpdateRequest>,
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
        (status = 400, description = "Invalid fields", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_settings_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminSettingsUpdateRequest>,
) -> Result<Json<AdminSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    for (field, days) in [
        (
            "userApprovalRetentionDays",
            req.user_approval_retention_days,
        ),
        (
            "skillApprovalRetentionDays",
            req.skill_approval_retention_days,
        ),
        (
            "readNotificationRetentionDays",
            req.read_notification_retention_days,
        ),
        (
            "unreadNotificationRetentionDays",
            req.unread_notification_retention_days,
        ),
    ] {
        if !(1..=MAX_RETENTION_DAYS).contains(&days) {
            return Err(ApiError::bad_request(
                "validation_error",
                format!("{field} must be between 1 and {MAX_RETENTION_DAYS}"),
            ));
        }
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
        signup_enabled: req.signup_enabled,
        max_pending_signups: req.max_pending_signups.clamp(1, 10_000),
        auto_delete_enabled: req.auto_delete_enabled,
        user_approval_retention_days: req.user_approval_retention_days,
        skill_approval_retention_days: req.skill_approval_retention_days,
        read_notification_retention_days: req.read_notification_retention_days,
        unread_notification_retention_days: req.unread_notification_retention_days,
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
            "signupEnabled": dto.signup_enabled,
            "autoDeleteEnabled": dto.auto_delete_enabled,
            "userApprovalRetentionDays": dto.user_approval_retention_days,
            "skillApprovalRetentionDays": dto.skill_approval_retention_days,
            "readNotificationRetentionDays": dto.read_notification_retention_days,
            "unreadNotificationRetentionDays": dto.unread_notification_retention_days,
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit settings"))?;
    Ok(Json(dto))
}

/// How long an account may go unused before it becomes inactive (ADR-0047).
#[utoipa::path(
    get,
    path = "/admin/api/settings/inactivity",
    tag = "admin-system",
    responses(
        (status = 200, description = "Inactivity period", body = InactivitySettingsDto),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody)
    )
)]
pub async fn admin_inactivity_settings_get(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<InactivitySettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let policy = load_inactivity_policy(&state.db).await?;
    Ok(Json(InactivitySettingsDto {
        version: policy.version,
        days: policy.days,
    }))
}

/// Changes the period to 15, 30, 60 or 90 days, with a reason and a recent password
/// re-authentication. It applies to existing accounts from the next check.
#[utoipa::path(
    put,
    path = "/admin/api/settings/inactivity",
    tag = "admin-system",
    request_body = InactivitySettingsUpdateRequest,
    responses(
        (status = 200, description = "Period changed", body = InactivitySettingsDto),
        (status = 400, description = "Not one of the periods, or no reason", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_inactivity_settings_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<InactivitySettingsUpdateRequest>,
) -> Result<Json<InactivitySettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    if !INACTIVITY_DAY_PRESETS.contains(&req.days) {
        return Err(ApiError::bad_request(
            "validation_error",
            "days must be 15, 30, 60 or 90",
        ));
    }
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin inactivity settings tx"))?;
    // Writing first takes the write lock, so the version checked is the one replaced.
    sqlx::query("UPDATE policies SET version = version WHERE key = ?")
        .bind(INACTIVITY_POLICY_KEY)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock inactivity settings"))?;
    let current = load_inactivity_policy(&mut *tx).await?;
    if current.version != req.version {
        return Err(ApiError::conflict(
            "version_conflict",
            "Settings were modified concurrently",
        ));
    }
    let next = current.version + 1;
    let value = serde_json::to_string(&InactivityPolicy {
        days: req.days,
        version: next,
    })
    .map_err(|_| ApiError::internal("encode inactivity settings"))?;
    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at) VALUES (?, ?, ?, ?)
           ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                                          version = excluded.version,
                                          updated_at = excluded.updated_at"#,
    )
    .bind(INACTIVITY_POLICY_KEY)
    .bind(&value)
    .bind(next)
    .bind(format_unix_utc(now_unix))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("save inactivity settings"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "settings.inactivity_update",
        "policy",
        Some(INACTIVITY_POLICY_KEY),
        None,
        "SUCCESS",
        Some(&json!({ "days": req.days, "previousDays": current.days, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit inactivity settings"))?;
    Ok(Json(InactivitySettingsDto {
        version: next,
        days: req.days,
    }))
}

#[derive(Debug, Deserialize)]
pub struct AuditLogsQuery {
    pub actor: Option<String>,
    pub target: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub outcome: Option<String>,
    pub q: Option<String>,
    pub cursor: Option<String>,
}

/// The audit list's filters; the list and its total share them. `a` is the acting account.
const AUDIT_FILTERS: &str = r#"(?1 IS NULL OR l.actor_id = ?1)
             AND (?2 IS NULL OR l.target_id = ?2)
             AND (?3 IS NULL OR l.created_at >= ?3)
             AND (?4 IS NULL OR l.created_at <= ?4)
             AND (?5 IS NULL OR (?5 = 'success') = (l.result = 'SUCCESS'))
             AND (?6 IS NULL OR LOWER(COALESCE(a.login_id, '')) LIKE ?6
                  OR LOWER(COALESCE(l.target_id, '')) LIKE ?6)"#;

#[utoipa::path(
    get,
    path = "/admin/api/audit-logs",
    tag = "admin-system",
    params(
        ("actor" = Option<String>, Query, description = "Actor user ID"),
        ("target" = Option<String>, Query, description = "Target ID"),
        ("from" = Option<String>, Query, description = "Earliest time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("outcome" = Option<String>, Query, description = "`success`, or `other` for every result but `SUCCESS`"),
        ("q" = Option<String>, Query, description = "Actor login ID or target ID contains this text, ignoring case"),
        ("cursor" = Option<String>, Query, description = "`nextCursor` of the previous page")
    ),
    responses(
        (status = 200, description = "Immutable audit logs", body = AuditLogListResponse),
        (status = 400, description = "Invalid filter or cursor", body = ErrorBody)
    )
)]
pub async fn admin_audit_logs_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(q): Query<AuditLogsQuery>,
) -> Result<Json<AuditLogListResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::Auditor])?;
    let from = parse_timestamp(q.from.as_deref())?;
    let to = parse_timestamp(q.to.as_deref())?;
    let outcome = parse_choice(q.outcome.as_deref(), &["success", "other"], "outcome")?;
    let q_like =
        q.q.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_ascii_lowercase()));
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
    >(&format!(
        r#"SELECT l.id, l.created_at, l.actor_id, l.action, l.target_type, l.target_id,
                  l.client_ip, l.result, l.metadata_json
           FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE {AUDIT_FILTERS}
             AND (?7 IS NULL OR l.created_at < ?7 OR (l.created_at = ?7 AND l.id < ?8))
           ORDER BY l.created_at DESC, l.id DESC
           LIMIT 51"#
    ))
    .bind(&q.actor)
    .bind(&q.target)
    .bind(from)
    .bind(to)
    .bind(outcome)
    .bind(&q_like)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list audit logs"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM audit_logs l
           LEFT JOIN users a ON a.id = l.actor_id
           WHERE {AUDIT_FILTERS}"#
    ))
    .bind(&q.actor)
    .bind(&q.target)
    .bind(from)
    .bind(to)
    .bind(outcome)
    .bind(&q_like)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count audit logs"))?;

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

    Ok(Json(AuditLogListResponse {
        items,
        next_cursor,
        total: total.max(0) as u64,
    }))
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
        trusted_proxies: state.trusted_proxies().describe(),
        forwarded_header_ignored: state.forwarded_header_ignored(),
    }))
}
