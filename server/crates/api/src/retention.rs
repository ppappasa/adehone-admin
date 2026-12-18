//! Retention of rejected and unprocessed requests (`docs/user-approval.md` §9, ADR-0008):
//! signups that were never approved, rejected or withdrawn skill versions, and rejected or
//! withdrawn skill and account deletion requests (ADR-0018, ADR-0027). User approval records
//! (signups, account deletion requests) and skill approval records (versions, skill deletion
//! requests) have their own periods. Notifications follow their own periods whether or not
//! automatic deletion is on (ADR-0019, ADR-0036).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use sqlx::{Sqlite, Transaction};
use synapse_lab_domain::format_unix_utc;
use tracing::{error, info, warn};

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

/// A version whose request was rejected or withdrawn long enough ago (`?1` = cutoff). Pending,
/// approved and blocked versions can never match.
const EXPIRED_SKILL_VERSION: &str = r#"
    status IN ('REJECTED', 'WITHDRAWN') AND closed_at <= ?1
"#;

/// A deletion request that was rejected or withdrawn long enough ago (`?1` = cutoff). Pending
/// and approved requests can never match.
const EXPIRED_DELETION_REQUEST: &str = r#"
    status IN ('REJECTED', 'WITHDRAWN') AND closed_at <= ?1
"#;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RetentionReport {
    pub signups_deleted: usize,
    pub skill_versions_deleted: usize,
    pub deletion_requests_deleted: usize,
    /// Rejected or withdrawn account deletion requests (ADR-0027).
    pub user_deletion_requests_deleted: usize,
    /// Rejected or withdrawn requests to activate an account again (ADR-0047).
    pub reactivation_requests_deleted: usize,
    /// Rejected or withdrawn requests to remove a registered device (ADR-0050).
    pub device_reset_requests_deleted: usize,
    pub recovery_requests_deleted: usize,
    pub notifications_deleted: usize,
}

/// Runs a pass at start-up and then every hour for as long as the server lives.
pub fn spawn(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(RUN_INTERVAL);
        loop {
            timer.tick().await;
            // Counts of the open entrances whose window has passed (issue #97).
            state.entry_limiter.sweep(state.clock.now_unix());
            // Finished mail and codes that ran out long ago (ADR-0054).
            if let Err(err) = crate::mail_outbox::sweep(&state).await {
                error!(code = %err.body.code, "mail outbox sweep failed; retrying later");
            }
            // Inactive accounts are a separate pass on the same schedule (ADR-0047).
            match crate::lifecycle::run_once(&state).await {
                Ok(0) => {}
                Ok(count) => info!(count, "made unused accounts inactive"),
                Err(err) => error!(code = %err.body.code, "inactivity pass failed; retrying later"),
            }
            match run_once(&state).await {
                Ok(report) if report != RetentionReport::default() => info!(
                    signups_deleted = report.signups_deleted,
                    skill_versions_deleted = report.skill_versions_deleted,
                    deletion_requests_deleted = report.deletion_requests_deleted,
                    user_deletion_requests_deleted = report.user_deletion_requests_deleted,
                    reactivation_requests_deleted = report.reactivation_requests_deleted,
                    device_reset_requests_deleted = report.device_reset_requests_deleted,
                    recovery_requests_deleted = report.recovery_requests_deleted,
                    notifications_deleted = report.notifications_deleted,
                    "retention pass deleted expired records"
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
    let now_unix = state.clock.now_unix();
    let settings = load_settings(&state.db).await?;
    let mut report = RetentionReport {
        notifications_deleted: delete_expired_notifications(
            state,
            now_unix,
            settings.read_notification_retention_days,
            settings.unread_notification_retention_days,
        )
        .await?,
        ..RetentionReport::default()
    };
    if !settings.auto_delete_enabled {
        return Ok(report);
    }
    let user_days = settings.user_approval_retention_days;
    let skill_days = settings.skill_approval_retention_days;
    let cutoff = format_unix_utc(now_unix - i64::from(user_days) * SECONDS_PER_DAY);
    let skill_cutoff = format_unix_utc(now_unix - i64::from(skill_days) * SECONDS_PER_DAY);

    let candidates: Vec<(String,)> =
        sqlx::query_as(&format!("SELECT id FROM users WHERE {EXPIRED_SIGNUP}"))
            .bind(&cutoff)
            .fetch_all(&state.db)
            .await
            .map_err(|_| ApiError::internal("find expired signups"))?;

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
                "retentionDays": user_days,
            })),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit retention delete"))?;
        report.signups_deleted += 1;
    }
    report.skill_versions_deleted =
        delete_expired_skill_versions(state, now_unix, &skill_cutoff, skill_days).await?;
    report.deletion_requests_deleted =
        delete_expired_deletion_requests(state, now_unix, &skill_cutoff, skill_days).await?;
    report.user_deletion_requests_deleted = delete_expired_user_requests(
        state,
        now_unix,
        &cutoff,
        user_days,
        "user_deletion_requests",
        "user_deletion_request",
    )
    .await?;
    report.reactivation_requests_deleted = delete_expired_user_requests(
        state,
        now_unix,
        &cutoff,
        user_days,
        "user_reactivation_requests",
        "user_reactivation_request",
    )
    .await?;
    report.device_reset_requests_deleted = delete_expired_user_requests(
        state,
        now_unix,
        &cutoff,
        user_days,
        "device_reset_requests",
        "device_reset_request",
    )
    .await?;
    report.recovery_requests_deleted = delete_expired_user_requests(
        state,
        now_unix,
        &cutoff,
        user_days,
        "recovery_requests",
        "recovery_request",
    )
    .await?;
    Ok(report)
}

