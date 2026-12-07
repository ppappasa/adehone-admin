use std::sync::Arc;

use adehone_crypto::{
    decrypt_content, encrypt_content, generate_opaque_token, generate_prefixed_id, hash_password,
    hash_token, hmac_login_id, sign_lease, verify_password, LeasePayload, WrappedKey,
};
use adehone_domain::{
    format_unix_utc, normalize_and_validate_login_id, validate_name, validate_password,
    validate_purpose, UserStatus,
};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::auth_extractors::{extract_bearer_token, load_settings, record_audit_tx, AppAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::state::AppState;

const ACCESS_TOKEN_TTL_SECONDS: i64 = 10 * 60; // 10 minutes
const REFRESH_GRACE_SECONDS: i64 = 60; // 60 seconds
const PASSWORD_CHANGE_TOKEN_TTL_SECONDS: i64 = 10 * 60; // 10 minutes
const LOCKOUT_MAX_FAILURES: i64 = 5;
const LOCKOUT_DURATION_SECONDS: i64 = 15 * 60; // 15 minutes
const REVOKED_TOKEN_RETENTION_SECONDS: i64 = 30 * 24 * 60 * 60; // 30 days
const LAST_SEEN_THROTTLE_SECONDS: i64 = 5 * 60; // 5 minutes

fn build_signed_lease(
    state: &AppState,
    user_id: &str,
    device_id: &str,
    now_unix: i64,
    lease_ttl_hours: u32,
) -> Result<SignedLeaseDto, ApiError> {
    let payload = LeasePayload {
        v: 1,
        kid: state.lease_kid.clone(),
        user_id: user_id.to_owned(),
        device_id: device_id.to_owned(),
        server_id: state.server_id.clone(),
        issued_at: now_unix,
        expires_at: now_unix + i64::from(lease_ttl_hours) * 3600,
    };
    let signed = sign_lease(&state.lease_signing_key, &payload)
        .map_err(|_| ApiError::internal("sign lease"))?;
    Ok(SignedLeaseDto {
        payload_b64: signed.payload_b64,
        signature_b64: signed.signature_b64,
    })
}

/// Whether the administrator has left skill access on for this user (ADR-0011).
async fn load_skill_access(db: &SqlitePool, user_id: &str) -> Result<bool, ApiError> {
    let (revoked_at,): (Option<String>,) =
        sqlx::query_as("SELECT skill_access_revoked_at FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(db)
            .await
            .map_err(|_| ApiError::internal("skill access lookup"))?;
    Ok(revoked_at.is_none())
}

async fn upsert_device_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    device: &DeviceRegistrationDto,
    now_unix: i64,
) -> Result<String, ApiError> {
    let name = device.name.trim();
    let os = device.os.trim();
    for (field, value) in [("device.name", name), ("device.os", os)] {
        if value.is_empty() || value.chars().count() > 100 {
            return Err(ApiError::bad_request(
                "validation_error",
                "device name and os must be 1 to 100 characters",
            )
            .with_details(serde_json::json!({ "field": field })));
        }
    }
    let now_str = now_unix.to_string();
    let existing = sqlx::query_as::<_, (String,)>(
        r#"SELECT id FROM devices
           WHERE user_id = ? AND name = ? AND os = ? AND revoked_at IS NULL
           ORDER BY last_seen_at DESC
           LIMIT 1"#,
    )
    .bind(user_id)
    .bind(name)
    .bind(os)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("device lookup"))?;

    if let Some((device_id,)) = existing {
        sqlx::query("UPDATE devices SET app_version = ?, last_seen_at = ? WHERE id = ?")
            .bind(&device.app_version)
            .bind(&now_str)
            .bind(&device_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("device update"))?;
        return Ok(device_id);
    }

    let device_id = generate_prefixed_id("dev");
    sqlx::query(
        r#"INSERT INTO devices
           (id, user_id, name, os, app_version, public_key_b64, last_seen_at, revoked_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, NULL)"#,
    )
    .bind(&device_id)
    .bind(user_id)
    .bind(name)
    .bind(os)
    .bind(&device.app_version)
    .bind("")
    .bind(&now_str)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("device insert"))?;
    Ok(device_id)
}

