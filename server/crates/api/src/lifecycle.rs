//! Making accounts inactive after a period without use (issue #88, ADR-0047).
//!
//! An `ACTIVE` account whose latest activity (app sign-in, console sign-in, token refresh,
//! approval or reactivation) is older than the configured period becomes `REVOKED` with
//! `revoked_reason = 'INACTIVITY'`. The hourly pass does it, and so do sign-in and token refresh
//! before they would record new activity. The last system administrator and group leaders are
//! never made inactive this way.

use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Sqlite, SqliteExecutor, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{format_unix_utc, AdminRole};

use crate::auth_extractors::record_audit_tx;
use crate::delegation::release_all_tx;
use crate::error::ApiError;
use crate::handlers::admin::{count_other_active_system_admins_tx, load_user_roles_tx};
use crate::state::AppState;

/// Periods a system administrator may choose, in days.
pub const INACTIVITY_DAY_PRESETS: [u32; 4] = [15, 30, 60, 90];
pub const DEFAULT_INACTIVITY_DAYS: u32 = 30;
pub const INACTIVITY_POLICY_KEY: &str = "account_inactivity";
const SECONDS_PER_DAY: i64 = 86_400;

/// What the period is counted from.
const BASELINE: &str = "COALESCE(last_active_at, approved_at, created_at)";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InactivityPolicy {
    pub days: u32,
    /// Optimistic lock of the stored setting; 1 while nothing has been stored.
    #[serde(skip, default = "first_version")]
    pub version: i64,
}

fn first_version() -> i64 {
    1
}

pub(crate) async fn load_inactivity_policy<'e>(
    db: impl SqliteExecutor<'e>,
) -> Result<InactivityPolicy, ApiError> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT value_json, version FROM policies WHERE key = ?")
            .bind(INACTIVITY_POLICY_KEY)
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load inactivity policy"))?;
    let Some((raw, version)) = row else {
        return Ok(InactivityPolicy {
            days: DEFAULT_INACTIVITY_DAYS,
            version: 1,
        });
    };
    let mut policy: InactivityPolicy =
        serde_json::from_str(&raw).map_err(|_| ApiError::internal("decode inactivity policy"))?;
    policy.version = version;
    Ok(policy)
}

/// Whether a `REVOKED` account was made inactive by the server rather than an administrator.
pub(crate) async fn revoked_for_inactivity<'e>(
    db: impl SqliteExecutor<'e>,
    user_id: &str,
) -> Result<bool, ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ? AND status = 'REVOKED' AND revoked_reason = 'INACTIVITY')",
    )
    .bind(user_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check revoked reason"))?;
    Ok(found)
}

/// Records that the account was used now.
pub(crate) async fn touch_activity_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now_unix: i64,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE users SET last_active_at = ? WHERE id = ?")
        .bind(format_unix_utc(now_unix))
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("record account activity"))?;
    Ok(())
}