/// Deletes rejected or withdrawn requests of an account holder (deletion or reactivation), whose
/// rows are their history steps, each in its own transaction with its audit entry. The account
/// itself stays. `table` and `target` are fixed names, never input.
async fn delete_expired_user_requests(
    state: &AppState,
    now_unix: i64,
    cutoff: &str,
    retention_days: u32,
    table: &str,
    target: &str,
) -> Result<usize, ApiError> {
    let candidates: Vec<(String,)> = sqlx::query_as(&format!(
        "SELECT id FROM {table} WHERE {EXPIRED_DELETION_REQUEST}"
    ))
    .bind(cutoff)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("find expired user deletion requests"))?;

    let mut deleted = 0;
    for (request_id,) in candidates {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| ApiError::internal("begin user deletion request retention tx"))?;
        let still_expired = sqlx::query(&format!(
            r#"UPDATE {table} SET version = version
               WHERE id = ?2 AND {EXPIRED_DELETION_REQUEST}"#
        ))
        .bind(cutoff)
        .bind(&request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("recheck expired user deletion request"))?;
        if still_expired.rows_affected() == 0 {
            continue;
        }
        let (user_id, status): (String, String) =
            sqlx::query_as(&format!("SELECT user_id, status FROM {table} WHERE id = ?"))
                .bind(&request_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("read expired user deletion request"))?;
        sqlx::query(&format!("DELETE FROM {table} WHERE id = ?"))
            .bind(&request_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("purge user deletion request"))?;
        // The account's history shrank, so a history deletion decided on the older state must
        // not apply.
        sqlx::query("UPDATE users SET version = version + 1 WHERE id = ?")
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("bump user version"))?;
        record_audit_tx(
            &mut tx,
            now_unix,
            None,
            "approval_history.auto_delete",
            target,
            Some(&request_id),
            None,
            "SUCCESS",
            Some(&json!({
                "scope": target,
                "userId": user_id,
                "status": status,
                "retentionDays": retention_days,
            })),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit user deletion request retention"))?;
        deleted += 1;
    }
    Ok(deleted)
}

