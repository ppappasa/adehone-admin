//! Admin console skill governance (`/admin/api/skills*`, `/admin/api/skill-shares*`).
//!
//! Every handler requires `SystemAdmin` or `SkillAdmin`. Mutations claim the row's optimistic lock
//! with their first statement, then validate and audit inside the same transaction.

use std::sync::Arc;

use adehone_crypto::{decrypt_content, skill_aad, WrappedKey};
use adehone_domain::{
    format_unix_utc, validate_mandatory_reason, AdminRole, DelegateKind, UserStatus,
};
use adehone_skill_package::limits::SKILLS_PREFIX;
use adehone_skill_package::tar_ustar::parse_gzip_ustar;
use adehone_skill_package::{classify_bytes, sha256_hex, BundleManifest, FileClassification};
use axum::extract::{Path, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, Transaction};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::handlers::notifications::{notify_tx, skill_ref, version_label_tx};
use crate::pagination::{decode_cursor, encode_cursor, parse_choice, parse_timestamp, PAGE_SIZE};
use crate::skill_review::{delete_skill_tx, record_review_tx, ReviewAction, ReviewEntry};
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
    version: i64,
    created_at: String,
    deleted_at: Option<String>,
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
            } else {
                ApiSkillStatus::Active
            },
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
       s.version, s.created_at, s.deleted_at, s.contribution_policy,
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
struct ShareRow {
    id: String,
    skill_id: String,
    skill_name: String,
    skill_deleted_at: Option<String>,
    pinned_version_id: Option<String>,
    created_by: String,
    created_by_login_id: String,
    version: i64,
    expires_at: Option<String>,
    revoked_at: Option<String>,
    created_at: String,
}

impl ShareRow {
    fn into_dto(self, now_unix: i64) -> AdminSkillShareDto {
        // `expires_at` is stored as Unix seconds; `revoked_at` is already formatted.
        let expires_unix = self.expires_at.and_then(|s| s.parse::<i64>().ok());
        let state = if self.revoked_at.is_some() {
            ApiSkillShareState::Revoked
        } else if self.skill_deleted_at.is_some() {
            ApiSkillShareState::SkillDeleted
        } else if expires_unix.is_some_and(|ts| ts <= now_unix) {
            ApiSkillShareState::Expired
        } else {
            ApiSkillShareState::Active
        };
        AdminSkillShareDto {
            id: self.id,
            skill_id: self.skill_id,
            skill_name: self.skill_name,
            pinned_version_id: self.pinned_version_id,
            created_by: self.created_by,
            created_by_login_id: self.created_by_login_id,
            state,
            version: self.version,
            expires_at: expires_unix.map(format_unix_utc),
            revoked_at: self.revoked_at,
            created_at: self.created_at,
        }
    }
}

const SHARE_SELECT: &str = r#"
SELECT sh.id, sh.skill_id, s.name AS skill_name, s.deleted_at AS skill_deleted_at,
       sh.pinned_version_id, sh.created_by, u.login_id AS created_by_login_id,
       sh.version, sh.expires_at, sh.revoked_at, sh.created_at
FROM skill_shares sh
JOIN skills s ON s.id = sh.skill_id
JOIN users u ON u.id = sh.created_by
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
    created_at: String,
}

impl VersionRow {
    fn into_dto(self, owner_id: &str) -> Result<AdminSkillVersionDto, ApiError> {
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
            auto_rejection: self
                .scan_findings_json
                .as_deref()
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
            created_at: self.created_at,
        })
    }
}

