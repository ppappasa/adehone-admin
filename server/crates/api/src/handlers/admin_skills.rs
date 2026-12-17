//! Admin console skill governance (`/admin/api/skills*`).
//!
//! Every handler requires `SystemAdmin` or `SkillAdmin`. Mutations claim the row's optimistic lock
//! with their first statement, then validate and audit inside the same transaction.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};
use synapse_lab_crypto::{decrypt_content, skill_aad, WrappedKey};
use synapse_lab_domain::{
    format_unix_utc, validate_mandatory_reason, AdminRole, DelegateKind, UserStatus,
};
use synapse_lab_skill_package::limits::SKILLS_PREFIX;
use synapse_lab_skill_package::tar_ustar::parse_gzip_ustar;
use synapse_lab_skill_package::{classify_bytes, sha256_hex, BundleManifest, FileClassification};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::groups::{load_skill_allowed_groups, load_version_group_reviews};
use crate::handlers::notifications::{notify_tx, skill_ref, version_label_tx};
use crate::pagination::{decode_cursor, encode_cursor, PAGE_SIZE};
use crate::skill_review::{
    delete_skill_tx, is_skill_disabled, record_group_review_tx, record_review_tx, skill_disabled,
    ReviewAction, ReviewEntry,
};
use crate::state::AppState;

fn require_skill_admin(admin: &AdminAuth) -> Result<(), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin, AdminRole::SkillAdmin])
}

fn version_conflict() -> ApiError {
    ApiError::conflict(
        "version_conflict",
        "Resource was modified concurrently; reload and retry",
    )
}

#[derive(sqlx::FromRow)]
struct SkillRow {
    id: String,
    name: String,
    owner_id: String,
    owner_login_id: String,
    owner_name: String,
    owner_status: String,
    visibility: String,
    version: i64,
    created_at: String,
    deleted_at: Option<String>,
    skill_status: String,
    contribution_policy: String,
    version_count: i64,
    pending_version_count: i64,
    approved_version_count: i64,
    blocked_version_count: i64,
    pending_deletion_request_id: Option<String>,
}

impl From<SkillRow> for AdminSkillSummaryDto {
    fn from(row: SkillRow) -> Self {
        Self {
            id: row.id,
            name: row.name,
            owner_id: row.owner_id,
            owner_login_id: row.owner_login_id,
            owner_name: row.owner_name,
            owner_status: UserStatus::from_db_str(&row.owner_status)
                .unwrap_or(UserStatus::Deleted)
                .into(),
            status: if row.deleted_at.is_some() {
                ApiSkillStatus::Deleted
            } else if row.skill_status == "DISABLED" {
                ApiSkillStatus::Disabled
            } else {
                ApiSkillStatus::Active
            },
            visibility: row.visibility,
            allowed_groups: Vec::new(),
            version: row.version,
            version_count: row.version_count,
            pending_version_count: row.pending_version_count,
            approved_version_count: row.approved_version_count,
            blocked_version_count: row.blocked_version_count,
            contribution_policy: if row.contribution_policy == "open" {
                ApiContributionPolicy::Open
            } else {
                ApiContributionPolicy::OwnerOnly
            },
            // Filled in from the statistics of all skills by the caller.
            stats: crate::skill_catalog::empty_stats(),
            pending_deletion_request_id: row.pending_deletion_request_id,
            created_at: row.created_at,
            deleted_at: row.deleted_at,
        }
    }
}

const SKILL_SELECT: &str = r#"
SELECT s.id, s.name, s.owner_id, u.login_id AS owner_login_id,
       COALESCE(u.name, '') AS owner_name, u.status AS owner_status,
       s.visibility, s.version, s.created_at, s.deleted_at, s.status AS skill_status,
       s.contribution_policy,
       (SELECT COUNT(*) FROM skill_versions v WHERE v.skill_id = s.id) AS version_count,
       (SELECT COUNT(*) FROM skill_versions v
         WHERE v.skill_id = s.id AND v.status = 'PENDING') AS pending_version_count,
       (SELECT COUNT(*) FROM skill_versions v
         WHERE v.skill_id = s.id AND v.status IN ('ACTIVE', 'BLOCKED')) AS approved_version_count,
       (SELECT COUNT(*) FROM skill_versions v
         WHERE v.skill_id = s.id AND v.status = 'BLOCKED') AS blocked_version_count,
       (SELECT r.id FROM skill_deletion_requests r
         WHERE r.skill_id = s.id AND r.status = 'PENDING') AS pending_deletion_request_id
FROM skills s
JOIN users u ON u.id = s.owner_id
"#;

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: String,
    status: String,
    version: i64,
    block_reason: Option<String>,
    reject_reason: Option<String>,
    published_by_login_id: Option<String>,
    published_by: Option<String>,
    reject_source: Option<String>,
    scan_findings_json: Option<String>,
    version_number: Option<i64>,
    base_version_id: Option<String>,
    bundle_digest: String,
    archive_sha256: String,
    compressed_bytes: i64,
    manifest_json: String,
    release_notes: Option<String>,
    target_scope: String,
    created_at: String,
}

impl VersionRow {
    fn into_dto(
        self,
        owner_id: &str,
        group_reviews: Vec<SkillVersionGroupReviewDto>,
    ) -> Result<AdminSkillVersionDto, ApiError> {
        let manifest: BundleManifest = serde_json::from_str(&self.manifest_json)
            .map_err(|_| ApiError::internal("parse stored manifest"))?;
        let skills = manifest
            .skills
            .into_iter()
            .map(|skill| AdminBundledSkillDto {
                name: skill.name,
                description: skill.description,
                files: skill
                    .files
                    .into_iter()
                    .map(|file| AdminSkillFileDto {
                        path: file.path,
                        size: file.size,
                        executable: file.executable,
                        classification: file.classification.as_str().to_owned(),
                        sha256: file.sha256,
                    })
                    .collect(),
            })
            .collect();
        let system_rejected = self.reject_source.as_deref() == Some("system");
        let target_scope =
            ApiSkillScope::from_db_str(&self.target_scope).unwrap_or(ApiSkillScope::Org);
        Ok(AdminSkillVersionDto {
            id: self.id,
            status: ApiSkillVersionStatus::from_db_str(&self.status)
                .ok_or_else(|| ApiError::internal("unknown skill version status"))?,
            version: self.version,
            block_reason: self.block_reason,
            rejection_reason: self.reject_reason,
            reject_source: match self.reject_source.as_deref() {
                Some("system") => Some(ApiRejectSource::System),
                Some("admin") => Some(ApiRejectSource::Admin),
                _ => None,
            },
            // `reject_source` tells a system rejection from the warnings of `warn` rules (5.13).
            auto_rejection: self
                .scan_findings_json
                .as_deref()
                .filter(|_| system_rejected)
                .and_then(|json| serde_json::from_str(json).ok()),
            scan_warnings: self
                .scan_findings_json
                .as_deref()
                .filter(|_| !system_rejected)
                .and_then(|json| serde_json::from_str(json).ok()),
            published_by_login_id: self.published_by_login_id,
            is_contribution: self.published_by.as_deref().is_some_and(|p| p != owner_id),
            version_number: self.version_number.map(|n| n.max(0) as u32),
            base_version_id: self.base_version_id,
            bundle_digest: self.bundle_digest,
            archive_sha256: self.archive_sha256,
            compressed_bytes: self.compressed_bytes.max(0) as u64,
            description: manifest.description,
            skills,
            release_notes: self.release_notes,
            target_scope,
            group_reviews,
            created_at: self.created_at,
        })
    }
}

