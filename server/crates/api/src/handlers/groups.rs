//! Group composition, leader assignment, member management, and group create/delete requests
//! (`docs/group-management-design.md`, #96).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::{FromRow, Sqlite, SqliteExecutor, SqlitePool, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{
    format_unix_utc, validate_group_description, validate_group_name, validate_mandatory_reason,
    AdminRole, DelegateKind, DomainError, UserStatus,
};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::notifications::{group_ref, notify_tx};
use crate::pagination::{decode_cursor, encode_cursor, Keyed, KeyedPage, QueueSearch, PAGE_SIZE};
use crate::state::AppState;

// ---------------------------------------------------------------------------
// Shared DB helpers used across handlers
// ---------------------------------------------------------------------------

/// Active groups a user belongs to (with `is_leader`), sorted by name.
pub(crate) async fn load_user_groups<'e>(
    db: impl SqliteExecutor<'e>,
    user_id: &str,
) -> Result<Vec<AdminAccountGroupDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, bool)>(
        r#"SELECT g.id, g.name, (g.leader_id = ?1) AS is_leader
           FROM group_members gm
           JOIN groups g ON g.id = gm.group_id
           WHERE gm.user_id = ?1 AND g.deleted_at IS NULL AND g.disabled_at IS NULL
           ORDER BY LOWER(g.name) ASC, g.id ASC"#,
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load user groups"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name, is_leader)| AdminAccountGroupDto {
            id,
            name,
            is_leader,
        })
        .collect())
}

/// Active groups a user leads, sorted by name.
pub(crate) async fn load_leader_groups<'e>(
    db: impl SqliteExecutor<'e>,
    user_id: &str,
) -> Result<Vec<AdminAccountGroupDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT id, name
           FROM groups
           WHERE leader_id = ?1 AND deleted_at IS NULL AND disabled_at IS NULL
           ORDER BY LOWER(name) ASC, id ASC"#,
    )
    .bind(user_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load leader groups"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| AdminAccountGroupDto {
            id,
            name,
            is_leader: true,
        })
        .collect())
}

/// All active groups (`id` and `name` only), for unauthenticated signup settings.
pub(crate) async fn load_active_group_refs<'e>(
    db: impl SqliteExecutor<'e>,
) -> Result<Vec<GroupRefDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        "SELECT id, name FROM groups WHERE deleted_at IS NULL AND disabled_at IS NULL \
         ORDER BY LOWER(name) ASC, id ASC",
    )
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load signup groups"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| GroupRefDto { id, name })
        .collect())
}

/// A group that may be picked for something new: neither removed nor disabled.
pub(crate) async fn load_selectable_group_ref<'e>(
    db: impl SqliteExecutor<'e>,
    group_id: &str,
) -> Result<Option<GroupRefDto>, ApiError> {
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT id, name FROM groups WHERE id = ? AND deleted_at IS NULL AND disabled_at IS NULL",
    )
    .bind(group_id)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load selectable group ref"))?;
    Ok(row.map(|(id, name)| GroupRefDto { id, name }))
}

/// Loads one active group reference by ID.
pub(crate) async fn load_group_ref<'e>(
    db: impl SqliteExecutor<'e>,
    group_id: &str,
) -> Result<Option<GroupRefDto>, ApiError> {
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT id, name FROM groups WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(group_id)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load group ref"))?;
    Ok(row.map(|(id, name)| GroupRefDto { id, name }))
}

/// Active groups currently assigned to a skill (`skill_group_scopes`).
pub(crate) async fn load_skill_allowed_groups<'e>(
    db: impl SqliteExecutor<'e>,
    skill_id: &str,
) -> Result<Vec<GroupRefDto>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT g.id, g.name
           FROM skill_group_scopes sgs
           JOIN groups g ON g.id = sgs.group_id
           WHERE sgs.skill_id = ? AND g.deleted_at IS NULL
           ORDER BY LOWER(g.name) ASC, g.id ASC"#,
    )
    .bind(skill_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load skill allowed groups"))?;
    Ok(rows
        .into_iter()
        .map(|(id, name)| GroupRefDto { id, name })
        .collect())
}

/// Per-group review rows for a skill version.
pub(crate) async fn load_version_group_reviews(
    db: &SqlitePool,
    version_id: &str,
    caller: Option<&AdminAuth>,
) -> Result<Vec<SkillVersionGroupReviewDto>, ApiError> {
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<String>,
            String,
            i64,
            Option<String>,
            Option<String>,
            Option<String>,
        ),
    >(
        r#"SELECT r.group_id, g.name,
                  CASE WHEN g.disabled_at IS NULL THEN g.leader_id END, r.status, r.version,
                  CASE WHEN d.status = 'DELETED' THEN NULL ELSE d.login_id END,
                  r.decision_reason, r.decided_at
           FROM skill_version_group_reviews r
           JOIN groups g ON g.id = r.group_id
           LEFT JOIN users d ON d.id = r.decided_by
           WHERE r.version_id = ?
           ORDER BY LOWER(g.name) ASC, r.group_id ASC"#,
    )
    .bind(version_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load version group reviews"))?;

    let mut out = Vec::with_capacity(rows.len());
    for (
        group_id,
        group_name,
        leader_id,
        status_str,
        version,
        decided_by_login_id,
        decision_reason,
        decided_at,
    ) in rows
    {
        let status = ApiSkillVersionGroupReviewStatus::from_db_str(&status_str)
            .unwrap_or(ApiSkillVersionGroupReviewStatus::Pending);
        let can_decide = status == ApiSkillVersionGroupReviewStatus::Pending
            && caller.is_some_and(|admin| {
                admin.manages(DelegateKind::Skill)
                    || admin.leads_group(&group_id)
                    || (admin.delegations.contains(&DelegateKind::Skill) && leader_id.is_none())
            });
        out.push(SkillVersionGroupReviewDto {
            group_id,
            group_name,
            status,
            version,
            decided_by_login_id,
            decision_reason,
            decided_at,
            can_decide,
        });
    }
    Ok(out)
}

/// Refuses revocation or deletion of any account that currently leads at least one active group
/// (`409 group_leader_protected`).
pub(crate) async fn ensure_not_active_group_leader_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
) -> Result<(), ApiError> {
    let led: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, name FROM groups WHERE leader_id = ? AND deleted_at IS NULL ORDER BY LOWER(name) ASC",
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check active group leadership"))?;
    if !led.is_empty() {
        let names: Vec<&str> = led.iter().map(|(_, n)| n.as_str()).collect();
        return Err(ApiError::conflict(
            "group_leader_protected",
            "Reassign the group leader before revoking or deleting this account",
        )
        .with_details(json!({ "groups": names })));
    }
    Ok(())
}

