use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, Transaction};
use synapse_lab_crypto::{
    decrypt_content, encrypt_content, generate_opaque_token, generate_prefixed_id, hash_password,
    hash_token, hmac_login_id, verify_password, WrappedKey,
};
use synapse_lab_domain::{
    format_unix_utc, normalize_and_validate_login_id, validate_department, validate_email,
    validate_name, validate_password, validate_phone, validate_purpose, UserStatus,
};

use crate::auth_extractors::{
    extract_bearer_token, load_published_terms, load_settings, record_audit_tx, AppAuth,
};
use crate::client_ip::ClientIp;
use crate::contact::{self, Contact};
use crate::dto::*;
use crate::entry_limit::{refuse, Entry};
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::groups::{
    load_active_group_refs, load_selectable_group_ref, load_user_groups,
};
use crate::lifecycle::{
    deactivate_if_stale, dormant_error, revoked_for_inactivity, touch_activity_tx,
};
use crate::state::AppState;

const ACCESS_TOKEN_TTL_SECONDS: i64 = 10 * 60; // 10 minutes
const REFRESH_GRACE_SECONDS: i64 = 60; // 60 seconds
const PASSWORD_CHANGE_TOKEN_TTL_SECONDS: i64 = 10 * 60; // 10 minutes
const LOCKOUT_MAX_FAILURES: i64 = 5;
const LOCKOUT_DURATION_SECONDS: i64 = 15 * 60; // 15 minutes
const REVOKED_TOKEN_RETENTION_SECONDS: i64 = 30 * 24 * 60 * 60; // 30 days

/// The applicant's details from a signup or resubmission, after validation.
struct SignupProfile {
    name: String,
    department: Option<String>,
    contact: Contact,
    purpose: String,
}

impl SignupProfile {
    /// Validates the fields in the order the form lays them out. Email and phone are optional
    /// (ADR-0043): absent or blank means none, anything else follows the same rules as before.
    /// The purpose stays required.
    fn validate(
        name: &str,
        department: Option<&str>,
        email: Option<&str>,
        phone: Option<&str>,
        purpose: &str,
    ) -> Result<Self, ApiError> {
        fn given(value: Option<&str>) -> Option<&str> {
            value.filter(|v| !v.trim().is_empty())
        }
        Ok(Self {
            name: validate_name(name)?,
            department: validate_department(department)?,
            contact: Contact {
                email: given(email).map(validate_email).transpose()?,
                phone: given(phone).map(validate_phone).transpose()?,
            },
            purpose: validate_purpose(purpose)?,
        })
    }
}

/// Keeps what the applicant submitted with this request step, because a later resubmission
/// overwrites the values on `users` (ADR-0016). The contact details are sealed for this copy
/// (ADR-0026).
async fn insert_signup_application_tx(
    state: &AppState,
    tx: &mut Transaction<'_, Sqlite>,
    history_id: &str,
    user_id: &str,
    profile: &SignupProfile,
    requested_group: Option<&GroupRefDto>,
    created_at: &str,
) -> Result<(), ApiError> {
    let sealed = contact::seal(
        state,
        &contact::application_aad(history_id),
        &profile.contact,
    )?;
    sqlx::query(
        r#"INSERT INTO signup_applications
           (history_id, user_id, name, department, contact_sealed, purpose,
            requested_group_id, requested_group_name, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(history_id)
    .bind(user_id)
    .bind(&profile.name)
    .bind(&profile.department)
    .bind(&sealed)
    .bind(&profile.purpose)
    .bind(requested_group.map(|g| g.id.as_str()))
    .bind(requested_group.map(|g| g.name.as_str()))
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("insert signup application"))?;
    Ok(())
}

pub(crate) async fn issue_app_session_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now_unix: i64,
) -> Result<SessionDto, ApiError> {
    let session_id = generate_prefixed_id("ses");
    let family_id = generate_prefixed_id("fam");
    let access_token = generate_opaque_token();
    let refresh_token = generate_opaque_token();
    let expires_unix = now_unix + ACCESS_TOKEN_TTL_SECONDS;

    sqlx::query(
        r#"INSERT INTO app_sessions
           (id, user_id, access_hash, refresh_hash, family_id, expires_at, revoked_at, revoke_reason)
           VALUES (?, ?, ?, ?, ?, ?, NULL, NULL)"#,
    )
    .bind(&session_id)
    .bind(user_id)
    .bind(hash_token(&access_token))
    .bind(hash_token(&refresh_token))
    .bind(&family_id)
    .bind(expires_unix.to_string())
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("app session insert"))?;

    Ok(SessionDto {
        access_token,
        refresh_token,
        expires_at: expires_unix * 1000,
    })
}

/// Counts one wrong password for login, signup resubmission and password change alike, and locks
/// the account at the fifth. The count is increased in the database, so parallel wrong guesses are
/// all counted instead of overwriting each other.
pub(crate) async fn record_failed_login_attempt(
    state: &AppState,
    user_id: &str,
    now_unix: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"UPDATE users
           SET failed_count = failed_count + 1,
               locked_until = CASE WHEN failed_count + 1 >= ?1 THEN ?2 ELSE NULL END
           WHERE id = ?3"#,
    )
    .bind(LOCKOUT_MAX_FAILURES)
    .bind((now_unix + LOCKOUT_DURATION_SECONDS).to_string())
    .bind(user_id)
    .execute(&state.db)
    .await
    .map_err(|_| ApiError::internal("update failed_count"))?;
    Ok(())
}

