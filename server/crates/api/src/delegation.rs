//! Deputy approver appointments (`docs/user-approval.md` §9, ADR-0009).

use std::collections::HashSet;

use serde_json::json;
use sqlx::{Sqlite, SqliteExecutor, Transaction};
use synapse_lab_domain::{format_unix_utc, AdminRole, DelegateKind, DomainError};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::error::ApiError;

/// An appointment counts while it has no end or its end is still ahead (`?` = now).
pub(crate) const ACTIVE_APPOINTMENT: &str = "(expires_at IS NULL OR expires_at > ?)";

/// The kinds `user_id` may currently decide as a deputy.
pub(crate) async fn active_delegations<'e>(
    db: impl SqliteExecutor<'e>,
    user_id: &str,
    now_unix: i64,
) -> Result<HashSet<DelegateKind>, ApiError> {
    let rows = sqlx::query_as::<_, (String,)>(&format!(
        "SELECT kind FROM approval_delegates WHERE user_id = ? AND {ACTIVE_APPOINTMENT}"
    ))
    .bind(user_id)
    .bind(format_unix_utc(now_unix))
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load deputy appointments"))?;
    Ok(rows
        .into_iter()
        .filter_map(|(kind,)| DelegateKind::from_db_str(&kind))
        .collect())
}

/// Only a system administrator may change an account that holds an admin role, a deputy
/// appointment, or an active group leader assignment; otherwise resetting its password would hand
/// its permissions (including skill approval) to someone else.
pub(crate) async fn require_may_modify_tx(
    tx: &mut Transaction<'_, Sqlite>,
    admin: &AdminAuth,
    target_id: &str,
    target_roles: &HashSet<AdminRole>,
    now_unix: i64,
) -> Result<(), ApiError> {
    if admin.roles.contains(&AdminRole::SystemAdmin) {
        return Ok(());
    }
    let is_group_leader: (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE leader_id = ? AND deleted_at IS NULL)",
    )
    .bind(target_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check group leader protection"))?;
    if !target_roles.is_empty()
        || is_group_leader.0
        || !active_delegations(&mut **tx, target_id, now_unix)
            .await?
            .is_empty()
    {
        return Err(DomainError::PrivilegeEscalationForbidden.into());
    }
    Ok(())
}

/// Removes every appointment of an account that is being revoked or deleted, auditing each one
/// that was still in effect.
pub(crate) async fn release_all_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    actor_id: Option<&str>,
    user_id: &str,
    cause: &str,
) -> Result<(), ApiError> {
    let held = active_delegations(&mut **tx, user_id, now_unix).await?;
    sqlx::query("DELETE FROM approval_delegates WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("release deputy appointments"))?;
    for kind in held {
        record_audit_tx(
            tx,
            now_unix,
            actor_id,
            "approval_delegate.revoke",
            "user",
            Some(user_id),
            None,
            "SUCCESS",
            Some(&json!({ "kind": kind.as_db_str(), "cause": cause })),
        )
        .await?;
    }
    Ok(())
}