/// Soft-deletes an active group inside the caller's transaction, applying all cascade protections
/// from `docs/group-management-design.md` §3.3:
/// - Pending signups that picked this group fall back to unassigned (`requested_group_id = NULL`).
/// - Group membership rows are deleted.
/// - `skill_group_scopes` entries are removed without ever widening `skills.visibility` to `'org'`.
/// - Pending `skill_version_group_reviews` for this group are marked `WITHDRAWN`, and any still-
///   `PENDING` version with no remaining pending/approved group reviews is closed as `WITHDRAWN`.
/// - Pending `DELETE` requests for this group are closed as `APPROVED` and their requester notified.
pub(crate) async fn delete_group_tx(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    actor_id: &str,
    group_id: &str,
    expected_version: Option<i64>,
    reason: &str,
) -> Result<String, ApiError> {
    let row: Option<(String, i64, Option<String>)> =
        sqlx::query_as("SELECT name, version, deleted_at FROM groups WHERE id = ?")
            .bind(group_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lookup group for deletion"))?;
    let Some((group_name, current_version, deleted_at)) = row else {
        return Err(ApiError::not_found());
    };
    if deleted_at.is_some() {
        return Err(ApiError::not_found());
    }
    if let Some(expected) = expected_version {
        if current_version != expected {
            return Err(DomainError::VersionConflict.into());
        }
    }

    let now_iso = format_unix_utc(now_unix);
    sqlx::query(
        r#"UPDATE groups
           SET deleted_at = ?, leader_id = NULL, updated_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(group_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("soft delete group"))?;

    // Pending signups targeting this group fall back to unassigned (admin approval queue).
    sqlx::query(
        "UPDATE users SET requested_group_id = NULL WHERE requested_group_id = ? AND status = 'PENDING'",
    )
    .bind(group_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("clear pending signup requested group"))?;

    // Remove memberships.
    sqlx::query("DELETE FROM group_members WHERE group_id = ?")
        .bind(group_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete group members"))?;

    // Remove skill group scopes (never flip visibility to 'org').
    sqlx::query("DELETE FROM skill_group_scopes WHERE group_id = ?")
        .bind(group_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("delete skill group scopes"))?;

    // Withdraw pending per-group skill reviews for this group and close orphaned pending versions.
    let affected_versions: Vec<(String,)> = sqlx::query_as(
        "SELECT version_id FROM skill_version_group_reviews WHERE group_id = ? AND status = 'PENDING'",
    )
    .bind(group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("list affected group reviews"))?;

    sqlx::query(
        r#"UPDATE skill_version_group_reviews
           SET status = 'WITHDRAWN', decided_by = ?, decision_reason = ?, decided_at = ?,
               version = version + 1
           WHERE group_id = ? AND status = 'PENDING'"#,
    )
    .bind(actor_id)
    .bind(reason)
    .bind(&now_iso)
    .bind(group_id)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("withdraw group skill reviews"))?;

    for (version_id,) in affected_versions {
        let (remaining,): (i64,) = sqlx::query_as(
            r#"SELECT COUNT(*) FROM skill_version_group_reviews
               WHERE version_id = ? AND status IN ('PENDING', 'APPROVED')"#,
        )
        .bind(&version_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("count remaining group reviews"))?;
        if remaining == 0 {
            sqlx::query(
                r#"UPDATE skill_versions
                   SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
                   WHERE id = ? AND status = 'PENDING'"#,
            )
            .bind(&now_iso)
            .bind(&version_id)
            .execute(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("withdraw orphaned pending version"))?;
        }
    }

    // Close any pending DELETE request for this group as APPROVED and notify its requester.
    let pending_deletes: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, requester_id FROM group_requests WHERE group_id = ? AND kind = 'DELETE' AND status = 'PENDING'",
    )
    .bind(group_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("list pending group delete requests"))?;
    for (req_id, requester_id) in pending_deletes {
        sqlx::query(
            r#"UPDATE group_requests
               SET status = 'APPROVED', decided_by = ?, decision_reason = ?,
                   decided_at = ?, closed_at = ?, version = version + 1
               WHERE id = ?"#,
        )
        .bind(actor_id)
        .bind(reason)
        .bind(&now_iso)
        .bind(&now_iso)
        .bind(&req_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("close group delete request"))?;
        let _ = notify_tx(
            tx,
            now_unix,
            &requester_id,
            "group.delete_approved",
            "그룹 삭제 요청 승인",
            &format!("'{group_name}' 그룹 삭제 요청이 승인되어 그룹이 삭제되었습니다."),
            Some(&group_ref(Some(group_id), Some(&req_id))),
        )
        .await?;
    }

    record_audit_tx(
        tx,
        now_unix,
        Some(actor_id),
        "group.delete",
        "group",
        Some(group_id),
        None,
        "SUCCESS",
        Some(&json!({ "name": group_name, "reason": reason })),
    )
    .await?;

    Ok(group_name)
}

// ---------------------------------------------------------------------------
// Internal query helpers for group summary/detail/requests
// ---------------------------------------------------------------------------

#[derive(Debug, FromRow)]
struct GroupRow {
    id: String,
    name: String,
    description: Option<String>,
    leader_id: Option<String>,
    leader_login_id: Option<String>,
    leader_name: Option<String>,
    member_count: i64,
    skill_count: i64,
    version: i64,
    has_pending_deletion_request: bool,
    created_at: String,
    updated_at: String,
    disabled_at: Option<String>,
    deleted_at: Option<String>,
}

impl GroupRow {
    fn into_dto(self, admin: &AdminAuth) -> GroupSummaryDto {
        let is_leader = self.leader_id.as_deref() == Some(admin.user_id.as_str());
        let is_member = is_leader || admin.is_member_of(&self.id);
        let leader = match (self.leader_id, self.leader_login_id, self.leader_name) {
            (Some(id), Some(login_id), Some(name)) => Some(GroupPersonDto { id, login_id, name }),
            _ => None,
        };
        let status = if self.deleted_at.is_some() {
            ApiGroupStatus::Deleted
        } else if self.disabled_at.is_some() {
            ApiGroupStatus::Disabled
        } else {
            ApiGroupStatus::Active
        };
        GroupSummaryDto {
            status,
            id: self.id,
            name: self.name,
            description: self.description,
            leader,
            member_count: self.member_count.max(0) as u64,
            skill_count: self.skill_count.max(0) as u64,
            version: self.version,
            is_member,
            is_leader,
            has_pending_deletion_request: self.has_pending_deletion_request,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(Debug, FromRow)]
struct GroupRequestRow {
    id: String,
    kind: String,
    status: String,
    version: i64,
    group_id: Option<String>,
    requested_name: Option<String>,
    group_name: Option<String>,
    requested_description: Option<String>,
    request_leader: i64,
    reason: String,
    requester_id: String,
    requester_login_id: Option<String>,
    requester_name: Option<String>,
    requester_status: Option<String>,
    current_leader_id: Option<String>,
    current_leader_login_id: Option<String>,
    current_leader_name: Option<String>,
    member_count: Option<i64>,
    skill_count: Option<i64>,
    pending_signup_count: Option<i64>,
    decision_reason: Option<String>,
    decided_by_login_id: Option<String>,
    created_at: String,
    decided_at: Option<String>,
}

impl GroupRequestRow {
    fn into_dto(self) -> GroupRequestDto {
        let kind = match self.kind.as_str() {
            "DELETE" => ApiGroupRequestKind::Delete,
            _ => ApiGroupRequestKind::Create,
        };
        let status = match self.status.as_str() {
            "APPROVED" => ApiGroupRequestStatus::Approved,
            "REJECTED" => ApiGroupRequestStatus::Rejected,
            "WITHDRAWN" => ApiGroupRequestStatus::Withdrawn,
            _ => ApiGroupRequestStatus::Pending,
        };
        let current_leader = match (
            self.current_leader_id,
            self.current_leader_login_id,
            self.current_leader_name,
        ) {
            (Some(id), Some(login_id), Some(name)) => Some(GroupPersonDto { id, login_id, name }),
            _ => None,
        };
        let is_delete = kind == ApiGroupRequestKind::Delete;
        GroupRequestDto {
            id: self.id,
            kind,
            status,
            version: self.version,
            group_id: self.group_id,
            requested_name: self.requested_name.or(self.group_name).unwrap_or_default(),
            requested_description: self.requested_description,
            request_leader: self.request_leader != 0,
            reason: self.reason,
            requester_id: self.requester_id,
            requester_login_id: self.requester_login_id,
            requester_name: self.requester_name,
            requester_status: self
                .requester_status
                .as_deref()
                .and_then(UserStatus::from_db_str)
                .map(ApiUserStatus::from),
            current_leader,
            member_count: if is_delete {
                self.member_count.map(|n| n.max(0) as u64)
            } else {
                None
            },
            skill_count: if is_delete {
                self.skill_count.map(|n| n.max(0) as u64)
            } else {
                None
            },
            pending_signup_count: if is_delete {
                self.pending_signup_count.map(|n| n.max(0) as u64)
            } else {
                None
            },
            decision_reason: self.decision_reason,
            decided_by_login_id: self.decided_by_login_id,
            created_at: self.created_at,
            decided_at: self.decided_at,
        }
    }
}

const GROUP_REQUEST_SELECT: &str = r#"
    SELECT r.id, r.kind, r.status, r.version, r.group_id,
           r.requested_name, g.name AS group_name,
           r.requested_description, r.request_leader, r.reason, r.requester_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.login_id END AS requester_login_id,
           CASE WHEN u.status = 'DELETED' THEN NULL ELSE u.name END AS requester_name,
           u.status AS requester_status,
           g.leader_id AS current_leader_id,
           CASE WHEN l.status = 'DELETED' THEN NULL ELSE l.login_id END AS current_leader_login_id,
           CASE WHEN l.status = 'DELETED' THEN NULL ELSE l.name END AS current_leader_name,
           CASE WHEN r.group_id IS NOT NULL THEN (
               SELECT COUNT(*) FROM group_members gm
               JOIN users mu ON mu.id = gm.user_id
               WHERE gm.group_id = r.group_id AND mu.status <> 'DELETED'
           ) ELSE NULL END AS member_count,
           CASE WHEN r.group_id IS NOT NULL THEN (
               SELECT COUNT(*) FROM skill_group_scopes sgs
               JOIN skills s ON s.id = sgs.skill_id
               WHERE sgs.group_id = r.group_id AND s.deleted_at IS NULL
           ) ELSE NULL END AS skill_count,
           CASE WHEN r.group_id IS NOT NULL THEN (
               SELECT COUNT(*) FROM users pu
               WHERE pu.requested_group_id = r.group_id AND pu.status = 'PENDING'
           ) ELSE NULL END AS pending_signup_count,
           r.decision_reason,
           CASE WHEN d.status = 'DELETED' THEN NULL ELSE d.login_id END AS decided_by_login_id,
           r.created_at, r.decided_at
    FROM group_requests r
    LEFT JOIN groups g ON g.id = r.group_id
    LEFT JOIN users u ON u.id = r.requester_id
    LEFT JOIN users l ON l.id = g.leader_id
    LEFT JOIN users d ON d.id = r.decided_by
"#;

async fn load_group_request_dto(
    db: &SqlitePool,
    request_id: &str,
) -> Result<Option<GroupRequestDto>, ApiError> {
    let row =
        sqlx::query_as::<_, GroupRequestRow>(&format!("{GROUP_REQUEST_SELECT} WHERE r.id = ?"))
            .bind(request_id)
            .fetch_optional(db)
            .await
            .map_err(|_| ApiError::internal("load group request"))?;
    Ok(row.map(GroupRequestRow::into_dto))
}

async fn load_group_detail(
    db: &SqlitePool,
    admin: &AdminAuth,
    group_id: &str,
) -> Result<GroupDetailResponse, ApiError> {
    let row = sqlx::query_as::<_, GroupRow>(
        r#"SELECT g.id, g.name, g.description, g.leader_id,
                  CASE WHEN l.status = 'DELETED' THEN NULL ELSE l.login_id END AS leader_login_id,
                  CASE WHEN l.status = 'DELETED' THEN NULL ELSE COALESCE(l.name, '') END AS leader_name,
                  (SELECT COUNT(*) FROM group_members gm
                   JOIN users u ON u.id = gm.user_id
                   WHERE gm.group_id = g.id AND u.status <> 'DELETED') AS member_count,
                  (SELECT COUNT(*) FROM skill_group_scopes sgs
                   JOIN skills s ON s.id = sgs.skill_id
                   WHERE sgs.group_id = g.id AND s.deleted_at IS NULL) AS skill_count,
                  g.version,
                  EXISTS(
                      SELECT 1 FROM group_requests gr
                      WHERE gr.group_id = g.id AND gr.kind = 'DELETE' AND gr.status = 'PENDING'
                  ) AS has_pending_deletion_request,
                  g.created_at, g.updated_at, g.disabled_at, g.deleted_at
           FROM groups g
           LEFT JOIN users l ON l.id = g.leader_id
           WHERE g.id = ? AND (g.deleted_at IS NULL OR ?)"#,
    )
    .bind(group_id)
    .bind(can_view_all_groups(admin))
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load group detail"))?
    .ok_or_else(ApiError::not_found)?;

    let group = row.into_dto(admin);

    let member_rows = sqlx::query_as::<_, (String, String, String, String)>(
        r#"SELECT u.id, u.login_id, COALESCE(u.name, ''), gm.added_at
           FROM group_members gm
           JOIN users u ON u.id = gm.user_id
           WHERE gm.group_id = ? AND u.status <> 'DELETED'
           ORDER BY (u.id = COALESCE((SELECT leader_id FROM groups WHERE id = ?), '')) DESC,
                    LOWER(COALESCE(u.name, u.login_id)) ASC, u.id ASC"#,
    )
    .bind(group_id)
    .bind(group_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load group members"))?;

    let leader_id = group.leader.as_ref().map(|l| l.id.as_str());
    let members = member_rows
        .into_iter()
        .map(|(user_id, login_id, name, added_at)| GroupMemberDto {
            is_leader: leader_id == Some(user_id.as_str()),
            user_id,
            login_id,
            name,
            added_at,
        })
        .collect();

    let skill_rows = sqlx::query_as::<_, (String, String, String, String, Option<i64>)>(
        r#"SELECT s.id, s.name, s.visibility,
                  COALESCE(CASE WHEN o.status = 'DELETED' THEN NULL ELSE o.login_id END, ''),
                  (SELECT MAX(v.version_number) FROM skill_versions v
                   WHERE v.skill_id = s.id AND v.status = 'ACTIVE')
           FROM skill_group_scopes sgs
           JOIN skills s ON s.id = sgs.skill_id
           LEFT JOIN users o ON o.id = s.owner_id
           WHERE sgs.group_id = ? AND s.deleted_at IS NULL
           ORDER BY LOWER(s.name) ASC, s.id ASC"#,
    )
    .bind(group_id)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("load group skills"))?;

    let skills = skill_rows
        .into_iter()
        .map(
            |(id, name, visibility, owner_login_id, latest_version_number)| GroupSkillSummaryDto {
                id,
                name,
                visibility,
                owner_login_id,
                latest_version_number: latest_version_number.and_then(|n| u32::try_from(n).ok()),
            },
        )
        .collect();

    let pending_deletion_request = sqlx::query_as::<_, GroupRequestRow>(&format!(
        "{GROUP_REQUEST_SELECT} WHERE r.group_id = ? AND r.kind = 'DELETE' AND r.status = 'PENDING' LIMIT 1"
    ))
    .bind(group_id)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("load pending group deletion request"))?
    .map(GroupRequestRow::into_dto);

    Ok(GroupDetailResponse {
        group,
        members,
        skills,
        pending_deletion_request,
    })
}

/// Pending group create/delete requests page for the merged `계정·그룹 결재` queue.
pub(crate) async fn pending_group_requests_page(
    db: &SqlitePool,
    search: &QueueSearch<'_>,
    kind_filter: Option<&str>,
) -> Result<KeyedPage<GroupRequestDto>, ApiError> {
    let (cursor_created_at, cursor_id) = &search.cursor;
    let filters = r#"r.status = 'PENDING'
        AND (?1 IS NULL OR r.kind = ?1)
        AND (?2 IS NULL
             OR LOWER(COALESCE(r.requested_name, g.name, '')) LIKE ?2
             OR LOWER(COALESCE(u.login_id, '')) LIKE ?2
             OR LOWER(COALESCE(u.name, '')) LIKE ?2)
        AND (?3 IS NULL OR r.created_at >= ?3)
        AND (?4 IS NULL OR r.created_at <= ?4)"#;

    let rows = sqlx::query_as::<_, GroupRequestRow>(&format!(
        r#"{GROUP_REQUEST_SELECT}
           WHERE {filters}
             AND (?5 IS NULL OR r.created_at < ?5 OR (r.created_at = ?5 AND r.id < ?6))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?7"#
    ))
    .bind(kind_filter)
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .bind(cursor_created_at)
    .bind(cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(db)
    .await
    .map_err(|_| ApiError::internal("list pending group requests"))?;

    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*)
           FROM group_requests r
           LEFT JOIN groups g ON g.id = r.group_id
           LEFT JOIN users u ON u.id = r.requester_id
           WHERE {filters}"#
    ))
    .bind(kind_filter)
    .bind(&search.q_like)
    .bind(search.from)
    .bind(search.to)
    .fetch_one(db)
    .await
    .map_err(|_| ApiError::internal("count pending group requests"))?;

    let keyed = rows
        .into_iter()
        .map(|row| {
            let item = row.into_dto();
            Keyed {
                created_at: item.created_at.clone(),
                id: item.id.clone(),
                item,
            }
        })
        .collect();

    Ok(KeyedPage {
        rows: keyed,
        total: total.max(0) as u64,
    })
}