/// `429 too_many_attempts` while the account is locked.
pub(crate) fn refuse_while_locked(
    locked_until: Option<&str>,
    now_unix: i64,
) -> Result<(), ApiError> {
    if let Some(lock_unix) = locked_until.and_then(|s| s.parse::<i64>().ok()) {
        if lock_unix > now_unix {
            return Err(ApiError::too_many_attempts((lock_unix - now_unix) as u64));
        }
    }
    Ok(())
}

/// Returns whether signups are open and the privacy terms to agree to.
///
/// The signup form itself is fixed by the contract; only values administrators change at run time
/// and the address of the signup page come from the server (ADR-0015, ADR-0035).
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/signup-settings",
    tag = "synapse-lab-auth",
    responses(
        (status = 200, description = "Signup availability and privacy terms", body = SignupSettingsResponse)
    )
)]
pub async fn v1_signup_settings(
    State(state): State<Arc<AppState>>,
) -> Result<Json<SignupSettingsResponse>, ApiError> {
    let settings = load_settings(&state.db).await?;
    let (terms_version, terms_text) = load_published_terms(&state.db).await?;
    let groups = load_active_group_refs(&state.db).await?;
    Ok(Json(SignupSettingsResponse {
        signup_enabled: settings.signup_enabled,
        terms_version,
        terms_text,
        groups,
        links: signup_links(&state),
        recovery_channels: recovery_channels(&state).await?,
    }))
}

/// Links to the open account pages, or `None` while the public address is not set (ADR-0044).
fn signup_links(state: &AppState) -> Option<SignupLinks> {
    Some(SignupLinks {
        signup: state.page_url(crate::state::SIGNUP_PAGE_PATH)?,
        resubmit: state.page_url(crate::state::SIGNUP_RESUBMIT_PAGE_PATH)?,
        recovery_password: state.page_url(crate::state::RECOVERY_PASSWORD_PAGE_PATH)?,
        recovery_login_id: state.page_url(crate::state::RECOVERY_LOGIN_ID_PAGE_PATH)?,
    })
}

/// The recovery methods that are switched on, in the order `app`, `sms`, `email` (ADR-0049
/// decision 11). Only the app method exists so far.
async fn recovery_channels(state: &AppState) -> Result<Vec<String>, ApiError> {
    let mut channels = Vec::new();
    if crate::two_factor::load_methods(&state.db).await?.app {
        channels.push("app".to_owned());
    }
    Ok(channels)
}

