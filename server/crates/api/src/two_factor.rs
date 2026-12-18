//! App number-matching second factor: device, challenges and limits (issue #94, ADR-0049).
//!
//! A challenge is made for one purpose, shows a random four-digit number to the web page that
//! asked, and is approved when the account's registered client enters that number. This module
//! holds the rules every route shares: the method switch, the device check, issuing (real and
//! decoy), the one-per-account limits, and the web page's confirm. The routes are in
//! [`crate::handlers::two_factor`]; web features (recovery, own-details change) call
//! [`issue_challenge`], [`issue_decoy`] and [`confirm_challenge`].

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Sqlite, SqliteExecutor, Transaction};
use synapse_lab_crypto::{
    generate_four_digit_code, generate_opaque_token, generate_prefixed_id, hash_token,
    hmac_sha256_hex, verify_hmac_sha256_hex,
};
use synapse_lab_domain::format_unix_utc;
use zeroize::Zeroizing;

use crate::auth_extractors::record_audit_tx;
use crate::error::ApiError;
use crate::state::AppState;

/// Key of the method switches in `policies` (`docs/user-approval.md` 9, ADR-0049 decision 11).
pub const METHODS_POLICY_KEY: &str = "two_factor_methods";
/// Seconds a challenge may be approved after it was made.
pub const CHALLENGE_TTL_SECONDS: i64 = 120;
/// Seconds the web page may confirm after the approval.
pub const CONFIRM_WINDOW_SECONDS: i64 = 60;
/// A challenge never lives longer than this, from its making.
pub const CHALLENGE_HARD_CAP_SECONDS: i64 = 180;
/// Wrong numbers that close one challenge.
pub const MAX_WRONG_PER_CHALLENGE: i64 = 3;
/// Wrong numbers in a row (across challenges) that lock approving.
pub const MAX_WRONG_IN_ROW: i64 = 5;
pub const LOCK_SECONDS: i64 = 15 * 60;
/// Least gap between two challenges of one account, and how many fit in the window.
pub const REISSUE_COOLDOWN_SECONDS: i64 = 30;
pub const ISSUE_WINDOW_SECONDS: i64 = 10 * 60;
pub const ISSUE_MAX_IN_WINDOW: i64 = 5;
/// Least gap between two reads of the waiting list by one account.
pub const LIST_MIN_INTERVAL_SECONDS: i64 = 2;
/// Expired rows are removed this long after they expired.
const SWEEP_AFTER_SECONDS: i64 = 10 * 60;
const CODE_DOMAIN: &str = "synapse-lab:v1:two-factor-code";

/// What a challenge approves. The strings are the contract's `purpose` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    ProfileChange,
    PasswordRecovery,
    LoginIdRecovery,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::ProfileChange => "profile_change",
            Purpose::PasswordRecovery => "password_recovery",
            Purpose::LoginIdRecovery => "login_id_recovery",
        }
    }
}

/// Field names a `profile_change` challenge may list for the client (never their values).
const SUMMARY_FIELD_NAMES: [&str; 4] = ["name", "email", "phone", "department"];

/// What an administrator switched on: the methods (`app` is on until someone switches it off)
/// and, with ADR-0050, whether the linked client needs a registered device to sign in
/// (`device_required`, on until someone switches it off).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct MethodsPolicy {
    #[serde(default = "on")]
    pub app: bool,
    #[serde(default = "on")]
    pub device_required: bool,
    /// Optimistic lock of the stored setting; 1 while nothing has been stored.
    #[serde(skip, default = "first_version")]
    pub version: i64,
}

fn on() -> bool {
    true
}

fn first_version() -> i64 {
    1
}