async fn load_skill_detail(
    state: &AppState,
    skill_id: &str,
    caller: Option<&AdminAuth>,
) -> Result<AdminSkillDetailResponse, ApiError> {
    let skill = sqlx::query_as::<_, SkillRow>(&format!("{SKILL_SELECT} WHERE s.id = ?"))
        .bind(skill_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("admin skill lookup"))?
        .ok_or_else(ApiError::not_found)?;

    let version_rows = sqlx::query_as::<_, VersionRow>(
        r#"SELECT v.id, v.status, v.version, v.block_reason, v.reject_reason,
                  CASE WHEN p.status = 'DELETED' THEN NULL ELSE p.login_id END
                    AS published_by_login_id,
                  v.published_by, v.reject_source, v.scan_findings_json, v.version_number,
                  v.base_version_id,
                  v.bundle_digest, v.archive_sha256, v.compressed_bytes, v.manifest_json,
                  v.release_notes, v.target_scope, v.created_at
           FROM skill_versions v
           LEFT JOIN users p ON p.id = v.published_by
           WHERE v.skill_id = ?
           ORDER BY v.created_at DESC, v.id DESC"#,
    )
    .bind(skill_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin skill versions"))?;

    let mut versions = Vec::with_capacity(version_rows.len());
    for row in version_rows {
        let group_reviews = if row.target_scope == "groups" {
            load_version_group_reviews(&state.db, &row.id, caller).await?
        } else {
            Vec::new()
        };
        versions.push(row.into_dto(&skill.owner_id, group_reviews)?);
    }

    let now_unix = state.clock.now_unix();

    let mut skill: AdminSkillSummaryDto = skill.into();
    skill.allowed_groups = if skill.visibility == "groups" {
        load_skill_allowed_groups(&state.db, &skill.id).await?
    } else {
        Vec::new()
    };
    skill.stats = crate::skill_catalog::load_stats(&state.db, now_unix)
        .await?
        .remove(&skill.id)
        .unwrap_or_else(crate::skill_catalog::empty_stats);

    Ok(AdminSkillDetailResponse { skill, versions })
}

/// Takes the write lock on a non-deleted skill, failing on a stale `version`.
/// Returns an error without side effects because the caller drops the transaction.
async fn claim_skill_tx(
    tx: &mut Transaction<'_, Sqlite>,
    skill_id: &str,
    version: i64,
) -> Result<(), ApiError> {
    let claimed = sqlx::query(
        "UPDATE skills SET version = version + 1 WHERE id = ? AND version = ? AND deleted_at IS NULL",
    )
    .bind(skill_id)
    .bind(version)
    .execute(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("claim skill"))?;
    if claimed.rows_affected() == 1 {
        return Ok(());
    }
    let exists =
        sqlx::query_as::<_, (i64,)>("SELECT 1 FROM skills WHERE id = ? AND deleted_at IS NULL")
            .bind(skill_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("diagnose skill claim"))?;
    Err(if exists.is_some() {
        version_conflict()
    } else {
        ApiError::not_found()
    })
}

async fn set_version_blocked(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
    version_id: &str,
    req: AdminStateTransitionRequest,
    block: bool,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    require_skill_admin(admin)?;
    // Blocking needs a reason; unblocking records one only when supplied.
    let reason = match req.reason.as_deref() {
        None if !block => None,
        other => Some(validate_mandatory_reason(other)?),
    };
    let (from, to, action, step) = if block {
        (
            "ACTIVE",
            "BLOCKED",
            "skill.version_block",
            ReviewAction::Blocked,
        )
    } else {
        (
            "BLOCKED",
            "ACTIVE",
            "skill.version_unblock",
            ReviewAction::Unblocked,
        )
    };
    let now_unix = state.clock.now_unix();

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin version status tx"))?;

    let claimed = sqlx::query(
        r#"UPDATE skill_versions SET version = version + 1
           WHERE id = ? AND skill_id = ? AND version = ?
             AND EXISTS (SELECT 1 FROM skills s WHERE s.id = ? AND s.deleted_at IS NULL)"#,
    )
    .bind(version_id)
    .bind(skill_id)
    .bind(req.version)
    .bind(skill_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("claim skill version"))?;

    let current = sqlx::query_as::<_, (String, Option<String>, String, String)>(
        r#"SELECT v.status, v.published_by, s.owner_id, s.name FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.id = ? AND v.skill_id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(version_id)
    .bind(skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup skill version status"))?;

    let Some((status, published_by, owner_id, skill_name)) = current else {
        return Err(ApiError::not_found());
    };
    if claimed.rows_affected() == 0 {
        return Err(version_conflict());
    }
    if status != from {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            format!("Skill version is not {from}"),
        ));
    }

    sqlx::query("UPDATE skill_versions SET status = ?, block_reason = ? WHERE id = ?")
        .bind(to)
        .bind(if block { reason.as_deref() } else { None })
        .bind(version_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update skill version status"))?;
    // The skill's history grew, so a history deletion decided on the older state must not apply.
    bump_skill_tx(&mut tx, skill_id).await?;
    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: Some(version_id),
            action: step,
            scope: None,
            reason: reason.as_deref(),
            actor_id: Some(&admin.user_id),
        },
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        action,
        "skill_version",
        Some(version_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "reason": reason })),
    )
    .await?;

    // Unblocking is not announced (design 7).
    if block {
        let label = version_label_tx(&mut tx, version_id).await?;
        let body = format!(
            "{skill_name}{label}이 차단되었습니다. 사유: {}",
            reason.as_deref().unwrap_or_default()
        );
        let publisher = published_by.as_deref().unwrap_or(&owner_id);
        let mut recipients = vec![publisher];
        if owner_id != publisher {
            recipients.push(&owner_id);
        }
        for user_id in recipients {
            notify_tx(
                &mut tx,
                now_unix,
                user_id,
                "skill.version_blocked",
                "스킬 버전이 차단되었습니다",
                &body,
                Some(&skill_ref(skill_id, Some(version_id))),
            )
            .await?;
        }
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit version status"))?;

    load_skill_detail(state, skill_id, Some(admin))
        .await
        .map(Json)
}

/// Tells the owner that a version published by someone else is now shared.
async fn notify_contribution_approved(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    owner_id: &str,
    publisher_id: &str,
    skill_id: &str,
    version_id: &str,
    skill_name: &str,
) -> Result<(), ApiError> {
    let (publisher, number) = sqlx::query_as::<_, (String, Option<i64>)>(
        r#"SELECT COALESCE((SELECT COALESCE(NULLIF(name, ''), login_id) FROM users WHERE id = ?1), ''),
                  (SELECT version_number FROM skill_versions WHERE id = ?2)"#,
    )
    .bind(publisher_id)
    .bind(version_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("lookup contribution details"))?;
    let version_label = number.map(|n| format!(" v{n}")).unwrap_or_default();
    let who = if publisher.is_empty() {
        "다른 사용자".to_owned()
    } else {
        publisher
    };
    notify_tx(
        tx,
        now_unix,
        owner_id,
        "skill.contribution_approved",
        "다른 사용자의 새 버전이 공유되었습니다",
        &format!("{who}님이 올린 {skill_name}{version_label}이 승인되어 공유되었습니다."),
        Some(&skill_ref(skill_id, Some(version_id))),
    )
    .await?;
    Ok(())
}

async fn bump_skill_tx(tx: &mut Transaction<'_, Sqlite>, skill_id: &str) -> Result<(), ApiError> {
    sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
        .bind(skill_id)
        .execute(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("bump skill version"))?;
    Ok(())
}

enum Decision {
    /// Shares the version (globally or for a specific group).
    Approve {
        scope: Option<ApiSkillScope>,
        group_id: Option<String>,
        target_group_ids: Option<Vec<String>>,
        /// Approved from the queue's bulk approval; audited as `skill.version_bulk_approve`.
        bulk: bool,
    },
    Reject {
        reason: String,
        group_id: Option<String>,
    },
}

/// Validates that every group ID in `raw_ids` exists and is active, returning a deduplicated list.
async fn validate_active_groups_tx(
    tx: &mut Transaction<'_, Sqlite>,
    raw_ids: &[String],
) -> Result<Vec<(String, String)>, ApiError> {
    let mut out = Vec::new();
    for raw in raw_ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() || out.iter().any(|(id, _): &(String, String)| id == trimmed) {
            continue;
        }
        let row: Option<(String,)> =
            sqlx::query_as("SELECT name FROM groups WHERE id = ? AND deleted_at IS NULL")
                .bind(trimmed)
                .fetch_optional(&mut **tx)
                .await
                .map_err(|_| ApiError::internal("validate active group"))?;
        let Some((name,)) = row else {
            return Err(ApiError::bad_request(
                "invalid_group",
                "Target group does not exist or has been deleted",
            ));
        };
        out.push((trimmed.to_owned(), name));
    }
    Ok(out)
}