/// Submits a new user signup request (`PENDING` until admin approval).
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/signups",
    tag = "synapse-lab-auth",
    request_body = SignupRequest,
    responses(
        (status = 202, description = "Signup pending admin approval", body = SignupAcceptedResponse),
        (status = 400, description = "Validation error", body = ErrorBody),
        (status = 403, description = "Signup closed", body = ErrorBody),
        (status = 409, description = "Login ID unavailable or idempotency conflict", body = ErrorBody)
    )
)]
pub async fn v1_signups(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    headers: HeaderMap,
    ApiJson(req): ApiJson<SignupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
    // Before anything is looked up, so the answer cannot depend on whether the ID exists (#97).
    if let Err(blocked) =
        state
            .entry_limiter
            .admit(now_unix, Entry::Signup, &client.key(), Some(&req.login_id))
    {
        return Err(refuse(&state, Entry::Signup, &client, blocked).await);
    }
    let idempotency_key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let req_hash = {
        let mut hasher = Sha256::new();
        // Exclude raw password from hash key only? No, hash full canonical request so body drift is caught.
        let bytes = serde_json::to_vec(&req).unwrap_or_default();
        hasher.update(&bytes);
        hex::encode(hasher.finalize())
    };

    if let Some(ref key) = idempotency_key {
        let existing = sqlx::query_as::<_, (String, i64, String)>(
            r#"SELECT request_hash, response_status, response_body_json
               FROM idempotency_keys
               WHERE scope_key = 'public_signup' AND route = 'POST /v1/synapse-lab/signups' AND idempotency_key = ?"#,
        )
        .bind(key)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("idempotency lookup"))?;

        if let Some((stored_hash, stored_status, stored_body)) = existing {
            if stored_hash != req_hash {
                return Err(ApiError::conflict(
                    "idempotency_conflict",
                    "Idempotency-Key was already used with a different request payload",
                ));
            }
            let parsed: SignupAcceptedResponse = serde_json::from_str(&stored_body)
                .map_err(|_| ApiError::internal("idempotency decode"))?;
            let status = StatusCode::from_u16(stored_status as u16).unwrap_or(StatusCode::ACCEPTED);
            return Ok((status, Json(parsed)));
        }
    }

    let settings = load_settings(&state.db).await?;
    let (terms_version, terms_text) = load_published_terms(&state.db).await?;
    if !settings.signup_enabled {
        return Err(ApiError::forbidden(
            "signup_disabled",
            "New signups are currently paused by the administrator",
        ));
    }

    let normalized_login = normalize_and_validate_login_id(&req.login_id)?;
    validate_password(&req.password, &normalized_login)?;
    let profile = SignupProfile::validate(
        &req.name,
        req.department.as_deref(),
        req.email.as_deref(),
        req.phone.as_deref(),
        &req.purpose,
    )?;
    if req.terms_version != terms_version {
        return Err(ApiError::bad_request(
            "terms_version_mismatch",
            "Please agree to the latest privacy terms version",
        ));
    }

    let (pending_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM users WHERE status = 'PENDING'")
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("pending count"))?;
    if pending_count >= i64::from(settings.max_pending_signups) {
        return Err(ApiError::too_many_attempts(300));
    }

    // Check reserved deleted login IDs (HMAC) and active/existing users
    let login_hmac = hmac_login_id(state.hmac_secret.as_ref(), &normalized_login)
        .map_err(|_| ApiError::internal("hmac login_id"))?;
    let reserved =
        sqlx::query_as::<_, (i64,)>("SELECT 1 FROM reserved_login_ids WHERE login_id_hmac = ?")
            .bind(&login_hmac)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("reserved login check"))?;
    if reserved.is_some() {
        return Err(ApiError::conflict(
            "login_id_unavailable",
            "This login ID cannot be used",
        ));
    }

    let existing_user = sqlx::query_as::<_, (i64,)>("SELECT 1 FROM users WHERE login_id = ?")
        .bind(&normalized_login)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("existing login check"))?;
    if existing_user.is_some() {
        return Err(ApiError::conflict(
            "login_id_unavailable",
            "This login ID cannot be used",
        ));
    }

    let requested_group = match req
        .group_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(gid) => {
            let group = load_selectable_group_ref(&state.db, gid)
                .await?
                .ok_or_else(|| {
                    ApiError::bad_request("invalid_group", "Selected group does not exist")
                })?;
            Some(group)
        }
    };

    // Hash password outside write transaction so SQLite write lock is held minimally.
    let pw_hash = hash_password(&req.password).map_err(|_| ApiError::internal("hash password"))?;
    let user_id = generate_prefixed_id("usr");
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin signup tx"))?;

    let insert_res = sqlx::query(
        r#"INSERT INTO users
           (id, login_id, password_hash, name, department, contact_sealed, purpose,
            requested_group_id, status, version, must_change_password, failed_count, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'PENDING', 1, 0, 0, ?)"#,
    )
    .bind(&user_id)
    .bind(&normalized_login)
    .bind(&pw_hash)
    .bind(&profile.name)
    .bind(&profile.department)
    .bind(contact::seal(
        &state,
        &contact::user_aad(&user_id),
        &profile.contact,
    )?)
    .bind(&profile.purpose)
    .bind(requested_group.as_ref().map(|g| g.id.as_str()))
    .bind(&now_iso)
    .execute(&mut *tx)
    .await;

    if let Err(err) = insert_res {
        let msg = err.to_string();
        if msg.contains("UNIQUE") {
            return Err(ApiError::conflict(
                "login_id_unavailable",
                "This login ID cannot be used",
            ));
        }
        return Err(ApiError::internal("insert user"));
    }

    let consent_id = generate_prefixed_id("cns");
    sqlx::query(
        r#"INSERT INTO user_consents (id, user_id, terms_version, terms_text, agreed_at)
           VALUES (?, ?, ?, ?, ?)"#,
    )
    .bind(&consent_id)
    .bind(&user_id)
    .bind(&req.terms_version)
    .bind(&terms_text)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert consent"))?;

    let hist_id = generate_prefixed_id("ush");
    sqlx::query(
        r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
           VALUES (?, ?, NULL, 'PENDING', NULL, ?, ?)"#,
    )
    .bind(&hist_id)
    .bind(&user_id)
    .bind(&user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert status history"))?;
    insert_signup_application_tx(
        &state,
        &mut tx,
        &hist_id,
        &user_id,
        &profile,
        requested_group.as_ref(),
        &now_iso,
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "user.signup",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    let resp = SignupAcceptedResponse {
        status: ApiUserStatus::Pending,
    };

    if let Some(ref key) = idempotency_key {
        let body_json = serde_json::to_string(&resp).unwrap_or_default();
        let exp = (now_unix + 24 * 3600).to_string();
        sqlx::query(
            r#"INSERT OR IGNORE INTO idempotency_keys
               (scope_key, route, idempotency_key, request_hash, response_status, response_body_json, expires_at)
               VALUES ('public_signup', 'POST /v1/synapse-lab/signups', ?, ?, 202, ?, ?)"#,
        )
        .bind(key)
        .bind(&req_hash)
        .bind(&body_json)
        .bind(&exp)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save idempotency"))?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit signup"))?;

    Ok((StatusCode::ACCEPTED, Json(resp)))
}