async fn issue_app_session_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    device_id: &str,
    now_unix: i64,
) -> Result<SessionDto, ApiError> {
    let session_id = generate_prefixed_id("ses");
    let family_id = generate_prefixed_id("fam");
    let access_token = generate_opaque_token();
    let refresh_token = generate_opaque_token();
    let expires_unix = now_unix + ACCESS_TOKEN_TTL_SECONDS;

    sqlx::query(
        r#"INSERT INTO app_sessions
           (id, user_id, device_id, access_hash, refresh_hash, family_id, expires_at, revoked_at, revoke_reason)
           VALUES (?, ?, ?, ?, ?, ?, ?, NULL, NULL)"#,
    )
    .bind(&session_id)
    .bind(user_id)
    .bind(device_id)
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

async fn record_failed_login_attempt(
    state: &AppState,
    user_id: &str,
    current_failed: i64,
    now_unix: i64,
) -> Result<(), ApiError> {
    let next_failed = current_failed + 1;
    let locked_until = if next_failed >= LOCKOUT_MAX_FAILURES {
        Some((now_unix + LOCKOUT_DURATION_SECONDS).to_string())
    } else {
        None
    };
    sqlx::query("UPDATE users SET failed_count = ?, locked_until = ? WHERE id = ?")
        .bind(next_failed)
        .bind(&locked_until)
        .bind(user_id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("update failed_count"))?;
    Ok(())
}

/// Returns signup form schema, active departments, terms, and password policy.
#[utoipa::path(
    get,
    path = "/v1/adehone/signup-form",
    tag = "adehone-auth",
    responses(
        (status = 200, description = "Signup form schema & departments", body = SignupFormResponse)
    )
)]
pub async fn v1_signup_form(
    State(state): State<Arc<AppState>>,
) -> Result<Json<SignupFormResponse>, ApiError> {
    let settings = load_settings(&state.db).await?;
    let rows = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT id, name, active FROM departments WHERE active = 1 ORDER BY name ASC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list departments"))?;

    let departments = rows
        .into_iter()
        .map(|(id, name, active)| DepartmentDto {
            id,
            name,
            active: active != 0,
        })
        .collect();

    Ok(Json(SignupFormResponse {
        signup_enabled: settings.signup_enabled,
        fields: vec![
            SignupFormFieldDto {
                key: "loginId".into(),
                label: "아이디".into(),
                field_type: "text".into(),
                required: true,
            },
            SignupFormFieldDto {
                key: "name".into(),
                label: "이름".into(),
                field_type: "text".into(),
                required: true,
            },
            SignupFormFieldDto {
                key: "departmentId".into(),
                label: "부서".into(),
                field_type: "select".into(),
                required: true,
            },
            SignupFormFieldDto {
                key: "purpose".into(),
                label: "사용 목적".into(),
                field_type: "textarea".into(),
                required: true,
            },
            SignupFormFieldDto {
                key: "termsAccepted".into(),
                label: "개인정보 수집 동의".into(),
                field_type: "checkbox".into(),
                required: true,
            },
        ],
        departments,
        terms_version: settings.terms_version,
        terms_text: settings.terms_text,
        password_policy: PasswordPolicyDto {
            min_length: 10,
            max_length: 128,
            forbid_login_id: true,
        },
    }))
}