/// Deletes notifications past their period in one transaction, with one audit entry carrying
/// the count when anything was deleted. Read ones are counted from reading, unread ones from
/// creation.
async fn delete_expired_notifications(
    state: &AppState,
    now_unix: i64,
    read_days: u32,
    unread_days: u32,
) -> Result<usize, ApiError> {
    let read_cutoff = format_unix_utc(now_unix - i64::from(read_days) * SECONDS_PER_DAY);
    let unread_cutoff = format_unix_utc(now_unix - i64::from(unread_days) * SECONDS_PER_DAY);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin notification retention tx"))?;
    let deleted = sqlx::query(
        r#"DELETE FROM notifications
           WHERE (read_at IS NOT NULL AND read_at <= ?1)
              OR (read_at IS NULL AND created_at <= ?2)"#,
    )
    .bind(&read_cutoff)
    .bind(&unread_cutoff)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("delete expired notifications"))?
    .rows_affected() as usize;
    if deleted == 0 {
        return Ok(0);
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        None,
        "notification.auto_delete",
        "notification",
        None,
        None,
        "SUCCESS",
        Some(&json!({
            "count": deleted,
            "readDays": read_days,
            "unreadDays": unread_days,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit notification retention"))?;
    Ok(deleted)
}

/// Deletes rejected or withdrawn deletion requests with the history linked to them, each in its
/// own transaction with its audit entry.
async fn delete_expired_deletion_requests(
    state: &AppState,
    now_unix: i64,
    cutoff: &str,
    retention_days: u32,
) -> Result<usize, ApiError> {
    let candidates: Vec<(String,)> = sqlx::query_as(&format!(
        "SELECT id FROM skill_deletion_requests WHERE {EXPIRED_DELETION_REQUEST}"
    ))
    .bind(cutoff)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("find expired deletion requests"))?;

    let mut deleted = 0;
    for (request_id,) in candidates {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| ApiError::internal("begin deletion request retention tx"))?;
        // Writing first takes the write lock, so the request cannot change before the delete.
        let still_expired = sqlx::query(&format!(
            r#"UPDATE skill_deletion_requests SET version = version
               WHERE id = ?2 AND {EXPIRED_DELETION_REQUEST}"#
        ))
        .bind(cutoff)
        .bind(&request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("recheck expired deletion request"))?;
        if still_expired.rows_affected() == 0 {
            continue;
        }
        let (skill_id, status): (String, String) =
            sqlx::query_as("SELECT skill_id, status FROM skill_deletion_requests WHERE id = ?")
                .bind(&request_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("read expired deletion request"))?;
        for sql in [
            "DELETE FROM skill_review_history WHERE request_id = ?",
            "DELETE FROM skill_deletion_requests WHERE id = ?",
        ] {
            sqlx::query(sql)
                .bind(&request_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("purge deletion request"))?;
        }
        // The skill's history shrank, so a history deletion decided on the older state must not
        // apply.
        sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
            .bind(&skill_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("bump skill version"))?;
        record_audit_tx(
            &mut tx,
            now_unix,
            None,
            "approval_history.auto_delete",
            "skill_deletion_request",
            Some(&request_id),
            None,
            "SUCCESS",
            Some(&json!({
                "scope": "skill_deletion_request",
                "skillId": skill_id,
                "status": status,
                "retentionDays": retention_days,
            })),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit deletion request retention"))?;
        deleted += 1;
    }
    Ok(deleted)
}

async fn delete_expired_skill_versions(
    state: &AppState,
    now_unix: i64,
    cutoff: &str,
    retention_days: u32,
) -> Result<usize, ApiError> {
    let candidates: Vec<(String,)> = sqlx::query_as(&format!(
        "SELECT id FROM skill_versions WHERE {EXPIRED_SKILL_VERSION}"
    ))
    .bind(cutoff)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("find expired skill versions"))?;

    let mut deleted = 0;
    for (version_id,) in candidates {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|_| ApiError::internal("begin skill retention tx"))?;
        let still_expired = sqlx::query(&format!(
            "UPDATE skill_versions SET version = version WHERE id = ?2 AND {EXPIRED_SKILL_VERSION}"
        ))
        .bind(cutoff)
        .bind(&version_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("recheck expired skill version"))?;
        if still_expired.rows_affected() == 0 {
            continue;
        }
        let (skill_id, status): (String, String) =
            sqlx::query_as("SELECT skill_id, status FROM skill_versions WHERE id = ?")
                .bind(&version_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("read expired skill version"))?;

        let mut blobs = purge_skill_version_tx(&mut tx, &version_id).await?;
        let (remaining,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM skill_versions WHERE skill_id = ?")
                .bind(&skill_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("count remaining versions"))?;
        // A skill with nothing left is removed, which frees its name.
        let scope = if remaining == 0 {
            blobs.extend(purge_skill_tx(&mut tx, &skill_id).await?);
            "skill"
        } else {
            sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
                .bind(&skill_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("bump skill version"))?;
            "skill_version"
        };
        record_audit_tx(
            &mut tx,
            now_unix,
            None,
            "approval_history.auto_delete",
            "skill_version",
            Some(&version_id),
            None,
            "SUCCESS",
            Some(&json!({
                "scope": scope,
                "skillId": skill_id,
                "status": status,
                "retentionDays": retention_days,
            })),
        )
        .await?;
        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit skill retention delete"))?;
        remove_blobs(state, blobs).await;
        deleted += 1;
    }
    Ok(deleted)
}

/// Removes a rejected or withdrawn version with its history, wrapped key and upload records.
/// Returns the ciphertext to remove after commit.
///
/// Only unapproved versions may be passed: approved and blocked versions are never deleted
/// (ADR-0008).
pub(crate) async fn purge_skill_version_tx(
    tx: &mut Transaction<'_, Sqlite>,
    version_id: &str,
) -> Result<Vec<String>, ApiError> {
    let blobs =
        sqlx::query_as::<_, (String,)>("SELECT blob_sha256 FROM skill_versions WHERE id = ?")
            .bind(version_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("read purged ciphertext"))?;
    for sql in [
        "DELETE FROM skill_review_history WHERE version_id = ?",
        // The replayable finalize response repeats the version's manifest.
        r#"DELETE FROM idempotency_keys WHERE route IN (
             SELECT 'POST /v1/synapse-lab/skills/uploads/' || id || '/finalize'
             FROM skill_uploads WHERE version_id = ?)"#,
        "DELETE FROM skill_uploads WHERE version_id = ? AND status = 'FINALIZED'",
        "DELETE FROM skill_versions WHERE id = ?",
    ] {
        sqlx::query(sql)
            .bind(version_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("purge skill version"))?;
    }
    // A version rejected by the secret scan never had ciphertext (its `blob_sha256` is empty).
    Ok(blobs
        .into_iter()
        .map(|(sha,)| sha)
        .filter(|sha| !sha.is_empty())
        .collect())
}