/// Resubmits a `REJECTED` signup after verifying the applicant's current password.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/signups/resubmit",
    tag = "synapse-lab-auth",
    request_body = SignupResubmitRequest,
    responses(
        (status = 202, description = "Signup resubmitted", body = SignupAcceptedResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 409, description = "Account is not in REJECTED state", body = ErrorBody),
        (status = 429, description = "Account temporarily locked", body = ErrorBody)
    )
)]
pub async fn v1_signups_resubmit(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<SignupResubmitRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
    // Before the password is hashed or the account is looked up (#97).
    if let Err(blocked) = state.entry_limiter.admit(
        now_unix,
        Entry::Resubmit,
        &client.key(),
        Some(&req.login_id),
    ) {
        return Err(refuse(&state, Entry::Resubmit, &client, blocked).await);
    }
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    let row = sqlx::query_as::<_, (String, Option<String>, String, Option<String>)>(
        "SELECT id, password_hash, status, locked_until FROM users WHERE login_id = ?",
    )
    .bind(&normalized_login)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("resubmit user lookup"))?;

    let Some((user_id, password_hash_opt, status_str, locked_until)) = row else {
        let _ = verify_password(&req.current_password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    };

    if status_str == "DELETED" {
        let _ = verify_password(&req.current_password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    refuse_while_locked(locked_until.as_deref(), now_unix)?;

    let hash_ref = password_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.current_password, hash_ref) {
        record_failed_login_attempt(&state, &user_id, now_unix).await?;
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    if status_str != "REJECTED" {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Only REJECTED accounts can be resubmitted",
        ));
    }

    let (terms_version, terms_text) = load_published_terms(&state.db).await?;
    let profile = SignupProfile::validate(
        &req.name,
        req.department.as_deref(),
        req.email.as_deref(),
        req.phone.as_deref(),
        &req.purpose,
    )?;
    if req.terms_version != terms_version {
        return Err(ApiError::bad_request(
            "terms_version_mismatch",
            "Please agree to the latest privacy terms version",
        ));
    }

    let requested_group = match req
        .group_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(gid) => {
            let group = load_selectable_group_ref(&state.db, gid)
                .await?
                .ok_or_else(|| {
                    ApiError::bad_request("invalid_group", "Selected group does not exist")
                })?;
            Some(group)
        }
    };

    let new_hash = if let Some(ref np) = req.new_password {
        validate_password(np, &normalized_login)?;
        Some(hash_password(np).map_err(|_| ApiError::internal("hash new password"))?)
    } else {
        None
    };

    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin resubmit tx"))?;

    let updated = sqlx::query(
        r#"UPDATE users
           SET password_hash = COALESCE(?, password_hash),
               name = ?,
               department = ?,
               contact_sealed = ?,
               purpose = ?,
               requested_group_id = ?,
               status = 'PENDING',
               rejection_reason = NULL,
               failed_count = 0,
               locked_until = NULL,
               version = version + 1
           WHERE id = ? AND status = 'REJECTED'"#,
    )
    .bind(&new_hash)
    .bind(&profile.name)
    .bind(&profile.department)
    .bind(contact::seal(
        &state,
        &contact::user_aad(&user_id),
        &profile.contact,
    )?)
    .bind(&profile.purpose)
    .bind(requested_group.as_ref().map(|g| g.id.as_str()))
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update resubmitted user"))?;

    if updated.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Account state changed concurrently",
        ));
    }

    let consent_id = generate_prefixed_id("cns");
    sqlx::query(
        r#"INSERT INTO user_consents (id, user_id, terms_version, terms_text, agreed_at)
           VALUES (?, ?, ?, ?, ?)"#,
    )
    .bind(&consent_id)
    .bind(&user_id)
    .bind(&req.terms_version)
    .bind(&terms_text)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert resubmit consent"))?;

    let hist_id = generate_prefixed_id("ush");
    sqlx::query(
        r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
           VALUES (?, ?, 'REJECTED', 'PENDING', NULL, ?, ?)"#,
    )
    .bind(&hist_id)
    .bind(&user_id)
    .bind(&user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert resubmit history"))?;
    insert_signup_application_tx(
        &state,
        &mut tx,
        &hist_id,
        &user_id,
        &profile,
        requested_group.as_ref(),
        &now_iso,
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "user.resubmit",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit resubmit"))?;

    Ok((
        StatusCode::ACCEPTED,
        Json(SignupAcceptedResponse {
            status: ApiUserStatus::Pending,
        }),
    ))
}

/// Authenticates an approved user and issues an opaque session.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/login",
    tag = "synapse-lab-auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated session", body = AuthLoginResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 400, description = "`deviceId` missing or malformed while a registered device is required (`validation_error`)", body = ErrorBody),
        (status = 403, description = "Account pending/rejected/revoked, password change required, or no matching device (`device_registration_required`, `device_mismatch`; both carry `details.registrationToken`)", body = ErrorBody),
        (status = 429, description = "Temporarily locked due to repeated failures", body = ErrorBody)
    )
)]
pub async fn v1_auth_login(
    State(state): State<Arc<AppState>>,
    client: ClientIp,
    ApiJson(req): ApiJson<LoginRequest>,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    // An address that failed too often is refused before any password is hashed (#97). Only
    // failures count, so a busy office signing in correctly is never held back by it.
    let now_unix = state.clock.now_unix();
    if let Err(blocked) =
        state
            .entry_limiter
            .check_failures(now_unix, Entry::AppLogin, &client.key())
    {
        return Err(refuse(&state, Entry::AppLogin, &client, blocked).await);
    }
    let result = login_checked(state.clone(), req).await;
    if matches!(&result, Err(e) if e.body.code == "invalid_credentials") {
        state
            .entry_limiter
            .record_failure(state.clock.now_unix(), Entry::AppLogin, &client.key());
    }
    result
}