/// Checks whether `admin` may decide a per-group review for `group_id`.
async fn require_can_decide_group_review_tx(
    tx: &mut Transaction<'_, Sqlite>,
    admin: &AdminAuth,
    group_id: &str,
) -> Result<String, ApiError> {
    let row: Option<(String, Option<String>)> =
        // A disabled group has no leader to decide for it, so it falls to the global deciders.
        sqlx::query_as(
            "SELECT name, CASE WHEN disabled_at IS NULL THEN leader_id END FROM groups \
             WHERE id = ? AND deleted_at IS NULL",
        )
            .bind(group_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|_| ApiError::internal("lookup review group"))?;
    let Some((group_name, leader_id)) = row else {
        return Err(ApiError::not_found());
    };
    let allowed = admin.manages(DelegateKind::Skill)
        || admin.leads_group(group_id)
        || (admin.delegations.contains(&DelegateKind::Skill) && leader_id.is_none());
    if !allowed {
        return Err(ApiError::forbidden(
            "forbidden",
            "Not authorized to decide skill reviews for this group",
        ));
    }
    Ok(group_name)
}

/// Decides a pending share request. The state change, history and audit log commit together.
/// An administrator may decide their own request (ADR-0007).
async fn decide_version(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
    version_id: &str,
    version: i64,
    decision: Decision,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    apply_decision(state, admin, skill_id, version_id, version, decision).await?;
    let detail = load_skill_detail(state, skill_id, Some(admin)).await?;
    Ok(Json(detail))
}

