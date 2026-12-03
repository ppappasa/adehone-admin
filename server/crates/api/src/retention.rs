//! Retention of rejected and unprocessed requests (`docs/user-approval.md` §9, ADR-0008).
//!
//! Only signups that were never approved are covered today. Rejected and withdrawn skill versions
//! join once skill approval exists.

use std::sync::Arc;
use std::time::Duration;

use adehone_domain::format_unix_utc;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use tracing::{error, info};

use crate::auth_extractors::{load_settings, record_audit_tx};
use crate::error::ApiError;
use crate::state::AppState;

const RUN_INTERVAL: Duration = Duration::from_secs(60 * 60);
const SECONDS_PER_DAY: i64 = 86_400;

/// A signup that is still waiting or was rejected, and whose last request or rejection
/// (`?1` = cutoff) is old enough. Approved accounts can never match.
const EXPIRED_SIGNUP: &str = r#"
    status IN ('PENDING', 'REJECTED')
    AND approved_at IS NULL
    AND COALESCE(
          (SELECT MAX(h.created_at) FROM user_status_history h
           WHERE h.user_id = users.id AND h.to_status = users.status),
          created_at
        ) <= ?1
"#;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RetentionReport {
    pub signups_deleted: usize,
}

/// Runs a pass at start-up and then every hour for as long as the server lives.
pub fn spawn(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(RUN_INTERVAL);
        loop {
            timer.tick().await;
            match run_once(&state).await {
                Ok(report) if report.signups_deleted > 0 => info!(
                    signups_deleted = report.signups_deleted,
                    "retention pass deleted expired requests"
                ),
                Ok(_) => {}
                Err(err) => error!(code = %err.body.code, "retention pass failed; retrying later"),
            }
        }
    })
}

/// Deletes everything whose retention period has passed. Each target is its own transaction
/// together with its audit entry, so a failure leaves that target untouched.
pub async fn run_once(state: &AppState) -> Result<RetentionReport, ApiError> {
    let settings = load_settings(&state.db).await?;
    if !settings.auto_delete_enabled {
        return Ok(RetentionReport::default());
    }
    let now_unix = state.clock.now_unix();
    let cutoff = format_unix_utc(now_unix - i64::from(settings.retention_days) * SECONDS_PER_DAY);

    let candidates: Vec<(String,)> =
        sqlx::query_as(&format!("SELECT id FROM users WHERE {EXPIRED_SIGNUP}"))
            .bind(&cutoff)
            .fetch_all(&state.db)
            .await
            .map_err(|_| ApiError::internal("find expired signups"))?;

    let mut report = RetentionReport::default();
    for (user_id,) in candidates {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| ApiError::internal("begin retention tx"))?;

        // Writing first takes the write lock, so the status and age checked here cannot change
        // before the delete: an applicant resubmitting meanwhile is left alone.
        let still_expired = sqlx::query(&format!(
            "UPDATE users SET version = version WHERE id = ?2 AND {EXPIRED_SIGNUP}"
        ))
        .bind(&cutoff)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("recheck expired signup"))?;
        if still_expired.rows_affected() == 0 {
            continue;
        }
        let (status,): (String,) = sqlx::query_as("SELECT status FROM users WHERE id = ?")
            .bind(&user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("read expired signup"))?;

        purge_signup_tx(&mut tx, &user_id).await?;
        record_audit_tx(
            &mut tx,
            now_unix,
            None,
            "approval_history.auto_delete",
            "user",
            Some(&user_id),
            None,
            "SUCCESS",
            Some(&json!({
                "scope": "signup",
                "status": status,
                "retentionDays": settings.retention_days,
            })),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit retention delete"))?;
        report.signups_deleted += 1;
    }
    Ok(report)
}

/// Removes a never-approved signup with all of its application data. The login ID becomes
/// available again. Audit logs are not touched.
///
/// A never-approved account owns no skills or artifacts; if one ever did, the foreign keys make
/// this fail and the transaction roll back instead of orphaning content.
pub(crate) async fn purge_signup_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
) -> Result<(), ApiError> {
    for sql in [
        "DELETE FROM user_consents WHERE user_id = ?",
        "DELETE FROM user_status_history WHERE user_id = ?",
        "DELETE FROM password_change_tokens WHERE user_id = ?",
        "DELETE FROM app_sessions WHERE user_id = ?",
        "DELETE FROM devices WHERE user_id = ?",
        "DELETE FROM admin_sessions WHERE user_id = ?",
        "DELETE FROM admin_roles WHERE user_id = ?",
        "DELETE FROM users WHERE id = ?",
    ] {
        sqlx::query(sql)
            .bind(user_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("purge signup"))?;
    }
    Ok(())
}