pub async fn load_methods<'e>(db: impl SqliteExecutor<'e>) -> Result<MethodsPolicy, ApiError> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT value_json, version FROM policies WHERE key = ?")
            .bind(METHODS_POLICY_KEY)
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load two-factor methods"))?;
    let Some((raw, version)) = row else {
        return Ok(MethodsPolicy {
            app: true,
            device_required: true,
            version: 1,
        });
    };
    let mut policy: MethodsPolicy =
        serde_json::from_str(&raw).map_err(|_| ApiError::internal("decode two-factor methods"))?;
    policy.version = version;
    Ok(policy)
}

pub(crate) fn disabled() -> ApiError {
    ApiError::forbidden(
        "two_factor_disabled",
        "The administrator has turned this second factor off",
    )
}

pub(crate) fn device_mismatch() -> ApiError {
    ApiError::forbidden(
        "two_factor_device_mismatch",
        "This is not the registered second-factor device",
    )
}

/// Checks the shape of a client-made `deviceId`: 43 URL-safe base64 characters that decode to 32
/// bytes which are not one byte repeated (`docs/client-integration-auth.md` 7.7).
pub fn validate_device_id(device_id: &str) -> Result<(), ApiError> {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    let bad = || {
        ApiError::bad_request("validation_error", "Invalid deviceId: wrong format")
            .with_details(json!({ "field": "deviceId" }))
    };
    if device_id.len() != 43
        || !device_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(bad());
    }
    let decoded = URL_SAFE_NO_PAD.decode(device_id).map_err(|_| bad())?;
    if decoded.len() != 32 || decoded.iter().all(|b| *b == decoded[0]) {
        return Err(bad());
    }
    Ok(())
}

pub fn hash_device_id(device_id: &str) -> String {
    hash_token(device_id)
}

/// Seconds a registration token lives (ADR-0050 decision 3).
pub const REGISTRATION_TOKEN_TTL_SECONDS: i64 = 10 * 60;
/// How long a rejected reset request is still shown to the person at sign-in.
const REJECTED_REQUEST_SHOWN_SECONDS: i64 = 7 * 24 * 60 * 60;

fn device_id_missing() -> ApiError {
    ApiError::bad_request("validation_error", "deviceId is required")
        .with_details(json!({ "field": "deviceId" }))
}

pub(crate) fn invalid_registration_token() -> ApiError {
    ApiError::unauthorized(
        "invalid_registration_token",
        "The registration token is invalid, expired or already used; sign in again",
    )
}

/// Which request of decision 5 the person has, for the answer to a sign-in from another PC:
/// `{"status":"PENDING"}`, or `{"status":"REJECTED","reason":..}` for a week after the decision.
async fn reset_request_state(
    state: &AppState,
    user_id: &str,
    now: i64,
) -> Result<Option<serde_json::Value>, ApiError> {
    let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT status, decision_reason, closed_at FROM device_reset_requests
           WHERE user_id = ? AND status IN ('PENDING', 'REJECTED')
           ORDER BY created_at DESC, id DESC LIMIT 1"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load device reset request state"))?;
    Ok(row.and_then(|(status, reason, closed_at)| {
        if status == "PENDING" {
            return Some(json!({ "status": "PENDING" }));
        }
        let closed = closed_at
            .as_deref()
            .and_then(synapse_lab_domain::parse_utc_timestamp)
            .unwrap_or(0);
        (now - closed <= REJECTED_REQUEST_SHOWN_SECONDS)
            .then(|| json!({ "status": "REJECTED", "reason": reason }))
    }))
}

/// Makes a registration token for `user_id`; only its hash is stored. Sweeps expired ones.
async fn issue_registration_token(
    state: &AppState,
    user_id: &str,
    now: i64,
) -> Result<Zeroizing<String>, ApiError> {
    let token = Zeroizing::new(generate_opaque_token());
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin registration token tx"))?;
    sqlx::query("DELETE FROM device_registration_tokens WHERE expires_at < ?")
        .bind(now - SWEEP_AFTER_SECONDS)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("sweep registration tokens"))?;
    sqlx::query(
        r#"INSERT INTO device_registration_tokens (id, user_id, token_hash, created_at, expires_at)
           VALUES (?, ?, ?, ?, ?)"#,
    )
    .bind(generate_prefixed_id("drt"))
    .bind(user_id)
    .bind(hash_token(&token))
    .bind(now)
    .bind(now + REGISTRATION_TOKEN_TTL_SECONDS)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert registration token"))?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit registration token"))?;
    Ok(token)
}