/// Decides one pending version (or one pending per-group review): the decision, its review step,
/// notifications and the audit record commit together.
async fn apply_decision(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
    version_id: &str,
    version: i64,
    decision: Decision,
) -> Result<(), ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill decision tx"))?;

    // Check whether this decision targets a single per-group review row.
    let single_group_id = match &decision {
        Decision::Approve { group_id, .. } | Decision::Reject { group_id, .. } => {
            group_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
        }
    };

    if let Some(gid) = single_group_id {
        let group_name = require_can_decide_group_review_tx(&mut tx, admin, gid).await?;

        // Lock and verify the per-group review row first.
        let claimed = sqlx::query(
            r#"UPDATE skill_version_group_reviews SET version = version + 1
               WHERE version_id = ? AND group_id = ? AND version = ?"#,
        )
        .bind(version_id)
        .bind(gid)
        .bind(version)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("claim group review"))?;

        let review_row: Option<(String,)> = sqlx::query_as(
            "SELECT status FROM skill_version_group_reviews WHERE version_id = ? AND group_id = ?",
        )
        .bind(version_id)
        .bind(gid)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup group review"))?;
        let Some((review_status,)) = review_row else {
            return Err(ApiError::not_found());
        };
        if claimed.rows_affected() == 0 {
            return Err(version_conflict());
        }
        if review_status != "PENDING" {
            return Err(ApiError::conflict(
                "invalid_status_transition",
                "Group review is not PENDING",
            ));
        }

        let current = sqlx::query_as::<_, (String, String, String, Option<String>, String)>(
            r#"SELECT v.status, COALESCE(pu.status, ou.status), s.owner_id, v.published_by, s.name
               FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               JOIN users ou ON ou.id = s.owner_id
               LEFT JOIN users pu ON pu.id = v.published_by
               WHERE v.id = ? AND v.skill_id = ? AND s.deleted_at IS NULL"#,
        )
        .bind(version_id)
        .bind(skill_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup version for group decision"))?;
        let Some((ver_status, owner_status, owner_id, published_by, skill_name)) = current else {
            return Err(ApiError::not_found());
        };
        if !matches!(ver_status.as_str(), "PENDING" | "ACTIVE") {
            return Err(ApiError::conflict(
                "invalid_status_transition",
                "Skill version is not open for group review",
            ));
        }

        match &decision {
            Decision::Approve { bulk, .. } => {
                if is_skill_disabled(&mut *tx, skill_id).await? {
                    return Err(skill_disabled());
                }
                if owner_status != "ACTIVE" {
                    return Err(ApiError::conflict(
                        "owner_not_active",
                        "The skill owner is not an ACTIVE user",
                    ));
                }
                sqlx::query(
                    r#"UPDATE skill_version_group_reviews
                       SET status = 'APPROVED', decided_by = ?, decided_at = ?
                       WHERE version_id = ? AND group_id = ?"#,
                )
                .bind(&admin.user_id)
                .bind(&now_iso)
                .bind(version_id)
                .bind(gid)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("approve group review"))?;

                let first_approval = ver_status == "PENDING";
                if first_approval {
                    sqlx::query(
                        r#"UPDATE skill_versions
                           SET status = 'ACTIVE', approved_at = ?1,
                               version_number = (SELECT COALESCE(MAX(version_number), 0) + 1
                                                 FROM skill_versions WHERE skill_id = ?2),
                               version = version + 1
                           WHERE id = ?3"#,
                    )
                    .bind(&now_iso)
                    .bind(skill_id)
                    .bind(version_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("activate version on first group approval"))?;
                }

                sqlx::query("UPDATE skills SET visibility = 'groups' WHERE id = ?")
                    .bind(skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("keep skill group visibility"))?;
                sqlx::query(
                    r#"INSERT OR IGNORE INTO skill_group_scopes (skill_id, group_id, granted_by, granted_at)
                       VALUES (?, ?, ?, ?)"#,
                )
                .bind(skill_id)
                .bind(gid)
                .bind(&admin.user_id)
                .bind(&now_iso)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("grant skill group scope"))?;

                let publisher = published_by.as_deref().unwrap_or(&owner_id);
                let label = version_label_tx(&mut tx, version_id).await?;
                notify_tx(
                    &mut tx,
                    now_unix,
                    publisher,
                    "skill.version_approved",
                    "스킬이 승인되었습니다",
                    &format!(
                        "{skill_name}{label}이 '{group_name}' 그룹에 승인되어 공유되었습니다."
                    ),
                    Some(&skill_ref(skill_id, Some(version_id))),
                )
                .await?;
                if first_approval {
                    if let Some(publisher_id) = published_by.as_deref().filter(|p| *p != owner_id) {
                        notify_contribution_approved(
                            &mut tx,
                            now_unix,
                            &owner_id,
                            publisher_id,
                            skill_id,
                            version_id,
                            &skill_name,
                        )
                        .await?;
                    }
                }

                bump_skill_tx(&mut tx, skill_id).await?;
                record_group_review_tx(
                    &mut tx,
                    now_unix,
                    ReviewEntry {
                        skill_id,
                        version_id: Some(version_id),
                        action: ReviewAction::Approved,
                        scope: Some("groups"),
                        reason: None,
                        actor_id: Some(&admin.user_id),
                    },
                    gid,
                    &group_name,
                )
                .await?;
                record_audit_tx(
                    &mut tx,
                    now_unix,
                    Some(&admin.user_id),
                    if *bulk {
                        "skill.version_bulk_approve"
                    } else {
                        "skill.version_approve"
                    },
                    "skill_version",
                    Some(version_id),
                    None,
                    "SUCCESS",
                    Some(&json!({
                        "skillId": skill_id,
                        "scope": "groups",
                        "groupId": gid,
                        "groupName": group_name
                    })),
                )
                .await?;
            }
            Decision::Reject { reason, .. } => {
                sqlx::query(
                    r#"UPDATE skill_version_group_reviews
                       SET status = 'REJECTED', decided_by = ?, decision_reason = ?, decided_at = ?
                       WHERE version_id = ? AND group_id = ?"#,
                )
                .bind(&admin.user_id)
                .bind(reason)
                .bind(&now_iso)
                .bind(version_id)
                .bind(gid)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("reject group review"))?;

                // If every group review for this version is now rejected/withdrawn and none are
                // pending or approved, close the version itself as REJECTED.
                let (open_or_approved,): (i64,) = sqlx::query_as(
                    r#"SELECT COUNT(*) FROM skill_version_group_reviews
                       WHERE version_id = ? AND status IN ('PENDING', 'APPROVED')"#,
                )
                .bind(version_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("count open group reviews"))?;
                if open_or_approved == 0 && ver_status == "PENDING" {
                    sqlx::query(
                        r#"UPDATE skill_versions
                           SET status = 'REJECTED', reject_reason = ?, reject_source = 'admin',
                               closed_at = ?, version = version + 1
                           WHERE id = ?"#,
                    )
                    .bind(reason)
                    .bind(&now_iso)
                    .bind(version_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("close rejected group version"))?;
                }

                notify_tx(
                    &mut tx,
                    now_unix,
                    published_by.as_deref().unwrap_or(&owner_id),
                    "skill.version_rejected",
                    "스킬이 반려되었습니다",
                    &format!("{skill_name} 스킬의 '{group_name}' 그룹 공유 요청이 반려되었습니다. 사유: {reason}"),
                    Some(&skill_ref(skill_id, Some(version_id))),
                )
                .await?;

                bump_skill_tx(&mut tx, skill_id).await?;
                record_group_review_tx(
                    &mut tx,
                    now_unix,
                    ReviewEntry {
                        skill_id,
                        version_id: Some(version_id),
                        action: ReviewAction::Rejected,
                        scope: Some("groups"),
                        reason: Some(reason.as_str()),
                        actor_id: Some(&admin.user_id),
                    },
                    gid,
                    &group_name,
                )
                .await?;
                record_audit_tx(
                    &mut tx,
                    now_unix,
                    Some(&admin.user_id),
                    "skill.version_reject",
                    "skill_version",
                    Some(version_id),
                    None,
                    "SUCCESS",
                    Some(&json!({
                        "skillId": skill_id,
                        "groupId": gid,
                        "groupName": group_name,
                        "reason": reason
                    })),
                )
                .await?;
            }
        }

        tx.commit()
            .await
            .map_err(|_| ApiError::internal("commit group skill decision"))?;
        return Ok(());
    }

    // Whole-version decision (org-scoped version, or global skill manager overriding scope).
    admin.require_decider(DelegateKind::Skill)?;

    let claimed = sqlx::query(
        r#"UPDATE skill_versions SET version = version + 1
           WHERE id = ? AND skill_id = ? AND version = ?"#,
    )
    .bind(version_id)
    .bind(skill_id)
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("claim pending version"))?;
    // Approval needs an ACTIVE publisher; for a version whose publisher is unknown, the owner.
    let current = sqlx::query_as::<_, (String, String, String, Option<String>, String, String)>(
        r#"SELECT v.status, COALESCE(pu.status, ou.status), s.owner_id, v.published_by, s.name,
                  v.target_scope
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           JOIN users ou ON ou.id = s.owner_id
           LEFT JOIN users pu ON pu.id = v.published_by
           WHERE v.id = ? AND v.skill_id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(version_id)
    .bind(skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup pending version"))?;
    let Some((status, owner_status, owner_id, published_by, skill_name, ver_target_scope)) =
        current
    else {
        return Err(ApiError::not_found());
    };
    if claimed.rows_affected() == 0 {
        return Err(version_conflict());
    }
    if status != "PENDING" {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Skill version is not PENDING",
        ));
    }
    if matches!(decision, Decision::Approve { .. }) && is_skill_disabled(&mut *tx, skill_id).await?
    {
        return Err(skill_disabled());
    }

    let (step, audit_action, scope_str, reason) = match &decision {
        Decision::Approve {
            scope,
            target_group_ids,
            bulk,
            ..
        } => {
            if owner_status != "ACTIVE" {
                return Err(ApiError::conflict(
                    "owner_not_active",
                    "The skill owner is not an ACTIVE user",
                ));
            }
            if *bulk && ver_target_scope == "groups" {
                return Err(ApiError::bad_request(
                    "group_id_required",
                    "Specify groupId when bulk-approving a group-scoped skill version",
                ));
            }
            let effective_scope = match scope {
                Some(s) => *s,
                None if target_group_ids.as_ref().is_some_and(|v| !v.is_empty()) => {
                    ApiSkillScope::Groups
                }
                None => ApiSkillScope::from_db_str(&ver_target_scope).unwrap_or(ApiSkillScope::Org),
            };
            // Only global skill managers (`SYSTEM_ADMIN`/`SKILL_ADMIN`) may override a version's
            // requested scope at approval time.
            let is_scope_override =
                effective_scope.as_db_str() != ver_target_scope || target_group_ids.is_some();
            if is_scope_override && !admin.manages(DelegateKind::Skill) {
                return Err(ApiError::forbidden(
                    "forbidden",
                    "Only skill administrators may change the requested scope at approval",
                ));
            }

            let final_groups: Option<Vec<(String, String)>> = match effective_scope {
                ApiSkillScope::Org => None,
                ApiSkillScope::Groups => {
                    if let Some(raw_ids) = target_group_ids {
                        let valid = validate_active_groups_tx(&mut tx, raw_ids).await?;
                        if valid.is_empty() {
                            return Err(ApiError::bad_request(
                                "validation_error",
                                "At least one active group is required for groups scope",
                            ));
                        }
                        Some(valid)
                    } else {
                        let existing: Vec<(String, String)> = sqlx::query_as(
                            r#"SELECT r.group_id, g.name
                               FROM skill_version_group_reviews r
                               JOIN groups g ON g.id = r.group_id
                               WHERE r.version_id = ? AND r.status = 'PENDING' AND g.deleted_at IS NULL"#,
                        )
                        .bind(version_id)
                        .fetch_all(&mut *tx)
                        .await
                        .map_err(|_| ApiError::internal("load pending review groups"))?;
                        if existing.is_empty() {
                            return Err(ApiError::bad_request(
                                "validation_error",
                                "At least one active group is required for groups scope",
                            ));
                        }
                        Some(existing)
                    }
                }
            };

            // The next number among this skill's approved versions; rejections and retention
            // deletions never renumber it (design 8).
            sqlx::query(
                r#"UPDATE skill_versions
                   SET status = 'ACTIVE', approved_at = ?1, target_scope = ?2,
                       version_number = (SELECT COALESCE(MAX(version_number), 0) + 1
                                         FROM skill_versions WHERE skill_id = ?3)
                   WHERE id = ?4"#,
            )
            .bind(&now_iso)
            .bind(effective_scope.as_db_str())
            .bind(skill_id)
            .bind(version_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("approve version"))?;

            if let Some(groups) = final_groups {
                sqlx::query("UPDATE skills SET visibility = 'groups' WHERE id = ?")
                    .bind(skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("set group sharing scope"))?;
                sqlx::query("DELETE FROM skill_group_scopes WHERE skill_id = ?")
                    .bind(skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("clear previous skill group scopes"))?;
                // Withdraw any prior pending reviews not in the final list.
                sqlx::query(
                    r#"UPDATE skill_version_group_reviews
                       SET status = 'WITHDRAWN', decided_by = ?, decided_at = ?, version = version + 1
                       WHERE version_id = ? AND status = 'PENDING'"#,
                )
                .bind(&admin.user_id)
                .bind(&now_iso)
                .bind(version_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("reset pending group reviews"))?;
                for (gid, _) in &groups {
                    sqlx::query(
                        "INSERT OR IGNORE INTO skill_group_scopes (skill_id, group_id, granted_by, granted_at) VALUES (?, ?, ?, ?)",
                    )
                    .bind(skill_id)
                    .bind(gid)
                    .bind(&admin.user_id)
                    .bind(&now_iso)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("insert skill group scope"))?;
                    sqlx::query(
                        r#"INSERT INTO skill_version_group_reviews
                           (version_id, group_id, status, decided_by, created_at, decided_at, version)
                           VALUES (?, ?, 'APPROVED', ?, ?, ?, 1)
                           ON CONFLICT(version_id, group_id) DO UPDATE SET
                             status = 'APPROVED', decided_by = excluded.decided_by,
                             decided_at = excluded.decided_at, version = version + 1"#,
                    )
                    .bind(version_id)
                    .bind(gid)
                    .bind(&admin.user_id)
                    .bind(&now_iso)
                    .bind(&now_iso)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("upsert approved group review"))?;
                }
            } else {
                sqlx::query("UPDATE skills SET visibility = 'org' WHERE id = ?")
                    .bind(skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("set org sharing scope"))?;
                sqlx::query("DELETE FROM skill_group_scopes WHERE skill_id = ?")
                    .bind(skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("clear skill group scopes"))?;
                sqlx::query(
                    r#"UPDATE skill_version_group_reviews
                       SET status = 'WITHDRAWN', decided_by = ?, decided_at = ?, version = version + 1
                       WHERE version_id = ? AND status = 'PENDING'"#,
                )
                .bind(&admin.user_id)
                .bind(&now_iso)
                .bind(version_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("close superseded group reviews"))?;
            }

            // The publisher, or the owner for a version whose publisher is unknown.
            let publisher = published_by.as_deref().unwrap_or(&owner_id);
            let label = version_label_tx(&mut tx, version_id).await?;
            notify_tx(
                &mut tx,
                now_unix,
                publisher,
                "skill.version_approved",
                "스킬이 승인되었습니다",
                &format!("{skill_name}{label}이 승인되어 공유되었습니다."),
                Some(&skill_ref(skill_id, Some(version_id))),
            )
            .await?;
            // The owner learns of someone else's version only once it is approved (ADR-0017).
            if let Some(publisher_id) = published_by.as_deref().filter(|p| *p != owner_id) {
                notify_contribution_approved(
                    &mut tx,
                    now_unix,
                    &owner_id,
                    publisher_id,
                    skill_id,
                    version_id,
                    &skill_name,
                )
                .await?;
            }
            (
                ReviewAction::Approved,
                if *bulk {
                    "skill.version_bulk_approve"
                } else {
                    "skill.version_approve"
                },
                Some(effective_scope.as_db_str()),
                None,
            )
        }
        Decision::Reject { reason, .. } => {
            sqlx::query(
                r#"UPDATE skill_versions
                   SET status = 'REJECTED', reject_reason = ?, reject_source = 'admin', closed_at = ?
                   WHERE id = ?"#,
            )
            .bind(reason)
            .bind(&now_iso)
            .bind(version_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reject version"))?;
            sqlx::query(
                r#"UPDATE skill_version_group_reviews
                   SET status = 'REJECTED', decided_by = ?, decision_reason = ?, decided_at = ?,
                       version = version + 1
                   WHERE version_id = ? AND status = 'PENDING'"#,
            )
            .bind(&admin.user_id)
            .bind(reason)
            .bind(&now_iso)
            .bind(version_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reject pending group reviews"))?;
            // Only the publisher hears of a rejection; the owner of someone else's version never
            // learns of it (ADR-0017).
            notify_tx(
                &mut tx,
                now_unix,
                published_by.as_deref().unwrap_or(&owner_id),
                "skill.version_rejected",
                "스킬이 반려되었습니다",
                &format!("{skill_name} 스킬의 공유 요청이 반려되었습니다. 사유: {reason}"),
                Some(&skill_ref(skill_id, Some(version_id))),
            )
            .await?;
            (
                ReviewAction::Rejected,
                "skill.version_reject",
                None,
                Some(reason.as_str()),
            )
        }
    };
    bump_skill_tx(&mut tx, skill_id).await?;
    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: Some(version_id),
            action: step,
            scope: scope_str,
            reason,
            actor_id: Some(&admin.user_id),
        },
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        audit_action,
        "skill_version",
        Some(version_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "scope": scope_str, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill decision"))?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct AdminSkillsQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    /// Only skills that have had an approved version (issue #81, ADR-0039).
    pub managed: Option<bool>,
    pub cursor: Option<String>,
}

