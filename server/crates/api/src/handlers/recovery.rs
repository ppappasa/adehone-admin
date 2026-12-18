//! Finding a forgotten password or login ID on the open pages with the number-matching second
//! factor (issue #83, ADR-0049 decision 7, ADR-0044 decision 6).
//!
//! Nothing here may tell a caller whether an account, a device or a lock exists. A real challenge
//! is made only for an `ACTIVE` account without an admin role that has a registered device and no
//! lock; every other input, and every refusal a real account would show (the re-issue limits, a
//! locked device), gets a **decoy** of the same shape. While a challenge has not expired, the page
//! only ever reads "waiting": a denied, failed or replaced challenge looks like a decoy that is
//! waiting, and all of them end as "expired".

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use synapse_lab_crypto::{generate_prefixed_id, generate_temporary_password, hash_password};
use synapse_lab_domain::format_unix_utc;

use super::admin::TEMP_PASSWORD_TTL_SECONDS;
use crate::auth_extractors::record_audit_tx;
use crate::client_ip::ClientIp;
use crate::dto::*;
use crate::entry_limit::{refuse, Entry};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::AppState;
use crate::two_factor::{
    self, challenge_expires_at, disabled, load_methods, ClosedReason, ConfirmOutcome,
    IssuedChallenge, Purpose,
};

const MAX_LOGIN_ID_CHARS: usize = 64;
const MAX_TEXT_CHARS: usize = 100;
/// The id and secret of a challenge are far shorter than this; anything longer is not one.
const MAX_CONFIRM_FIELD_CHARS: usize = 256;

fn invalid(field: &'static str) -> ApiError {
    ApiError::bad_request("validation_error", format!("Invalid {field}"))
        .with_details(json!({ "field": field }))
}

/// A required text of 1 to `max` characters after trimming. The check looks at the input only, so
/// it cannot depend on whether an account exists.
fn required_text(raw: &str, field: &'static str, max: usize) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > max || trimmed.chars().any(char::is_control) {
        return Err(invalid(field));
    }
    Ok(trimmed.to_owned())
}

fn pending() -> ApiError {
    ApiError::conflict(
        "two_factor_pending",
        "The request has not been approved in the linked client yet",
    )
}

fn expired() -> ApiError {
    ApiError::conflict("two_factor_expired", "The request expired; ask again")
}

fn answer(issued: IssuedChallenge) -> (StatusCode, Json<RecoveryChallengeResponse>) {
    (
        StatusCode::ACCEPTED,
        Json(RecoveryChallengeResponse {
            challenge: RecoveryChallenge {
                id: issued.id,
                code: issued.code.to_string(),
                secret: issued.secret.to_string(),
                expires_at: format_unix_utc(issued.expires_at),
            },
        }),
    )
}

/// Refusals that depend on the account (no device, locked, admin role, re-issue limits).
fn is_account_refusal(err: &ApiError) -> bool {
    matches!(
        err.body.code.as_str(),
        "two_factor_not_available" | "two_factor_device_required" | "too_many_attempts"
    )
}

/// Makes the real challenge for the one candidate account, or a decoy when there is none or when a
/// real account would have been refused for a reason a stranger must not learn.
async fn challenge_for(
    state: &AppState,
    purpose: Purpose,
    candidate: Option<String>,
) -> Result<IssuedChallenge, ApiError> {
    if let Some(user_id) = candidate {
        match two_factor::issue_challenge(state, &user_id, None, purpose, &[], None).await {
            Ok(issued) => return Ok(issued),
            Err(err) if is_account_refusal(&err) => {}
            Err(err) => return Err(err),
        }
    }
    two_factor::issue_decoy(state, purpose).await
}

/// The method switch is the same for everybody, so refusing on it tells nothing about accounts.
async fn require_method_on(state: &AppState) -> Result<(), ApiError> {
    if load_methods(&state.db).await?.app {
        Ok(())
    } else {
        Err(disabled())
    }
}