/// What `auth/login` does about the device once the password, the account status and a pending
/// password change are settled (ADR-0050 decision 3, steps 4 to 6). Returns `Ok` when the
/// requirement is off or the ID is the registered one.
pub async fn check_device_at_login(
    state: &AppState,
    user_id: &str,
    device_id: Option<&str>,
) -> Result<(), ApiError> {
    if !load_methods(&state.db).await?.device_required {
        return Ok(());
    }
    let device_id = device_id.ok_or_else(device_id_missing)?;
    validate_device_id(device_id)?;
    let now = state.clock.now_unix();
    match load_device(&state.db, user_id).await? {
        Some(device) if device.device_hash == hash_device_id(device_id) => Ok(()),
        Some(device) => {
            let token = issue_registration_token(state, user_id, now).await?;
            let mut details = json!({
                "registrationToken": token.as_str(),
                "deviceName": device.name,
                "registeredAt": format_unix_utc(device.registered_at),
            });
            if let Some(request) = reset_request_state(state, user_id, now).await? {
                details["resetRequest"] = request;
            }
            Err(ApiError::forbidden(
                "device_mismatch",
                "This computer is not the registered device of the account",
            )
            .with_details(details))
        }
        None => {
            let token = issue_registration_token(state, user_id, now).await?;
            Err(ApiError::forbidden(
                "device_registration_required",
                "Register this computer to sign in",
            )
            .with_details(json!({ "registrationToken": token.as_str() })))
        }
    }
}

/// The same check for `auth/refresh`: no token is handed out (a refresh token is not a proof of
/// the password), and the caller leaves the session untouched when this fails.
pub async fn check_device_at_refresh(
    state: &AppState,
    user_id: &str,
    device_id: Option<&str>,
) -> Result<(), ApiError> {
    if !load_methods(&state.db).await?.device_required {
        return Ok(());
    }
    let device_id = device_id.ok_or_else(device_id_missing)?;
    validate_device_id(device_id)?;
    match load_device(&state.db, user_id).await? {
        Some(device) if device.device_hash == hash_device_id(device_id) => Ok(()),
        Some(_) => Err(ApiError::forbidden(
            "device_mismatch",
            "This computer is not the registered device of the account",
        )),
        None => Err(ApiError::forbidden(
            "device_registration_required",
            "Sign in again to register this computer",
        )),
    }
}

/// Ends every app session of the account (a release or a reset of its device).
pub(crate) async fn end_app_sessions_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'device_removed', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now.to_string())
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("end app sessions of removed device"))?;
    Ok(())
}

/// Closes the account's pending reset request, if any, because the device went away by another
/// route.
pub(crate) async fn withdraw_pending_reset_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now: i64,
) -> Result<(), ApiError> {
    let now_iso = format_unix_utc(now);
    sqlx::query(
        r#"UPDATE device_reset_requests
           SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE user_id = ? AND status = 'PENDING'"#,
    )
    .bind(now_iso)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("withdraw device reset request"))?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Device {
    pub device_hash: String,
    pub name: String,
    pub failed_count: i64,
    pub locked_until: Option<i64>,
    pub registered_at: i64,
}