/// A skill that has had a version approved (`ACTIVE`, or `BLOCKED` after having been approved),
/// that is, one that is managed rather than only waiting for its first decision.
const HAS_BEEN_APPROVED: &str = "EXISTS(SELECT 1 FROM skill_versions av
                                         WHERE av.skill_id = s.id AND av.status IN ('ACTIVE', 'BLOCKED'))";

#[derive(Debug, Deserialize)]
pub struct AdminSkillFileQuery {
    pub skill: Option<String>,
    pub path: Option<String>,
}

/// Lists skills, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/skills",
    tag = "admin-skills",
    params(
        ("q" = Option<String>, Query, description = "Case-insensitive bundle name search"),
        ("status" = Option<String>, Query, description = "`ACTIVE` or `DELETED`; all when omitted"),
        ("managed" = Option<bool>, Query, description = "`true` keeps only skills that have had an approved version, so skills still waiting for their first approval, or whose versions were all rejected, are left out; deleted skills that were approved stay (ADR-0039)"),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")
    ),
    responses(
        (status = 200, description = "Paginated skill list", body = AdminSkillListResponse),
        (status = 400, description = "Invalid filter or cursor", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_skills_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<AdminSkillsQuery>,
) -> Result<Json<AdminSkillListResponse>, ApiError> {
    if !admin.can_view_skills_panel() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let status = query.status.as_deref().filter(|s| !s.is_empty());
    if !matches!(status, None | Some("ACTIVE" | "DISABLED" | "DELETED")) {
        return Err(ApiError::bad_request(
            "validation_error",
            "status must be ACTIVE, DISABLED or DELETED",
        ));
    }
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let (after_created, after_id) = decode_cursor(query.cursor.as_deref())?;
    let managed = if query.managed.unwrap_or(false) {
        HAS_BEEN_APPROVED
    } else {
        "1 = 1"
    };

    let leader_ids_json = if admin.manages(DelegateKind::Skill) {
        None
    } else {
        let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
        ids.sort();
        Some(serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode leader groups"))?)
    };
    let leader_scope = r#"(?3 IS NULL OR EXISTS(
        SELECT 1 FROM skill_group_scopes sgs
        WHERE sgs.skill_id = s.id AND sgs.group_id IN (SELECT value FROM json_each(?3))
        UNION ALL
        SELECT 1 FROM skill_version_group_reviews r
        JOIN skill_versions v ON v.id = r.version_id
        WHERE v.skill_id = s.id AND r.group_id IN (SELECT value FROM json_each(?3))
    ))"#;

    let mut rows = sqlx::query_as::<_, SkillRow>(&format!(
        r#"{SKILL_SELECT}
           WHERE {managed}
             AND {leader_scope}
             AND (?1 IS NULL OR LOWER(s.name) LIKE ?1)
             AND (?2 IS NULL
                  OR (?2 = 'ACTIVE' AND s.deleted_at IS NULL AND s.status <> 'DISABLED')
                  OR (?2 = 'DISABLED' AND s.deleted_at IS NULL AND s.status = 'DISABLED')
                  OR (?2 = 'DELETED' AND s.deleted_at IS NOT NULL))
             AND (?4 IS NULL OR s.created_at < ?4 OR (s.created_at = ?4 AND s.id < ?5))
           ORDER BY s.created_at DESC, s.id DESC
           LIMIT 51"#
    ))
    .bind(&q_like)
    .bind(status)
    .bind(&leader_ids_json)
    .bind(&after_created)
    .bind(&after_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin list skills"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM skills s
           JOIN users u ON u.id = s.owner_id
           WHERE {managed}
             AND {leader_scope}
             AND (?1 IS NULL OR LOWER(s.name) LIKE ?1)
             AND (?2 IS NULL
                  OR (?2 = 'ACTIVE' AND s.deleted_at IS NULL AND s.status <> 'DISABLED')
                  OR (?2 = 'DISABLED' AND s.deleted_at IS NULL AND s.status = 'DISABLED')
                  OR (?2 = 'DELETED' AND s.deleted_at IS NOT NULL))"#
    ))
    .bind(&q_like)
    .bind(status)
    .bind(&leader_ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin count skills"))?;

    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_cursor(&row.created_at, &row.id));

    let mut stats = crate::skill_catalog::load_stats(&state.db, state.clock.now_unix()).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut dto: AdminSkillSummaryDto = row.into();
        if dto.visibility == "groups" {
            dto.allowed_groups = load_skill_allowed_groups(&state.db, &dto.id).await?;
        }
        if let Some(found) = stats.remove(&dto.id) {
            dto.stats = found;
        }
        items.push(dto);
    }

    Ok(Json(AdminSkillListResponse {
        items,
        next_cursor,
        total: total.max(0) as u64,
    }))
}

/// Counts skills and versions for the skill screen's summary, over every skill not deleted.
#[utoipa::path(
    get,
    path = "/admin/api/skills/summary",
    tag = "admin-skills",
    responses(
        (status = 200, description = "Skill counts", body = AdminSkillCountsResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, SkillAdmin, or group leader", body = ErrorBody)
    )
)]
pub async fn admin_skills_summary(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSkillCountsResponse>, ApiError> {
    if !admin.can_view_skills_panel() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let leader_ids_json = if admin.manages(DelegateKind::Skill) {
        None
    } else {
        let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
        ids.sort();
        Some(serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode leader groups"))?)
    };
    let (total, approved, versions, blocked, deleted, disabled): (i64, i64, i64, i64, i64, i64) =
        sqlx::query_as(&format!(
            r#"SELECT COALESCE(SUM(CASE WHEN s.deleted_at IS NULL THEN 1 ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN s.deleted_at IS NULL AND EXISTS(
                      SELECT 1 FROM skill_versions v
                      WHERE v.skill_id = s.id AND v.status = 'ACTIVE'
                  ) THEN 1 ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN s.deleted_at IS NULL THEN (
                      SELECT COUNT(*) FROM skill_versions v WHERE v.skill_id = s.id
                  ) ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN s.deleted_at IS NULL THEN (
                      SELECT COUNT(*) FROM skill_versions v
                      WHERE v.skill_id = s.id AND v.status = 'BLOCKED'
                  ) ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN s.deleted_at IS NOT NULL THEN 1 ELSE 0 END), 0),
                  COALESCE(SUM(CASE WHEN s.deleted_at IS NULL AND s.status = 'DISABLED'
                               THEN 1 ELSE 0 END), 0)
           FROM skills s
           WHERE {HAS_BEEN_APPROVED}
             AND (?1 IS NULL OR EXISTS(
                 SELECT 1 FROM skill_group_scopes sgs
                 WHERE sgs.skill_id = s.id AND sgs.group_id IN (SELECT value FROM json_each(?1))
                 UNION ALL
                 SELECT 1 FROM skill_version_group_reviews r
                 JOIN skill_versions v ON v.id = r.version_id
                 WHERE v.skill_id = s.id AND r.group_id IN (SELECT value FROM json_each(?1))
             ))"#
        ))
        .bind(&leader_ids_json)
        .fetch_one(&state.db)
        .await
        .map_err(|_| ApiError::internal("count skills"))?;
    let count = |n: i64| n.max(0) as u64;
    Ok(Json(AdminSkillCountsResponse {
        total: count(total),
        approved: count(approved),
        versions: count(versions),
        blocked_versions: count(blocked),
        deleted: count(deleted),
        disabled: count(disabled),
    }))
}