/// Starts a password recovery: the page shows the number the person types in the linked client.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/password",
    tag = "synapse-lab-recovery",
    request_body = RecoveryPasswordRequest,
    responses(
        (status = 202, description = "A challenge, real or decoy; the page cannot tell which", body = RecoveryChallengeResponse),
        (status = 400, description = "Malformed input", body = ErrorBody),
        (status = 403, description = "The method is switched off (`two_factor_disabled`)", body = ErrorBody),
        (status = 429, description = "Too many attempts from this address, for this ID or overall", body = ErrorBody)
    )
)]
pub async fn v1_recovery_password(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<RecoveryPasswordRequest>,
) -> Result<(StatusCode, Json<RecoveryChallengeResponse>), ApiError> {
    let now = state.clock.now_unix();
    // Before anything is looked up, and counted whether or not the account exists (#97).
    if let Err(blocked) = state.entry_limiter.admit(
        now,
        Entry::PasswordRecovery,
        &client.key(),
        Some(&req.login_id),
    ) {
        return Err(refuse(&state, Entry::PasswordRecovery, &client, blocked).await);
    }
    let login_id =
        required_text(&req.login_id, "loginId", MAX_LOGIN_ID_CHARS)?.to_ascii_lowercase();
    let name = required_text(&req.name, "name", MAX_TEXT_CHARS)?;
    require_method_on(&state).await?;

    let candidate: Option<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE login_id = ? AND name = ? AND status = 'ACTIVE'",
    )
    .bind(&login_id)
    .bind(&name)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("recovery user lookup"))?;
    let issued = challenge_for(&state, Purpose::PasswordRecovery, candidate).await?;
    Ok(answer(issued))
}

/// Starts a login ID recovery.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/login-id",
    tag = "synapse-lab-recovery",
    request_body = RecoveryLoginIdRequest,
    responses(
        (status = 202, description = "A challenge, real or decoy; the page cannot tell which", body = RecoveryChallengeResponse),
        (status = 400, description = "Malformed input", body = ErrorBody),
        (status = 403, description = "The method is switched off (`two_factor_disabled`)", body = ErrorBody),
        (status = 429, description = "Too many attempts from this address, for this name or overall", body = ErrorBody)
    )
)]
pub async fn v1_recovery_login_id(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<RecoveryLoginIdRequest>,
) -> Result<(StatusCode, Json<RecoveryChallengeResponse>), ApiError> {
    let now = state.clock.now_unix();
    if let Err(blocked) =
        state
            .entry_limiter
            .admit(now, Entry::LoginIdRecovery, &client.key(), Some(&req.name))
    {
        return Err(refuse(&state, Entry::LoginIdRecovery, &client, blocked).await);
    }
    let name = required_text(&req.name, "name", MAX_TEXT_CHARS)?;
    let department = match req.department.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => Some(required_text(d, "department", MAX_TEXT_CHARS)?),
    };
    require_method_on(&state).await?;

    // Only a single match is usable: with two, nobody can tell which person is asking.
    let matches: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM users
           WHERE name = ?1 AND status = 'ACTIVE' AND (?2 IS NULL OR department = ?2)
           LIMIT 2"#,
    )
    .bind(&name)
    .bind(&department)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("recovery name lookup"))?;
    let candidate = (matches.len() == 1).then(|| matches[0].clone());
    let issued = challenge_for(&state, Purpose::LoginIdRecovery, candidate).await?;
    Ok(answer(issued))
}

/// The page's confirm, shared by both purposes: the user whose challenge the client approved, or
/// `two_factor_pending` / `two_factor_expired`. Until a challenge expires the page reads only
/// "waiting", whatever happened to it.
async fn confirm(
    state: &AppState,
    purpose: Purpose,
    req: &RecoveryConfirmRequest,
) -> Result<String, ApiError> {
    require_method_on(state).await?;
    let id = required_text(&req.challenge_id, "challengeId", MAX_CONFIRM_FIELD_CHARS)?;
    let secret = required_text(&req.secret, "secret", MAX_CONFIRM_FIELD_CHARS)?;
    match two_factor::confirm_challenge(state, &id, &secret, purpose, None).await? {
        ConfirmOutcome::Approved { user_id, .. } => Ok(user_id),
        ConfirmOutcome::Pending => Err(pending()),
        // Used up: only the page that already received the answer can get here.
        ConfirmOutcome::Closed(ClosedReason::Used) => Err(expired()),
        ConfirmOutcome::Closed(_) => {
            // A refused, failed, replaced or unknown request must not show up as a difference
            // from a decoy, which waits until it expires.
            let now = state.clock.now_unix();
            match challenge_expires_at(&state.db, &id).await? {
                Some(expires_at) if now < expires_at => Err(pending()),
                _ => Err(expired()),
            }
        }
    }
}

