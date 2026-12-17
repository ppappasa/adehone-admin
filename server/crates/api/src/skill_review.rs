//! Skill share approval state shared by the app API, the admin API, account disposal and
//! retention (`docs/content-sharing.md` §3, ADR-0007).

use sqlx::{Sqlite, SqliteExecutor, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::format_unix_utc;

use crate::error::ApiError;

/// One step of a skill's append-only review history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewAction {
    Requested,
    Withdrawn,
    Approved,
    Rejected,
    Blocked,
    Unblocked,
    /// An administrator made the skill inactive, or active again (ADR-0047).
    Disabled,
    Enabled,
    /// Deleted by an administrator, including disposal with its owner's account.
    Deleted,
    /// Rejected by the server itself after the secret scan; it has no actor.
    AutoRejected,
    /// The owner asked for the skill to be deleted (ADR-0018).
    DeleteRequested,
    DeleteRequestRejected,
    DeleteRequestWithdrawn,
}

impl ReviewAction {
    fn as_db_str(self) -> &'static str {
        match self {
            Self::Requested => "REQUESTED",
            Self::Withdrawn => "WITHDRAWN",
            Self::Approved => "APPROVED",
            Self::Rejected => "REJECTED",
            Self::Blocked => "BLOCKED",
            Self::Unblocked => "UNBLOCKED",
            Self::Disabled => "DISABLED",
            Self::Enabled => "ENABLED",
            Self::Deleted => "DELETED",
            Self::AutoRejected => "AUTO_REJECTED",
            Self::DeleteRequested => "DELETE_REQUESTED",
            Self::DeleteRequestRejected => "DELETE_REQUEST_REJECTED",
            Self::DeleteRequestWithdrawn => "DELETE_REQUEST_WITHDRAWN",
        }
    }
}

pub(crate) struct ReviewEntry<'a> {
    pub skill_id: &'a str,
    /// `None` for steps that concern the whole skill.
    pub version_id: Option<&'a str>,
    pub action: ReviewAction,
    pub scope: Option<&'a str>,
    pub reason: Option<&'a str>,
    /// `None` for steps the system takes itself.
    pub actor_id: Option<&'a str>,
}

/// An inactive skill is not offered to anyone new (ADR-0047).
pub(crate) fn skill_disabled() -> ApiError {
    ApiError::conflict("skill_disabled", "This skill is inactive")
}

pub(crate) async fn is_skill_disabled<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
) -> Result<bool, ApiError> {
    let (disabled,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM skills WHERE id = ? AND status = 'DISABLED' AND deleted_at IS NULL)",
    )
    .bind(skill_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check skill state"))?;
    Ok(disabled)
}

/// Whether the caller already has something to do with a skill: they own it, or downloaded it
/// before. They keep reaching it while it is inactive.
pub(crate) async fn holds_skill<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
    user_id: &str,
) -> Result<bool, ApiError> {
    let (holds,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(SELECT 1 FROM skills WHERE id = ?1 AND owner_id = ?2
                         UNION ALL
                         SELECT 1 FROM skill_downloads WHERE skill_id = ?1 AND user_id = ?2)"#,
    )
    .bind(skill_id)
    .bind(user_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check skill holder"))?;
    Ok(holds)
}

/// Appends a history entry inside the transaction that changes the state it records.
pub(crate) async fn record_review_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    entry: ReviewEntry<'_>,
) -> Result<(), ApiError> {
    insert_review_tx(tx, now_unix, entry, None, None, None).await
}

/// Appends a per-group review decision entry inside the transaction.
pub(crate) async fn record_group_review_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    entry: ReviewEntry<'_>,
    group_id: &str,
    group_name: &str,
) -> Result<(), ApiError> {
    insert_review_tx(tx, now_unix, entry, None, Some(group_id), Some(group_name)).await
}

