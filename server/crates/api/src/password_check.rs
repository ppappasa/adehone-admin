//! The current-password check of the console's own account actions (issue #74, ADR-0033).
//!
//! `reauth`, changing one's own password and changing one's own details all ask the signed-in
//! account for its current password. They share one count of wrong answers in
//! `users.reauth_failed_count`, apart from the app's login lock (`failed_count`,
//! `locked_until`), so a wrong guess at the console never locks the holder out of the linked
//! client. The fifth wrong answer in a row locks the three checks for 15 minutes; sessions are
//! left alone. A refusal says how many wrong answers in a row there are (`details.failedAttempts`
//! of `details.maxAttempts`), so the holder knows how many tries are left.

use serde_json::json;
use synapse_lab_crypto::verify_password;
use synapse_lab_domain::format_unix_utc;

use crate::auth_extractors::record_audit_tx;
use crate::error::ApiError;
use crate::state::AppState;

/// Wrong answers in a row that lock the check.
const MAX_FAILURES: i64 = 5;
/// How long the check stays locked, in seconds.
const LOCK_SECONDS: i64 = 15 * 60;

/// `401 invalid_credentials` that says which wrong answer in a row this was.
fn wrong_password(attempts: i64) -> ApiError {
    ApiError::unauthorized("invalid_credentials", "Current password is incorrect")
        .with_details(json!({ "failedAttempts": attempts, "maxAttempts": MAX_FAILURES }))
}

/// `429 too_many_attempts` for a lock with `seconds` left; the count is the limit it reached.
fn locked(seconds: u64) -> ApiError {
    ApiError::too_many_attempts(seconds).with_details(json!({
        "retryAfterSeconds": seconds,
        "failedAttempts": MAX_FAILURES,
        "maxAttempts": MAX_FAILURES,
    }))
}

/// Checks `password` against the account's current one and returns the verified password hash.
///
/// While the check is locked it answers `429 too_many_attempts` even to the right password. A
/// wrong answer is counted in the database (parallel guesses are all counted) and audited as
/// `admin.password_check` with the number of wrong answers, never the password; the answer that
/// reaches the limit is itself a `429`. A right answer clears the count.
pub async fn verify_current_password(
    state: &AppState,
    user_id: &str,
    password: &str,
) -> Result<String, ApiError> {
    let (hash, locked_until): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT password_hash, reauth_locked_until FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::internal("password check lookup"))?;

    let now_unix = state.clock.now_unix();
    if let Some(lock_unix) = locked_until.as_deref().and_then(|s| s.parse::<i64>().ok()) {
        if lock_unix > now_unix {
            return Err(locked((lock_unix - now_unix) as u64));
        }
    }

    // Argon2id runs outside any transaction. An account without a password still pays for one
    // verification so the answer takes as long as a wrong password does.
    let hash_ref = hash
        .as_deref()
        .unwrap_or(state.dummy_password_hash.as_str());
    let verified = verify_password(password, hash_ref);
    if let (true, Some(hash)) = (verified, hash) {
        sqlx::query(
            "UPDATE users SET reauth_failed_count = 0, reauth_locked_until = NULL \
             WHERE id = ? AND (reauth_failed_count != 0 OR reauth_locked_until IS NOT NULL)",
        )
        .bind(user_id)
        .execute(&state.db)
        .await
        .map_err(|_| ApiError::internal("clear password check count"))?;
        return Ok(hash);
    }

    record_failure(state, user_id, now_unix).await
}

/// Counts one wrong answer and audits it. A lock that has run out starts the count again at one.
async fn record_failure(
    state: &AppState,
    user_id: &str,
    now_unix: i64,
) -> Result<String, ApiError> {
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin password check tx"))?;
    let lock_until = (now_unix + LOCK_SECONDS).to_string();
    sqlx::query(
        r#"UPDATE users
           SET reauth_failed_count = CASE
                   WHEN reauth_locked_until IS NOT NULL
                        AND CAST(reauth_locked_until AS INTEGER) <= ?1 THEN 1
                   ELSE reauth_failed_count + 1 END,
               reauth_locked_until = CASE
                   WHEN (CASE
                           WHEN reauth_locked_until IS NOT NULL
                                AND CAST(reauth_locked_until AS INTEGER) <= ?1 THEN 1
                           ELSE reauth_failed_count + 1 END) >= ?2
                   THEN ?3 ELSE NULL END
           WHERE id = ?4"#,
    )
    .bind(now_unix)
    .bind(MAX_FAILURES)
    .bind(&lock_until)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("count wrong current password"))?;
    let (attempts, locked_until): (i64, Option<String>) =
        sqlx::query_as("SELECT reauth_failed_count, reauth_locked_until FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("read password check count"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(user_id),
        "admin.password_check",
        "user",
        Some(user_id),
        None,
        "FAILURE",
        Some(&json!({
            "attempts": attempts,
            "locked": locked_until.is_some(),
            "lockedUntil": locked_until.as_deref().and_then(|s| s.parse::<i64>().ok()).map(format_unix_utc),
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit password check count"))?;

    if locked_until.is_some() {
        return Err(locked(LOCK_SECONDS as u64));
    }
    Err(wrong_password(attempts))
}