/// Verifies a user ID points to an `ACTIVE` account.
async fn require_active_user_tx(
    tx: &mut Transaction<'_, Sqlite>,
    user_id: &str,
    error_code: &'static str,
) -> Result<(String, String), ApiError> {
    let row: Option<(String, String, String)> =
        sqlx::query_as("SELECT login_id, COALESCE(name, ''), status FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lookup user"))?;
    match row {
        Some((login_id, name, status)) if status == "ACTIVE" => Ok((login_id, name)),
        _ => Err(ApiError::bad_request(
            error_code,
            "Selected user must be an ACTIVE account",
        )),
    }
}

fn can_view_all_groups(admin: &AdminAuth) -> bool {
    admin.has_any_role(&[
        AdminRole::SystemAdmin,
        AdminRole::UserAdmin,
        AdminRole::SkillAdmin,
        AdminRole::Auditor,
    ]) || admin.is_group_leader()
}

fn can_view_group_detail(admin: &AdminAuth, group_id: &str) -> bool {
    admin.has_any_role(&[
        AdminRole::SystemAdmin,
        AdminRole::UserAdmin,
        AdminRole::SkillAdmin,
        AdminRole::Auditor,
    ]) || admin.leads_group(group_id)
        || admin.is_member_of(group_id)
}