/// Submits a new user signup request (`PENDING` until admin approval).
#[utoipa::path(
    post,
    path = "/v1/adehone/signups",
    tag = "adehone-auth",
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
    headers: HeaderMap,
    Json(req): Json<SignupRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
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
               WHERE scope_key = 'public_signup' AND route = 'POST /v1/adehone/signups' AND idempotency_key = ?"#,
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
    if !settings.signup_enabled {
        return Err(ApiError::forbidden(
            "signup_disabled",
            "New signups are currently paused by the administrator",
        ));
    }

    let normalized_login = normalize_and_validate_login_id(&req.login_id)?;
    validate_password(&req.password, &normalized_login)?;
    let valid_name = validate_name(&req.name)?;
    let valid_purpose = validate_purpose(&req.purpose)?;
    if req.terms_version != settings.terms_version {
        return Err(ApiError::bad_request(
            "terms_version_mismatch",
            "Please agree to the latest privacy terms version",
        ));
    }

    let dept_active = sqlx::query_as::<_, (i64,)>("SELECT active FROM departments WHERE id = ?")
        .bind(&req.department_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("department lookup"))?;
    if dept_active != Some((1,)) {
        return Err(ApiError::bad_request(
            "invalid_department",
            "Selected department does not exist or is inactive",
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

    // Hash password outside write transaction so SQLite write lock is held minimally.
    let pw_hash = hash_password(&req.password).map_err(|_| ApiError::internal("hash password"))?;
    let user_id = generate_prefixed_id("usr");
    let now_iso = format_unix_utc(now_unix);
    let extra_json = req.extra.as_ref().map(|v| v.to_string());

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin signup tx"))?;

    let insert_res = sqlx::query(
        r#"INSERT INTO users
           (id, login_id, password_hash, name, department_id, purpose, extra_json, status, version,
            must_change_password, failed_count, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, 'PENDING', 1, 0, 0, ?)"#,
    )
    .bind(&user_id)
    .bind(&normalized_login)
    .bind(&pw_hash)
    .bind(&valid_name)
    .bind(&req.department_id)
    .bind(&valid_purpose)
    .bind(&extra_json)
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
        "INSERT INTO user_consents (id, user_id, terms_version, agreed_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&consent_id)
    .bind(&user_id)
    .bind(&req.terms_version)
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
               VALUES ('public_signup', 'POST /v1/adehone/signups', ?, ?, 202, ?, ?)"#,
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
    path = "/v1/adehone/signups/resubmit",
    tag = "adehone-auth",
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
    Json(req): Json<SignupResubmitRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let now_unix = state.clock.now_unix();
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    let row = sqlx::query_as::<_, (String, Option<String>, String, i64, Option<String>)>(
        "SELECT id, password_hash, status, failed_count, locked_until FROM users WHERE login_id = ?",
    )
    .bind(&normalized_login)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("resubmit user lookup"))?;

    let Some((user_id, password_hash_opt, status_str, failed_count, locked_until)) = row else {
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

    if let Some(lock_str) = &locked_until {
        if let Ok(lock_unix) = lock_str.parse::<i64>() {
            if lock_unix > now_unix {
                return Err(ApiError::too_many_attempts((lock_unix - now_unix) as u64));
            }
        }
    }

    let hash_ref = password_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.current_password, hash_ref) {
        record_failed_login_attempt(&state, &user_id, failed_count, now_unix).await?;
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

    let settings = load_settings(&state.db).await?;
    let valid_name = validate_name(&req.name)?;
    let valid_purpose = validate_purpose(&req.purpose)?;
    if req.terms_version != settings.terms_version {
        return Err(ApiError::bad_request(
            "terms_version_mismatch",
            "Please agree to the latest privacy terms version",
        ));
    }

    let new_hash = if let Some(ref np) = req.new_password {
        validate_password(np, &normalized_login)?;
        Some(hash_password(np).map_err(|_| ApiError::internal("hash new password"))?)
    } else {
        None
    };

    let now_iso = format_unix_utc(now_unix);
    let extra_json = req.extra.as_ref().map(|v| v.to_string());
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin resubmit tx"))?;

    let updated = sqlx::query(
        r#"UPDATE users
           SET password_hash = COALESCE(?, password_hash),
               name = ?,
               department_id = ?,
               purpose = ?,
               extra_json = ?,
               status = 'PENDING',
               rejection_reason = NULL,
               failed_count = 0,
               locked_until = NULL,
               version = version + 1
           WHERE id = ? AND status = 'REJECTED'"#,
    )
    .bind(&new_hash)
    .bind(&valid_name)
    .bind(&req.department_id)
    .bind(&valid_purpose)
    .bind(&extra_json)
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
        "INSERT INTO user_consents (id, user_id, terms_version, agreed_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&consent_id)
    .bind(&user_id)
    .bind(&req.terms_version)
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

/// Authenticates an approved user and issues an opaque session + Ed25519 offline lease.
#[utoipa::path(
    post,
    path = "/v1/adehone/auth/login",
    tag = "adehone-auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated session and lease", body = AuthLoginResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 403, description = "Account pending/rejected/revoked or password change required", body = ErrorBody),
        (status = 429, description = "Temporarily locked due to repeated failures", body = ErrorBody)
    )
)]
pub async fn v1_auth_login(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    let now_unix = state.clock.now_unix();
    let normalized_login = req.login_id.trim().to_ascii_lowercase();

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            i64,
            Option<String>,
            i64,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT id, password_hash, name, department_id, status, must_change_password,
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
        name_opt,
        dept_opt,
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

    if let Some(lock_str) = &locked_until {
        if let Ok(lock_unix) = lock_str.parse::<i64>() {
            if lock_unix > now_unix {
                return Err(ApiError::too_many_attempts((lock_unix - now_unix) as u64));
            }
        }
    }

    let hash_ref = password_hash_opt
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&req.password, hash_ref) {
        record_failed_login_attempt(&state, &user_id, failed_count, now_unix).await?;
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
        let pending_device_json =
            serde_json::to_string(&req.device).map_err(|_| ApiError::internal("encode device"))?;
        let expires_str = (now_unix + PASSWORD_CHANGE_TOKEN_TTL_SECONDS).to_string();

        sqlx::query(
            r#"INSERT INTO password_change_tokens
               (id, user_id, token_hash, pending_device_json, expires_at, used_at)
               VALUES (?, ?, ?, ?, ?, NULL)"#,
        )
        .bind(&token_id)
        .bind(&user_id)
        .bind(hash_token(&change_token))
        .bind(&pending_device_json)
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

    let settings = load_settings(&state.db).await?;
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin login tx"))?;

    let device_id = upsert_device_tx(&mut tx, &user_id, &req.device, now_unix).await?;
    let session = issue_app_session_tx(&mut tx, &user_id, &device_id, now_unix).await?;

    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(&now_iso)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update last_login_at"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&user_id),
        "auth.login",
        "device",
        Some(&device_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit login"))?;

    let lease = build_signed_lease(
        &state,
        &user_id,
        &device_id,
        now_unix,
        settings.lease_ttl_hours,
    )?;

    let skill_access = load_skill_access(&state.db, &user_id).await?;

    Ok(Json(AuthLoginResponse {
        session,
        user: UserSummaryDto {
            id: user_id,
            login_id: normalized_login,
            name: name_opt.unwrap_or_default(),
            department_id: dept_opt.unwrap_or_default(),
            skill_access,
        },
        device_id,
        lease,
    }))
}

/// Changes password via either an active Bearer session or a one-time `changeToken`,
/// revoking all other sessions and returning a fresh session + lease.
#[utoipa::path(
    post,
    path = "/v1/adehone/auth/password",
    tag = "adehone-auth",
    request_body = PasswordChangeRequest,
    responses(
        (status = 200, description = "Password changed and fresh session issued", body = AuthLoginResponse),
        (status = 400, description = "Password policy violation", body = ErrorBody),
        (status = 401, description = "Invalid token or current password", body = ErrorBody)
    )
)]
pub async fn v1_auth_password(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<PasswordChangeRequest>,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    let token = extract_bearer_token(&headers)
        .ok_or_else(|| ApiError::unauthorized("unauthorized", "Missing Bearer token"))?;
    let token_hash = hash_token(token);
    let now_unix = state.clock.now_unix();

    // Try one-time password_change_tokens first, then active app_sessions.
    let change_token_row = sqlx::query_as::<_, (String, String, String, String, Option<String>)>(
        r#"SELECT id, user_id, pending_device_json, expires_at, used_at
           FROM password_change_tokens
           WHERE token_hash = ?"#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("change token lookup"))?;

    enum AuthSource {
        ChangeToken {
            token_id: String,
            user_id: String,
            pending_device: DeviceRegistrationDto,
        },
        ActiveSession {
            user_id: String,
            device_id: String,
        },
    }

    let source = if let Some((token_id, user_id, pending_json, exp_str, used_at)) = change_token_row
    {
        let exp_unix = exp_str.parse::<i64>().unwrap_or(0);
        if used_at.is_some() || exp_unix <= now_unix {
            return Err(ApiError::unauthorized(
                "invalid_change_token",
                "Password change token is expired or already used",
            ));
        }
        let pending_device: DeviceRegistrationDto = serde_json::from_str(&pending_json)
            .map_err(|_| ApiError::internal("decode pending device"))?;
        AuthSource::ChangeToken {
            token_id,
            user_id,
            pending_device,
        }
    } else {
        let sess_row =
            sqlx::query_as::<_, (String, String, String, Option<String>, Option<String>)>(
                r#"SELECT s.user_id, s.device_id, s.expires_at, s.revoked_at, d.revoked_at
               FROM app_sessions s
               JOIN devices d ON d.id = s.device_id
               WHERE s.access_hash = ?"#,
            )
            .bind(&token_hash)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("session lookup for password change"))?;

        let Some((user_id, device_id, exp_str, sess_rev, dev_rev)) = sess_row else {
            return Err(ApiError::unauthorized("session_revoked", "Invalid token"));
        };
        if sess_rev.is_some()
            || dev_rev.is_some()
            || exp_str.parse::<i64>().unwrap_or(0) <= now_unix
        {
            return Err(ApiError::unauthorized(
                "session_revoked",
                "Session is expired or revoked",
            ));
        }
        AuthSource::ActiveSession { user_id, device_id }
    };

    let user_id = match &source {
        AuthSource::ChangeToken { user_id, .. } | AuthSource::ActiveSession { user_id, .. } => {
            user_id.clone()
        }
    };

    let user_row = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT login_id, password_hash, name, department_id, status, temp_password_expires_at
           FROM users WHERE id = ?"#,
    )
    .bind(&user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("user lookup for password change"))?;

    let Some((login_id, pw_hash_opt, name_opt, dept_opt, status_str, temp_exp_opt)) = user_row
    else {
        return Err(ApiError::unauthorized("session_revoked", "User not found"));
    };
    if status_str != "ACTIVE" {
        return Err(ApiError::forbidden(
            "account_revoked",
            "Account is not active",
        ));
    }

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

    let settings = load_settings(&state.db).await?;
    let now_iso = format_unix_utc(now_unix);
    let now_str = now_unix.to_string();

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
               last_login_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&new_hash)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update password"))?;

    // Revoke all previous app sessions on password change.
    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'password_changed' WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(&now_str)
    .bind(&user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("revoke old sessions"))?;

    let device_id = match source {
        AuthSource::ChangeToken { pending_device, .. } => {
            upsert_device_tx(&mut tx, &user_id, &pending_device, now_unix).await?
        }
        AuthSource::ActiveSession { device_id, .. } => device_id,
    };

    let session = issue_app_session_tx(&mut tx, &user_id, &device_id, now_unix).await?;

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

    let lease = build_signed_lease(
        &state,
        &user_id,
        &device_id,
        now_unix,
        settings.lease_ttl_hours,
    )?;

    let skill_access = load_skill_access(&state.db, &user_id).await?;

    Ok(Json(AuthLoginResponse {
        session,
        user: UserSummaryDto {
            id: user_id,
            login_id,
            name: name_opt.unwrap_or_default(),
            department_id: dept_opt.unwrap_or_default(),
            skill_access,
        },
        device_id,
        lease,
    }))
}

