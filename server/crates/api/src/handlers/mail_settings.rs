//! `설정 > 연동` mail (SMTP) connection (issue #93, ADR-0051). `SYSTEM_ADMIN` only, a reason and a
//! recent password re-authentication for every change, the password sealed at rest and never
//! returned, and every change audited without values.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use lettre::address::Address;
use serde_json::json;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, AdminRole};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::mail::{self, MailFailure, Security, StoredMail};
use crate::mail_outbox;
use crate::state::AppState;

/// Least time between two test sends, so the form cannot be used to flood a mailbox.
const TEST_MIN_INTERVAL_SECONDS: i64 = 10;

async fn dto(state: &AppState, stored: &StoredMail) -> Result<AdminMailSettingsDto, ApiError> {
    let configured = stored.is_configured();
    let outbox = mail_outbox::summary(&state.db, state.clock.now_unix()).await?;
    Ok(AdminMailSettingsDto {
        version: stored.version,
        configured,
        available: stored.is_available(),
        host: stored.host.clone(),
        port: stored.port,
        security: stored.security.clone(),
        username: stored.username.clone(),
        has_password: stored.password_sealed.is_some(),
        from_address: stored.from_address.clone(),
        from_name: stored.from_name.clone(),
        ca_pem: stored.ca_pem.clone(),
        tested_at: stored.tested_at.clone(),
        updated_at: stored.updated_at.clone(),
        outbox: AdminMailOutboxDto {
            queued: outbox.queued,
            sent_last_24_hours: outbox.sent_last_24h,
            failed_last_24_hours: outbox.failed_last_24h,
            last_failure: outbox.last_failure,
        },
    })
}

fn version_conflict() -> ApiError {
    ApiError::conflict("version_conflict", "Settings were modified concurrently")
}

/// Reads the mail connection. The password is never part of the answer.
#[utoipa::path(
    get,
    path = "/admin/api/settings/mail",
    tag = "admin-system",
    responses(
        (status = 200, description = "The saved connection, or an empty one", body = AdminMailSettingsDto),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody)
    )
)]
pub async fn admin_mail_settings_get(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminMailSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    Ok(Json(dto(&state, &mail::load(&state.db).await?).await?))
}

/// Saves the mail connection. Needs a recent re-authentication and a reason. The saved test result
/// is cleared, so the connection counts as available only after a new test send.
#[utoipa::path(
    put,
    path = "/admin/api/settings/mail",
    tag = "admin-system",
    request_body = AdminMailSettingsUpdateRequest,
    responses(
        (status = 200, description = "Saved", body = AdminMailSettingsDto),
        (status = 400, description = "A field is invalid", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_mail_settings_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminMailSettingsUpdateRequest>,
) -> Result<Json<AdminMailSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now = state.clock.now_unix();
    admin.require_recent_reauth(now)?;

    let host = mail::validate_host(&req.host)?;
    let port = mail::validate_port(req.port)?;
    let security = Security::parse(&req.security).ok_or_else(|| {
        ApiError::bad_request("validation_error", "security must be TLS, STARTTLS or NONE")
            .with_details(json!({ "field": "security" }))
    })?;
    let username = match req.username.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value) => Some(mail::validate_username(value)?),
    };
    mail::check_security_matches_account(security, username.is_some())?;
    let new_password = match req.password.as_deref() {
        None => None,
        Some(value) => {
            if username.is_none() {
                return Err(ApiError::bad_request(
                    "validation_error",
                    "a password needs a username",
                )
                .with_details(json!({ "field": "password" })));
            }
            Some(mail::validate_password(value)?)
        }
    };
    let from_address = mail::validate_from_address(&req.from_address)?;
    let from_name = mail::validate_from_name(req.from_name.as_deref().unwrap_or(""))?;
    let ca_pem = mail::validate_ca_pem(req.ca_pem.as_deref().unwrap_or(""))?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin mail settings tx"))?;
    // Writing first takes the write lock, so the version checked is the one replaced.
    sqlx::query("UPDATE mail_settings SET version = version WHERE id = 1")
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock mail settings"))?;
    let current = mail::load(&mut *tx).await?;
    if current.version != req.version {
        return Err(version_conflict());
    }

    // The password: sign-in off drops it, a new value replaces it, otherwise the saved one stays.
    let password_sealed = match (&username, &new_password) {
        (None, _) => None,
        (Some(_), Some(password)) => Some(mail::seal_password(&state, password)?),
        (Some(_), None) => match current.password_sealed.clone() {
            Some(sealed) => Some(sealed),
            None => {
                return Err(ApiError::bad_request(
                    "validation_error",
                    "a username needs a password",
                )
                .with_details(json!({ "field": "password" })))
            }
        },
    };

    let mut changed: Vec<&str> = Vec::new();
    let mut note = |name: &'static str, differs: bool| {
        if differs {
            changed.push(name);
        }
    };
    note("host", current.host.as_deref() != Some(host.as_str()));
    note("port", current.port != Some(i64::from(port)));
    note(
        "security",
        current.security.as_deref() != Some(security.as_db_str()),
    );
    note("username", current.username != username);
    note(
        "password",
        new_password.is_some() || (username.is_none() && current.password_sealed.is_some()),
    );
    note(
        "fromAddress",
        current.from_address.as_deref() != Some(from_address.as_str()),
    );
    note("fromName", current.from_name != from_name);
    note("caPem", current.ca_pem != ca_pem);
    let created = !current.is_configured();

    let next = current.version + 1;
    sqlx::query(
        r#"UPDATE mail_settings
           SET host = ?, port = ?, security = ?, username = ?, password_sealed = ?,
               from_address = ?, from_name = ?, ca_pem = ?, version = ?, tested_at = NULL,
               updated_by = ?, updated_at = ?
           WHERE id = 1"#,
    )
    .bind(&host)
    .bind(i64::from(port))
    .bind(security.as_db_str())
    .bind(&username)
    .bind(&password_sealed)
    .bind(&from_address)
    .bind(&from_name)
    .bind(&ca_pem)
    .bind(next)
    .bind(&admin.user_id)
    .bind(format_unix_utc(now))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("save mail settings"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        if created {
            "settings.mail_create"
        } else {
            "settings.mail_update"
        },
        "policy",
        Some("mail_settings"),
        None,
        "SUCCESS",
        Some(&json!({ "changed": changed, "security": security.as_db_str(), "reason": reason })),
    )
    .await?;
    let saved = mail::load(&mut *tx).await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit mail settings"))?;
    Ok(Json(dto(&state, &saved).await?))
}