// ---------------------------------------------------------------------------
// HTTP Handlers
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct GroupListQuery {
    /// `all` (default), `led` (groups led by caller), or `member` (groups caller belongs to).
    pub view: Option<String>,
    /// `all` (default), `assigned`, or `unassigned`.
    pub leader: Option<String>,
    pub q: Option<String>,
    /// `active`, `disabled`, `deleted` or `all`; groups that are not removed when absent.
    pub status: Option<String>,
    pub cursor: Option<String>,
}

/// Returns summary counts across active groups visible to the signed-in console user.
#[utoipa::path(
    get,
    path = "/admin/api/groups/summary",
    tag = "admin-groups",
    responses(
        (status = 200, description = "Group summary counts", body = GroupSummaryCountsResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn admin_groups_summary(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<GroupSummaryCountsResponse>, ApiError> {
    let view_all = can_view_all_groups(&admin);
    let (disabled, deleted): (i64, i64) = sqlx::query_as(
        r#"SELECT COALESCE(SUM(g.deleted_at IS NULL AND g.disabled_at IS NOT NULL), 0),
                  COALESCE(SUM(?1 AND g.deleted_at IS NOT NULL), 0)
           FROM groups g
           WHERE ?1 OR EXISTS(
               SELECT 1 FROM group_members gm WHERE gm.group_id = g.id AND gm.user_id = ?2)"#,
    )
    .bind(view_all)
    .bind(&admin.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count inactive groups"))?;
    // Members who see only their own groups do not see disabled ones (they have no effect).
    let disabled = if view_all { disabled.max(0) as u64 } else { 0 };
    let counts: (i64, i64, i64, i64) = if view_all {
        sqlx::query_as(
            r#"SELECT
                   COUNT(*) AS total,
                   COALESCE(SUM(CASE WHEN g.leader_id IS NOT NULL THEN 1 ELSE 0 END), 0) AS leader_assigned,
                   COALESCE(SUM(CASE WHEN g.leader_id IS NULL THEN 1 ELSE 0 END), 0) AS leader_unassigned,
                   COALESCE(SUM(CASE WHEN EXISTS (
                       SELECT 1 FROM group_requests gr
                       WHERE gr.group_id = g.id AND gr.kind = 'DELETE' AND gr.status = 'PENDING'
                   ) THEN 1 ELSE 0 END), 0) AS deletion_pending
               FROM groups g
               WHERE g.deleted_at IS NULL"#,
        )
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("load group summary"))?
    } else {
        sqlx::query_as(
            r#"SELECT
                   COUNT(*) AS total,
                   COALESCE(SUM(CASE WHEN g.leader_id IS NOT NULL THEN 1 ELSE 0 END), 0) AS leader_assigned,
                   COALESCE(SUM(CASE WHEN g.leader_id IS NULL THEN 1 ELSE 0 END), 0) AS leader_unassigned,
                   COALESCE(SUM(CASE WHEN EXISTS (
                       SELECT 1 FROM group_requests gr
                       WHERE gr.group_id = g.id AND gr.kind = 'DELETE' AND gr.status = 'PENDING'
                   ) THEN 1 ELSE 0 END), 0) AS deletion_pending
               FROM groups g
               WHERE g.deleted_at IS NULL AND g.disabled_at IS NULL
                 AND EXISTS (
                     SELECT 1 FROM group_members gm
                     WHERE gm.group_id = g.id AND gm.user_id = ?1
                 )"#,
        )
        .bind(&admin.user_id)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("load group summary"))?
    };

    let total = counts.0.max(0) as u64;
    Ok(Json(GroupSummaryCountsResponse {
        total,
        active: total.saturating_sub(disabled),
        inactive: disabled,
        deleted: deleted.max(0) as u64,
        leader_assigned: counts.1.max(0) as u64,
        leader_unassigned: counts.2.max(0) as u64,
        deletion_pending: counts.3.max(0) as u64,
    }))
}

/// Lists active groups visible to the signed-in console user.
#[utoipa::path(
    get,
    path = "/admin/api/groups",
    tag = "admin-groups",
    params(
        ("view" = Option<String>, Query, description = "`all`, `led`, or `member`"),
        ("leader" = Option<String>, Query, description = "`all`, `assigned`, or `unassigned`"),
        ("q" = Option<String>, Query, description = "Matches group name or leader login ID/name"),
        ("status" = Option<String>, Query, description = "`active`, `disabled`, `deleted` or `all`. Absent: every group that is not removed. Removed groups are listed only for those who see every group"),
        ("cursor" = Option<String>, Query, description = "Pagination cursor")
    ),
    responses(
        (status = 200, description = "Group list", body = GroupListResponse),
        (status = 400, description = "Invalid filter or cursor", body = ErrorBody),
        (status = 401, description = "Console login required", body = ErrorBody)
    )
)]
pub async fn admin_groups_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<GroupListQuery>,
) -> Result<Json<GroupListResponse>, ApiError> {
    let view = match query
        .view
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None | Some("all") => {
            if can_view_all_groups(&admin) {
                "all"
            } else {
                "member"
            }
        }
        Some("led") => "led",
        Some("member") => "member",
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "view must be all, led, or member",
            ))
        }
    };
    let leader_filter = match query
        .leader
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None | Some("all") => "all",
        Some("assigned") => "assigned",
        Some("unassigned") => "unassigned",
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "leader must be all, assigned, or unassigned",
            ))
        }
    };
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    let status_filter = match query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => "present",
        Some("all") => "all",
        Some("active") => "active",
        Some("disabled") => "disabled",
        Some("deleted") => "deleted",
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "status must be active, disabled, deleted, or all",
            ))
        }
    };
    let see_deleted = can_view_all_groups(&admin);

    let where_clause = r#"(g.deleted_at IS NULL OR (?5 AND ?6 IN ('all', 'deleted')))
        AND (?6 IN ('present', 'all')
             OR (?6 = 'active' AND g.deleted_at IS NULL AND g.disabled_at IS NULL)
             OR (?6 = 'disabled' AND g.deleted_at IS NULL AND g.disabled_at IS NOT NULL)
             OR (?6 = 'deleted' AND g.deleted_at IS NOT NULL))
        AND (?1 = 'all' OR g.disabled_at IS NULL)
        AND (?1 = 'all'
             OR (?1 = 'led' AND g.leader_id = ?2)
             OR (?1 = 'member' AND (g.leader_id = ?2
                 OR EXISTS(SELECT 1 FROM group_members gm WHERE gm.group_id = g.id AND gm.user_id = ?2))))
        AND (?3 = 'all'
             OR (?3 = 'assigned' AND g.leader_id IS NOT NULL)
             OR (?3 = 'unassigned' AND g.leader_id IS NULL))
        AND (?4 IS NULL
             OR LOWER(g.name) LIKE ?4
             OR LOWER(COALESCE(l.login_id, '')) LIKE ?4
             OR LOWER(COALESCE(l.name, '')) LIKE ?4)"#;

    let mut rows = sqlx::query_as::<_, GroupRow>(&format!(
        r#"SELECT g.id, g.name, g.description, g.leader_id,
                  CASE WHEN l.status = 'DELETED' THEN NULL ELSE l.login_id END AS leader_login_id,
                  CASE WHEN l.status = 'DELETED' THEN NULL ELSE COALESCE(l.name, '') END AS leader_name,
                  (SELECT COUNT(*) FROM group_members gm
                   JOIN users u ON u.id = gm.user_id
                   WHERE gm.group_id = g.id AND u.status <> 'DELETED') AS member_count,
                  (SELECT COUNT(*) FROM skill_group_scopes sgs
                   JOIN skills s ON s.id = sgs.skill_id
                   WHERE sgs.group_id = g.id AND s.deleted_at IS NULL) AS skill_count,
                  g.version,
                  EXISTS(
                      SELECT 1 FROM group_requests gr
                      WHERE gr.group_id = g.id AND gr.kind = 'DELETE' AND gr.status = 'PENDING'
                  ) AS has_pending_deletion_request,
                  g.created_at, g.updated_at, g.disabled_at, g.deleted_at
           FROM groups g
           LEFT JOIN users l ON l.id = g.leader_id
           WHERE {where_clause}
             AND (?7 IS NULL OR g.created_at < ?7 OR (g.created_at = ?7 AND g.id < ?8))
           ORDER BY g.created_at DESC, g.id DESC
           LIMIT ?9"#
    ))
    .bind(view)
    .bind(&admin.user_id)
    .bind(leader_filter)
    .bind(&q_like)
    .bind(see_deleted)
    .bind(status_filter)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list groups"))?;

    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*)
           FROM groups g
           LEFT JOIN users l ON l.id = g.leader_id
           WHERE {where_clause}"#
    ))
    .bind(view)
    .bind(&admin.user_id)
    .bind(leader_filter)
    .bind(&q_like)
    .bind(see_deleted)
    .bind(status_filter)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count groups"))?;

    let next_cursor = if rows.len() > PAGE_SIZE {
        rows.truncate(PAGE_SIZE);
        rows.last().map(|r| encode_cursor(&r.created_at, &r.id))
    } else {
        None
    };

    let items = rows.into_iter().map(|r| r.into_dto(&admin)).collect();
    Ok(Json(GroupListResponse {
        items,
        next_cursor,
        total: total.max(0) as u64,
    }))
}