async fn login_checked(
    state: Arc<AppState>,
    req: LoginRequest,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    let now_unix = state.clock.now_unix();
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            String,
            i64,
            Option<String>,
            i64,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT id, password_hash, status, must_change_password,
                  temp_password_expires_at, failed_count, locked_until, rejection_reason
           FROM users
           WHERE login_id = ?"#,
    )
    .bind(&normalized_login)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("login lookup"))?;

    let Some((
        user_id,
        password_hash_opt,
        status_str,
        must_change_password,
        temp_pw_exp_opt,
        failed_count,
        locked_until,
        rejection_reason,
    )) = row
    else {
        let _ = verify_password(&req.password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    };

    // Deleted accounts always return invalid_credentials after constant-time dummy verification.
    if status_str == "DELETED" {
        let _ = verify_password(&req.password, &state.dummy_password_hash);
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    refuse_while_locked(locked_until.as_deref(), now_unix)?;

    let hash_ref = password_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.password, hash_ref) {
        record_failed_login_attempt(&state, &user_id, now_unix).await?;
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Invalid login ID or password",
        ));
    }

    // Expired admin-issued temporary password fails as invalid_credentials.
    if must_change_password != 0 {
        if let Some(exp_str) = &temp_pw_exp_opt {
            if let Ok(exp_unix) = exp_str.parse::<i64>() {
                if exp_unix <= now_unix {
                    return Err(ApiError::unauthorized(
                        "invalid_credentials",
                        "Temporary password has expired",
                    ));
                }
            }
        }
    }

    // Reset lockout counters now that password matched.
    if failed_count > 0 || locked_until.is_some() {
        let _ = sqlx::query("UPDATE users SET failed_count = 0, locked_until = NULL WHERE id = ?")
            .bind(&user_id)
            .execute(&state.db)
            .await;
    }

    if status_str == "ACTIVE" && deactivate_if_stale(&state, &user_id).await? {
        return Err(dormant_error(&state, &user_id).await);
    }

    // Status checks happen ONLY after password verification succeeds (`user-approval.md` §6).
    match UserStatus::from_db_str(&status_str) {
        Some(UserStatus::Pending) => {
            return Err(ApiError::forbidden(
                "account_pending",
                "Your account is awaiting administrator approval",
            ));
        }
        Some(UserStatus::Rejected) => {
            return Err(ApiError::forbidden(
                "account_rejected",
                "Your signup application was rejected",
            )
            .with_details(json!({ "reason": rejection_reason.unwrap_or_default() })));
        }
        Some(UserStatus::Revoked) if revoked_for_inactivity(&state.db, &user_id).await? => {
            return Err(dormant_error(&state, &user_id).await);
        }
        Some(UserStatus::Revoked) => {
            return Err(ApiError::forbidden(
                "account_revoked",
                "Your access approval has been revoked",
            ));
        }
        Some(UserStatus::Active) => {}
        _ => {
            return Err(ApiError::unauthorized(
                "invalid_credentials",
                "Invalid login ID or password",
            ));
        }
    }

    if must_change_password != 0 {
        let change_token = generate_opaque_token();
        let token_id = generate_prefixed_id("pct");
        let expires_str = (now_unix + PASSWORD_CHANGE_TOKEN_TTL_SECONDS).to_string();

        sqlx::query(
            r#"INSERT INTO password_change_tokens
               (id, user_id, token_hash, expires_at, used_at)
               VALUES (?, ?, ?, ?, NULL)"#,
        )
        .bind(&token_id)
        .bind(&user_id)
        .bind(hash_token(&change_token))
        .bind(&expires_str)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("insert password_change_token"))?;

        return Err(ApiError::forbidden(
            "password_change_required",
            "Password change is required before signing in",
        )
        .with_details(json!({ "changeToken": change_token })));
    }

    // The device is the last condition, after the password, the status and a pending password
    // change, so nothing about the account is shown to someone who does not know the password
    // (ADR-0050 decision 3).
    crate::two_factor::check_device_at_login(&state, &user_id, req.device_id.as_deref()).await?;

    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin login tx"))?;

    let session = issue_app_session_tx(&mut tx, &user_id, now_unix).await?;

    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(&now_iso)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update last_login_at"))?;
    touch_activity_tx(&mut tx, &user_id, now_unix).await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "auth.login",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit login"))?;

    Ok(Json(AuthLoginResponse { session }))
}