/// Removes the mail connection, including the sealed password. Features that need mail go back to
/// the administrator route.
#[utoipa::path(
    delete,
    path = "/admin/api/settings/mail",
    tag = "admin-system",
    request_body = AdminMailSettingsDeleteRequest,
    responses(
        (status = 200, description = "Removed", body = AdminMailSettingsDto),
        (status = 400, description = "Reason missing or too long", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 404, description = "Nothing is saved", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_mail_settings_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminMailSettingsDeleteRequest>,
) -> Result<Json<AdminMailSettingsDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now = state.clock.now_unix();
    admin.require_recent_reauth(now)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin mail delete tx"))?;
    sqlx::query("UPDATE mail_settings SET version = version WHERE id = 1")
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock mail settings"))?;
    let current = mail::load(&mut *tx).await?;
    if current.version != req.version {
        return Err(version_conflict());
    }
    if !current.is_configured() {
        return Err(ApiError::not_found());
    }
    sqlx::query(
        r#"UPDATE mail_settings
           SET host = NULL, port = NULL, security = NULL, username = NULL, password_sealed = NULL,
               from_address = NULL, from_name = NULL, ca_pem = NULL, version = ?, tested_at = NULL,
               updated_by = ?, updated_at = ?
           WHERE id = 1"#,
    )
    .bind(current.version + 1)
    .bind(&admin.user_id)
    .bind(format_unix_utc(now))
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("delete mail settings"))?;
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        "settings.mail_delete",
        "policy",
        Some("mail_settings"),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason })),
    )
    .await?;
    let saved = mail::load(&mut *tx).await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit mail delete"))?;
    Ok(Json(dto(&state, &saved).await?))
}

/// Sends one test message through the saved connection. A pass marks the settings as tested, which
/// is what makes them available. The recipient is not stored or logged; the audit record holds
/// only the result.
#[utoipa::path(
    post,
    path = "/admin/api/settings/mail/test",
    tag = "admin-system",
    request_body = AdminMailTestRequest,
    responses(
        (status = 200, description = "The test ran; `ok` says whether it passed", body = AdminMailTestResponse),
        (status = 400, description = "The recipient is not an email address", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 409, description = "Not set up, or the version changed", body = ErrorBody),
        (status = 429, description = "A test was sent a moment ago", body = ErrorBody)
    )
)]
pub async fn admin_mail_settings_test(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminMailTestRequest>,
) -> Result<Json<AdminMailTestResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now = state.clock.now_unix();
    admin.require_recent_reauth(now)?;
    let to = req.to.trim();
    if to.len() > 254
        || to.contains(['<', '>', ' ', ',', '\r', '\n'])
        || to.parse::<Address>().is_err()
    {
        return Err(
            ApiError::bad_request("validation_error", "to must be one email address")
                .with_details(json!({ "field": "to" })),
        );
    }

    let stored = mail::load(&state.db).await?;
    if stored.version != req.version {
        return Err(version_conflict());
    }
    let config = mail::config_from_stored(&state, &stored)?;
    state
        .mail_test_guard
        .claim(now, TEST_MIN_INTERVAL_SECONDS)?;

    // No transaction is open while the network is used.
    let outcome = mail::send_test(&config, to).await;
    drop(config);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin mail test tx"))?;
    let result_text = match outcome {
        Ok(()) => "SUCCESS",
        Err(_) => "FAILURE",
    };
    if outcome.is_ok() {
        // Only the version that was tested is marked; a save in between keeps its cleared mark.
        sqlx::query("UPDATE mail_settings SET tested_at = ? WHERE id = 1 AND version = ?")
            .bind(format_unix_utc(now))
            .bind(stored.version)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("mark mail tested"))?;
    }
    record_audit_tx(
        &mut tx,
        now,
        Some(&admin.user_id),
        "settings.mail_test",
        "policy",
        Some("mail_settings"),
        None,
        result_text,
        Some(&json!({ "failure": outcome.err().map(MailFailure::code) })),
    )
    .await?;
    let after = mail::load(&mut *tx).await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit mail test"))?;
    Ok(Json(AdminMailTestResponse {
        ok: outcome.is_ok(),
        failure: outcome.err().map(|f| f.code().to_owned()),
        settings: dto(&state, &after).await?,
    }))
}
