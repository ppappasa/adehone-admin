//! Proof that the email address on an account is the account holder's (issue #93, ADR-0054).
//!
//! The account holder asks, on `설정 > 계정`, for a six-digit code to be mailed to the address on
//! file and enters it. The code goes through the mail queue ([`crate::mail_outbox`]), so the answer
//! never waits for the mail server. It is valid for ten minutes, takes five tries and is used once;
//! it is kept only as a keyed hash tied to the address it was sent to. A proven address is stored
//! as a keyed hash of the account and the address, so any change of the address, from any screen,
//! drops the mark without that screen having to know about it. Nothing here logs or audits an
//! address or a code.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use synapse_lab_crypto::{generate_six_digit_code, hmac_sha256_hex, verify_hmac_sha256_hex};
use synapse_lab_domain::format_unix_utc;

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::contact::{self, Contact};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::mail;
use crate::mail_outbox::{self, Delivery, Kind, NewMessage};
use crate::state::AppState;

/// How long a code works.
const CODE_TTL_SECONDS: i64 = 600;
/// Least time between two codes for one account.
const RESEND_INTERVAL_SECONDS: i64 = 60;
/// Wrong tries a code allows. The fifth wrong one deletes it.
const MAX_WRONG_TRIES: i64 = 5;

fn code_mac(
    state: &AppState,
    user_id: &str,
    address_mac: &str,
    code: &str,
) -> Result<String, ApiError> {
    hmac_sha256_hex(
        state.hmac_secret.as_ref(),
        &format!("synapse-lab:v1:email-code:{user_id}:{address_mac}:{code}"),
    )
    .map_err(|_| ApiError::internal("hmac email code"))
}

fn invalid_code(remaining: Option<i64>) -> ApiError {
    let err = ApiError::bad_request(
        "verification_code_invalid",
        "The code is wrong or has expired",
    );
    match remaining {
        Some(left) => err.with_details(json!({ "remainingAttempts": left })),
        None => err,
    }
}

/// What the account screen shows about the address on file.
pub(crate) async fn state_of(
    state: &AppState,
    user_id: &str,
    contact: &Contact,
    stored_mark: Option<&str>,
) -> Result<AccountEmailVerificationDto, ApiError> {
    let verified = contact::email_is_verified(state, user_id, contact, stored_mark);
    let usable_mail = mail::load(&state.db).await?.is_available();
    let available = usable_mail && contact.email.is_some();
    let mut pending = None;
    if !verified {
        if let Some(email) = contact.email.as_deref() {
            let now = state.clock.now_unix();
            let row: Option<(String, Option<String>, i64, i64)> = sqlx::query_as(
                "SELECT address_mac, outbox_id, created_at, expires_at \
                 FROM email_verifications WHERE user_id = ?",
            )
            .bind(user_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("read email verification"))?;
            if let Some((address_mac, outbox_id, created_at, expires_at)) = row {
                if expires_at > now && address_mac == contact::email_mac(state, user_id, email)? {
                    let delivery = match outbox_id.as_deref() {
                        Some(id) => mail_outbox::delivery_of(&state.db, id).await?,
                        None => None,
                    };
                    pending = Some(EmailVerificationPendingDto {
                        delivery: match delivery.unwrap_or(Delivery::Queued) {
                            Delivery::Queued => "QUEUED",
                            Delivery::Sent => "SENT",
                            Delivery::Failed => "FAILED",
                        }
                        .to_owned(),
                        expires_at: format_unix_utc(expires_at),
                        resend_after_seconds: (created_at + RESEND_INTERVAL_SECONDS - now).max(0)
                            as u64,
                    });
                }
            }
        }
    }
    Ok(AccountEmailVerificationDto {
        verified,
        available,
        pending,
    })
}