/// Changes password via either an active Bearer session or a one-time `changeToken`,
/// revoking all other sessions and returning a fresh session.
///
/// A wrong current password counts toward the same lock as login: the fifth in a row locks the
/// account for 15 minutes, and while locked both this route and login answer
/// `429 too_many_attempts` with `Retry-After`, even to the right password. The lock does not end
/// the session. A successful change clears the count.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/password",
    tag = "synapse-lab-auth",
    request_body = PasswordChangeRequest,
    responses(
        (status = 200, description = "Password changed and fresh session issued", body = AuthLoginResponse),
        (status = 204, description = "Password changed with a one-time `changeToken` while a registered device is required: no session is issued, sign in again with `deviceId` (ADR-0050)"),
        (status = 400, description = "Password policy violation", body = ErrorBody),
        (status = 401, description = "Invalid token or current password", body = ErrorBody),
        (status = 429, description = "Locked after five wrong passwords (`too_many_attempts`, `Retry-After`)", body = ErrorBody)
    )
)]
pub async fn v1_auth_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    ApiJson(req): ApiJson<PasswordChangeRequest>,
) -> Result<axum::response::Response, ApiError> {
    let token = extract_bearer_token(&headers)
        .ok_or_else(|| ApiError::unauthorized("unauthorized", "Missing Bearer token"))?;
    let token_hash = hash_token(token);
    let now_unix = state.clock.now_unix();

    // Try one-time password_change_tokens first, then active app_sessions.
    let change_token_row = sqlx::query_as::<_, (String, String, String, Option<String>)>(
        r#"SELECT id, user_id, expires_at, used_at
           FROM password_change_tokens
           WHERE token_hash = ?"#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("change token lookup"))?;

    enum AuthSource {
        ChangeToken { token_id: String, user_id: String },
        ActiveSession { user_id: String },
    }

    let source = if let Some((token_id, user_id, exp_str, used_at)) = change_token_row {
        let exp_unix = exp_str.parse::<i64>().unwrap_or(0);
        if used_at.is_some() || exp_unix <= now_unix {
            return Err(ApiError::unauthorized(
                "invalid_change_token",
                "Password change token is expired or already used",
            ));
        }
        AuthSource::ChangeToken { token_id, user_id }
    } else {
        let sess_row = sqlx::query_as::<_, (String, String, Option<String>)>(
            r#"SELECT user_id, expires_at, revoked_at
               FROM app_sessions
               WHERE access_hash = ?"#,
        )
        .bind(&token_hash)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("session lookup for password change"))?;

        let Some((user_id, exp_str, sess_rev)) = sess_row else {
            return Err(ApiError::unauthorized("session_revoked", "Invalid token"));
        };
        if sess_rev.is_some() || exp_str.parse::<i64>().unwrap_or(0) <= now_unix {
            return Err(ApiError::unauthorized(
                "session_revoked",
                "Session is expired or revoked",
            ));
        }
        AuthSource::ActiveSession { user_id }
    };

    let user_id = match &source {
        AuthSource::ChangeToken { user_id, .. } | AuthSource::ActiveSession { user_id, .. } => {
            user_id.clone()
        }
    };

    #[allow(clippy::type_complexity)]
    let user_row = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT login_id, password_hash, status, temp_password_expires_at, locked_until
           FROM users WHERE id = ?"#,
    )
    .bind(&user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("user lookup for password change"))?;

    let Some((login_id, pw_hash_opt, status_str, temp_exp_opt, locked_until)) = user_row else {
        return Err(ApiError::unauthorized("session_revoked", "User not found"));
    };
    if status_str != "ACTIVE" {
        return Err(ApiError::forbidden(
            "account_revoked",
            "Account is not active",
        ));
    }
    // The current password is checked against the same count and lock as login, so a leaked
    // access token or change token cannot be used to guess it (client-integration-auth §10-2).
    refuse_while_locked(locked_until.as_deref(), now_unix)?;

    if let Some(exp_str) = &temp_exp_opt {
        if let Ok(exp_unix) = exp_str.parse::<i64>() {
            if exp_unix <= now_unix {
                return Err(ApiError::unauthorized(
                    "invalid_credentials",
                    "Temporary password has expired",
                ));
            }
        }
    }

    let hash_ref = pw_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.current_password, hash_ref) {
        record_failed_login_attempt(&state, &user_id, now_unix).await?;
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Current password is incorrect",
        ));
    }

    if req.current_password == req.new_password {
        return Err(ApiError::bad_request(
            "validation_error",
            "New password must differ from current password",
        ));
    }
    validate_password(&req.new_password, &login_id)?;
    let new_hash =
        hash_password(&req.new_password).map_err(|_| ApiError::internal("hash new password"))?;

    let now_iso = format_unix_utc(now_unix);
    let now_str = now_unix.to_string();
    // A temporary password never registers a device, nor opens a session without one: after the
    // change the client signs in again and meets the device check (ADR-0050 decision 3).
    let sign_in_again = matches!(source, AuthSource::ChangeToken { .. })
        && crate::two_factor::load_methods(&state.db)
            .await?
            .device_required;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin password change tx"))?;

    if let AuthSource::ChangeToken { ref token_id, .. } = source {
        let marked = sqlx::query(
            "UPDATE password_change_tokens SET used_at = ? WHERE id = ? AND used_at IS NULL",
        )
        .bind(&now_iso)
        .bind(token_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("consume change token"))?;
        if marked.rows_affected() == 0 {
            return Err(ApiError::unauthorized(
                "invalid_change_token",
                "Password change token was already used",
            ));
        }
    }

    sqlx::query(
        r#"UPDATE users
           SET password_hash = ?, must_change_password = 0, temp_password_expires_at = NULL,
               failed_count = 0, locked_until = NULL,
               last_login_at = ?, password_changed_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&new_hash)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update password"))?;
    touch_activity_tx(&mut tx, &user_id, now_unix).await?;

    // Revoke all previous app sessions on password change.
    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_changed', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&now_str)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke old sessions"))?;

    let session = if sign_in_again {
        None
    } else {
        Some(issue_app_session_tx(&mut tx, &user_id, now_unix).await?)
    };

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "auth.password_change",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit password change"))?;

    Ok(match session {
        Some(session) => Json(AuthLoginResponse { session }).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// Checks session & approval status (~1 min interval).
/// Distinguishes `403 account_revoked` (for tokens revoked within 30 days) from `401 session_revoked`.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/session/status",
    tag = "synapse-lab-auth",
    responses(
        (status = 200, description = "Active status", body = SessionStatusResponse),
        (status = 401, description = "Session revoked or expired", body = ErrorBody),
        (status = 403, description = "Account revoked", body = ErrorBody)
    )
)]
pub async fn v1_session_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Json<SessionStatusResponse>, ApiError> {
    let token = extract_bearer_token(&headers)
        .ok_or_else(|| ApiError::unauthorized("session_revoked", "Missing Bearer token"))?;
    let token_hash = hash_token(token);
    let now_unix = state.clock.now_unix();

    let row = sqlx::query_as::<_, (String, Option<String>, Option<String>, String, String)>(
        r#"SELECT s.expires_at, s.revoked_at, s.revoke_reason, u.status, s.user_id
           FROM app_sessions s
           JOIN users u ON u.id = s.user_id
           WHERE s.access_hash = ?"#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("session status lookup"))?;

    let Some((expires_at, session_revoked_at, revoke_reason, status_str, user_id)) = row else {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session is invalid or revoked",
        ));
    };

    // Report `403 account_revoked` on this route if account was revoked within the 30-day retention window.
    if status_str == "REVOKED" || revoke_reason.as_deref() == Some("account_revoked") {
        let within_retention = session_revoked_at
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .map(|ts| now_unix - ts <= REVOKED_TOKEN_RETENTION_SECONDS)
            .unwrap_or(true);
        if within_retention {
            return Err(ApiError::forbidden(
                "account_revoked",
                "Your access approval has been revoked",
            ));
        }
    }

    let expires_unix = expires_at.parse::<i64>().unwrap_or(0);
    if session_revoked_at.is_some() || status_str != "ACTIVE" || expires_unix <= now_unix {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been terminated",
        ));
    }

    Ok(Json(SessionStatusResponse {
        status: ApiUserStatus::Active,
        next_check_seconds: 60,
        unread_notifications: super::notifications::unread_count(&state, &user_id).await?,
        pending_two_factor: crate::two_factor::pending_count(&state, &user_id).await?,
    }))
}