/// Shows the temporary password once, after the linked client approved the request.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/password/confirm",
    tag = "synapse-lab-recovery",
    request_body = RecoveryConfirmRequest,
    responses(
        (status = 200, description = "A 24-hour temporary password, shown once; the next sign-in must change it", body = RecoveryPasswordResult),
        (status = 409, description = "Not approved yet (`two_factor_pending`) or over (`two_factor_expired`)", body = ErrorBody)
    )
)]
pub async fn v1_recovery_password_confirm(
    State(state): State<Arc<AppState>>,
    ApiJson(req): ApiJson<RecoveryConfirmRequest>,
) -> Result<Json<RecoveryPasswordResult>, ApiError> {
    let user_id = confirm(&state, Purpose::PasswordRecovery, &req).await?;
    let now = state.clock.now_unix();
    let expires_unix = now + TEMP_PASSWORD_TTL_SECONDS;
    let temp_password = generate_temporary_password();
    let pw_hash =
        hash_password(&temp_password).map_err(|_| ApiError::internal("hash temp password"))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin password recovery tx"))?;
    // The same effect as the administrator's reset. The account is checked again: it may have
    // been revoked or given a role since the request was made.
    let updated = sqlx::query(
        r#"UPDATE users
           SET password_hash = ?,
               must_change_password = 1,
               temp_password_expires_at = ?,
               failed_count = 0,
               locked_until = NULL,
               version = version + 1
           WHERE id = ? AND status = 'ACTIVE'
             AND NOT EXISTS (SELECT 1 FROM admin_roles WHERE user_id = users.id)"#,
    )
    .bind(&pw_hash)
    .bind(expires_unix.to_string())
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update recovered password"))?;
    if updated.rows_affected() == 0 {
        return Err(expired());
    }
    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_reset', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now.to_string())
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke app sessions on password recovery"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&user_id),
        "user.password_recovery",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        // Never the password itself.
        Some(&json!({ "method": "two_factor" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit password recovery"))?;
    Ok(Json(RecoveryPasswordResult {
        temporary_password: temp_password,
        expires_at: format_unix_utc(expires_unix),
    }))
}

/// Shows the login ID once, after the linked client approved the request.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/login-id/confirm",
    tag = "synapse-lab-recovery",
    request_body = RecoveryConfirmRequest,
    responses(
        (status = 200, description = "The login ID, shown once", body = RecoveryLoginIdResult),
        (status = 409, description = "Not approved yet (`two_factor_pending`) or over (`two_factor_expired`)", body = ErrorBody)
    )
)]
pub async fn v1_recovery_login_id_confirm(
    State(state): State<Arc<AppState>>,
    ApiJson(req): ApiJson<RecoveryConfirmRequest>,
) -> Result<Json<RecoveryLoginIdResult>, ApiError> {
    let user_id = confirm(&state, Purpose::LoginIdRecovery, &req).await?;
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin login id recovery tx"))?;
    let login_id: Option<String> = sqlx::query_scalar(
        r#"SELECT login_id FROM users
           WHERE id = ? AND status = 'ACTIVE'
             AND NOT EXISTS (SELECT 1 FROM admin_roles WHERE user_id = users.id)"#,
    )
    .bind(&user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load recovered login id"))?;
    let login_id = login_id.ok_or_else(expired)?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&user_id),
        "user.login_id_recovery",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        // Never the login ID itself.
        Some(&json!({ "method": "two_factor" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit login id recovery"))?;
    Ok(Json(RecoveryLoginIdResult { login_id }))
}

/// The one answer to a request for an administrator's help.
fn received() -> (StatusCode, Json<RecoveryAdminRequestAccepted>) {
    (
        StatusCode::ACCEPTED,
        Json(RecoveryAdminRequestAccepted { received: true }),
    )
}

/// Files one request for an administrator's help, when one may be filed (ADR-0053 decision 2): the
/// account is active, holds no administrator role and has no request waiting. Nothing is told to
/// the caller either way; the only trace of a refusal is none.
async fn file_admin_request(
    state: &AppState,
    kind: &'static str,
    candidate: Option<String>,
) -> Result<(), ApiError> {
    let Some(user_id) = candidate else {
        return Ok(());
    };
    let now = state.clock.now_unix();
    let now_iso = format_unix_utc(now);
    let request_id = generate_prefixed_id("rcv");
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin recovery request tx"))?;
    // The unique index on pending requests keeps one per account; the insert ignores a second.
    let inserted = sqlx::query(
        r#"INSERT OR IGNORE INTO recovery_requests (id, user_id, kind, status, created_at)
           SELECT ?, u.id, ?, 'PENDING', ?
           FROM users u
           WHERE u.id = ? AND u.status = 'ACTIVE'
             AND NOT EXISTS (SELECT 1 FROM admin_roles ar WHERE ar.user_id = u.id)"#,
    )
    .bind(&request_id)
    .bind(kind)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert recovery request"))?;
    if inserted.rows_affected() == 0 {
        return Ok(());
    }
    record_audit_tx(
        &mut tx,
        now,
        // Nobody signed in: whoever typed the name may be someone else.
        None,
        "user.recovery_requested",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "kind": kind, "requestId": request_id })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit recovery request"))
}

/// Files the request after the answer has been sent, so the time the answer takes does not depend
/// on whether anything matched.
fn file_in_background(state: &Arc<AppState>, kind: &'static str, candidate: Option<String>) {
    let guard = state.begin_recovery_request();
    let state = Arc::clone(state);
    tokio::spawn(async move {
        let _guard = guard;
        if let Err(err) = file_admin_request(&state, kind, candidate).await {
            // The caller was told "received"; the log is the only place this shows.
            tracing::warn!(code = %err.body.code, "recovery request could not be filed");
        }
    });
}

/// Asks an administrator for a new password. Works whatever mail or app methods are set up.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/password/admin-request",
    tag = "synapse-lab-recovery",
    request_body = RecoveryPasswordRequest,
    responses(
        (status = 202, description = "Received; the same answer whether or not an account matched", body = RecoveryAdminRequestAccepted),
        (status = 400, description = "Malformed input", body = ErrorBody),
        (status = 429, description = "Too many attempts from this address, for this ID or overall", body = ErrorBody)
    )
)]
pub async fn v1_recovery_password_admin_request(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<RecoveryPasswordRequest>,
) -> Result<(StatusCode, Json<RecoveryAdminRequestAccepted>), ApiError> {
    let now = state.clock.now_unix();
    if let Err(blocked) = state.entry_limiter.admit(
        now,
        Entry::PasswordRecoveryAdmin,
        &client.key(),
        Some(&req.login_id),
    ) {
        return Err(refuse(&state, Entry::PasswordRecoveryAdmin, &client, blocked).await);
    }
    let login_id =
        required_text(&req.login_id, "loginId", MAX_LOGIN_ID_CHARS)?.to_ascii_lowercase();
    let name = required_text(&req.name, "name", MAX_TEXT_CHARS)?;
    let candidate: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM users
           WHERE login_id = ? AND name = ? AND status = 'ACTIVE'
             AND NOT EXISTS (SELECT 1 FROM admin_roles ar WHERE ar.user_id = users.id)"#,
    )
    .bind(&login_id)
    .bind(&name)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("recovery request lookup"))?;
    file_in_background(&state, "PASSWORD", candidate);
    Ok(received())
}