/// Queues a six-digit code for the address on file. Answers at once: it says the code was queued,
/// not that it arrived (the account screen shows the delivery state). A new request replaces the
/// code before it, and is refused for a minute after the last one and beyond the daily send
/// limits.
#[utoipa::path(
    post,
    path = "/admin/api/auth/account/email-verification",
    tag = "admin-auth",
    responses(
        (status = 202, description = "The code was queued for the address on file", body = EmailVerificationRequestResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody),
        (status = 409, description = "`email_not_registered`, `email_already_verified` or `mail_unavailable` (no tested mail connection)", body = ErrorBody),
        (status = 429, description = "A code was asked for a minute ago, or a daily send limit is reached (`too_many_attempts`, `Retry-After`)", body = ErrorBody)
    )
)]
pub async fn admin_email_verification_request(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<(StatusCode, Json<EmailVerificationRequestResponse>), ApiError> {
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin email verification tx"))?;
    // Writing first takes the write lock, so the checks below cannot change before the insert.
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&admin.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock account for email verification"))?;
    let (sealed, mark): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT contact_sealed, email_verified_mac FROM users WHERE id = ?")
            .bind(&admin.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load account contact"))?;
    let own = contact::open(
        &state,
        &contact::user_aad(&admin.user_id),
        sealed.as_deref(),
    )?
    .unwrap_or_default();
    let Some(email) = own.email.clone() else {
        return Err(ApiError::conflict(
            "email_not_registered",
            "This account has no email address",
        ));
    };
    if contact::email_is_verified(&state, &admin.user_id, &own, mark.as_deref()) {
        return Err(ApiError::conflict(
            "email_already_verified",
            "The email address is already verified",
        ));
    }
    if !mail::load(&mut *tx).await?.is_available() {
        return Err(ApiError::conflict(
            "mail_unavailable",
            "Mail is not set up on this server",
        ));
    }
    let last: Option<(i64,)> =
        sqlx::query_as("SELECT created_at FROM email_verifications WHERE user_id = ?")
            .bind(&admin.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("read last email verification"))?;
    if let Some((created_at,)) = last {
        let wait = created_at + RESEND_INTERVAL_SECONDS - now;
        if wait > 0 {
            return Err(ApiError::too_many_attempts(wait as u64));
        }
    }
    let recipient = mail_outbox::recipient_mac(&state, &email)?;
    mail_outbox::check_send_limits_tx(&mut tx, &admin.user_id, &recipient, now).await?;

    let code = generate_six_digit_code();
    let address_mac = contact::email_mac(&state, &admin.user_id, &email)?;
    let outbox_id = mail_outbox::enqueue_tx(
        &mut tx,
        &state,
        &NewMessage {
            kind: Kind::EmailVerification,
            user_id: &admin.user_id,
            to: &email,
            code: &code,
            ttl_seconds: CODE_TTL_SECONDS,
        },
        now,
    )
    .await?;
    sqlx::query(
        r#"INSERT INTO email_verifications
           (user_id, code_mac, address_mac, outbox_id, wrong_count, created_at, expires_at)
           VALUES (?, ?, ?, ?, 0, ?, ?)
           ON CONFLICT(user_id) DO UPDATE SET
             code_mac = excluded.code_mac, address_mac = excluded.address_mac,
             outbox_id = excluded.outbox_id, wrong_count = 0,
             created_at = excluded.created_at, expires_at = excluded.expires_at"#,
    )
    .bind(&admin.user_id)
    .bind(code_mac(&state, &admin.user_id, &address_mac, &code)?)
    .bind(&address_mac)
    .bind(&outbox_id)
    .bind(now)
    .bind(now + CODE_TTL_SECONDS)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("save email verification"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        "account.email_verification_request",
        "user",
        Some(&admin.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "channel": "email" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit email verification"))?;
    state.wake_mail_outbox();
    Ok((
        StatusCode::ACCEPTED,
        Json(EmailVerificationRequestResponse {
            expires_at: format_unix_utc(now + CODE_TTL_SECONDS),
            resend_after_seconds: RESEND_INTERVAL_SECONDS as u64,
        }),
    ))
}

/// Checks the code and marks the address on file as verified. A wrong code, an expired one and one
/// meant for another address all answer the same `400 verification_code_invalid`; the fifth wrong
/// try deletes the code, so a new one has to be asked for.
#[utoipa::path(
    post,
    path = "/admin/api/auth/account/email-verification/confirm",
    tag = "admin-auth",
    request_body = EmailVerificationConfirmRequest,
    responses(
        (status = 200, description = "Verified; the account as it now stands", body = AdminAccountResponse),
        (status = 400, description = "The code is not six digits (`validation_error`), or wrong, expired or used up (`verification_code_invalid`, `details.remainingAttempts` while tries are left)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Missing or invalid CSRF token", body = ErrorBody)
    )
)]
pub async fn admin_email_verification_confirm(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<EmailVerificationConfirmRequest>,
) -> Result<Json<AdminAccountResponse>, ApiError> {
    let code = req.code.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(
            ApiError::bad_request("validation_error", "The code is six digits")
                .with_details(json!({ "field": "code" })),
        );
    }
    let now = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin email confirm tx"))?;
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&admin.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock account for email confirm"))?;
    let sealed: Option<(Option<String>,)> =
        sqlx::query_as("SELECT contact_sealed FROM users WHERE id = ?")
            .bind(&admin.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("load account contact"))?;
    let own = contact::open(
        &state,
        &contact::user_aad(&admin.user_id),
        sealed.and_then(|(c,)| c).as_deref(),
    )?
    .unwrap_or_default();
    let row: Option<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT code_mac, address_mac, wrong_count, expires_at \
         FROM email_verifications WHERE user_id = ?",
    )
    .bind(&admin.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("read email verification"))?;

    // Everything is decided before anything is written, and the writing is committed whatever the
    // answer is: a wrong try must count even though it is refused.
    enum Outcome {
        Verified,
        Refused(Option<i64>),
    }
    let current_address = match own.email.as_deref() {
        Some(email) => Some(contact::email_mac(&state, &admin.user_id, email)?),
        None => None,
    };
    let outcome = match row {
        Some((stored_code, address_mac, wrong, expires_at))
            if expires_at > now && current_address.as_deref() == Some(address_mac.as_str()) =>
        {
            let message = format!(
                "synapse-lab:v1:email-code:{}:{address_mac}:{code}",
                admin.user_id
            );
            if verify_hmac_sha256_hex(state.hmac_secret.as_ref(), &message, &stored_code) {
                sqlx::query(
                    "UPDATE users SET email_verified_mac = ?, email_verified_at = ? WHERE id = ?",
                )
                .bind(&address_mac)
                .bind(format_unix_utc(now))
                .bind(&admin.user_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("mark email verified"))?;
                sqlx::query("DELETE FROM email_verifications WHERE user_id = ?")
                    .bind(&admin.user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("use up email verification"))?;
                Outcome::Verified
            } else {
                let wrong = wrong + 1;
                let left = MAX_WRONG_TRIES - wrong;
                if left <= 0 {
                    sqlx::query("DELETE FROM email_verifications WHERE user_id = ?")
                        .bind(&admin.user_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|_| ApiError::internal("end email verification"))?;
                } else {
                    sqlx::query("UPDATE email_verifications SET wrong_count = ? WHERE user_id = ?")
                        .bind(wrong)
                        .bind(&admin.user_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|_| ApiError::internal("count wrong email code"))?;
                }
                Outcome::Refused((left > 0).then_some(left))
            }
        }
        Some(_) => {
            // Expired, or meant for an address the account no longer has.
            sqlx::query("DELETE FROM email_verifications WHERE user_id = ?")
                .bind(&admin.user_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("drop stale email verification"))?;
            Outcome::Refused(None)
        }
        None => Outcome::Refused(None),
    };
    let verified = matches!(outcome, Outcome::Verified);
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        if verified {
            "account.email_verified"
        } else {
            "account.email_verification_failed"
        },
        "user",
        Some(&admin.user_id),
        None,
        if verified { "SUCCESS" } else { "FAILURE" },
        Some(&json!({ "channel": "email" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit email confirm"))?;
    match outcome {
        Outcome::Verified => super::admin::load_own_account(&state, &admin.user_id)
            .await
            .map(Json),
        Outcome::Refused(remaining) => Err(invalid_code(remaining)),
    }
}