/// Returns current authenticated user's profile and approval timestamp.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/me",
    tag = "synapse-lab-auth",
    responses(
        (status = 200, description = "Current user profile", body = UserMeResponse),
        (status = 401, description = "Session revoked", body = ErrorBody)
    )
)]
pub async fn v1_me(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
) -> Result<Json<UserMeResponse>, ApiError> {
    let (approved_at, sealed): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT approved_at, contact_sealed FROM users WHERE id = ?")
            .bind(&auth.user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("me lookup"))?;
    // The account holder reads their own details in full, without an audit entry (ADR-0026).
    let own = contact::open(&state, &contact::user_aad(&auth.user_id), sealed.as_deref())?
        .unwrap_or_default();

    let groups = load_user_groups(&state.db, &auth.user_id).await?;

    Ok(Json(UserMeResponse {
        id: auth.user_id,
        login_id: auth.login_id,
        name: auth.name,
        department: auth.department,
        email: own.email.clone(),
        phone: own.phone.clone(),
        status: ApiUserStatus::Active,
        approved_at,
        skill_access: auth.skill_access,
        groups,
    }))
}

/// Rotates refresh token with a 60-second encrypted retry grace window;
/// reuse after the grace window revokes the entire session family.
///
/// Concurrent requests with the same refresh token all receive the one stored successor pair, as a
/// retry within the grace window does; a `200` never carries tokens the server did not keep.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/refresh",
    tag = "synapse-lab-auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Rotated session tokens (the stored successor pair, also for concurrent and retried requests)", body = RefreshResponse),
        (status = 400, description = "`deviceId` missing or malformed while a registered device is required (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Invalid or reused refresh token", body = ErrorBody),
        (status = 403, description = "No matching device (`device_registration_required`, `device_mismatch`); the session and the refresh token are left as they were", body = ErrorBody)
    )
)]
pub async fn v1_auth_refresh(
    State(state): State<Arc<AppState>>,
    ApiJson(req): ApiJson<RefreshRequest>,
) -> Result<Json<RefreshResponse>, ApiError> {
    let token_hash = hash_token(&req.refresh_token);
    let now_unix = state.clock.now_unix();

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT s.id, s.user_id, s.family_id, s.refresh_hash, COALESCE(s.prev_refresh_hash, ''),
                  s.prev_refresh_grace_until, s.grace_response_enc, s.revoked_at,
                  u.status, s.revoke_reason
           FROM app_sessions s
           JOIN users u ON u.id = s.user_id
           WHERE s.refresh_hash = ? OR s.prev_refresh_hash = ?"#,
    )
    .bind(&token_hash)
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("refresh lookup"))?;

    let Some((
        session_id,
        user_id,
        family_id,
        current_refresh_hash,
        prev_refresh_hash,
        grace_until_opt,
        grace_enc_opt,
        session_revoked_at,
        status_str,
        _revoke_reason,
    )) = row
    else {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Refresh token is invalid",
        ));
    };

    // A client that has not refreshed for the whole period does not get to start it over.
    if session_revoked_at.is_some()
        || status_str != "ACTIVE"
        || deactivate_if_stale(&state, &user_id).await?
    {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been revoked",
        ));
    }

    // The device is checked before anything is rotated or revoked, so a refresh token copied to
    // another computer is refused there and the owner's own client is not signed out by it
    // (ADR-0050 decision 3).
    crate::two_factor::check_device_at_refresh(&state, &user_id, req.device_id.as_deref()).await?;

    let aad = format!("adehone:v1:refresh-grace:{session_id}").into_bytes();

    // Case 1: Previous refresh token presented -> either 60s retry grace or token theft reuse!
    if token_hash != current_refresh_hash && token_hash == prev_refresh_hash {
        let within_grace = grace_until_opt
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .map(|until| now_unix <= until)
            .unwrap_or(false);

        if within_grace {
            if let Some(enc_json) = grace_enc_opt {
                if let Ok(payload) = decrypt_grace_session(&state, &aad, &enc_json) {
                    return Ok(Json(RefreshResponse { session: payload }));
                }
            }
        }

        // Reuse outside 60-second grace window -> revoke entire session family!
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| ApiError::internal("begin family revoke tx"))?;
        sqlx::query(
            "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'refresh_reuse_detected', grace_response_enc = NULL WHERE family_id = ? AND revoked_at IS NULL",
        )
        .bind(now_unix.to_string())
        .bind(&family_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("revoke family"))?;

        record_audit_tx(
            &mut tx,
            now_unix,
            Some(&user_id),
            "auth.refresh_reuse_detected",
            "session_family",
            Some(&family_id),
            None,
            "REVOKED",
            None,
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit family revoke"))?;

        return Err(ApiError::unauthorized(
            "session_revoked",
            "Refresh token reuse detected; session family revoked",
        ));
    }

    // Case 2: Current refresh token presented -> rotate and store 60s encrypted grace payload.
    let new_access = generate_opaque_token();
    let new_refresh = generate_opaque_token();
    let new_expires_unix = now_unix + ACCESS_TOKEN_TTL_SECONDS;
    let new_session = SessionDto {
        access_token: new_access.clone(),
        refresh_token: new_refresh.clone(),
        expires_at: new_expires_unix * 1000,
    };

    let grace_enc = encrypt_grace_session(&state, &aad, &new_session)?;
    let grace_until = (now_unix + REFRESH_GRACE_SECONDS).to_string();

    let rotated = sqlx::query(
        r#"UPDATE app_sessions
           SET access_hash = ?,
               refresh_hash = ?,
               prev_refresh_hash = ?,
               prev_refresh_grace_until = ?,
               grace_response_enc = ?,
               expires_at = ?
           WHERE id = ? AND refresh_hash = ? AND revoked_at IS NULL"#,
    )
    .bind(hash_token(&new_access))
    .bind(hash_token(&new_refresh))
    .bind(&current_refresh_hash)
    .bind(&grace_until)
    .bind(&grace_enc)
    .bind(new_expires_unix.to_string())
    .bind(&session_id)
    .bind(&current_refresh_hash)
    .execute(&state.db)
    .await
    .map_err(|_| ApiError::internal("rotate session"))?;

    if rotated.rows_affected() == 1 {
        let _ = sqlx::query("UPDATE users SET last_active_at = ? WHERE id = ?")
            .bind(format_unix_utc(now_unix))
            .bind(&user_id)
            .execute(&state.db)
            .await;
        return Ok(Json(RefreshResponse {
            session: new_session,
        }));
    }

    // Another request with the same refresh token rotated the session first, so the pair made here
    // was never stored. Answer with the stored successor, exactly as a retry within the grace
    // window would get (client-integration-auth §10-1); otherwise refuse without revoking the
    // family, since this is a race and not a reuse.
    let stored = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        r#"SELECT prev_refresh_grace_until, grace_response_enc
           FROM app_sessions
           WHERE id = ? AND prev_refresh_hash = ? AND revoked_at IS NULL"#,
    )
    .bind(&session_id)
    .bind(&current_refresh_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("refresh race lookup"))?;
    if let Some((Some(until), Some(enc_json))) = stored {
        if until.parse::<i64>().is_ok_and(|until| now_unix <= until) {
            if let Ok(payload) = decrypt_grace_session(&state, &aad, &enc_json) {
                return Ok(Json(RefreshResponse { session: payload }));
            }
        }
    }
    Err(ApiError::unauthorized(
        "session_revoked",
        "Refresh token was already used",
    ))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct EncryptedGraceBlob {
    wrapped_key: WrappedKey,
    ciphertext_b64: String,
}