/// Checks session & approval status (~1 min interval), returning renewed Ed25519 lease.
/// Distinguishes `403 account_revoked` (for tokens revoked within 30 days) from `401 session_revoked`.
#[utoipa::path(
    post,
    path = "/v1/adehone/session/status",
    tag = "adehone-auth",
    request_body = SessionStatusRequest,
    responses(
        (status = 200, description = "Active status with renewed lease", body = SessionStatusResponse),
        (status = 401, description = "Session revoked or expired", body = ErrorBody),
        (status = 403, description = "Account revoked", body = ErrorBody)
    )
)]
pub async fn v1_session_status(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<SessionStatusRequest>,
) -> Result<Json<SessionStatusResponse>, ApiError> {
    let token = extract_bearer_token(&headers)
        .ok_or_else(|| ApiError::unauthorized("session_revoked", "Missing Bearer token"))?;
    let token_hash = hash_token(token);
    let now_unix = state.clock.now_unix();

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
            String,
            String,
            String,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT s.user_id, s.device_id, s.expires_at, s.revoked_at, s.revoke_reason,
                  u.login_id, COALESCE(u.name, ''), COALESCE(u.department_id, ''), u.status,
                  d.app_version, d.last_seen_at, d.revoked_at
           FROM app_sessions s
           JOIN users u ON u.id = s.user_id
           JOIN devices d ON d.id = s.device_id
           WHERE s.access_hash = ?"#,
    )
    .bind(&token_hash)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("session status lookup"))?;

    let Some((
        user_id,
        device_id,
        expires_at,
        session_revoked_at,
        revoke_reason,
        login_id,
        name,
        department_id,
        status_str,
        current_app_version,
        last_seen_at,
        device_revoked_at,
    )) = row
    else {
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
    if session_revoked_at.is_some()
        || device_revoked_at.is_some()
        || status_str != "ACTIVE"
        || expires_unix <= now_unix
    {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been terminated",
        ));
    }

    // Throttle SQLite writes: update `devices.last_seen_at` only if >= 5 minutes elapsed or version changed.
    let last_seen_unix = last_seen_at.parse::<i64>().unwrap_or(0);
    if now_unix - last_seen_unix >= LAST_SEEN_THROTTLE_SECONDS
        || current_app_version != req.app_version
    {
        let _ = sqlx::query("UPDATE devices SET app_version = ?, last_seen_at = ? WHERE id = ?")
            .bind(&req.app_version)
            .bind(now_unix.to_string())
            .bind(&device_id)
            .execute(&state.db)
            .await;
    }

    let settings = load_settings(&state.db).await?;
    let lease = build_signed_lease(
        &state,
        &user_id,
        &device_id,
        now_unix,
        settings.lease_ttl_hours,
    )?;

    let skill_access = load_skill_access(&state.db, &user_id).await?;

    Ok(Json(SessionStatusResponse {
        status: ApiUserStatus::Active,
        user: UserSummaryDto {
            id: user_id,
            login_id,
            name,
            department_id,
            skill_access,
        },
        lease,
        next_check_seconds: 60,
    }))
}

