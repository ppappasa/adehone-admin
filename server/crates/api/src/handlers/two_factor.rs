//! App number-matching second factor: the client's routes and the administrator's switch and
//! device reset (issue #94, ADR-0049). The rules and the storage helpers are in
//! [`crate::two_factor`].

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use synapse_lab_crypto::{generate_prefixed_id, hash_token, verify_password};
use synapse_lab_domain::{
    check_admin_target_mutation, format_unix_utc, validate_mandatory_reason, AdminRole,
};

use super::admin::load_user_roles_tx;
use super::notifications::{device_reset_ref, notify_tx};
use super::user_auth::{issue_app_session_tx, record_failed_login_attempt, refuse_while_locked};
use crate::auth_extractors::{record_audit_tx, AdminAuth, AppAuth};
use crate::delegation::require_may_modify_tx;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::lifecycle::touch_activity_tx;
use crate::state::AppState;
use crate::two_factor::{
    self, close_waiting_for_user_tx, device_mismatch, disabled, end_app_sessions_tx,
    hash_device_id, invalid_registration_token, load_device, load_methods, validate_device_id,
    withdraw_pending_reset_tx, ClosedReason, LOCK_SECONDS, MAX_WRONG_IN_ROW,
    MAX_WRONG_PER_CHALLENGE, METHODS_POLICY_KEY,
};

fn require_app_method_on(on: bool) -> Result<(), ApiError> {
    if on {
        Ok(())
    } else {
        Err(disabled())
    }
}

fn validate_device_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    let len = name.chars().count();
    if len == 0 || len > 100 || name.chars().any(char::is_control) {
        return Err(ApiError::bad_request(
            "validation_error",
            "Invalid deviceName: 1 to 100 characters without control characters",
        )
        .with_details(json!({ "field": "deviceName" })));
    }
    Ok(name.to_string())
}

fn closed_error(reason: ClosedReason) -> ApiError {
    ApiError::conflict(
        "two_factor_challenge_closed",
        "This request is no longer waiting for approval",
    )
    .with_details(json!({ "reason": reason.as_str() }))
}

fn not_found_challenge() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "two_factor_challenge_not_found",
        "No such second-factor request",
    )
}