/// Checks whether a group-leader-only caller is allowed to inspect this skill.
async fn leader_may_view_skill(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
) -> Result<bool, ApiError> {
    let mut ids: Vec<&str> = admin.leader_group_ids.iter().map(String::as_str).collect();
    ids.sort();
    let ids_json = serde_json::to_string(&ids).map_err(|_| ApiError::internal("encode groups"))?;
    let (allowed,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(
             SELECT 1 FROM skill_group_scopes
              WHERE skill_id = ?1 AND group_id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT 1 FROM skill_version_group_reviews r
              JOIN skill_versions v ON v.id = r.version_id
              WHERE v.skill_id = ?1 AND r.group_id IN (SELECT value FROM json_each(?2))
           )"#,
    )
    .bind(skill_id)
    .bind(&ids_json)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check leader skill view scope"))?;
    Ok(allowed)
}

/// Returns a skill with its versions and bundled file inventory (no file contents).
#[utoipa::path(
    get,
    path = "/admin/api/skills/{id}",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    responses(
        (status = 200, description = "Skill detail", body = AdminSkillDetailResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin, SkillAdmin, skill deputy, or target group leader", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody)
    )
)]
pub async fn admin_skill_detail(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let detail = load_skill_detail(&state, &skill_id, Some(&admin)).await?;
    if !admin.manages(DelegateKind::Skill) {
        if admin.is_group_leader() && leader_may_view_skill(&state, &admin, &skill_id).await? {
            return Ok(Json(detail));
        }
        if admin.delegations.contains(&DelegateKind::Skill) {
            let has_pending_group_review = detail.versions.iter().any(|v| {
                v.group_reviews
                    .iter()
                    .any(|r| r.status == ApiSkillVersionGroupReviewStatus::Pending && r.can_decide)
            });
            if detail.skill.status == ApiSkillStatus::Active
                && (detail.skill.pending_version_count > 0 || has_pending_group_review)
            {
                return Ok(Json(detail));
            }
            return Err(deputy_pending_only());
        }
        return Err(ApiError::forbidden(
            "forbidden",
            "Group leaders may only inspect skills targeting groups they lead",
        ));
    }
    Ok(Json(detail))
}

fn deputy_pending_only() -> ApiError {
    ApiError::forbidden(
        "forbidden",
        "A deputy approver sees pending share requests only",
    )
}

/// Decrypts one bundled file in memory and returns its plaintext. The view is audit logged
/// before any plaintext leaves the server.
#[utoipa::path(
    get,
    path = "/admin/api/skills/{id}/versions/{version_id}/files",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID"),
        ("skill" = String, Query, description = "Bundled skill name"),
        ("path" = String, Query, description = "File path relative to the bundled skill")
    ),
    responses(
        (status = 200, description = "File content (`Cache-Control: no-store`)", body = AdminSkillFileContentResponse),
        (status = 400, description = "Missing `skill` or `path`", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody),
        (status = 404, description = "Skill, version, or file not found", body = ErrorBody)
    )
)]
pub async fn admin_skill_version_file(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    Query(query): Query<AdminSkillFileQuery>,
) -> Result<impl IntoResponse, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let (Some(skill_name), Some(path)) = (query.skill, query.path) else {
        return Err(ApiError::bad_request(
            "validation_error",
            "Query parameters 'skill' and 'path' are required",
        ));
    };

    let row = sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT v.blob_sha256, v.wrapped_key_json, v.status
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin skill file lookup"))?;
    let Some((blob_sha256, wrapped_key_json, status)) = row else {
        return Err(ApiError::not_found());
    };
    // A version the secret scan rejected has no content: it was never stored.
    if blob_sha256.is_empty() {
        return Err(ApiError::not_found());
    }
    if !admin.manages(DelegateKind::Skill) {
        let leader_ok = if admin.is_group_leader() {
            leader_may_view_skill(&state, &admin, &skill_id).await?
        } else {
            false
        };
        if !leader_ok {
            if admin.delegations.contains(&DelegateKind::Skill) {
                if status != "PENDING" {
                    return Err(deputy_pending_only());
                }
            } else {
                return Err(ApiError::forbidden(
                    "forbidden",
                    "Group leaders may only inspect files of skills targeting groups they lead",
                ));
            }
        }
    }

    // Same bound as upload validation: each permit holds one decrypted archive in memory.
    let permit = state
        .archive_validation_permits
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("archive validation semaphore closed"))?;

    let ciphertext = state
        .blobs
        .get_ciphertext(&blob_sha256)
        .await
        .map_err(|_| ApiError::internal("read skill ciphertext"))?;
    let wrapped: WrappedKey = serde_json::from_str(&wrapped_key_json)
        .map_err(|_| ApiError::internal("parse skill wrapped key"))?;
    let aad = skill_aad(&skill_id, &version_id);
    let content_key = state
        .master_keys
        .unwrap_content_key(&wrapped, &aad)
        .map_err(|_| ApiError::internal("unwrap skill content key"))?;
    let archive = decrypt_content(&content_key, &aad, &ciphertext)
        .map_err(|_| ApiError::internal("decrypt skill archive"))?;

    // The requested path is only compared with in-memory entry names; nothing touches the disk.
    let wanted = format!("{SKILLS_PREFIX}{skill_name}/{path}");
    let entry = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        parse_gzip_ustar(&archive).map(|entries| entries.into_iter().find(|e| e.path == wanted))
    })
    .await
    .map_err(|_| ApiError::internal("join archive reader"))?
    .map_err(|_| ApiError::internal("parse stored skill archive"))?
    .ok_or_else(ApiError::not_found)?;

    let classification = classify_bytes(&entry.data);
    let content = match classification {
        FileClassification::Text => Some(
            String::from_utf8(entry.data.to_vec())
                .map_err(|_| ApiError::internal("decode text file"))?,
        ),
        FileClassification::Binary => None,
    };
    let body = AdminSkillFileContentResponse {
        skill_name,
        path,
        size: entry.data.len() as u64,
        executable: entry.executable,
        classification: classification.as_str().to_owned(),
        sha256: sha256_hex(&entry.data),
        content,
    };

    // Commit the audit record first: if it cannot be written, no plaintext is returned.
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin plaintext view audit"))?;
    record_audit_tx(
        &mut tx,
        state.clock.now_unix(),
        Some(&admin.user_id),
        "skill.plaintext_view",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({
            "skillId": skill_id,
            "skillName": body.skill_name,
            "path": body.path,
            "sha256": body.sha256,
        })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit plaintext view audit"))?;

    Ok(([(CACHE_CONTROL, "no-store")], Json(body)))
}

/// Approves a pending share request, which shares the version.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/versions/{version_id}/approve",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    request_body = AdminSkillApproveRequest,
    responses(
        (status = 200, description = "Version approved", body = AdminSkillDetailResponse),
        (status = 400, description = "Unsupported scope", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "Version conflict, not pending, or owner not ACTIVE", body = ErrorBody)
    )
)]
pub async fn admin_skill_version_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminSkillApproveRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let scope = match req.scope.as_deref() {
        None => None,
        Some("org") => Some(ApiSkillScope::Org),
        Some("groups") => Some(ApiSkillScope::Groups),
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "Unsupported sharing scope",
            ))
        }
    };
    decide_version(
        &state,
        &admin,
        &skill_id,
        &version_id,
        req.version,
        Decision::Approve {
            scope,
            group_id: req.group_id,
            target_group_ids: req.target_group_ids,
            bulk: false,
        },
    )
    .await
}