pub async fn load_device<'e>(
    db: impl SqliteExecutor<'e>,
    user_id: &str,
) -> Result<Option<Device>, ApiError> {
    let row: Option<(String, String, i64, Option<i64>, i64)> = sqlx::query_as(
        r#"SELECT device_hash, name, failed_count, locked_until, registered_at
           FROM two_factor_devices WHERE user_id = ?"#,
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load two-factor device"))?;
    Ok(row.map(
        |(device_hash, name, failed_count, locked_until, registered_at)| Device {
            device_hash,
            name,
            failed_count,
            locked_until,
            registered_at,
        },
    ))
}

/// Why a challenge no longer accepts anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClosedReason {
    Expired,
    Failed,
    Denied,
    Used,
}

impl ClosedReason {
    pub fn as_str(self) -> &'static str {
        match self {
            ClosedReason::Expired => "expired",
            ClosedReason::Failed => "failed",
            ClosedReason::Denied => "denied",
            ClosedReason::Used => "used",
        }
    }
}

/// A challenge as the page that asked receives it, once.
pub struct IssuedChallenge {
    pub id: String,
    /// The number the web page shows. Zeroized when dropped; never stored or logged.
    pub code: Zeroizing<String>,
    /// Authorizes the confirm; only its hash is stored.
    pub secret: Zeroizing<String>,
    pub expires_at: i64,
}

fn code_message(challenge_id: &str, code: &str) -> String {
    format!("{CODE_DOMAIN}:{challenge_id}:{code}")
}

pub(crate) fn code_hmac(
    state: &AppState,
    challenge_id: &str,
    code: &str,
) -> Result<String, ApiError> {
    hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &code_message(challenge_id, code),
    )
    .map_err(|_| ApiError::internal("hmac two-factor code"))
}

pub(crate) fn code_matches(state: &AppState, challenge_id: &str, code: &str, stored: &str) -> bool {
    verify_hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &code_message(challenge_id, code),
        stored,
    )
}

fn summary_json(fields: &[&str]) -> Result<Option<String>, ApiError> {
    if fields.is_empty() {
        return Ok(None);
    }
    if fields.iter().any(|f| !SUMMARY_FIELD_NAMES.contains(f)) {
        return Err(ApiError::internal("unknown two-factor summary field"));
    }
    serde_json::to_string(fields)
        .map(Some)
        .map_err(|_| ApiError::internal("encode two-factor summary"))
}

async fn insert_challenge(
    tx: &mut Transaction<'_, Sqlite>,
    state: &AppState,
    user_id: Option<&str>,
    purpose: Purpose,
    summary_fields: &[&str],
    action_digest: Option<&str>,
    now: i64,
) -> Result<IssuedChallenge, ApiError> {
    let id = generate_prefixed_id("tfc");
    let code = generate_four_digit_code();
    let secret = Zeroizing::new(generate_opaque_token());
    let expires_at = now + CHALLENGE_TTL_SECONDS;
    sqlx::query(
        r#"INSERT INTO two_factor_challenges
           (id, user_id, method, purpose, summary_fields, code_hmac, secret_hash, action_digest,
            status, wrong_count, created_at, expires_at)
           VALUES (?, ?, 'app', ?, ?, ?, ?, ?, 'PENDING', 0, ?, ?)"#,
    )
    .bind(&id)
    .bind(user_id)
    .bind(purpose.as_str())
    .bind(summary_json(summary_fields)?)
    .bind(code_hmac(state, &id, &code)?)
    .bind(hash_token(&secret))
    .bind(action_digest)
    .bind(now)
    .bind(expires_at)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("insert two-factor challenge"))?;
    Ok(IssuedChallenge {
        id,
        code,
        secret,
        expires_at,
    })
}

async fn sweep_expired(tx: &mut Transaction<'_, Sqlite>, now: i64) -> Result<(), ApiError> {
    sqlx::query("DELETE FROM two_factor_challenges WHERE expires_at < ?")
        .bind(now - SWEEP_AFTER_SECONDS)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("sweep two-factor challenges"))?;
    Ok(())
}