/// Reads the account's second-factor device state.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/two-factor/device",
    tag = "synapse-lab-two-factor",
    responses(
        (status = 200, description = "Whether the method is on and whether a device is registered", body = TwoFactorDeviceStateResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_device_get(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
) -> Result<Json<TwoFactorDeviceStateResponse>, ApiError> {
    let policy = load_methods(&state.db).await?;
    let device = load_device(&state.db, &auth.user_id).await?;
    let pending: Option<(String, String)> = sqlx::query_as(
        "SELECT id, created_at FROM device_reset_requests WHERE user_id = ? AND status = 'PENDING'",
    )
    .bind(&auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load pending device reset request"))?;
    Ok(Json(TwoFactorDeviceStateResponse {
        enabled: policy.app,
        required: policy.device_required,
        registered: device.is_some(),
        device_name: device.as_ref().map(|d| d.name.clone()),
        registered_at: device.map(|d| format_unix_utc(d.registered_at)),
        reset_request: pending.map(|(id, requested_at)| TwoFactorResetRequestState {
            id,
            requested_at,
        }),
    }))
}

/// Registers the client's own `deviceId` as the account's one second-factor device. The same
/// `deviceId` sent again answers `200`, so a lost answer is repaired by retrying; another
/// `deviceId` is refused with `409` even with the right password (ADR-0049 decision 3).
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/two-factor/device",
    tag = "synapse-lab-two-factor",
    request_body = TwoFactorDeviceRegisterRequest,
    responses(
        (status = 201, description = "Registered", body = TwoFactorDeviceRegisterResponse),
        (status = 200, description = "The same device was already registered", body = TwoFactorDeviceRegisterResponse),
        (status = 400, description = "Malformed `deviceId` or `deviceName` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Wrong current password (`invalid_credentials`) or unauthorized", body = ErrorBody),
        (status = 403, description = "The method is off (`two_factor_disabled`)", body = ErrorBody),
        (status = 409, description = "Another device is registered (`two_factor_device_exists`)", body = ErrorBody),
        (status = 429, description = "Sign-in lock (`too_many_attempts`)", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_device_register(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(body): ApiJson<TwoFactorDeviceRegisterRequest>,
) -> Result<(StatusCode, Json<TwoFactorDeviceRegisterResponse>), ApiError> {
    require_app_method_on(load_methods(&state.db).await?.app)?;
    validate_device_id(&body.device_id)?;
    let name = validate_device_name(&body.device_name)?;
    let now = state.clock.now_unix();

    // The current password is checked against the app sign-in count and lock, as `auth/password`
    // does, so a leaked access token cannot be used to guess it.
    let (password_hash, locked_until): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT password_hash, locked_until FROM users WHERE id = ?")
            .bind(&auth.user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("load user for two-factor registration"))?;
    refuse_while_locked(locked_until.as_deref(), now)?;
    let hash_ref = password_hash
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    if !verify_password(&body.current_password, hash_ref) {
        record_failed_login_attempt(&state, &auth.user_id, now).await?;
        return Err(ApiError::unauthorized(
            "invalid_credentials",
            "Current password is incorrect",
        ));
    }

    let device_hash = hash_device_id(&body.device_id);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor register tx"))?;
    // Writing first takes the write lock, so two registrations cannot both see "no device".
    let locked =
        sqlx::query("UPDATE users SET version = version WHERE id = ? AND status = 'ACTIVE'")
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lock user for two-factor registration"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been terminated",
        ));
    }
    if let Some(existing) = load_device(&mut *tx, &auth.user_id).await? {
        if existing.device_hash == device_hash {
            return Ok((
                StatusCode::OK,
                Json(TwoFactorDeviceRegisterResponse {
                    registered: true,
                    device_name: existing.name,
                    registered_at: format_unix_utc(existing.registered_at),
                }),
            ));
        }
        return Err(ApiError::conflict(
            "two_factor_device_exists",
            "Another device is already registered; release it or ask an administrator",
        ));
    }
    sqlx::query(
        r#"INSERT INTO two_factor_devices (user_id, device_hash, name, registered_at)
           VALUES (?, ?, ?, ?)"#,
    )
    .bind(&auth.user_id)
    .bind(&device_hash)
    .bind(&name)
    .bind(now)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert two-factor device"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&auth.user_id),
        "two_factor.device_registered",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor registration"))?;
    Ok((
        StatusCode::CREATED,
        Json(TwoFactorDeviceRegisterResponse {
            registered: true,
            device_name: name,
            registered_at: format_unix_utc(now),
        }),
    ))
}

/// Releases the account's device from the client that holds it. Waiting requests end, a pending
/// reset request is withdrawn and every app session of the account ends (ADR-0050 decision 6).
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/two-factor/device/release",
    tag = "synapse-lab-two-factor",
    request_body = TwoFactorDeviceReleaseRequest,
    responses(
        (status = 204, description = "Released"),
        (status = 400, description = "Malformed `deviceId` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the registered device (`two_factor_device_mismatch`)", body = ErrorBody),
        (status = 404, description = "No device is registered", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_device_release(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(body): ApiJson<TwoFactorDeviceReleaseRequest>,
) -> Result<StatusCode, ApiError> {
    validate_device_id(&body.device_id)?;
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor release tx"))?;
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock user for two-factor release"))?;
    let device = load_device(&mut *tx, &auth.user_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if device.device_hash != hash_device_id(&body.device_id) {
        return Err(device_mismatch());
    }
    sqlx::query("DELETE FROM two_factor_devices WHERE user_id = ?")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete two-factor device"))?;
    close_waiting_for_user_tx(&mut tx, &auth.user_id).await?;
    withdraw_pending_reset_tx(&mut tx, &auth.user_id, now).await?;
    // The person signs in again elsewhere (ADR-0050 decision 6).
    end_app_sessions_tx(&mut tx, &auth.user_id, now).await?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&auth.user_id),
        "two_factor.device_released",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor release"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Withdraws the waiting request to reset this account's device. Only the registered device can:
/// someone who knows the password but does not hold the device cannot (ADR-0050 decision 5).
/// The request ends as `WITHDRAWN`, and the person who asked can ask again.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/two-factor/device/reset-request/withdraw",
    tag = "synapse-lab-two-factor",
    request_body = TwoFactorResetWithdrawRequest,
    responses(
        (status = 204, description = "Withdrawn"),
        (status = 400, description = "Malformed `deviceId` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the registered device (`two_factor_device_mismatch`)", body = ErrorBody),
        (status = 409, description = "No request is waiting (`device_reset_request_closed`)", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_reset_request_withdraw(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(body): ApiJson<TwoFactorResetWithdrawRequest>,
) -> Result<StatusCode, ApiError> {
    validate_device_id(&body.device_id)?;
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin reset withdraw tx"))?;
    // Writing first takes the write lock, so a decision and a withdrawal cannot both win.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock user for reset withdraw"))?;
    let device = load_device(&mut *tx, &auth.user_id)
        .await?
        .ok_or_else(device_mismatch)?;
    if device.device_hash != hash_device_id(&body.device_id) {
        return Err(device_mismatch());
    }
    let pending: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM device_reset_requests WHERE user_id = ? AND status = 'PENDING'",
    )
    .bind(&auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load pending device reset request"))?;
    let Some((request_id,)) = pending else {
        return Err(ApiError::conflict(
            "device_reset_request_closed",
            "No reset request is waiting for a decision",
        ));
    };
    withdraw_pending_reset_tx(&mut tx, &auth.user_id, now).await?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&auth.user_id),
        "two_factor.device_reset_withdrawn",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "by": "device" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit reset withdraw"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Lists the requests waiting for this account's client to approve. The number is never part of
/// the list. A second read within two seconds is `429 too_many_attempts`.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/two-factor/challenges",
    tag = "synapse-lab-two-factor",
    responses(
        (status = 200, description = "Waiting requests, oldest first", body = TwoFactorChallengeListResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 429, description = "Read again within two seconds (`too_many_attempts`)", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_challenges_list(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
) -> Result<Json<TwoFactorChallengeListResponse>, ApiError> {
    let now = state.clock.now_unix();
    state
        .two_factor_list_guard
        .check(&auth.user_id, now)
        .map_err(ApiError::too_many_attempts)?;
    if !load_methods(&state.db).await?.app || load_device(&state.db, &auth.user_id).await?.is_none()
    {
        return Ok(Json(TwoFactorChallengeListResponse { challenges: vec![] }));
    }
    let rows: Vec<(String, String, Option<String>, i64, i64)> = sqlx::query_as(
        r#"SELECT id, purpose, summary_fields, created_at, expires_at
           FROM two_factor_challenges
           WHERE user_id = ? AND status = 'PENDING' AND expires_at > ?
           ORDER BY created_at, id"#,
    )
    .bind(&auth.user_id)
    .bind(now)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list two-factor challenges"))?;
    let challenges = rows
        .into_iter()
        .map(|(id, purpose, fields, created_at, expires_at)| {
            let fields: Option<Vec<String>> =
                fields.and_then(|raw| serde_json::from_str(&raw).ok());
            TwoFactorChallengeDto {
                id,
                purpose,
                summary: TwoFactorChallengeSummary { fields },
                created_at: format_unix_utc(created_at),
                expires_at: format_unix_utc(expires_at),
            }
        })
        .collect();
    Ok(Json(TwoFactorChallengeListResponse { challenges }))
}

enum ApproveOutcome {
    Approved,
    NotFound,
    Closed(ClosedReason),
    Locked { retry_after: i64, failed: i64 },
    Wrong { failed: i64, closed: bool },
    WrongAndLocked { retry_after: i64, failed: i64 },
}

fn wrong_number_details(failed: i64) -> serde_json::Value {
    json!({ "failedAttempts": failed, "maxAttempts": MAX_WRONG_IN_ROW })
}

/// Approves a waiting request by the number the person read on the web page. Needs the access
/// token and the registered `deviceId`. Three wrong numbers close the request; five in a row
/// lock approving for 15 minutes, even for the right number.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/two-factor/challenges/{id}/approve",
    tag = "synapse-lab-two-factor",
    params(("id" = String, Path, description = "Challenge ID")),
    request_body = TwoFactorApproveRequest,
    responses(
        (status = 200, description = "Approved (also when it was already approved)", body = TwoFactorApproveResponse),
        (status = 400, description = "Malformed value, or a wrong number (`two_factor_code_invalid`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the registered device (`two_factor_device_mismatch`) or the method is off", body = ErrorBody),
        (status = 404, description = "No such request of the caller (`two_factor_challenge_not_found`)", body = ErrorBody),
        (status = 409, description = "The request is closed (`two_factor_challenge_closed`)", body = ErrorBody),
        (status = 429, description = "Approving is locked (`too_many_attempts`)", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_challenge_approve(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(challenge_id): Path<String>,
    ApiJson(body): ApiJson<TwoFactorApproveRequest>,
) -> Result<Json<TwoFactorApproveResponse>, ApiError> {
    require_app_method_on(load_methods(&state.db).await?.app)?;
    validate_device_id(&body.device_id)?;
    if body.code.len() != 4 || !body.code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::bad_request(
            "validation_error",
            "Invalid code: four digits expected",
        )
        .with_details(json!({ "field": "code" })));
    }
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor approve tx"))?;
    // Writing first takes the write lock, so parallel wrong numbers are all counted.
    let touched =
        sqlx::query("UPDATE two_factor_devices SET last_used_at = last_used_at WHERE user_id = ?")
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lock two-factor device"))?;
    if touched.rows_affected() == 0 {
        return Err(device_mismatch());
    }
    let device = load_device(&mut *tx, &auth.user_id)
        .await?
        .ok_or_else(device_mismatch)?;
    if device.device_hash != hash_device_id(&body.device_id) {
        return Err(device_mismatch());
    }

    let mut failed = device.failed_count;
    let outcome = 'decide: {
        if let Some(until) = device.locked_until {
            if until > now {
                break 'decide ApproveOutcome::Locked {
                    retry_after: until - now,
                    failed,
                };
            }
            // The lock ran out: the first wrong number after it counts as one.
            failed = 0;
            sqlx::query("UPDATE two_factor_devices SET failed_count = 0, locked_until = NULL WHERE user_id = ?")
                .bind(&auth.user_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("clear two-factor lock"))?;
        }
        let row: Option<(String, String, String, i64, i64)> = sqlx::query_as(
            r#"SELECT purpose, status, code_hmac, wrong_count, expires_at
               FROM two_factor_challenges WHERE id = ? AND user_id = ?"#,
        )
        .bind(&challenge_id)
        .bind(&auth.user_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("load two-factor challenge"))?;
        let Some((purpose, status, code_hmac, wrong_count, expires_at)) = row else {
            break 'decide ApproveOutcome::NotFound;
        };
        match status.as_str() {
            "APPROVED" => break 'decide ApproveOutcome::Approved,
            "PENDING" if expires_at > now => {}
            "PENDING" | "EXPIRED" => break 'decide ApproveOutcome::Closed(ClosedReason::Expired),
            "DENIED" => break 'decide ApproveOutcome::Closed(ClosedReason::Denied),
            "FAILED" => break 'decide ApproveOutcome::Closed(ClosedReason::Failed),
            _ => break 'decide ApproveOutcome::Closed(ClosedReason::Used),
        }
        if two_factor::code_matches(&state, &challenge_id, &body.code, &code_hmac) {
            sqlx::query(
                "UPDATE two_factor_challenges SET status = 'APPROVED', approved_at = ? WHERE id = ?",
            )
            .bind(now)
            .bind(&challenge_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("approve two-factor challenge"))?;
            sqlx::query(
                "UPDATE two_factor_devices SET failed_count = 0, locked_until = NULL, last_used_at = ? WHERE user_id = ?",
            )
            .bind(now)
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reset two-factor failures"))?;
            record_audit_tx(
                &mut tx,
                now,
                Some(&auth.user_id),
                "two_factor.challenge_approved",
                "user",
                Some(&auth.user_id),
                None,
                "SUCCESS",
                Some(&json!({ "purpose": purpose })),
            )
            .await?;
            break 'decide ApproveOutcome::Approved;
        }
        // A wrong number: counted for the challenge and, in a row, for the device.
        failed += 1;
        let wrong = wrong_count + 1;
        let locks = failed >= MAX_WRONG_IN_ROW;
        let closes = wrong >= MAX_WRONG_PER_CHALLENGE;
        sqlx::query("UPDATE two_factor_challenges SET wrong_count = ?, status = ? WHERE id = ?")
            .bind(wrong)
            .bind(if closes { "FAILED" } else { "PENDING" })
            .bind(&challenge_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("count wrong two-factor number"))?;
        sqlx::query(
            "UPDATE two_factor_devices SET failed_count = ?, locked_until = ? WHERE user_id = ?",
        )
        .bind(failed)
        .bind(locks.then_some(now + LOCK_SECONDS))
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("count wrong two-factor number on device"))?;
        if closes {
            record_audit_tx(
                &mut tx,
                now,
                Some(&auth.user_id),
                "two_factor.challenge_failed",
                "user",
                Some(&auth.user_id),
                None,
                "FAILURE",
                Some(&json!({ "purpose": purpose, "failedAttempts": failed })),
            )
            .await?;
        }
        if locks {
            record_audit_tx(
                &mut tx,
                now,
                Some(&auth.user_id),
                "two_factor.locked",
                "user",
                Some(&auth.user_id),
                None,
                "FAILURE",
                Some(&json!({ "failedAttempts": failed, "lockedUntil": format_unix_utc(now + LOCK_SECONDS) })),
            )
            .await?;
            break 'decide ApproveOutcome::WrongAndLocked {
                retry_after: LOCK_SECONDS,
                failed,
            };
        }
        ApproveOutcome::Wrong {
            failed,
            closed: closes,
        }
    };
    // The count is kept whatever the answer is, so commit before refusing.
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor approve"))?;

    match outcome {
        ApproveOutcome::Approved => Ok(Json(TwoFactorApproveResponse {
            status: "APPROVED".into(),
        })),
        ApproveOutcome::NotFound => Err(not_found_challenge()),
        ApproveOutcome::Closed(reason) => Err(closed_error(reason)),
        ApproveOutcome::Locked {
            retry_after,
            failed,
        }
        | ApproveOutcome::WrongAndLocked {
            retry_after,
            failed,
        } => Err(
            ApiError::too_many_attempts(retry_after as u64).with_details(json!({
                "retryAfterSeconds": retry_after,
                "failedAttempts": failed,
                "maxAttempts": MAX_WRONG_IN_ROW,
            })),
        ),
        ApproveOutcome::Wrong {
            failed,
            closed: true,
        } => Err(closed_error(ClosedReason::Failed).with_details(json!({
            "reason": "failed",
            "failedAttempts": failed,
            "maxAttempts": MAX_WRONG_IN_ROW,
        }))),
        ApproveOutcome::Wrong {
            failed,
            closed: false,
        } => Err(
            ApiError::bad_request("two_factor_code_invalid", "The number does not match")
                .with_details(wrong_number_details(failed)),
        ),
    }
}

/// Refuses a waiting request ("I did not ask for this"). Allowed while approving is locked.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/two-factor/challenges/{id}/deny",
    tag = "synapse-lab-two-factor",
    params(("id" = String, Path, description = "Challenge ID")),
    request_body = TwoFactorDenyRequest,
    responses(
        (status = 204, description = "Refused"),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the registered device (`two_factor_device_mismatch`) or the method is off", body = ErrorBody),
        (status = 404, description = "No such request of the caller (`two_factor_challenge_not_found`)", body = ErrorBody),
        (status = 409, description = "The request is closed (`two_factor_challenge_closed`)", body = ErrorBody)
    )
)]
pub async fn v1_two_factor_challenge_deny(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(challenge_id): Path<String>,
    ApiJson(body): ApiJson<TwoFactorDenyRequest>,
) -> Result<StatusCode, ApiError> {
    require_app_method_on(load_methods(&state.db).await?.app)?;
    validate_device_id(&body.device_id)?;
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor deny tx"))?;
    sqlx::query("UPDATE two_factor_devices SET last_used_at = last_used_at WHERE user_id = ?")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock two-factor device for deny"))?;
    let device = load_device(&mut *tx, &auth.user_id)
        .await?
        .ok_or_else(device_mismatch)?;
    if device.device_hash != hash_device_id(&body.device_id) {
        return Err(device_mismatch());
    }
    let row: Option<(String, String, i64)> = sqlx::query_as(
        "SELECT purpose, status, expires_at FROM two_factor_challenges WHERE id = ? AND user_id = ?",
    )
    .bind(&challenge_id)
    .bind(&auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load two-factor challenge for deny"))?;
    let Some((purpose, status, expires_at)) = row else {
        return Err(not_found_challenge());
    };
    if status != "PENDING" || expires_at <= now {
        let reason = match status.as_str() {
            "DENIED" => ClosedReason::Denied,
            "FAILED" => ClosedReason::Failed,
            "USED" | "APPROVED" => ClosedReason::Used,
            _ => ClosedReason::Expired,
        };
        return Err(closed_error(reason));
    }
    sqlx::query("UPDATE two_factor_challenges SET status = 'DENIED' WHERE id = ?")
        .bind(&challenge_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("deny two-factor challenge"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&auth.user_id),
        "two_factor.challenge_denied",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "purpose": purpose })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor deny"))?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Sign-in registration and reset request (ADR-0050) ----

/// The token row a registration or reset call presents.
struct TokenRow {
    id: String,
    user_id: String,
    expires_at: i64,
    used_at: Option<i64>,
}

async fn load_registration_token(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    raw: &str,
) -> Result<TokenRow, ApiError> {
    let row: Option<(String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT id, user_id, expires_at, used_at FROM device_registration_tokens WHERE token_hash = ?",
    )
    .bind(hash_token(raw))
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("load registration token"))?;
    let (id, user_id, expires_at, used_at) = row.ok_or_else(invalid_registration_token)?;
    Ok(TokenRow {
        id,
        user_id,
        expires_at,
        used_at,
    })
}

/// Registers this computer from the dialog a refused sign-in asked for, and signs in. The
/// password was checked when the token was made, so it is not asked again. The same `deviceId`
/// sent again answers `200` with a new session, so a lost answer is repaired by retrying.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/device",
    tag = "synapse-lab-auth",
    request_body = DeviceRegistrationRequest,
    responses(
        (status = 201, description = "Registered and signed in", body = AuthLoginResponse),
        (status = 200, description = "The same device was already registered; signed in", body = AuthLoginResponse),
        (status = 400, description = "Malformed `deviceId` or `deviceName` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unknown, expired or used token (`invalid_registration_token`)", body = ErrorBody),
        (status = 409, description = "Another device is registered (`two_factor_device_exists`)", body = ErrorBody)
    )
)]
pub async fn v1_auth_device_register(
    State(state): State<Arc<AppState>>,
    ApiJson(body): ApiJson<DeviceRegistrationRequest>,
) -> Result<(StatusCode, Json<AuthLoginResponse>), ApiError> {
    validate_device_id(&body.device_id)?;
    let name = validate_device_name(&body.device_name)?;
    let now = state.clock.now_unix();
    let device_hash = hash_device_id(&body.device_id);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin device registration tx"))?;
    // Writing first takes the write lock, so two registrations cannot both see "no device".
    sqlx::query("UPDATE device_registration_tokens SET used_at = used_at WHERE token_hash = ?")
        .bind(hash_token(&body.registration_token))
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock registration token"))?;
    let token = load_registration_token(&mut tx, &body.registration_token).await?;
    if token.expires_at <= now {
        return Err(invalid_registration_token());
    }
    let locked = sqlx::query(
        r#"UPDATE users SET version = version
           WHERE id = ? AND status = 'ACTIVE' AND must_change_password = 0"#,
    )
    .bind(&token.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lock user for device registration"))?;
    if locked.rows_affected() == 0 {
        return Err(invalid_registration_token());
    }

    let created = match load_device(&mut *tx, &token.user_id).await? {
        Some(existing) if existing.device_hash == device_hash => false,
        Some(_) => {
            return Err(ApiError::conflict(
                "two_factor_device_exists",
                "Another device is already registered; ask an administrator to reset it",
            ));
        }
        None => {
            // A used token only repairs a lost answer; it never registers.
            if token.used_at.is_some() {
                return Err(invalid_registration_token());
            }
            sqlx::query(
                r#"INSERT INTO two_factor_devices (user_id, device_hash, name, registered_at)
                   VALUES (?, ?, ?, ?)"#,
            )
            .bind(&token.user_id)
            .bind(&device_hash)
            .bind(&name)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("insert device at sign-in"))?;
            sqlx::query("UPDATE device_registration_tokens SET used_at = ? WHERE id = ?")
                .bind(now)
                .bind(&token.id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("use registration token"))?;
            true
        }
    };
    if created {
        record_audit_tx(
            &mut tx,
            now,
            Some(&token.user_id),
            "two_factor.device_registered",
            "user",
            Some(&token.user_id),
            None,
            "SUCCESS",
            Some(&json!({ "via": "sign_in" })),
        )
        .await?;
    }

    let session = issue_app_session_tx(&mut tx, &token.user_id, now).await?;
    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(format_unix_utc(now))
        .bind(&token.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update last_login_at"))?;
    touch_activity_tx(&mut tx, &token.user_id, now).await?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&token.user_id),
        "auth.login",
        "user",
        Some(&token.user_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit device registration"))?;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(AuthLoginResponse { session }),
    ))
}