/// Approves several pending versions or per-group reviews, preserving each item's requested
/// scope so a group-scoped version is never widened to `org`.
#[utoipa::path(
    post,
    path = "/admin/api/skills/bulk-approve",
    tag = "admin-skills",
    request_body = AdminSkillBulkApproveRequest,
    responses(
        (status = 200, description = "Per-version approval outcomes", body = AdminSkillBulkApproveResponse),
        (status = 400, description = "More than 50 items", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody)
    )
)]
pub async fn admin_skills_bulk_approve(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<AdminSkillBulkApproveRequest>,
) -> Result<Json<AdminSkillBulkApproveResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    if req.items.len() > PAGE_SIZE {
        return Err(ApiError::bad_request(
            "validation_error",
            "At most 50 versions can be approved at once",
        ));
    }
    let mut results = Vec::with_capacity(req.items.len());
    for item in req.items {
        let outcome = apply_decision(
            &state,
            &admin,
            &item.skill_id,
            &item.version_id,
            item.version,
            Decision::Approve {
                scope: None,
                group_id: item.group_id.clone(),
                target_group_ids: None,
                bulk: true,
            },
        )
        .await;
        results.push(AdminSkillBulkApproveResultItemDto {
            skill_id: item.skill_id,
            version_id: item.version_id,
            group_id: item.group_id,
            ok: outcome.is_ok(),
            error_code: outcome.err().map(|e| e.body.code),
        });
    }
    Ok(Json(AdminSkillBulkApproveResponse { results }))
}

/// Rejects a pending share request (globally or for a specific target group) with a reason the
/// publisher can read.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/versions/{version_id}/reject",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    request_body = AdminSkillRejectRequest,
    responses(
        (status = 200, description = "Version rejected", body = AdminSkillDetailResponse),
        (status = 400, description = "Missing reason", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "Version conflict or not pending", body = ErrorBody)
    )
)]
pub async fn admin_skill_version_reject(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminSkillRejectRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    if !admin.can_decide_skills() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    decide_version(
        &state,
        &admin,
        &skill_id,
        &version_id,
        req.version,
        Decision::Reject {
            reason,
            group_id: req.group_id,
        },
    )
    .await
}

/// Updates a skill's deployment scope (`org` vs `groups`).
/// Global skill administrators (`SYSTEM_ADMIN`/`SKILL_ADMIN`) may replace `visibility` and
/// `groupIds`. Group leaders may only toggle (`addGroupId` / `removeGroupId`) a group they lead
/// on a `groups`-scoped skill.
#[utoipa::path(
    patch,
    path = "/admin/api/skills/{id}/scope",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = AdminSkillScopeUpdateRequest,
    responses(
        (status = 200, description = "Skill deployment scope updated", body = AdminSkillDetailResponse),
        (status = 400, description = "Invalid scope payload or inactive group", body = ErrorBody),
        (status = 403, description = "Forbidden", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_skill_scope_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
    ApiJson(req): ApiJson<AdminSkillScopeUpdateRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    if !admin.can_view_skills_panel() {
        return Err(ApiError::forbidden("forbidden", "Insufficient admin role"));
    }
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill scope update tx"))?;
    claim_skill_tx(&mut tx, &skill_id, req.version).await?;

    let (current_visibility,): (String,) =
        sqlx::query_as("SELECT visibility FROM skills WHERE id = ?")
            .bind(&skill_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup skill visibility"))?;

    let audit_meta = if req.visibility.is_some() || req.group_ids.is_some() {
        // Full replacement mode: global skill administrators only.
        if !admin.manages(DelegateKind::Skill) {
            return Err(ApiError::forbidden(
                "forbidden",
                "Only skill administrators may change global visibility or assign other groups",
            ));
        }
        let target_visibility = req.visibility.unwrap_or(ApiSkillScope::Groups);
        match target_visibility {
            ApiSkillScope::Org => {
                sqlx::query("UPDATE skills SET visibility = 'org' WHERE id = ?")
                    .bind(&skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("update skill visibility org"))?;
                sqlx::query("DELETE FROM skill_group_scopes WHERE skill_id = ?")
                    .bind(&skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("clear skill group scopes"))?;
                json!({ "visibility": "org" })
            }
            ApiSkillScope::Groups => {
                let raw_ids = req.group_ids.as_deref().unwrap_or(&[]);
                let valid_groups = validate_active_groups_tx(&mut tx, raw_ids).await?;
                sqlx::query("UPDATE skills SET visibility = 'groups' WHERE id = ?")
                    .bind(&skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("update skill visibility groups"))?;
                sqlx::query("DELETE FROM skill_group_scopes WHERE skill_id = ?")
                    .bind(&skill_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("replace skill group scopes"))?;

                let active_versions: Vec<(String,)> = sqlx::query_as(
                    "SELECT id FROM skill_versions WHERE skill_id = ? AND status = 'ACTIVE'",
                )
                .bind(&skill_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("list active versions for scope update"))?;

                for (gid, _) in &valid_groups {
                    sqlx::query(
                        "INSERT OR IGNORE INTO skill_group_scopes (skill_id, group_id, granted_by, granted_at) VALUES (?, ?, ?, ?)",
                    )
                    .bind(&skill_id)
                    .bind(gid)
                    .bind(&admin.user_id)
                    .bind(&now_iso)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("insert skill group scope"))?;
                    for (vid,) in &active_versions {
                        sqlx::query(
                            r#"INSERT INTO skill_version_group_reviews
                               (version_id, group_id, status, decided_by, created_at, decided_at, version)
                               VALUES (?, ?, 'APPROVED', ?, ?, ?, 1)
                               ON CONFLICT(version_id, group_id) DO UPDATE SET
                                 status = 'APPROVED', decided_by = excluded.decided_by,
                                 decided_at = excluded.decided_at, version = version + 1"#,
                        )
                        .bind(vid)
                        .bind(gid)
                        .bind(&admin.user_id)
                        .bind(&now_iso)
                        .bind(&now_iso)
                        .execute(&mut *tx)
                        .await
                        .map_err(|_| ApiError::internal("approve active version for added group"))?;
                    }
                }
                let ids: Vec<&str> = valid_groups.iter().map(|(id, _)| id.as_str()).collect();
                json!({ "visibility": "groups", "groupIds": ids })
            }
        }
    } else {
        // Single-group toggle mode (for target group leaders or global skill managers).
        match (
            req.add_group_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
            req.remove_group_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty()),
        ) {
            (Some(gid), None) => {
                if !admin.manages(DelegateKind::Skill) && !admin.leads_group(gid) {
                    return Err(ApiError::forbidden(
                        "forbidden",
                        "Group leaders may only enable deployment for groups they lead",
                    ));
                }
                if current_visibility != "groups" {
                    return Err(ApiError::forbidden(
                        "forbidden",
                        "Group leaders cannot change global org-scoped skills",
                    ));
                }
                let _ = validate_active_groups_tx(&mut tx, &[gid.to_owned()]).await?;
                if !admin.manages(DelegateKind::Skill) {
                    // Leader may only re-enable a group that already has an approved active version.
                    let (has_approved_for_group,): (bool,) = sqlx::query_as(
                        r#"SELECT EXISTS(
                             SELECT 1 FROM skill_versions v
                             WHERE v.skill_id = ?1 AND v.status = 'ACTIVE'
                               AND (v.target_scope = 'org'
                                    OR EXISTS(
                                        SELECT 1 FROM skill_version_group_reviews r
                                        WHERE r.version_id = v.id AND r.group_id = ?2
                                          AND r.status = 'APPROVED'
                                    ))
                           )"#,
                    )
                    .bind(&skill_id)
                    .bind(gid)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("check leader re-add permission"))?;
                    if !has_approved_for_group {
                        return Err(ApiError::forbidden(
                            "forbidden",
                            "No version of this skill is approved for this group",
                        ));
                    }
                }
                sqlx::query(
                    "INSERT OR IGNORE INTO skill_group_scopes (skill_id, group_id, granted_by, granted_at) VALUES (?, ?, ?, ?)",
                )
                .bind(&skill_id)
                .bind(gid)
                .bind(&admin.user_id)
                .bind(&now_iso)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("add group scope"))?;
                json!({ "action": "addGroup", "groupId": gid })
            }
            (None, Some(gid)) => {
                if !admin.manages(DelegateKind::Skill) && !admin.leads_group(gid) {
                    return Err(ApiError::forbidden(
                        "forbidden",
                        "Group leaders may only remove deployment for groups they lead",
                    ));
                }
                if current_visibility != "groups" {
                    return Err(ApiError::forbidden(
                        "forbidden",
                        "Group leaders cannot change global org-scoped skills",
                    ));
                }
                sqlx::query("DELETE FROM skill_group_scopes WHERE skill_id = ? AND group_id = ?")
                    .bind(&skill_id)
                    .bind(gid)
                    .execute(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("remove group scope"))?;
                json!({ "action": "removeGroup", "groupId": gid })
            }
            _ => {
                return Err(ApiError::bad_request(
                    "validation_error",
                    "Specify visibility/groupIds, or exactly one of addGroupId or removeGroupId",
                ));
            }
        }
    };

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "skill.scope_update",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&audit_meta),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill scope update"))?;

    load_skill_detail(&state, &skill_id, Some(&admin))
        .await
        .map(Json)
}