/// Makes a real challenge for `user_id`. Refuses with the error a signed-in page may show:
/// `403 two_factor_disabled`, `403 two_factor_not_available` (not an active ordinary account),
/// `409 two_factor_device_required`, or `429 too_many_attempts` while the device is locked or the
/// re-issue limits (30 s apart, 5 in 10 minutes) are used up. Open recovery pages must decide
/// eligibility first and call [`issue_decoy`] instead of showing these errors.
///
/// A new challenge ends the account's waiting ones of the same purpose.
pub async fn issue_challenge(
    state: &AppState,
    user_id: &str,
    actor_id: Option<&str>,
    purpose: Purpose,
    summary_fields: &[&str],
    action_digest: Option<&str>,
) -> Result<IssuedChallenge, ApiError> {
    if !load_methods(&state.db).await?.app {
        return Err(disabled());
    }
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor issue tx"))?;
    // Writing first takes the write lock, so the checks below and the insert see one state.
    let locked =
        sqlx::query("UPDATE users SET version = version WHERE id = ? AND status = 'ACTIVE'")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lock user for two-factor issue"))?;
    let (has_admin_role,): (bool,) =
        sqlx::query_as("SELECT EXISTS(SELECT 1 FROM admin_roles WHERE user_id = ?)")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check admin role for two-factor"))?;
    if locked.rows_affected() == 0 || has_admin_role {
        return Err(ApiError::forbidden(
            "two_factor_not_available",
            "Second-factor approval is not available for this account",
        ));
    }
    let device = load_device(&mut *tx, user_id).await?.ok_or_else(|| {
        ApiError::conflict(
            "two_factor_device_required",
            "No second-factor device is registered for this account",
        )
    })?;
    if let Some(until) = device.locked_until.filter(|u| *u > now) {
        return Err(ApiError::too_many_attempts((until - now) as u64));
    }
    let (last, in_window, oldest_in_window): (Option<i64>, i64, Option<i64>) = sqlx::query_as(
        r#"SELECT MAX(created_at),
                  COUNT(CASE WHEN created_at > ?2 THEN 1 END),
                  MIN(CASE WHEN created_at > ?2 THEN created_at END)
           FROM two_factor_challenges WHERE user_id = ?1"#,
    )
    .bind(user_id)
    .bind(now - ISSUE_WINDOW_SECONDS)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("count two-factor challenges"))?;
    if let Some(last) = last.filter(|l| now - *l < REISSUE_COOLDOWN_SECONDS) {
        return Err(ApiError::too_many_attempts(
            (REISSUE_COOLDOWN_SECONDS - (now - last)) as u64,
        ));
    }
    if in_window >= ISSUE_MAX_IN_WINDOW {
        let free_at = oldest_in_window.unwrap_or(now) + ISSUE_WINDOW_SECONDS;
        return Err(ApiError::too_many_attempts((free_at - now).max(1) as u64));
    }
    sqlx::query(
        r#"UPDATE two_factor_challenges SET status = 'EXPIRED'
           WHERE user_id = ? AND purpose = ? AND status IN ('PENDING', 'APPROVED')"#,
    )
    .bind(user_id)
    .bind(purpose.as_str())
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("replace waiting two-factor challenges"))?;
    sweep_expired(&mut tx, now).await?;
    let issued = insert_challenge(
        &mut tx,
        state,
        Some(user_id),
        purpose,
        summary_fields,
        action_digest,
        now,
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now,
        actor_id,
        "two_factor.challenge_issued",
        "user",
        Some(user_id),
        None,
        "SUCCESS",
        Some(&json!({ "purpose": purpose.as_str(), "fields": summary_fields })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor issue"))?;
    Ok(issued)
}

/// Makes a challenge that belongs to nobody, for an open recovery page whose input matched no
/// usable account. It has the same shape, number format and life as a real one and is never
/// approved, so the page cannot tell it apart (ADR-0049 decision 7). Nothing is audited.
pub async fn issue_decoy(state: &AppState, purpose: Purpose) -> Result<IssuedChallenge, ApiError> {
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor decoy tx"))?;
    sweep_expired(&mut tx, now).await?;
    let issued = insert_challenge(&mut tx, state, None, purpose, &[], None, now).await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor decoy"))?;
    Ok(issued)
}

/// What the web page learns when it presses **Confirm**.
#[derive(Debug, PartialEq, Eq)]
pub enum ConfirmOutcome {
    /// Approved and now used up: the caller carries out the action.
    Approved {
        user_id: String,
        purpose: String,
    },
    /// Not approved yet; the page keeps its button.
    Pending,
    Closed(ClosedReason),
}

/// The page's confirm: approved challenges are used once, inside the confirm window, and only
/// with the secret the page received and for the `expected` purpose. `action_digest` must equal the stored one when the
/// challenge carries one (`409 two_factor_action_mismatch`, nothing used up).
pub async fn confirm_challenge(
    state: &AppState,
    challenge_id: &str,
    secret: &str,
    expected: Purpose,
    action_digest: Option<&str>,
) -> Result<ConfirmOutcome, ApiError> {
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin two-factor confirm tx"))?;
    // Writing first takes the write lock, so two confirms cannot both use the challenge.
    sqlx::query("UPDATE two_factor_challenges SET status = status WHERE id = ?")
        .bind(challenge_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock two-factor challenge"))?;
    #[allow(clippy::type_complexity)]
    let row: Option<(
        Option<String>,
        String,
        String,
        Option<String>,
        String,
        i64,
        i64,
        Option<i64>,
    )> = sqlx::query_as(
        r#"SELECT user_id, purpose, secret_hash, action_digest, status,
                      created_at, expires_at, approved_at
               FROM two_factor_challenges WHERE id = ?"#,
    )
    .bind(challenge_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("load two-factor challenge"))?;
    let Some((
        user_id,
        purpose,
        secret_hash,
        stored_digest,
        status,
        created_at,
        expires_at,
        approved_at,
    )) = row
    else {
        return Ok(ConfirmOutcome::Closed(ClosedReason::Expired));
    };
    if hash_token(secret) != secret_hash || purpose != expected.as_str() {
        // A wrong secret, or a challenge made for another purpose, reads like an unknown one and
        // is never used up.
        return Ok(ConfirmOutcome::Closed(ClosedReason::Expired));
    }
    let outcome = match status.as_str() {
        "PENDING" if now >= expires_at => ConfirmOutcome::Closed(ClosedReason::Expired),
        "PENDING" => ConfirmOutcome::Pending,
        "APPROVED" => {
            let deadline = (approved_at.unwrap_or(created_at) + CONFIRM_WINDOW_SECONDS)
                .min(created_at + CHALLENGE_HARD_CAP_SECONDS);
            if now > deadline {
                ConfirmOutcome::Closed(ClosedReason::Expired)
            } else if stored_digest.as_deref() != action_digest {
                return Err(ApiError::conflict(
                    "two_factor_action_mismatch",
                    "The request differs from the one that was approved",
                ));
            } else {
                let used = sqlx::query(
                    "UPDATE two_factor_challenges SET status = 'USED' WHERE id = ? AND status = 'APPROVED'",
                )
                .bind(challenge_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("use two-factor challenge"))?;
                if used.rows_affected() == 0 {
                    ConfirmOutcome::Closed(ClosedReason::Used)
                } else {
                    let user_id = user_id.clone().unwrap_or_default();
                    record_audit_tx(
                        &mut tx,
                        now,
                        Some(&user_id),
                        "two_factor.challenge_used",
                        "user",
                        Some(&user_id),
                        None,
                        "SUCCESS",
                        Some(&json!({ "purpose": purpose })),
                    )
                    .await?;
                    ConfirmOutcome::Approved { user_id, purpose }
                }
            }
        }
        "DENIED" => ConfirmOutcome::Closed(ClosedReason::Denied),
        "FAILED" => ConfirmOutcome::Closed(ClosedReason::Failed),
        "USED" => ConfirmOutcome::Closed(ClosedReason::Used),
        _ => ConfirmOutcome::Closed(ClosedReason::Expired),
    };
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit two-factor confirm"))?;
    Ok(outcome)
}

/// When the challenge stops accepting anything, whatever its state. `None` for an unknown id.
pub async fn challenge_expires_at<'e>(
    db: impl SqliteExecutor<'e>,
    challenge_id: &str,
) -> Result<Option<i64>, ApiError> {
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT expires_at FROM two_factor_challenges WHERE id = ?")
            .bind(challenge_id)
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load two-factor challenge expiry"))?;
    Ok(row.map(|(at,)| at))
}

/// How many challenges wait for this account's client, for `session/status`. Zero when the
/// method is switched off or the account has no device.
pub async fn pending_count(state: &AppState, user_id: &str) -> Result<u32, ApiError> {
    if !load_methods(&state.db).await?.app {
        return Ok(0);
    }
    let now = state.clock.now_unix();
    let (count,): (i64,) = sqlx::query_as(
        r#"SELECT COUNT(*) FROM two_factor_challenges c
           WHERE c.user_id = ? AND c.status = 'PENDING' AND c.expires_at > ?
             AND EXISTS (SELECT 1 FROM two_factor_devices d WHERE d.user_id = c.user_id)"#,
    )
    .bind(user_id)
    .bind(now)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count waiting two-factor challenges"))?;
    Ok(u32::try_from(count).unwrap_or(u32::MAX))
}

/// Ends every waiting challenge of one account (a release or a reset of its device).
pub(crate) async fn close_waiting_for_user_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE two_factor_challenges SET status = 'EXPIRED' WHERE user_id = ? AND status IN ('PENDING', 'APPROVED')",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("close waiting two-factor challenges"))?;
    Ok(())
}