/// Creates a group directly (`SYSTEM_ADMIN` or `USER_ADMIN`). Initial leader is optional.
#[utoipa::path(
    post,
    path = "/admin/api/groups",
    tag = "admin-groups",
    request_body = GroupCreateRequest,
    responses(
        (status = 201, description = "Group created", body = GroupDetailResponse),
        (status = 400, description = "Validation error or invalid leader", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody),
        (status = 409, description = "Duplicate group name (`group_name_taken`)", body = ErrorBody)
    )
)]
pub async fn admin_groups_create(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<GroupCreateRequest>,
) -> Result<(StatusCode, Json<GroupDetailResponse>), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let name = validate_group_name(&req.name)?;
    let description = validate_group_description(req.description.as_deref())?;
    let leader_id = req
        .leader_user_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let group_id = generate_prefixed_id("grp");

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group create tx"))?;

    let dup: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM groups WHERE LOWER(name) = LOWER(?) AND deleted_at IS NULL")
            .bind(&name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check duplicate group name"))?;
    if dup.is_some() {
        return Err(ApiError::conflict(
            "group_name_taken",
            "An active group with this name already exists",
        ));
    }

    if let Some(ref lid) = leader_id {
        require_active_user_tx(&mut tx, lid, "invalid_leader").await?;
    }

    sqlx::query(
        r#"INSERT INTO groups (id, name, description, leader_id, version, created_by, created_at, updated_at)
           VALUES (?, ?, ?, ?, 1, ?, ?, ?)"#,
    )
    .bind(&group_id)
    .bind(&name)
    .bind(&description)
    .bind(&leader_id)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            ApiError::conflict("group_name_taken", "An active group with this name already exists")
        } else {
            ApiError::internal("insert group")
        }
    })?;

    if let Some(ref lid) = leader_id {
        sqlx::query(
            r#"INSERT OR IGNORE INTO group_members (group_id, user_id, added_by, added_at)
               VALUES (?, ?, ?, ?)"#,
        )
        .bind(&group_id)
        .bind(lid)
        .bind(&admin.user_id)
        .bind(&now_iso)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("insert initial group leader membership"))?;
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.create",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({ "name": name, "leaderId": leader_id })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group create"))?;

    let detail = load_group_detail(&state.db, &admin, &group_id).await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Returns details of an active group (metadata, leader, members, deployed skills).
#[utoipa::path(
    get,
    path = "/admin/api/groups/{id}",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    responses(
        (status = 200, description = "Group detail", body = GroupDetailResponse),
        (status = 403, description = "Not authorized to view this group", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody)
    )
)]
pub async fn admin_group_detail(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    if !can_view_group_detail(&admin, &group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Not authorized to view this group",
        ));
    }
    let detail = load_group_detail(&state.db, &admin, &group_id).await?;
    Ok(Json(detail))
}

/// Updates a group's name and/or description (`SYSTEM_ADMIN`, `USER_ADMIN`, or current leader).
#[utoipa::path(
    patch,
    path = "/admin/api/groups/{id}",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = GroupUpdateRequest,
    responses(
        (status = 200, description = "Group updated", body = GroupDetailResponse),
        (status = 400, description = "Validation error", body = ErrorBody),
        (status = 403, description = "Forbidden", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Version conflict or duplicate name", body = ErrorBody)
    )
)]
pub async fn admin_group_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<GroupUpdateRequest>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    if !admin.is_group_admin() && !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only administrators or the group leader may edit this group",
        ));
    }
    if req.name.is_none() && req.description.is_none() {
        return Err(ApiError::bad_request(
            "validation_error",
            "Provide at least one field to update",
        ));
    }
    let new_name = req.name.as_deref().map(validate_group_name).transpose()?;
    let new_desc = req
        .description
        .as_deref()
        .map(|d| validate_group_description(Some(d)))
        .transpose()?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group update tx"))?;

    let current: Option<(String, Option<String>, i64)> = sqlx::query_as(
        "SELECT name, description, version FROM groups WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup group"))?;
    let Some((cur_name, cur_desc, cur_version)) = current else {
        return Err(ApiError::not_found());
    };
    if cur_version != req.version {
        return Err(DomainError::VersionConflict.into());
    }

    let name_changed = new_name.as_deref().is_some_and(|n| n != cur_name);
    let desc_changed = new_desc.as_ref().is_some_and(|opt| opt != &cur_desc);
    let final_name = new_name.unwrap_or(cur_name);
    let final_desc = match new_desc {
        Some(opt) => opt,
        None => cur_desc,
    };

    let dup: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM groups WHERE LOWER(name) = LOWER(?) AND id <> ? AND deleted_at IS NULL",
    )
    .bind(&final_name)
    .bind(&group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check duplicate group name"))?;
    if dup.is_some() {
        return Err(ApiError::conflict(
            "group_name_taken",
            "An active group with this name already exists",
        ));
    }

    sqlx::query(
        "UPDATE groups SET name = ?, description = ?, updated_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(&final_name)
    .bind(&final_desc)
    .bind(&now_iso)
    .bind(&group_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update group"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.update",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({
            "name": final_name,
            "nameChanged": name_changed,
            "descriptionChanged": desc_changed
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group update"))?;

    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}

/// Soft-deletes a group directly (`SYSTEM_ADMIN` or `USER_ADMIN`, recent re-authentication,
/// mandatory reason).
#[utoipa::path(
    delete,
    path = "/admin/api/groups/{id}",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = GroupDeleteRequest,
    responses(
        (status = 204, description = "Group deleted"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires admin role and recent reauth", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_group_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<GroupDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group delete tx"))?;
    delete_group_tx(
        &mut tx,
        now_unix,
        &admin.user_id,
        &group_id,
        Some(req.version),
        &reason,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group delete"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Assigns the initial leader (admin only) or transfers leadership to another `ACTIVE` user
/// (admin or current leader). Automatically enrolls the new leader as a group member.
#[utoipa::path(
    put,
    path = "/admin/api/groups/{id}/leader",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = GroupLeaderUpdateRequest,
    responses(
        (status = 200, description = "Leader updated", body = GroupDetailResponse),
        (status = 400, description = "Target user is not ACTIVE (`invalid_leader`)", body = ErrorBody),
        (status = 403, description = "Forbidden", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_group_leader_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<GroupLeaderUpdateRequest>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    if !admin.is_group_admin() && !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Not authorized to change this group's leader",
        ));
    }
    let target_user_id = req.user_id.trim();
    if target_user_id.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_leader",
            "Leader user ID is required",
        ));
    }

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group leader update tx"))?;

    let current: Option<(Option<String>, i64, bool)> = sqlx::query_as(
        "SELECT leader_id, version, disabled_at IS NOT NULL FROM groups \
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup group leader"))?;
    let Some((current_leader_id, current_version, disabled)) = current else {
        return Err(ApiError::not_found());
    };

    // Initial leader assignment is admin-only; subsequent transfer is allowed for admin or current leader.
    let allowed = match current_leader_id.as_deref() {
        None => admin.is_group_admin(),
        Some(lid) => admin.is_group_admin() || (!disabled && lid == admin.user_id),
    };
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Not authorized to change this group's leader",
        ));
    }
    if current_version != req.version {
        return Err(DomainError::VersionConflict.into());
    }

    let (target_login_id, _) =
        require_active_user_tx(&mut tx, target_user_id, "invalid_leader").await?;

    sqlx::query(
        "UPDATE groups SET leader_id = ?, updated_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(target_user_id)
    .bind(&now_iso)
    .bind(&group_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update group leader"))?;

    sqlx::query(
        r#"INSERT OR IGNORE INTO group_members (group_id, user_id, added_by, added_at)
           VALUES (?, ?, ?, ?)"#,
    )
    .bind(&group_id)
    .bind(target_user_id)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("auto-enroll group leader"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.leader_update",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({
            "previousLeaderId": current_leader_id,
            "leaderId": target_user_id,
            "leaderLoginId": target_login_id
        })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group leader update"))?;

    // Refresh caller's view (note: if the leader transferred away, they are still a member so detail succeeds).
    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupCandidateQuery {
    pub q: Option<String>,
    pub exclude_members: Option<bool>,
}

/// Searches `ACTIVE` users (`id`, `loginId`, `name` only — no contact/history PII) that can be
/// added as group members or designated as leader.
#[utoipa::path(
    get,
    path = "/admin/api/groups/{id}/member-candidates",
    tag = "admin-groups",
    params(
        ("id" = String, Path, description = "Group ID"),
        ("q" = Option<String>, Query, description = "Login ID or name substring"),
        ("excludeMembers" = Option<bool>, Query, description = "When true, excludes current members of this group")
    ),
    responses(
        (status = 200, description = "Candidate active users", body = GroupCandidateListResponse),
        (status = 403, description = "Requires admin role or leadership of this group", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody)
    )
)]
pub async fn admin_group_member_candidates(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    Query(query): Query<GroupCandidateQuery>,
) -> Result<Json<GroupCandidateListResponse>, ApiError> {
    if !admin.is_group_admin() && !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only administrators or the group leader may search candidates for this group",
        ));
    }
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM groups WHERE id = ? AND deleted_at IS NULL")
            .bind(&group_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("check group exists"))?;
    if exists.is_none() {
        return Err(ApiError::not_found());
    }

    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));
    let exclude = query.exclude_members.unwrap_or(false);

    let rows = sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT u.id, u.login_id, COALESCE(u.name, '')
           FROM users u
           WHERE u.status = 'ACTIVE'
             AND (?1 = 0 OR NOT EXISTS(
                 SELECT 1 FROM group_members gm
                 WHERE gm.group_id = ?2 AND gm.user_id = u.id
             ))
             AND (?3 IS NULL
                  OR LOWER(u.login_id) LIKE ?3
                  OR LOWER(COALESCE(u.name, '')) LIKE ?3)
           ORDER BY LOWER(COALESCE(u.name, u.login_id)) ASC, u.id ASC
           LIMIT 20"#,
    )
    .bind(i64::from(exclude))
    .bind(&group_id)
    .bind(&q_like)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("search group member candidates"))?;

    let items = rows
        .into_iter()
        .map(|(id, login_id, name)| GroupCandidateDto { id, login_id, name })
        .collect();
    Ok(Json(GroupCandidateListResponse { items }))
}