/// Asks an administrator to remove the registered device because the person cannot use it any
/// more. The token of `device_mismatch` is spent. One request waits at a time.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/auth/device/reset-request",
    tag = "synapse-lab-auth",
    request_body = DeviceResetRequestCreate,
    responses(
        (status = 202, description = "Request waiting for a decision", body = DeviceResetRequestAccepted),
        (status = 400, description = "Reason missing or too long (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unknown, expired or used token (`invalid_registration_token`)", body = ErrorBody),
        (status = 409, description = "No device is registered (`two_factor_device_required`), or a request is already waiting (`device_reset_request_pending`)", body = ErrorBody)
    )
)]
pub async fn v1_auth_device_reset_request(
    State(state): State<Arc<AppState>>,
    ApiJson(body): ApiJson<DeviceResetRequestCreate>,
) -> Result<(StatusCode, Json<DeviceResetRequestAccepted>), ApiError> {
    let reason = validate_mandatory_reason(Some(&body.reason))?;
    let now = state.clock.now_unix();
    let now_iso = format_unix_utc(now);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin device reset request tx"))?;
    sqlx::query("UPDATE device_registration_tokens SET used_at = used_at WHERE token_hash = ?")
        .bind(hash_token(&body.registration_token))
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock registration token"))?;
    let token = load_registration_token(&mut tx, &body.registration_token).await?;
    if token.expires_at <= now || token.used_at.is_some() {
        return Err(invalid_registration_token());
    }
    let active =
        sqlx::query("UPDATE users SET version = version WHERE id = ? AND status = 'ACTIVE'")
            .bind(&token.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lock user for device reset request"))?;
    if active.rows_affected() == 0 {
        return Err(invalid_registration_token());
    }
    let device = load_device(&mut *tx, &token.user_id)
        .await?
        .ok_or_else(|| {
            ApiError::conflict(
                "two_factor_device_required",
                "No device is registered for this account",
            )
        })?;
    let (pending,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM device_reset_requests WHERE user_id = ? AND status = 'PENDING')",
    )
    .bind(&token.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending device reset request"))?;
    if pending {
        return Err(ApiError::conflict(
            "device_reset_request_pending",
            "A request for this account is already waiting for a decision",
        ));
    }
    let request_id = generate_prefixed_id("drr");
    sqlx::query(
        r#"INSERT INTO device_reset_requests
           (id, user_id, reason, device_name, device_registered_at, created_at)
           VALUES (?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&request_id)
    .bind(&token.user_id)
    .bind(&reason)
    .bind(&device.name)
    .bind(device.registered_at)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert device reset request"))?;
    sqlx::query("UPDATE device_registration_tokens SET used_at = ? WHERE id = ?")
        .bind(now)
        .bind(&token.id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("use registration token"))?;
    // The registered device, if its session is still open, learns of it. Only the time is told:
    // neither the reason nor the computer that asked (ADR-0050 decision 5).
    notify_tx(
        &mut tx,
        now,
        &token.user_id,
        "device.reset_requested",
        "기기 초기화 요청이 접수되었습니다",
        &format!(
            "내 계정에 등록된 기기를 초기화해 달라는 요청이 {now_iso}에 접수되었습니다. 직접 요청한 것이 아니면 '내가 요청하지 않았다'를 눌러 철회하세요."
        ),
        Some(&device_reset_ref(&request_id)),
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&token.user_id),
        "two_factor.device_reset_requested",
        "user",
        Some(&token.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit device reset request"))?;
    Ok((
        StatusCode::ACCEPTED,
        Json(DeviceResetRequestAccepted {
            requested_at: now_iso,
        }),
    ))
}

// ---- Administrator ----

const KNOWN_METHODS: [&str; 1] = ["app"];

async fn settings_dto(state: &AppState) -> Result<AdminTwoFactorSettingsDto, ApiError> {
    let policy = load_methods(&state.db).await?;
    let (devices,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM two_factor_devices")
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count two-factor devices"))?;
    let (registered, unregistered): (i64, i64) = sqlx::query_as(
        r#"SELECT COUNT(d.user_id), COUNT(*) - COUNT(d.user_id)
           FROM users u LEFT JOIN two_factor_devices d ON d.user_id = u.id
           WHERE u.status = 'ACTIVE'"#,
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count accounts by device"))?;
    Ok(AdminTwoFactorSettingsDto {
        version: policy.version,
        methods: vec![AdminTwoFactorMethodDto {
            method: "app".into(),
            enabled: policy.app,
            available: true,
            registered_devices: Some(devices),
        }],
        device: AdminDeviceRequirementDto {
            required: policy.device_required,
            registered_accounts: registered,
            unregistered_accounts: unregistered,
        },
    })
}

/// Reads which second-factor methods are on (`설정 > 2차 인증`).
#[utoipa::path(
    get,
    path = "/admin/api/settings/two-factor",
    tag = "admin-system",
    responses(
        (status = 200, description = "Methods and whether each is on and available", body = AdminTwoFactorSettingsDto),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody)
    )
)]
pub async fn admin_two_factor_settings_get(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminTwoFactorSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    Ok(Json(settings_dto(&state).await?))
}

/// Switches methods and the device requirement on or off. Needs a recent password
/// re-authentication, and a reason (1 to 500 characters) when either is switched off. Switching a
/// method off ends the waiting requests; neither switch removes registered devices (ADR-0049
/// decision 11, ADR-0050 decision 9).
#[utoipa::path(
    put,
    path = "/admin/api/settings/two-factor",
    tag = "admin-system",
    request_body = AdminTwoFactorSettingsUpdateRequest,
    responses(
        (status = 200, description = "Saved", body = AdminTwoFactorSettingsDto),
        (status = 400, description = "Unknown or missing method, or no reason for a switch-off", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 409, description = "Version conflict, or a method that is not available", body = ErrorBody)
    )
)]
pub async fn admin_two_factor_settings_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminTwoFactorSettingsUpdateRequest>,
) -> Result<Json<AdminTwoFactorSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now = state.clock.now_unix();
    admin.require_recent_reauth(now)?;

    // Every known method exactly once, nothing else.
    let methods_ok = req.methods.len() == KNOWN_METHODS.len()
        && KNOWN_METHODS
            .iter()
            .all(|known| req.methods.iter().filter(|m| m.method == *known).count() == 1);
    if !methods_ok {
        return Err(ApiError::bad_request(
            "validation_error",
            "methods must list every known method exactly once",
        )
        .with_details(json!({ "field": "methods" })));
    }
    let new_app = req
        .methods
        .iter()
        .find(|m| m.method == "app")
        .map(|m| m.enabled)
        .unwrap_or(true);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor settings tx"))?;
    // Writing first takes the write lock, so the version checked is the one replaced.
    sqlx::query("UPDATE policies SET version = version WHERE key = ?")
        .bind(METHODS_POLICY_KEY)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock two-factor settings"))?;
    let current = load_methods(&mut *tx).await?;
    if current.version != req.version {
        return Err(ApiError::conflict(
            "version_conflict",
            "Settings were modified concurrently",
        ));
    }
    let new_device_required = req.device_required.unwrap_or(current.device_required);
    if current.app == new_app && current.device_required == new_device_required {
        drop(tx);
        return Ok(Json(settings_dto(&state).await?));
    }
    let switching_off_app = current.app && !new_app;
    let switching_off = switching_off_app || (current.device_required && !new_device_required);
    let reason = if switching_off {
        Some(validate_mandatory_reason(req.reason.as_deref())?)
    } else {
        None
    };
    let next = current.version + 1;
    let value = serde_json::to_string(&two_factor::MethodsPolicy {
        app: new_app,
        device_required: new_device_required,
        version: next,
    })
    .map_err(|_| ApiError::internal("encode two-factor settings"))?;
    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at) VALUES (?, ?, ?, ?)
           ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                                          version = excluded.version,
                                          updated_at = excluded.updated_at"#,
    )
    .bind(METHODS_POLICY_KEY)
    .bind(&value)
    .bind(next)
    .bind(format_unix_utc(now))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("save two-factor settings"))?;
    if switching_off_app {
        sqlx::query(
            "UPDATE two_factor_challenges SET status = 'EXPIRED' WHERE status IN ('PENDING', 'APPROVED')",
        )
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("end waiting two-factor challenges"))?;
    }
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        "settings.two_factor_update",
        "policy",
        Some(METHODS_POLICY_KEY),
        None,
        "SUCCESS",
        Some(&json!({
            "method": "app",
            "enabled": new_app,
            "previousEnabled": current.app,
            "deviceRequired": new_device_required,
            "previousDeviceRequired": current.device_required,
            "reason": reason,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor settings"))?;
    Ok(Json(settings_dto(&state).await?))
}

/// Removes an account's registered second-factor device after a loss or a reinstall. Waiting
/// requests end, the wrong-number lock clears, a pending reset request is withdrawn and every app
/// session of the account ends, so the person signs in again and registers (ADR-0050); the
/// password is not touched.
#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/two-factor/reset",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminTwoFactorResetRequest,
    responses(
        (status = 204, description = "Device removed"),
        (status = 400, description = "Reason missing or longer than 500 characters", body = ErrorBody),
        (status = 403, description = "Forbidden (role, own account, protected target, or no recent reauth)", body = ErrorBody),
        (status = 404, description = "No such account, or no device registered", body = ErrorBody)
    )
)]
pub async fn admin_user_two_factor_reset(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(user_id): Path<String>,
    ApiJson(req): ApiJson<AdminTwoFactorResetRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now = state.clock.now_unix();
    admin.require_recent_reauth(now)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor reset tx"))?;
    let target_roles = load_user_roles_tx(&mut tx, &user_id).await?;
    check_admin_target_mutation(
        &admin.user_id,
        &admin.roles,
        &user_id,
        &target_roles,
        false,
        1,
    )?;
    require_may_modify_tx(&mut tx, &admin, &user_id, &target_roles, now).await?;
    let removed = sqlx::query("DELETE FROM two_factor_devices WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("reset two-factor device"))?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    close_waiting_for_user_tx(&mut tx, &user_id).await?;
    withdraw_pending_reset_tx(&mut tx, &user_id, now).await?;
    end_app_sessions_tx(&mut tx, &user_id, now).await?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        "two_factor.device_reset",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason, "via": "direct" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor reset"))?;
    Ok(StatusCode::NO_CONTENT)
}