/// Makes the account inactive if it has gone unused for longer than the configured period, and
/// says whether it did. Ends its sessions and deputy appointments, and writes the history step
/// and the audit record (`user.auto_deactivate`) in the same transaction.
pub(crate) async fn deactivate_if_stale(state: &AppState, user_id: &str) -> Result<bool, ApiError> {
    let now_unix = state.clock.now_unix();
    let policy = load_inactivity_policy(&state.db).await?;
    let cutoff = format_unix_utc(now_unix - i64::from(policy.days) * SECONDS_PER_DAY);

    // Read first so that the common case takes no write lock.
    let (stale,): (bool,) = sqlx::query_as(&format!(
        "SELECT EXISTS(SELECT 1 FROM users WHERE id = ? AND status = 'ACTIVE' AND {BASELINE} < ?)"
    ))
    .bind(user_id)
    .bind(&cutoff)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check account inactivity"))?;
    if !stale {
        return Ok(false);
    }

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin deactivation tx"))?;
    // Writing first takes the write lock and checks the condition again.
    let locked = sqlx::query(&format!(
        "UPDATE users SET version = version WHERE id = ? AND status = 'ACTIVE' AND {BASELINE} < ?"
    ))
    .bind(user_id)
    .bind(&cutoff)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lock inactive account"))?;
    if locked.rows_affected() == 0 {
        return Ok(false);
    }

    let (leads,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE leader_id = ? AND deleted_at IS NULL)",
    )
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check group leader"))?;
    let roles = load_user_roles_tx(&mut tx, user_id).await?;
    if leads
        || (roles.contains(&AdminRole::SystemAdmin)
            && count_other_active_system_admins_tx(&mut tx, user_id).await? == 0)
    {
        return Ok(false);
    }

    let (last_active_at,): (String,) =
        sqlx::query_as(&format!("SELECT {BASELINE} FROM users WHERE id = ?"))
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("read last activity"))?;
    let now_iso = format_unix_utc(now_unix);
    sqlx::query(
        r#"UPDATE users
           SET status = 'REVOKED', revoked_reason = 'INACTIVITY', version = version + 1
           WHERE id = ?"#,
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("deactivate account"))?;
    end_sessions_tx(&mut tx, user_id, now_unix).await?;
    release_all_tx(&mut tx, now_unix, None, user_id, "account_inactive").await?;
    sqlx::query(
        r#"INSERT INTO user_status_history (id, user_id, from_status, to_status, reason, actor_id, created_at)
           VALUES (?, ?, 'ACTIVE', 'REVOKED', NULL, NULL, ?)"#,
    )
    .bind(generate_prefixed_id("ush"))
    .bind(user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert deactivation history"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        None,
        "user.auto_deactivate",
        "user",
        Some(user_id),
        None,
        "SUCCESS",
        Some(&json!({ "days": policy.days, "lastActiveAt": last_active_at })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit deactivation"))?;
    Ok(true)
}

/// The answer to a sign-in of an account the server made inactive, given only after the password
/// matched: `403 account_dormant` with whether a request is waiting and, when the last request
/// since the account became inactive was rejected, why.
pub(crate) async fn dormant_error(state: &AppState, user_id: &str) -> ApiError {
    let latest: Result<Option<(String, Option<String>)>, _> = sqlx::query_as(
        r#"SELECT r.status, r.decision_reason FROM user_reactivation_requests r
           WHERE r.user_id = ?1
             AND r.created_at >= COALESCE(
                 (SELECT MAX(h.created_at) FROM user_status_history h
                  WHERE h.user_id = ?1 AND h.to_status = 'REVOKED'), '')
           ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1"#,
    )
    .bind(user_id)
    .fetch_optional(&state.db)
    .await;
    let Ok(latest) = latest else {
        return ApiError::internal("load latest reactivation request");
    };
    let pending = latest
        .as_ref()
        .is_some_and(|(status, _)| status == "PENDING");
    let rejection = latest
        .filter(|(status, _)| status == "REJECTED")
        .and_then(|(_, reason)| reason);
    ApiError::forbidden(
        "account_dormant",
        "Your account became inactive after a long period without use",
    )
    .with_details(json!({ "requestPending": pending, "rejectionReason": rejection }))
}

/// Ends every app and console session of an account that stops being usable.
pub(crate) async fn end_sessions_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    now_unix: i64,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE app_sessions SET revoked_at = ?, revoke_reason = 'account_revoked', grace_response_enc = NULL WHERE user_id = ? AND revoked_at IS NULL",
    )
    .bind(now_unix.to_string())
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("revoke app sessions"))?;
    sqlx::query("DELETE FROM admin_sessions WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("revoke admin sessions"))?;
    Ok(())
}

/// Makes every account that has gone unused too long inactive, and returns how many. The least
/// recently used go first, so the system administrator used last is the one that stays.
pub async fn run_once(state: &AppState) -> Result<usize, ApiError> {
    let now_unix = state.clock.now_unix();
    let policy = load_inactivity_policy(&state.db).await?;
    let cutoff = format_unix_utc(now_unix - i64::from(policy.days) * SECONDS_PER_DAY);
    let candidates: Vec<(String,)> = sqlx::query_as(&format!(
        "SELECT id FROM users WHERE status = 'ACTIVE' AND {BASELINE} < ? ORDER BY {BASELINE} ASC, id ASC"
    ))
    .bind(&cutoff)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list inactive accounts"))?;
    let mut count = 0;
    for (user_id,) in candidates {
        if deactivate_if_stale(state, &user_id).await? {
            count += 1;
        }
    }
    Ok(count)
}