/// Per-account guard on reading the waiting list: kept in memory, never written to the database.
#[derive(Default)]
pub struct ListGuard {
    seen: Mutex<HashMap<String, i64>>,
}

impl ListGuard {
    /// `Err` with the seconds to wait when the account read the list less than
    /// [`LIST_MIN_INTERVAL_SECONDS`] ago; otherwise remembers this read.
    pub fn check(&self, user_id: &str, now: i64) -> Result<(), u64> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(last) = seen.get(user_id) {
            let wait = LIST_MIN_INTERVAL_SECONDS - (now - *last);
            if wait > 0 {
                return Err(wait as u64);
            }
        }
        if seen.len() >= 10_000 {
            seen.retain(|_, last| now - *last < LIST_MIN_INTERVAL_SECONDS);
        }
        seen.insert(user_id.to_string(), now);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_must_be_43_url_safe_characters_of_32_varied_bytes() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine;
        let good = URL_SAFE_NO_PAD.encode((0u8..32).collect::<Vec<_>>());
        assert_eq!(good.len(), 43);
        assert!(validate_device_id(&good).is_ok());
        assert!(validate_device_id(&good[..42]).is_err());
        assert!(validate_device_id(&format!("{good}A")).is_err());
        assert!(validate_device_id(&format!("{}+", &good[..42])).is_err());
        assert!(validate_device_id(&URL_SAFE_NO_PAD.encode([0u8; 32])).is_err());
        assert!(validate_device_id(&URL_SAFE_NO_PAD.encode([9u8; 32])).is_err());
    }

    #[test]
    fn list_guard_refuses_a_second_read_within_two_seconds() {
        let guard = ListGuard::default();
        assert!(guard.check("u1", 100).is_ok());
        assert_eq!(guard.check("u1", 101), Err(1));
        assert!(guard.check("u2", 101).is_ok());
        assert!(guard.check("u1", 102).is_ok());
    }
}