fn encrypt_grace_session(
    state: &AppState,
    aad: &[u8],
    session: &SessionDto,
) -> Result<String, ApiError> {
    let ephem_key = synapse_lab_crypto::generate_content_key();
    let wrapped_key = state
        .master_keys
        .wrap_content_key(&ephem_key, aad)
        .map_err(|_| ApiError::internal("wrap grace key"))?;
    let pt = serde_json::to_vec(session).map_err(|_| ApiError::internal("encode grace session"))?;
    let ct = encrypt_content(&ephem_key, aad, &pt)
        .map_err(|_| ApiError::internal("encrypt grace session"))?;
    let blob = EncryptedGraceBlob {
        wrapped_key,
        ciphertext_b64: B64.encode(ct),
    };
    serde_json::to_string(&blob).map_err(|_| ApiError::internal("serialize grace blob"))
}

fn decrypt_grace_session(state: &AppState, aad: &[u8], raw: &str) -> Result<SessionDto, ApiError> {
    let blob: EncryptedGraceBlob =
        serde_json::from_str(raw).map_err(|_| ApiError::internal("parse grace blob"))?;
    let key = state
        .master_keys
        .unwrap_content_key(&blob.wrapped_key, aad)
        .map_err(|_| ApiError::internal("unwrap grace key"))?;
    let ct = B64
        .decode(&blob.ciphertext_b64)
        .map_err(|_| ApiError::internal("decode grace ct"))?;
    let pt = decrypt_content(&key, aad, &ct).map_err(|_| ApiError::internal("decrypt grace"))?;
    serde_json::from_slice(&pt).map_err(|_| ApiError::internal("decode grace json"))
}

/// Logs out the current session (revokes session and clears grace cache).
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/logout",
    tag = "synapse-lab-auth",
    request_body = RefreshRequest,
    responses(
        (status = 204, description = "Session terminated"),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_auth_logout(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(_req): ApiJson<RefreshRequest>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin logout tx"))?;

    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'logout', grace_response_enc = NULL WHERE id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(&auth.session_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke session on logout"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "auth.logout",
        "session",
        Some(&auth.session_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit logout"))?;
    Ok(StatusCode::NO_CONTENT)
}