/// Returns current authenticated user's profile and approval timestamp.
#[utoipa::path(
    get,
    path = "/v1/adehone/me",
    tag = "adehone-auth",
    responses(
        (status = 200, description = "Current user profile", body = UserMeResponse),
        (status = 401, description = "Session revoked", body = ErrorBody)
    )
)]
pub async fn v1_me(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
) -> Result<Json<UserMeResponse>, ApiError> {
    let (approved_at,): (Option<String>,) =
        sqlx::query_as("SELECT approved_at FROM users WHERE id = ?")
            .bind(&auth.user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("me lookup"))?;

    Ok(Json(UserMeResponse {
        id: auth.user_id,
        login_id: auth.login_id,
        name: auth.name,
        department_id: auth.department_id,
        status: ApiUserStatus::Active,
        approved_at,
        skill_access: auth.skill_access,
    }))
}

/// Rotates refresh token with a 60-second encrypted retry grace window;
/// reuse after the grace window revokes the entire session family.
#[utoipa::path(
    post,
    path = "/v1/adehone/auth/refresh",
    tag = "adehone-auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Rotated session tokens", body = RefreshResponse),
        (status = 401, description = "Invalid or reused refresh token", body = ErrorBody)
    )
)]
pub async fn v1_auth_refresh(
    State(state): State<Arc<AppState>>,
    Json(req): Json<RefreshRequest>,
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
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT s.id, s.user_id, s.family_id, s.refresh_hash, COALESCE(s.prev_refresh_hash, ''),
                  s.prev_refresh_grace_until, s.grace_response_enc, s.revoked_at, d.revoked_at,
                  u.status, s.revoke_reason
           FROM app_sessions s
           JOIN users u ON u.id = s.user_id
           JOIN devices d ON d.id = s.device_id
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
        device_revoked_at,
        status_str,
        _revoke_reason,
    )) = row
    else {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Refresh token is invalid",
        ));
    };

    if session_revoked_at.is_some() || device_revoked_at.is_some() || status_str != "ACTIVE" {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been revoked",
        ));
    }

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

    sqlx::query(
        r#"UPDATE app_sessions
           SET access_hash = ?,
               refresh_hash = ?,
               prev_refresh_hash = ?,
               prev_refresh_grace_until = ?,
               grace_response_enc = ?,
               expires_at = ?
           WHERE id = ? AND refresh_hash = ?"#,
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

    Ok(Json(RefreshResponse {
        session: new_session,
    }))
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
    let ephem_key = adehone_crypto::generate_content_key();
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
    path = "/v1/adehone/auth/logout",
    tag = "adehone-auth",
    request_body = RefreshRequest,
    responses(
        (status = 204, description = "Session terminated"),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_auth_logout(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Json(_req): Json<RefreshRequest>,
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