async fn load_skill_detail(
    state: &AppState,
    skill_id: &str,
) -> Result<AdminSkillDetailResponse, ApiError> {
    let skill = sqlx::query_as::<_, SkillRow>(&format!("{SKILL_SELECT} WHERE s.id = ?"))
        .bind(skill_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("admin skill lookup"))?
        .ok_or_else(ApiError::not_found)?;

    let versions = sqlx::query_as::<_, VersionRow>(
        r#"SELECT v.id, v.status, v.version, v.block_reason, v.reject_reason,
                  CASE WHEN p.status = 'DELETED' THEN NULL ELSE p.login_id END
                    AS published_by_login_id,
                  v.published_by, v.reject_source, v.scan_findings_json, v.version_number,
                  v.base_version_id,
                  v.bundle_digest, v.archive_sha256, v.compressed_bytes, v.manifest_json,
                  v.release_notes, v.created_at
           FROM skill_versions v
           LEFT JOIN users p ON p.id = v.published_by
           WHERE v.skill_id = ?
           ORDER BY v.created_at DESC, v.id DESC"#,
    )
    .bind(skill_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin skill versions"))?
    .into_iter()
    .map(|row| row.into_dto(&skill.owner_id))
    .collect::<Result<Vec<_>, _>>()?;

    let now_unix = state.clock.now_unix();
    let shares = sqlx::query_as::<_, ShareRow>(&format!(
        "{SHARE_SELECT} WHERE sh.skill_id = ? ORDER BY sh.created_at DESC, sh.id DESC"
    ))
    .bind(skill_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin skill shares"))?
    .into_iter()
    .map(|row| row.into_dto(now_unix))
    .collect();

    let mut skill: AdminSkillSummaryDto = skill.into();
    skill.stats = crate::skill_catalog::load_stats(&state.db, now_unix)
        .await?
        .remove(&skill.id)
        .unwrap_or_else(crate::skill_catalog::empty_stats);

    Ok(AdminSkillDetailResponse {
        skill,
        versions,
        shares,
    })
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

    load_skill_detail(state, skill_id).await.map(Json)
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
    /// Shares the version with the chosen scope.
    Approve {
        scope: ApiSkillScope,
    },
    Reject {
        reason: String,
    },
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
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill decision tx"))?;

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
    .map_err(|_| ApiError::internal("lookup pending version"))?;
    let Some((status, owner_status, owner_id, published_by, skill_name)) = current else {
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

    let (step, audit_action, scope, reason) = match &decision {
        Decision::Approve { scope } => {
            if owner_status != "ACTIVE" {
                return Err(ApiError::conflict(
                    "owner_not_active",
                    "The skill owner is not an ACTIVE user",
                ));
            }
            let scope = match scope {
                ApiSkillScope::Org => "org",
            };
            // The next number among this skill's approved versions; rejections and retention
            // deletions never renumber it (design 8).
            sqlx::query(
                r#"UPDATE skill_versions
                   SET status = 'ACTIVE', approved_at = ?1,
                       version_number = (SELECT COALESCE(MAX(version_number), 0) + 1
                                         FROM skill_versions WHERE skill_id = ?2)
                   WHERE id = ?3"#,
            )
            .bind(format_unix_utc(now_unix))
            .bind(skill_id)
            .bind(version_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("approve version"))?;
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
            sqlx::query("UPDATE skills SET visibility = ? WHERE id = ?")
                .bind(scope)
                .bind(skill_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("set sharing scope"))?;
            (
                ReviewAction::Approved,
                "skill.version_approve",
                Some(scope),
                None,
            )
        }
        Decision::Reject { reason } => {
            sqlx::query(
                r#"UPDATE skill_versions
                   SET status = 'REJECTED', reject_reason = ?, closed_at = ?
                   WHERE id = ?"#,
            )
            .bind(reason)
            .bind(format_unix_utc(now_unix))
            .bind(version_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reject version"))?;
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
            scope,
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
        Some(&json!({ "skillId": skill_id, "scope": scope, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill decision"))?;

    let detail = load_skill_detail(state, skill_id).await?;
    Ok(Json(for_viewer(admin, detail)))
}

#[derive(Debug, Deserialize)]
pub struct AdminSkillsQuery {
    pub q: Option<String>,
    pub status: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AdminSkillFileQuery {
    pub skill: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AdminSharesQuery {
    /// `active`, `expired` or `revoked`, in the same order of states as the rows.
    pub state: Option<String>,
    /// Skill name or creator login ID contains this text.
    pub q: Option<String>,
    /// Earliest and latest creation time, `YYYY-MM-DDTHH:MM:SSZ`.
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<String>,
}

/// The share list's filters; the list and its total share them. `?5` is now in Unix seconds,
/// since `expires_at` holds Unix seconds as text.
const SHARE_FILTERS: &str = r#"(?1 IS NULL
                  OR (?1 = 'revoked' AND sh.revoked_at IS NOT NULL)
                  OR (?1 = 'active' AND sh.revoked_at IS NULL AND s.deleted_at IS NULL
                      AND (sh.expires_at IS NULL OR CAST(sh.expires_at AS INTEGER) > ?5))
                  OR (?1 = 'expired' AND sh.revoked_at IS NULL AND s.deleted_at IS NULL
                      AND sh.expires_at IS NOT NULL AND CAST(sh.expires_at AS INTEGER) <= ?5))
             AND (?2 IS NULL OR LOWER(s.name) LIKE ?2 OR LOWER(u.login_id) LIKE ?2)
             AND (?3 IS NULL OR sh.created_at >= ?3)
             AND (?4 IS NULL OR sh.created_at <= ?4)"#;

/// Lists skills, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/skills",
    tag = "admin-skills",
    params(
        ("q" = Option<String>, Query, description = "Case-insensitive bundle name search"),
        ("status" = Option<String>, Query, description = "`ACTIVE` or `DELETED`; all when omitted"),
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
    require_skill_admin(&admin)?;
    let status = query.status.as_deref().filter(|s| !s.is_empty());
    if !matches!(status, None | Some("ACTIVE" | "DELETED")) {
        return Err(ApiError::bad_request(
            "validation_error",
            "status must be ACTIVE or DELETED",
        ));
    }
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let (after_created, after_id) = decode_cursor(query.cursor.as_deref())?;

    let mut rows = sqlx::query_as::<_, SkillRow>(&format!(
        r#"{SKILL_SELECT}
           WHERE (?1 IS NULL OR LOWER(s.name) LIKE ?1)
             AND (?2 IS NULL
                  OR (?2 = 'ACTIVE' AND s.deleted_at IS NULL)
                  OR (?2 = 'DELETED' AND s.deleted_at IS NOT NULL))
             AND (?3 IS NULL OR s.created_at < ?3 OR (s.created_at = ?3 AND s.id < ?4))
           ORDER BY s.created_at DESC, s.id DESC
           LIMIT 51"#
    ))
    .bind(&q_like)
    .bind(status)
    .bind(&after_created)
    .bind(&after_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin list skills"))?;
    let (total,): (i64,) = sqlx::query_as(
        r#"SELECT COUNT(*) FROM skills s
           JOIN users u ON u.id = s.owner_id
           WHERE (?1 IS NULL OR LOWER(s.name) LIKE ?1)
             AND (?2 IS NULL
                  OR (?2 = 'ACTIVE' AND s.deleted_at IS NULL)
                  OR (?2 = 'DELETED' AND s.deleted_at IS NOT NULL))"#,
    )
    .bind(&q_like)
    .bind(status)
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
    let items = rows
        .into_iter()
        .map(|row| {
            let mut dto: AdminSkillSummaryDto = row.into();
            if let Some(found) = stats.remove(&dto.id) {
                dto.stats = found;
            }
            dto
        })
        .collect();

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
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_skills_summary(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSkillCountsResponse>, ApiError> {
    require_skill_admin(&admin)?;
    let (total, approved, versions, blocked): (i64, i64, i64, i64) = sqlx::query_as(
        r#"SELECT COUNT(*),
                  COALESCE(SUM(EXISTS(SELECT 1 FROM skill_versions v
                                      WHERE v.skill_id = s.id
                                        AND v.status IN ('ACTIVE', 'BLOCKED'))), 0),
                  COALESCE(SUM((SELECT COUNT(*) FROM skill_versions v
                                WHERE v.skill_id = s.id)), 0),
                  COALESCE(SUM((SELECT COUNT(*) FROM skill_versions v
                                WHERE v.skill_id = s.id AND v.status = 'BLOCKED')), 0)
           FROM skills s
           WHERE s.deleted_at IS NULL"#,
    )
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count skills"))?;
    let count = |n: i64| n.max(0) as u64;
    Ok(Json(AdminSkillCountsResponse {
        total: count(total),
        approved: count(approved),
        versions: count(versions),
        blocked_versions: count(blocked),
    }))
}

/// Returns a skill with its versions, bundled file inventory, and share links (no file contents).
#[utoipa::path(
    get,
    path = "/admin/api/skills/{id}",
    tag = "admin-skills",
    params(("id" = String, Path, description = "Skill package ID")),
    responses(
        (status = 200, description = "Skill detail", body = AdminSkillDetailResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody)
    )
)]
pub async fn admin_skill_detail(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(skill_id): Path<String>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    admin.require_decider(DelegateKind::Skill)?;
    let detail = load_skill_detail(&state, &skill_id).await?;
    if !admin.manages(DelegateKind::Skill)
        && (detail.skill.status != ApiSkillStatus::Active
            || detail.skill.pending_version_count == 0)
    {
        return Err(deputy_pending_only());
    }
    Ok(Json(for_viewer(&admin, detail)))
}

fn deputy_pending_only() -> ApiError {
    ApiError::forbidden(
        "forbidden",
        "A deputy approver sees pending share requests only",
    )
}

/// Share links are not part of a share request, so deputies do not see them.
fn for_viewer(admin: &AdminAuth, mut detail: AdminSkillDetailResponse) -> AdminSkillDetailResponse {
    if !admin.manages(DelegateKind::Skill) {
        detail.shares.clear();
    }
    detail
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
    admin.require_decider(DelegateKind::Skill)?;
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
    if !admin.manages(DelegateKind::Skill) && status != "PENDING" {
        return Err(deputy_pending_only());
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
    Json(req): Json<AdminSkillApproveRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    admin.require_decider(DelegateKind::Skill)?;
    let scope = match req.scope.as_deref() {
        None | Some("org") => ApiSkillScope::Org,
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
        Decision::Approve { scope },
    )
    .await
}

/// Rejects a pending share request with a reason the owner can read.
#[utoipa::path(
    post,
    path = "/admin/api/skills/{id}/versions/{version_id}/reject",
    tag = "admin-skills",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    request_body = AdminStateTransitionRequest,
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
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<Json<AdminSkillDetailResponse>, ApiError> {
    admin.require_decider(DelegateKind::Skill)?;
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    decide_version(
        &state,
        &admin,
        &skill_id,
        &version_id,
        req.version,
        Decision::Reject { reason },
    )
    .await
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
    Json(req): Json<AdminStateTransitionRequest>,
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
    Json(req): Json<AdminStateTransitionRequest>,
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
    Json(req): Json<AdminSkillOwnerUpdateRequest>,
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

    load_skill_detail(&state, &skill_id).await.map(Json)
}

/// Soft-deletes a skill and revokes its share links. Requires recent password re-authentication.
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
    Json(req): Json<AdminStateTransitionRequest>,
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

/// Lists share links across all skills, newest first.
#[utoipa::path(
    get,
    path = "/admin/api/skill-shares",
    tag = "admin-skills",
    params(
        ("state" = Option<String>, Query, description = "`active`, `expired` or `revoked`"),
        ("q" = Option<String>, Query, description = "Skill name or creator login ID contains this text, ignoring case"),
        ("from" = Option<String>, Query, description = "Earliest creation time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("to" = Option<String>, Query, description = "Latest creation time, `YYYY-MM-DDTHH:MM:SSZ`"),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")
    ),
    responses(
        (status = 200, description = "Paginated share links", body = AdminSkillShareListResponse),
        (status = 400, description = "Invalid cursor", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_skill_shares_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<AdminSharesQuery>,
) -> Result<Json<AdminSkillShareListResponse>, ApiError> {
    require_skill_admin(&admin)?;
    let share_state = parse_choice(
        query.state.as_deref(),
        &["active", "expired", "revoked"],
        "state",
    )?;
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));
    let from = parse_timestamp(query.from.as_deref())?;
    let to = parse_timestamp(query.to.as_deref())?;
    let now_unix = state.clock.now_unix();
    let (after_created, after_id) = decode_cursor(query.cursor.as_deref())?;
    let mut rows = sqlx::query_as::<_, ShareRow>(&format!(
        r#"{SHARE_SELECT}
           WHERE {SHARE_FILTERS}
             AND (?6 IS NULL OR sh.created_at < ?6 OR (sh.created_at = ?6 AND sh.id < ?7))
           ORDER BY sh.created_at DESC, sh.id DESC
           LIMIT 51"#
    ))
    .bind(share_state)
    .bind(&q_like)
    .bind(from)
    .bind(to)
    .bind(now_unix)
    .bind(&after_created)
    .bind(&after_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin list shares"))?;
    let (total,): (i64,) = sqlx::query_as(&format!(
        r#"SELECT COUNT(*) FROM skill_shares sh
           JOIN skills s ON s.id = sh.skill_id
           JOIN users u ON u.id = sh.created_by
           WHERE {SHARE_FILTERS}"#
    ))
    .bind(share_state)
    .bind(&q_like)
    .bind(from)
    .bind(to)
    .bind(now_unix)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("admin count shares"))?;

    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_cursor(&row.created_at, &row.id));

    Ok(Json(AdminSkillShareListResponse {
        items: rows.into_iter().map(|row| row.into_dto(now_unix)).collect(),
        next_cursor,
        total: total.max(0) as u64,
    }))
}

/// Counts share links by state for the share link screen's summary, over every link.
#[utoipa::path(
    get,
    path = "/admin/api/skill-shares/summary",
    tag = "admin-skills",
    responses(
        (status = 200, description = "Share link counts", body = AdminSkillShareCountsResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin or SkillAdmin", body = ErrorBody)
    )
)]
pub async fn admin_skill_shares_summary(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<AdminSkillShareCountsResponse>, ApiError> {
    require_skill_admin(&admin)?;
    let now_unix = state.clock.now_unix();
    // The same order of states as the list rows (`ShareRow::into_dto`); `expires_at` holds Unix
    // seconds as text.
    let (total, active, expired, revoked): (i64, i64, i64, i64) = sqlx::query_as(
        r#"SELECT COUNT(*),
                  COALESCE(SUM(sh.revoked_at IS NULL AND s.deleted_at IS NULL
                               AND (sh.expires_at IS NULL
                                    OR CAST(sh.expires_at AS INTEGER) > ?1)), 0),
                  COALESCE(SUM(sh.revoked_at IS NULL AND s.deleted_at IS NULL
                               AND sh.expires_at IS NOT NULL
                               AND CAST(sh.expires_at AS INTEGER) <= ?1), 0),
                  COALESCE(SUM(sh.revoked_at IS NOT NULL), 0)
           FROM skill_shares sh
           JOIN skills s ON s.id = sh.skill_id"#,
    )
    .bind(now_unix)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("count share links"))?;
    let count = |n: i64| n.max(0) as u64;
    Ok(Json(AdminSkillShareCountsResponse {
        total: count(total),
        active: count(active),
        expired: count(expired),
        revoked: count(revoked),
    }))
}

/// Revokes a share link.
#[utoipa::path(
    delete,
    path = "/admin/api/skill-shares/{share_id}",
    tag = "admin-skills",
    params(("share_id" = String, Path, description = "Share link ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 204, description = "Share link revoked"),
        (status = 400, description = "Missing reason", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Forbidden or CSRF failure", body = ErrorBody),
        (status = 404, description = "Share link not found", body = ErrorBody),
        (status = 409, description = "Version conflict or already revoked", body = ErrorBody)
    )
)]
pub async fn admin_skill_share_revoke(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(share_id): Path<String>,
    Json(req): Json<AdminStateTransitionRequest>,
) -> Result<StatusCode, ApiError> {
    require_skill_admin(&admin)?;
    let reason = validate_mandatory_reason(req.reason.as_deref())?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin admin share revoke tx"))?;
    let claimed =
        sqlx::query("UPDATE skill_shares SET version = version + 1 WHERE id = ? AND version = ?")
            .bind(&share_id)
            .bind(req.version)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("claim share"))?;
    let current = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT skill_id, revoked_at FROM skill_shares WHERE id = ?",
    )
    .bind(&share_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup share"))?;
    let Some((skill_id, revoked_at)) = current else {
        return Err(ApiError::not_found());
    };
    if claimed.rows_affected() == 0 {
        return Err(version_conflict());
    }
    if revoked_at.is_some() {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Share link is already revoked",
        ));
    }

    sqlx::query("UPDATE skill_shares SET revoked_at = ? WHERE id = ?")
        .bind(&now_iso)
        .bind(&share_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("admin revoke share"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "skill_share.admin_revoke",
        "skill_share",
        Some(&share_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit admin share revoke"))?;
    Ok(StatusCode::NO_CONTENT)
}