/// Blocks a version: new downloads, key issuance, and pinned share resolution are denied.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/versions/{version_id}/block",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "Version blocked", body = AdminSkillDetailResponse),
        (status = 400, description = "Missing reason", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "Version conflict or already blocked", body = ErrorBody)
    )
)]
pub async fn admin_skill_version_block(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    set_version_blocked(&state, &admin, &skill_id, &version_id, req, true).await
}

/// Restores a blocked version.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/versions/{version_id}/unblock",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "Version unblocked", body = AdminSkillDetailResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "Version conflict or not blocked", body = ErrorBody)
    )
)]
pub async fn admin_skill_version_unblock(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    set_version_blocked(&state, &admin, &skill_id, &version_id, req, false).await
}

/// Transfers a skill to another `ACTIVE` user.
#[utoipa::path(
    patch,
    path = "/admin/api/skills/{id}/owner",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = AdminSkillOwnerUpdateRequest,
    responses(
        (status = 200, description = "Owner changed", body = AdminSkillDetailResponse),
        (status = 400, description = "Target is not an ACTIVE user", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_skill_owner_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
    ApiJson(req): ApiJson<AdminSkillOwnerUpdateRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    require_skill_admin(&admin)?;
    let login_id = req.owner_login_id.trim().to_ascii_lowercase();
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin owner change tx"))?;
    claim_skill_tx(&mut tx, &skill_id, req.version).await?;

    let (previous_owner, skill_name): (String, String) =
        sqlx::query_as("SELECT owner_id, name FROM skills WHERE id = ?")
            .bind(&skill_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup current owner"))?;
    let target = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM users WHERE login_id = ? AND status = 'ACTIVE'",
    )
    .bind(&login_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup new owner"))?;
    let Some((new_owner,)) = target else {
        return Err(ApiError::bad_request(
            "invalid_transfer_target",
            "New owner must be an ACTIVE user",
        ));
    };
    if new_owner == previous_owner {
        return Err(ApiError::bad_request(
            "invalid_transfer_target",
            "User already owns this skill",
        ));
    }

    sqlx::query("UPDATE skills SET owner_id = ? WHERE id = ?")
        .bind(&new_owner)
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("change skill owner"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "skill.owner_change",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&json!({ "fromUserId": previous_owner, "toUserId": new_owner })),
    )
    .await?;
    for (user_id, body) in [
        (
            &previous_owner,
            format!("{skill_name} 스킬의 소유자가 다른 사용자로 변경되었습니다."),
        ),
        (
            &new_owner,
            format!("{skill_name} 스킬의 소유자로 지정되었습니다."),
        ),
    ] {
        notify_tx(
            &mut tx,
            now_unix,
            user_id,
            "skill.owner_changed",
            "스킬 소유자가 변경되었습니다",
            &body,
            Some(&skill_ref(&skill_id, None)),
        )
        .await?;
    }
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit owner change"))?;

    load_skill_detail(&state, &skill_id, Some(&admin))
        .await
        .map(Json)
}

/// Soft-deletes a skill. Requires recent password re-authentication.
#[utoipa::path(
    delete,
    path = "/admin/api/skills/{id}",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 204, description = "Skill deleted"),
        (status = 400, description = "Missing reason", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden, CSRF failure, or reauth required", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody),
        (status = 409, description = "Version conflict", body = ErrorBody)
    )
)]
pub async fn admin_skill_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
    ApiJson(req): ApiJson<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    require_skill_admin(&admin)?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let reason = validate_mandatory_reason(req.reason.as_deref())?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin admin skill delete tx"))?;
    claim_skill_tx(&mut tx, &skill_id, req.version).await?;
    // Read before the deletion frees the name.
    let (owner_id, skill_name): (String, String) =
        sqlx::query_as("SELECT owner_id, name FROM skills WHERE id = ?")
            .bind(&skill_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup deleted skill"))?;

    let withdrawn =
        delete_skill_tx(&mut tx, now_unix, &skill_id, &admin.user_id, Some(&reason)).await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "skill.admin_delete",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason, "withdrawnVersionId": withdrawn })),
    )
    .await?;
    notify_tx(
        &mut tx,
        now_unix,
        &owner_id,
        "skill.deleted_by_admin",
        "스킬이 관리자에 의해 폐기되었습니다",
        &format!("{skill_name} 스킬이 폐기되었습니다. 사유: {reason}"),
        Some(&skill_ref(&skill_id, None)),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit admin skill delete"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes a skill inactive or active again. An inactive skill leaves the catalog and takes no new
/// installation or version; installed copies stay in use and whoever downloaded it can fetch it
/// again. The switch, its history step, the audit record and the owner's notification are written
/// in one transaction.
async fn set_skill_disabled(
    state: &AppState,
    admin: &AdminAuth,
    skill_id: &str,
    req: AdminEntityStateRequest,
    disable: bool,
) -> Result<(), ApiError> {
    require_skill_admin(admin)?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;
    let (from, to, action, step, title, verb) = if disable {
        (
            "ACTIVE",
            "DISABLED",
            "skill.disable",
            ReviewAction::Disabled,
            "스킬이 비활성화되었습니다",
            "비활성화",
        )
    } else {
        (
            "DISABLED",
            "ACTIVE",
            "skill.enable",
            ReviewAction::Enabled,
            "스킬이 활성화되었습니다",
            "활성화",
        )
    };
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill state tx"))?;
    claim_skill_tx(&mut tx, skill_id, req.version).await?;
    let (status, owner_id, name): (String, String, String) =
        sqlx::query_as("SELECT status, owner_id, name FROM skills WHERE id = ?")
            .bind(skill_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("read skill state"))?;
    if status != from {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "The skill is not in a state that allows this",
        ));
    }
    sqlx::query("UPDATE skills SET status = ? WHERE id = ?")
        .bind(to)
        .bind(skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update skill state"))?;
    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: None,
            action: step,
            scope: None,
            reason: Some(&reason),
            actor_id: Some(&admin.user_id),
        },
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        action,
        "skill",
        Some(skill_id),
        None,
        "SUCCESS",
        Some(&json!({ "reason": reason })),
    )
    .await?;
    if owner_id != admin.user_id {
        notify_tx(
            &mut tx,
            now_unix,
            &owner_id,
            action,
            title,
            &format!("{name} 스킬이 {verb}되었습니다. 사유: {reason}"),
            Some(&skill_ref(skill_id, None)),
        )
        .await?;
    }
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill state"))?;
    Ok(())
}

#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/disable",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = AdminEntityStateRequest,
    responses(
        (status = 204, description = "Skill made inactive"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody),
        (status = 409, description = "Version conflict or already inactive", body = ErrorBody)
    )
)]
pub async fn admin_skill_disable(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
    ApiJson(req): ApiJson<AdminEntityStateRequest>,
) -> Result<StatusCode, ApiError> {
    set_skill_disabled(&state, &admin, &skill_id, req, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/enable",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = AdminEntityStateRequest,
    responses(
        (status = 204, description = "Skill active again"),
        (status = 400, description = "Reason required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody),
        (status = 409, description = "Version conflict or not inactive", body = ErrorBody)
    )
)]
pub async fn admin_skill_enable(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
    ApiJson(req): ApiJson<AdminEntityStateRequest>,
) -> Result<StatusCode, ApiError> {
    set_skill_disabled(&state, &admin, &skill_id, req, false).await?;
    Ok(StatusCode::NO_CONTENT)
}