/// Adds an `ACTIVE` user to a group (`SYSTEM_ADMIN`, `USER_ADMIN`, or current group leader).
#[utoipa::path(
    post,
    path = "/admin/api/groups/{id}/members",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = GroupMemberAddRequest,
    responses(
        (status = 200, description = "Member added", body = GroupDetailResponse),
        (status = 400, description = "User is not ACTIVE (`invalid_member`)", body = ErrorBody),
        (status = 403, description = "Forbidden", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Already a member (`already_group_member`)", body = ErrorBody)
    )
)]
pub async fn admin_group_member_add(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<GroupMemberAddRequest>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    if !admin.is_group_admin() && !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only administrators or the group leader may add members",
        ));
    }
    let user_id = req.user_id.trim();
    if user_id.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_member",
            "User ID is required",
        ));
    }

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin add group member tx"))?;

    let group_exists: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM groups WHERE id = ? AND deleted_at IS NULL")
            .bind(&group_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check group exists"))?;
    if group_exists.is_none() {
        return Err(ApiError::not_found());
    }

    let (member_login_id, _) = require_active_user_tx(&mut tx, user_id, "invalid_member").await?;

    let existing: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?")
            .bind(&group_id)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check existing group member"))?;
    if existing.is_some() {
        return Err(ApiError::conflict(
            "already_group_member",
            "User is already a member of this group",
        ));
    }

    sqlx::query(
        "INSERT INTO group_members (group_id, user_id, added_by, added_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&group_id)
    .bind(user_id)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert group member"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.member_add",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({ "userId": user_id, "loginId": member_login_id })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit add group member"))?;

    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}

/// Removes a non-leader member from a group (`SYSTEM_ADMIN`, `USER_ADMIN`, or current group leader).
#[utoipa::path(
    delete,
    path = "/admin/api/groups/{id}/members/{user_id}",
    tag = "admin-groups",
    params(
        ("id" = String, Path, description = "Group ID"),
        ("user_id" = String, Path, description = "User ID to remove")
    ),
    responses(
        (status = 200, description = "Member removed", body = GroupDetailResponse),
        (status = 403, description = "Forbidden", body = ErrorBody),
        (status = 404, description = "Group or membership not found", body = ErrorBody),
        (status = 409, description = "Current leader cannot be removed (`leader_cannot_be_removed`)", body = ErrorBody)
    )
)]
pub async fn admin_group_member_remove(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((group_id, user_id)): Path<(String, String)>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    if !admin.is_group_admin() && !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only administrators or the group leader may remove members",
        ));
    }

    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin remove group member tx"))?;

    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT leader_id FROM groups WHERE id = ? AND deleted_at IS NULL")
            .bind(&group_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup group leader"))?;
    let Some((leader_id,)) = row else {
        return Err(ApiError::not_found());
    };
    if leader_id.as_deref() == Some(user_id.as_str()) {
        return Err(ApiError::conflict(
            "leader_cannot_be_removed",
            "Transfer group leadership before removing the leader from the group",
        ));
    }

    let res = sqlx::query("DELETE FROM group_members WHERE group_id = ? AND user_id = ?")
        .bind(&group_id)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("delete group member"))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.member_remove",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({ "userId": user_id })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit remove group member"))?;

    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}

#[derive(Debug, Deserialize)]
pub struct GroupRequestsQuery {
    /// `mine` (default for non-admins) or `all` (admins only).
    pub scope: Option<String>,
    pub status: Option<String>,
    pub kind: Option<String>,
    pub cursor: Option<String>,
}

/// Lists group creation/deletion requests. Non-admins only see their own requests.
#[utoipa::path(
    get,
    path = "/admin/api/groups/requests",
    tag = "admin-groups",
    params(
        ("scope" = Option<String>, Query, description = "`mine` or `all` (admin only)"),
        ("status" = Option<String>, Query, description = "`PENDING`, `APPROVED`, `REJECTED`, or `WITHDRAWN`"),
        ("kind" = Option<String>, Query, description = "`CREATE` or `DELETE`"),
        ("cursor" = Option<String>, Query, description = "Pagination cursor")
    ),
    responses(
        (status = 200, description = "Group requests", body = GroupRequestListResponse),
        (status = 400, description = "Invalid filter", body = ErrorBody),
        (status = 403, description = "Only administrators may request `scope=all`", body = ErrorBody)
    )
)]
pub async fn admin_group_requests_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<GroupRequestsQuery>,
) -> Result<Json<GroupRequestListResponse>, ApiError> {
    let scope = match query
        .scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => {
            if admin.is_group_admin() {
                "all"
            } else {
                "mine"
            }
        }
        Some("mine") => "mine",
        Some("all") => {
            if !admin.is_group_admin() {
                return Err(ApiError::forbidden(
                    "forbidden",
                    "Only administrators may list all group requests",
                ));
            }
            "all"
        }
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "scope must be mine or all",
            ))
        }
    };
    let status_filter = match query
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s @ ("PENDING" | "APPROVED" | "REJECTED" | "WITHDRAWN")) => Some(s),
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "Invalid request status",
            ))
        }
    };
    let kind_filter = match query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(k @ ("CREATE" | "DELETE")) => Some(k),
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "kind must be CREATE or DELETE",
            ))
        }
    };
    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    let where_clause = r#"(?1 = 'all' OR r.requester_id = ?2)
        AND (?3 IS NULL OR r.status = ?3)
        AND (?4 IS NULL OR r.kind = ?4)"#;

    let mut rows = sqlx::query_as::<_, GroupRequestRow>(&format!(
        r#"{GROUP_REQUEST_SELECT}
           WHERE {where_clause}
             AND (?5 IS NULL OR r.created_at < ?5 OR (r.created_at = ?5 AND r.id < ?6))
           ORDER BY r.created_at DESC, r.id DESC
           LIMIT ?7"#
    ))
    .bind(scope)
    .bind(&admin.user_id)
    .bind(status_filter)
    .bind(kind_filter)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .bind(PAGE_SIZE as i64 + 1)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list group requests"))?;

    let (total,): (i64,) = sqlx::query_as(&format!(
        "SELECT COUNT(*) FROM group_requests r WHERE {where_clause}"
    ))
    .bind(scope)
    .bind(&admin.user_id)
    .bind(status_filter)
    .bind(kind_filter)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count group requests"))?;

    let next_cursor = if rows.len() > PAGE_SIZE {
        rows.truncate(PAGE_SIZE);
        rows.last().map(|r| encode_cursor(&r.created_at, &r.id))
    } else {
        None
    };

    let items = rows.into_iter().map(GroupRequestRow::into_dto).collect();
    Ok(Json(GroupRequestListResponse {
        items,
        next_cursor,
        total: total.max(0) as u64,
    }))
}