/// Removes a skill that never had an approved version, freeing its name. Open upload
/// reservations are closed so that finalizing one cannot bring the skill back.
pub(crate) async fn purge_skill_tx(
    tx: &mut Transaction<'_, Sqlite>,
    skill_id: &str,
) -> Result<Vec<String>, ApiError> {
    let versions =
        sqlx::query_as::<_, (String,)>("SELECT id FROM skill_versions WHERE skill_id = ?")
            .bind(skill_id)
            .fetch_all(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("list purged versions"))?;
    let mut blobs = Vec::new();
    for (version_id,) in versions {
        blobs.extend(purge_skill_version_tx(tx, &version_id).await?);
    }
    let staged = sqlx::query_as::<_, (String,)>(
        r#"SELECT temp_blob_sha256 FROM skill_uploads
           WHERE skill_id = ? AND temp_blob_sha256 IS NOT NULL"#,
    )
    .bind(skill_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("list staged uploads"))?;
    blobs.extend(staged.into_iter().map(|(sha,)| sha));
    for sql in [
        r#"UPDATE skill_uploads
           SET status = 'EXPIRED', temp_blob_sha256 = NULL, temp_wrapped_key_json = NULL
           WHERE skill_id = ?"#,
        "DELETE FROM skill_review_history WHERE skill_id = ?",
        "DELETE FROM skill_deletion_requests WHERE skill_id = ?",
        "DELETE FROM skills WHERE id = ?",
    ] {
        sqlx::query(sql)
            .bind(skill_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("purge skill"))?;
    }
    Ok(blobs)
}

/// Deletes ciphertext that a committed purge left unreferenced. A failure leaves an orphaned
/// file, which is unreadable without its deleted key.
pub(crate) async fn remove_blobs(state: &AppState, blobs: Vec<String>) {
    for sha in blobs {
        let referenced: Result<(bool,), _> = sqlx::query_as(
            r#"SELECT EXISTS(
                 SELECT 1 FROM skill_versions WHERE blob_sha256 = ?1
                 UNION ALL SELECT 1 FROM artifacts WHERE blob_sha256 = ?1 AND deleted_at IS NULL
                 UNION ALL SELECT 1 FROM skill_uploads WHERE temp_blob_sha256 = ?1)"#,
        )
        .bind(&sha)
        .fetch_one(&state.db)
        .await;
        match referenced {
            Ok((true,)) => {}
            Ok((false,)) => {
                if state.blobs.delete_ciphertext(&sha).await.is_err() {
                    warn!(blob = %sha, "could not delete purged ciphertext");
                }
            }
            Err(_) => warn!(blob = %sha, "could not check purged ciphertext; keeping it"),
        }
    }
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
        "DELETE FROM signup_applications WHERE user_id = ?",
        "DELETE FROM user_status_history WHERE user_id = ?",
        "DELETE FROM user_skill_access_history WHERE user_id = ?",
        "DELETE FROM user_deletion_requests WHERE user_id = ?",
        "DELETE FROM password_change_tokens WHERE user_id = ?",
        "DELETE FROM app_sessions WHERE user_id = ?",
        "DELETE FROM admin_sessions WHERE user_id = ?",
        "DELETE FROM admin_roles WHERE user_id = ?",
        "DELETE FROM group_members WHERE user_id = ?",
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