/// Asks an administrator for a forgotten login ID. The administrator hands it over; the server
/// never shows it.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/recovery/login-id/admin-request",
    tag = "synapse-lab-recovery",
    request_body = RecoveryLoginIdRequest,
    responses(
        (status = 202, description = "Received; the same answer whether or not an account matched", body = RecoveryAdminRequestAccepted),
        (status = 400, description = "Malformed input", body = ErrorBody),
        (status = 429, description = "Too many attempts from this address, for this name or overall", body = ErrorBody)
    )
)]
pub async fn v1_recovery_login_id_admin_request(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<RecoveryLoginIdRequest>,
) -> Result<(StatusCode, Json<RecoveryAdminRequestAccepted>), ApiError> {
    let now = state.clock.now_unix();
    if let Err(blocked) = state.entry_limiter.admit(
        now,
        Entry::LoginIdRecoveryAdmin,
        &client.key(),
        Some(&req.name),
    ) {
        return Err(refuse(&state, Entry::LoginIdRecoveryAdmin, &client, blocked).await);
    }
    let name = required_text(&req.name, "name", MAX_TEXT_CHARS)?;
    let department = match req.department.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => Some(required_text(d, "department", MAX_TEXT_CHARS)?),
    };
    // Only a single match is usable: with two, nobody can tell which person is asking.
    let matches: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM users
           WHERE name = ?1 AND status = 'ACTIVE' AND (?2 IS NULL OR department = ?2)
             AND NOT EXISTS (SELECT 1 FROM admin_roles ar WHERE ar.user_id = users.id)
           LIMIT 2"#,
    )
    .bind(&name)
    .bind(&department)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("recovery request name lookup"))?;
    let candidate = (matches.len() == 1).then(|| matches[0].clone());
    file_in_background(&state, "LOGIN_ID", candidate);
    Ok(received())
}