/// Submits a request to create a new group (available to any signed-in `ACTIVE` console user).
#[utoipa::path(
    post,
    path = "/admin/api/groups/requests",
    tag = "admin-groups",
    request_body = GroupCreateRequestBody,
    responses(
        (status = 201, description = "Group creation request submitted", body = GroupRequestDto),
        (status = 400, description = "Validation error", body = ErrorBody),
        (status = 409, description = "Duplicate active group name or pending request", body = ErrorBody)
    )
)]
pub async fn admin_group_create_request(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<GroupCreateRequestBody>,
) -> Result<(StatusCode, Json<GroupRequestDto>), ApiError> {
    let name = validate_group_name(&req.name)?;
    let description = validate_group_description(req.description.as_deref())?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let req_id = generate_prefixed_id("greq");

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group create request tx"))?;

    let existing_group: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM groups WHERE LOWER(name) = LOWER(?) AND deleted_at IS NULL")
            .bind(&name)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check active group name"))?;
    if existing_group.is_some() {
        return Err(ApiError::conflict(
            "group_name_taken",
            "An active group with this name already exists",
        ));
    }

    let existing_req: Option<(i64,)> = sqlx::query_as(
        r#"SELECT 1 FROM group_requests
           WHERE kind = 'CREATE' AND status = 'PENDING' AND LOWER(requested_name) = LOWER(?)"#,
    )
    .bind(&name)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending create request"))?;
    if existing_req.is_some() {
        return Err(ApiError::conflict(
            "group_request_exists",
            "A pending creation request with this group name already exists",
        ));
    }

    sqlx::query(
        r#"INSERT INTO group_requests
           (id, kind, requested_name, requested_description, request_leader, reason,
            requester_id, status, created_at, version)
           VALUES (?, 'CREATE', ?, ?, ?, ?, ?, 'PENDING', ?, 1)"#,
    )
    .bind(&req_id)
    .bind(&name)
    .bind(&description)
    .bind(i64::from(req.request_leader))
    .bind(&reason)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            ApiError::conflict(
                "group_request_exists",
                "A pending creation request with this group name already exists",
            )
        } else {
            ApiError::internal("insert group create request")
        }
    })?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.create_request",
        "group_request",
        Some(&req_id),
        None,
        "SUCCESS",
        Some(&json!({ "name": name, "requestLeader": req.request_leader, "reason": reason })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group create request"))?;

    let dto = load_group_request_dto(&state.db, &req_id)
        .await?
        .ok_or_else(|| ApiError::internal("load created group request"))?;
    Ok((StatusCode::CREATED, Json(dto)))
}

/// Submits a request to delete an active group (only the group's current leader).
#[utoipa::path(
    post,
    path = "/admin/api/groups/{id}/deletion-requests",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = GroupDeleteRequestBody,
    responses(
        (status = 201, description = "Group deletion request submitted", body = GroupRequestDto),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Only the group's leader may request deletion", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Pending deletion request already exists (`group_request_exists`)", body = ErrorBody)
    )
)]
pub async fn admin_group_delete_request(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<GroupDeleteRequestBody>,
) -> Result<(StatusCode, Json<GroupRequestDto>), ApiError> {
    if !admin.leads_group(&group_id) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only the group's current leader may submit a deletion request",
        ));
    }
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let req_id = generate_prefixed_id("greq");

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group delete request tx"))?;

    let group: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT name, leader_id FROM groups WHERE id = ? AND deleted_at IS NULL")
            .bind(&group_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup group"))?;
    let Some((group_name, leader_id)) = group else {
        return Err(ApiError::not_found());
    };
    if leader_id.as_deref() != Some(admin.user_id.as_str()) {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only the group's current leader may submit a deletion request",
        ));
    }

    let dup: Option<(i64,)> = sqlx::query_as(
        "SELECT 1 FROM group_requests WHERE group_id = ? AND kind = 'DELETE' AND status = 'PENDING'",
    )
    .bind(&group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending delete request"))?;
    if dup.is_some() {
        return Err(ApiError::conflict(
            "group_request_exists",
            "A pending deletion request already exists for this group",
        ));
    }

    sqlx::query(
        r#"INSERT INTO group_requests
           (id, kind, group_id, requested_name, request_leader, reason,
            requester_id, status, created_at, version)
           VALUES (?, 'DELETE', ?, ?, 0, ?, ?, 'PENDING', ?, 1)"#,
    )
    .bind(&req_id)
    .bind(&group_id)
    .bind(&group_name)
    .bind(&reason)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            ApiError::conflict(
                "group_request_exists",
                "A pending deletion request already exists for this group",
            )
        } else {
            ApiError::internal("insert group delete request")
        }
    })?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.delete_request",
        "group",
        Some(&group_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": req_id, "name": group_name, "reason": reason })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group delete request"))?;

    let dto = load_group_request_dto(&state.db, &req_id)
        .await?
        .ok_or_else(|| ApiError::internal("load created group delete request"))?;
    Ok((StatusCode::CREATED, Json(dto)))
}

/// Withdraws a pending group request (requester, or current leader for a deletion request).
#[utoipa::path(
    delete,
    path = "/admin/api/groups/requests/{request_id}",
    tag = "admin-groups",
    params(("request_id" = String, Path, description = "Group request ID")),
    responses(
        (status = 204, description = "Request withdrawn"),
        (status = 403, description = "Not authorized to withdraw this request", body = ErrorBody),
        (status = 404, description = "Request not found", body = ErrorBody),
        (status = 409, description = "Request is no longer pending (`request_closed`)", body = ErrorBody)
    )
)]
pub async fn admin_group_request_withdraw(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group request withdraw tx"))?;

    let row: Option<(String, Option<String>, String, String)> = sqlx::query_as(
        "SELECT kind, group_id, requester_id, status FROM group_requests WHERE id = ?",
    )
    .bind(&request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup group request"))?;
    let Some((kind, group_id, requester_id, status)) = row else {
        return Err(ApiError::not_found());
    };

    let is_owner = requester_id == admin.user_id
        || (kind == "DELETE"
            && group_id
                .as_deref()
                .is_some_and(|gid| admin.leads_group(gid)));
    if !is_owner {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only the requester may withdraw this group request",
        ));
    }
    if status != "PENDING" {
        return Err(ApiError::conflict(
            "request_closed",
            "This group request has already been decided or withdrawn",
        ));
    }

    sqlx::query(
        "UPDATE group_requests SET status = 'WITHDRAWN', closed_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(&now_iso)
    .bind(&request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("withdraw group request"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.request_withdraw",
        "group_request",
        Some(&request_id),
        None,
        "SUCCESS",
        Some(&json!({ "kind": kind, "groupId": group_id })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group request withdraw"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Approves a pending group creation or deletion request (`SYSTEM_ADMIN` or `USER_ADMIN`).
/// Deletion requests require recent password re-authentication.
#[utoipa::path(
    post,
    path = "/admin/api/groups/requests/{request_id}/approve",
    tag = "admin-groups",
    params(("request_id" = String, Path, description = "Group request ID")),
    request_body = GroupRequestApproveRequest,
    responses(
        (status = 200, description = "Group request approved", body = GroupRequestDto),
        (status = 400, description = "Invalid leader or validation error", body = ErrorBody),
        (status = 403, description = "Requires admin role (and recent reauth for DELETE)", body = ErrorBody),
        (status = 404, description = "Request not found", body = ErrorBody),
        (status = 409, description = "Version conflict, closed request, or duplicate group name", body = ErrorBody)
    )
)]
pub async fn admin_group_request_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<GroupRequestApproveRequest>,
) -> Result<Json<GroupRequestDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group request approve tx"))?;

    #[allow(clippy::type_complexity)]
    let row: Option<(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        i64,
    )> = sqlx::query_as(
        r#"SELECT kind, group_id, requested_name, requested_description, requester_id, status, version
           FROM group_requests WHERE id = ?"#,
    )
    .bind(&request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup group request"))?;

    let Some((kind, group_id, requested_name, requested_desc, requester_id, status, cur_version)) =
        row
    else {
        return Err(ApiError::not_found());
    };
    if status != "PENDING" {
        return Err(ApiError::conflict(
            "request_closed",
            "This group request has already been decided or withdrawn",
        ));
    }
    if cur_version != req.version {
        return Err(DomainError::VersionConflict.into());
    }

    let decision_reason = req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    if kind == "CREATE" {
        let name = requested_name.unwrap_or_default();
        let dup: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM groups WHERE LOWER(name) = LOWER(?) AND deleted_at IS NULL",
        )
        .bind(&name)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("check active group name"))?;
        if dup.is_some() {
            return Err(ApiError::conflict(
                "group_name_taken",
                "An active group with this name already exists",
            ));
        }

        let leader_id = req
            .leader_user_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(ref lid) = leader_id {
            require_active_user_tx(&mut tx, lid, "invalid_leader").await?;
        }

        let new_group_id = generate_prefixed_id("grp");
        sqlx::query(
            r#"INSERT INTO groups (id, name, description, leader_id, version, created_by, created_at, updated_at)
               VALUES (?, ?, ?, ?, 1, ?, ?, ?)"#,
        )
        .bind(&new_group_id)
        .bind(&name)
        .bind(&requested_desc)
        .bind(&leader_id)
        .bind(&admin.user_id)
        .bind(&now_iso)
        .bind(&now_iso)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("insert approved group"))?;

        if let Some(ref lid) = leader_id {
            sqlx::query(
                "INSERT OR IGNORE INTO group_members (group_id, user_id, added_by, added_at) VALUES (?, ?, ?, ?)",
            )
            .bind(&new_group_id)
            .bind(lid)
            .bind(&admin.user_id)
            .bind(&now_iso)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("enroll leader in approved group"))?;
        }

        sqlx::query(
            r#"UPDATE group_requests
               SET status = 'APPROVED', group_id = ?, decided_by = ?, decision_reason = ?,
                   decided_at = ?, closed_at = ?, version = version + 1
               WHERE id = ?"#,
        )
        .bind(&new_group_id)
        .bind(&admin.user_id)
        .bind(&decision_reason)
        .bind(&now_iso)
        .bind(&now_iso)
        .bind(&request_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("approve group create request"))?;

        let _ = notify_tx(
            &mut tx,
            now_unix,
            &requester_id,
            "group.create_approved",
            "그룹 생성 요청 승인",
            &format!("'{name}' 그룹 생성 요청이 승인되었습니다."),
            Some(&group_ref(Some(&new_group_id), Some(&request_id))),
        )
        .await?;

        record_audit_tx(
            &mut tx,
            now_unix,
            Some(&admin.user_id),
            "group.create_request_approve",
            "group",
            Some(&new_group_id),
            None,
            "SUCCESS",
            Some(&json!({
                "requestId": request_id,
                "name": name,
                "leaderId": leader_id,
                "reason": decision_reason
            })),
        )
        .await?;
    } else {
        // DELETE request requires recent reauth.
        admin.require_recent_reauth(now_unix)?;
        let gid = group_id.ok_or_else(ApiError::not_found)?;
        let delete_reason = decision_reason
            .clone()
            .unwrap_or_else(|| "Approved group deletion request".to_owned());
        delete_group_tx(
            &mut tx,
            now_unix,
            &admin.user_id,
            &gid,
            None,
            &delete_reason,
        )
        .await?;
        record_audit_tx(
            &mut tx,
            now_unix,
            Some(&admin.user_id),
            "group.delete_request_approve",
            "group",
            Some(&gid),
            None,
            "SUCCESS",
            Some(&json!({ "requestId": request_id, "reason": delete_reason })),
        )
        .await?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group request approve"))?;

    let dto = load_group_request_dto(&state.db, &request_id)
        .await?
        .ok_or_else(|| ApiError::internal("load approved group request"))?;
    Ok(Json(dto))
}