/// Appends a step of a deletion request. `request_id` lets retention remove the step together
/// with a rejected or withdrawn request.
pub(crate) async fn record_deletion_request_review_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    entry: ReviewEntry<'_>,
    request_id: &str,
) -> Result<(), ApiError> {
    insert_review_tx(tx, now_unix, entry, Some(request_id), None, None).await
}

async fn insert_review_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    entry: ReviewEntry<'_>,
    request_id: Option<&str>,
    group_id: Option<&str>,
    group_name: Option<&str>,
) -> Result<(), ApiError> {
    sqlx::query(
        r#"INSERT INTO skill_review_history
           (id, skill_id, version_id, action, scope, reason, actor_id, created_at, request_id,
            group_id, group_name)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(generate_prefixed_id("srh"))
    .bind(entry.skill_id)
    .bind(entry.version_id)
    .bind(entry.action.as_db_str())
    .bind(entry.scope)
    .bind(entry.reason)
    .bind(entry.actor_id)
    .bind(format_unix_utc(now_unix))
    .bind(request_id)
    .bind(group_id)
    .bind(group_name)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("insert skill review history"))?;
    Ok(())
}

/// SQL predicate asserting that an approved (`ACTIVE`/`BLOCKED`) version `v` of skill `s` is
/// accessible to user `user_param` under `s.visibility` (`'org'` or `'groups'`) and per-group
/// independent approvals (`skill_version_group_reviews`).
pub(crate) fn version_visible_sql(s: &str, v: &str, user_param: &str) -> String {
    format!(
        r#"({s}.visibility = 'org' OR (
            {s}.visibility = 'groups' AND EXISTS(
                SELECT 1
                FROM skill_group_scopes sgs
                JOIN group_members gm ON gm.group_id = sgs.group_id AND gm.user_id = {user_param}
                JOIN groups grp ON grp.id = sgs.group_id AND grp.deleted_at IS NULL
                     AND grp.disabled_at IS NULL
                WHERE sgs.skill_id = {s}.id
                  AND ({v}.target_scope = 'org'
                       OR EXISTS(
                           SELECT 1 FROM skill_version_group_reviews gr
                           WHERE gr.version_id = {v}.id
                             AND gr.group_id = sgs.group_id
                             AND gr.status = 'APPROVED'
                       ))
            )
        ))"#
    )
}

/// Checks whether a single version row (`ACTIVE`/`BLOCKED`) is visible to `user_id`.
pub(crate) async fn is_version_visible_to_user<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
    version_id: &str,
    user_id: &str,
) -> Result<bool, ApiError> {
    let vis = version_visible_sql("s", "v", "?3");
    let (visible,): (bool,) = sqlx::query_as(&format!(
        r#"SELECT EXISTS(
             SELECT 1 FROM skill_versions v
             JOIN skills s ON s.id = v.skill_id
             WHERE v.id = ?1 AND s.id = ?2 AND s.deleted_at IS NULL
               AND v.status IN ('ACTIVE', 'BLOCKED')
               AND {vis}
           )"#
    ))
    .bind(version_id)
    .bind(skill_id)
    .bind(user_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check version visibility"))?;
    Ok(visible)
}

/// Whether any version was ever approved. Only such skills exist for users other than the owner.
pub(crate) async fn has_approved_version<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
) -> Result<bool, ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(SELECT 1 FROM skill_versions
                         WHERE skill_id = ? AND status IN ('ACTIVE', 'BLOCKED'))"#,
    )
    .bind(skill_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check approved versions"))?;
    Ok(found)
}

/// Whether the user published any version of the skill, in any state.
pub(crate) async fn has_published_version<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
    user_id: &str,
) -> Result<bool, ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM skill_versions WHERE skill_id = ? AND published_by = ?)",
    )
    .bind(skill_id)
    .bind(user_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check published versions"))?;
    Ok(found)
}

pub(crate) async fn has_pending_version<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
) -> Result<bool, ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM skill_versions WHERE skill_id = ? AND status = 'PENDING')",
    )
    .bind(skill_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check pending version"))?;
    Ok(found)
}