/// Rejects a pending group creation or deletion request with a mandatory reason
/// (`SYSTEM_ADMIN` or `USER_ADMIN`).
#[utoipa::path(
    post,
    path = "/admin/api/groups/requests/{request_id}/reject",
    tag = "admin-groups",
    params(("request_id" = String, Path, description = "Group request ID")),
    request_body = GroupRequestRejectRequest,
    responses(
        (status = 200, description = "Group request rejected", body = GroupRequestDto),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody),
        (status = 404, description = "Request not found", body = ErrorBody),
        (status = 409, description = "Version conflict or closed request", body = ErrorBody)
    )
)]
pub async fn admin_group_request_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(request_id): Path<String>,
    ApiJson(req): ApiJson<GroupRequestRejectRequest>,
) -> Result<Json<GroupRequestDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::UserAdmin])?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group request reject tx"))?;

    #[allow(clippy::type_complexity)]
    let row: Option<(String, Option<String>, Option<String>, String, String, i64)> =
        sqlx::query_as(
            r#"SELECT kind, group_id, requested_name, requester_id, status, version
               FROM group_requests WHERE id = ?"#,
        )
        .bind(&request_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup group request"))?;
    let Some((kind, group_id, requested_name, requester_id, status, cur_version)) = row else {
        return Err(ApiError::not_found());
    };
    if status != "PENDING" {
        return Err(ApiError::conflict(
            "request_closed",
            "This group request has already been decided or withdrawn",
        ));
    }
    if cur_version != req.version {
        return Err(DomainError::VersionConflict.into());
    }

    sqlx::query(
        r#"UPDATE group_requests
           SET status = 'REJECTED', decided_by = ?, decision_reason = ?,
               decided_at = ?, closed_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&admin.user_id)
    .bind(&reason)
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(&request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("reject group request"))?;

    let name = requested_name.unwrap_or_default();
    let (ntf_kind, title, body) = if kind == "CREATE" {
        (
            "group.create_rejected",
            "그룹 생성 요청 반려",
            format!("'{name}' 그룹 생성 요청이 반려되었습니다. 사유: {reason}"),
        )
    } else {
        (
            "group.delete_rejected",
            "그룹 삭제 요청 반려",
            format!("'{name}' 그룹 삭제 요청이 반려되었습니다. 사유: {reason}"),
        )
    };
    let _ = notify_tx(
        &mut tx,
        now_unix,
        &requester_id,
        ntf_kind,
        title,
        &body,
        Some(&group_ref(group_id.as_deref(), Some(&request_id))),
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "group.request_reject",
        "group_request",
        Some(&request_id),
        None,
        "SUCCESS",
        Some(&json!({ "kind": kind, "groupId": group_id, "name": name, "reason": reason })),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group request reject"))?;

    let dto = load_group_request_dto(&state.db, &request_id)
        .await?
        .ok_or_else(|| ApiError::internal("load rejected group request"))?;
    Ok(Json(dto))
}

/// Stops a group or lets it work again. A disabled group keeps its members and leader, but its
/// skill deployment reaches nobody, its leader decides nothing for it, and it cannot be picked at
/// signup or for a new deployment.
async fn set_group_disabled(
    state: &AppState,
    admin: &AdminAuth,
    group_id: &str,
    req: AdminEntityStateRequest,
    disable: bool,
) -> Result<(), ApiError> {
    if !admin.is_group_admin() {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only administrators may disable or enable a group",
        ));
    }
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin group state tx"))?;
    // Writing first takes the write lock.
    sqlx::query("UPDATE groups SET version = version WHERE id = ?")
        .bind(group_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock group"))?;
    let current: Option<(i64, bool)> = sqlx::query_as(
        "SELECT version, disabled_at IS NOT NULL FROM groups WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(group_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("read group state"))?;
    let Some((version, disabled)) = current else {
        return Err(ApiError::not_found());
    };
    if version != req.version {
        return Err(DomainError::VersionConflict.into());
    }
    if disabled == disable {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "The group is not in a state that allows this",
        ));
    }
    sqlx::query(
        "UPDATE groups SET disabled_at = ?, updated_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(disable.then_some(now_iso.as_str()))
    .bind(&now_iso)
    .bind(group_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update group state"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        if disable {
            "group.disable"
        } else {
            "group.enable"
        },
        "group",
        Some(group_id),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit group state"))?;
    Ok(())
}

#[utoipa::path(
    post,
    path = "/admin/api/groups/{id}/disable",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = AdminEntityStateRequest,
    responses(
        (status = 200, description = "Group disabled", body = GroupDetailResponse),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Version conflict or already disabled", body = ErrorBody)
    )
)]
pub async fn admin_group_disable(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<AdminEntityStateRequest>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    set_group_disabled(&state, &admin, &group_id, req, true).await?;
    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}

#[utoipa::path(
    post,
    path = "/admin/api/groups/{id}/enable",
    tag = "admin-groups",
    params(("id" = String, Path, description = "Group ID")),
    request_body = AdminEntityStateRequest,
    responses(
        (status = 200, description = "Group enabled", body = GroupDetailResponse),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or UserAdmin", body = ErrorBody),
        (status = 404, description = "Group not found", body = ErrorBody),
        (status = 409, description = "Version conflict or not disabled", body = ErrorBody)
    )
)]
pub async fn admin_group_enable(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(group_id): Path<String>,
    ApiJson(req): ApiJson<AdminEntityStateRequest>,
) -> Result<Json<GroupDetailResponse>, ApiError> {
    set_group_disabled(&state, &admin, &group_id, req, false).await?;
    Ok(Json(load_group_detail(&state.db, &admin, &group_id).await?))
}