pub(crate) fn review_pending() -> ApiError {
    ApiError::conflict(
        "skill_review_pending",
        "This skill already has a share request waiting for a decision",
    )
}

/// Records that a skill is being deleted. A pending request leaves the queue with it.
/// Returns the withdrawn version, if there was one.
pub(crate) async fn record_skill_deletion_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    skill_id: &str,
    actor_id: &str,
    action: ReviewAction,
    reason: Option<&str>,
) -> Result<Option<String>, ApiError> {
    let withdrawn: Option<(String,)> = sqlx::query_as(
        r#"UPDATE skill_versions SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE skill_id = ? AND status = 'PENDING'
           RETURNING id"#,
    )
    .bind(format_unix_utc(now_unix))
    .bind(skill_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("withdraw pending version of deleted skill"))?;
    sqlx::query(
        r#"UPDATE skill_version_group_reviews
           SET status = 'WITHDRAWN', decided_by = ?, decision_reason = ?, decided_at = ?,
               version = version + 1
           WHERE status = 'PENDING'
             AND version_id IN (SELECT id FROM skill_versions WHERE skill_id = ?)"#,
    )
    .bind(actor_id)
    .bind(reason)
    .bind(format_unix_utc(now_unix))
    .bind(skill_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("withdraw pending group reviews of deleted skill"))?;
    // A deletion request that is still open has just been fulfilled by another route.
    sqlx::query(
        r#"UPDATE skill_deletion_requests
           SET status = 'APPROVED', decided_by = ?, decision_reason = ?, decided_at = ?,
               closed_at = ?, version = version + 1
           WHERE skill_id = ? AND status = 'PENDING'"#,
    )
    .bind(actor_id)
    .bind(reason)
    .bind(format_unix_utc(now_unix))
    .bind(format_unix_utc(now_unix))
    .bind(skill_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("close deletion request of deleted skill"))?;
    record_review_tx(
        tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: None,
            action,
            scope: None,
            reason,
            actor_id: Some(actor_id),
        },
    )
    .await?;
    Ok(withdrawn.map(|(id,)| id))
}

pub(crate) fn deletion_pending() -> ApiError {
    ApiError::conflict(
        "skill_deletion_pending",
        "A deletion request for this skill is waiting for a decision",
    )
}

/// Whether a deletion request for the skill is waiting for a decision.
pub(crate) async fn has_pending_deletion_request<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
) -> Result<bool, ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS(SELECT 1 FROM skill_deletion_requests WHERE skill_id = ? AND status = 'PENDING')",
    )
    .bind(skill_id)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("check pending deletion request"))?;
    Ok(found)
}

pub(crate) fn deletion_status_from_db(
    raw: &str,
) -> Result<crate::dto::ApiDeletionRequestStatus, ApiError> {
    use crate::dto::ApiDeletionRequestStatus as S;
    match raw {
        "PENDING" => Ok(S::Pending),
        "APPROVED" => Ok(S::Approved),
        "REJECTED" => Ok(S::Rejected),
        "WITHDRAWN" => Ok(S::Withdrawn),
        _ => Err(ApiError::internal("unknown deletion request status")),
    }
}

/// Deletes a skill on an administrator's decision: the skill is marked deleted (which frees its
/// name), a version waiting for review is withdrawn and a deletion request still open is closed. Returns the withdrawn version. The caller records the audit
/// entry in the same transaction.
pub(crate) async fn delete_skill_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    skill_id: &str,
    actor_id: &str,
    reason: Option<&str>,
) -> Result<Option<String>, ApiError> {
    let now_iso = format_unix_utc(now_unix);
    sqlx::query(
        "UPDATE skills SET status = 'DELETED', deleted_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(&now_iso)
    .bind(skill_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("soft delete skill"))?;
    record_skill_deletion_tx(
        tx,
        now_unix,
        skill_id,
        actor_id,
        ReviewAction::Deleted,
        reason,
    )
    .await
}
