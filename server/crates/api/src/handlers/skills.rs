use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderName, HeaderValue, CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use synapse_lab_crypto::{
    decrypt_content, encrypt_content, generate_content_key, generate_prefixed_id, skill_aad,
    WrappedKey,
};
use synapse_lab_domain::format_unix_utc;
use synapse_lab_skill_package::limits::MAX_COMPRESSED_BYTES;
use synapse_lab_skill_package::naming::validate_bundle_name;
use synapse_lab_skill_package::{sha256_hex, verify_bundle, ExpectedReservation};

use crate::auth_extractors::{record_audit_tx, SkillAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::handlers::groups::{load_skill_allowed_groups, load_version_group_reviews};
use crate::handlers::notifications::{notify_tx, skill_ref};
use crate::idempotency::{
    extract_idempotency_key, hash_json_payload, lookup_idempotency, IDEMPOTENCY_TTL_SECONDS,
};
use crate::pagination::{decode_sorted_cursor, encode_cursor, encode_sorted_cursor, PAGE_SIZE};
use crate::secret_scan::{load_rules, scan_archive, summarize, ScanFailure};
use crate::skill_catalog::{empty_stats, load_stats, record_download_tx};
use crate::skill_review::{
    deletion_pending, deletion_status_from_db, has_approved_version, has_pending_deletion_request,
    has_pending_version, has_published_version, holds_skill, is_skill_disabled,
    is_version_visible_to_user, record_review_tx, review_pending, skill_disabled,
    version_visible_sql, ReviewAction, ReviewEntry,
};
use crate::state::AppState;

const UPLOAD_RESERVATION_TTL_SECONDS: i64 = 30 * 60; // 30 minutes

fn temp_upload_aad(upload_id: &str) -> Vec<u8> {
    format!("adehone:v1:skill-upload:{upload_id}").into_bytes()
}

#[derive(Debug, Deserialize)]
pub struct SkillsCatalogQuery {
    pub q: Option<String>,
    pub cursor: Option<String>,
    pub mine: Option<String>,
    pub sort: Option<String>,
}

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: String,
    skill_id: String,
    bundle_digest: String,
    archive_sha256: String,
    compressed_bytes: i64,
    manifest_json: String,
    release_notes: Option<String>,
    status: String,
    reject_reason: Option<String>,
    created_at: String,
    version_number: Option<i64>,
    publisher_id: Option<String>,
    publisher_login_id: Option<String>,
    publisher_name: Option<String>,
    base_version_id: Option<String>,
    scan_findings_json: Option<String>,
    reject_source: Option<String>,
    target_scope: String,
}

const VERSION_SELECT: &str = r#"
SELECT id, skill_id, bundle_digest, archive_sha256, compressed_bytes, manifest_json,
       release_notes, status, reject_reason, created_at, version_number,
       published_by AS publisher_id,
       (SELECT login_id FROM users WHERE id = skill_versions.published_by) AS publisher_login_id,
       (SELECT name FROM users WHERE id = skill_versions.published_by) AS publisher_name,
       base_version_id, scan_findings_json, reject_source, target_scope
FROM skill_versions
"#;

fn version_status(raw: &str) -> Result<ApiSkillVersionStatus, ApiError> {
    ApiSkillVersionStatus::from_db_str(raw)
        .ok_or_else(|| ApiError::internal("unknown skill version status"))
}

impl VersionRow {
    /// The rejection reason is only for the version's publisher.
    fn into_dto(
        self,
        caller_id: &str,
        group_reviews: Vec<SkillVersionGroupReviewDto>,
    ) -> Result<SkillVersionDto, ApiError> {
        let for_owner = self.publisher_id.as_deref() == Some(caller_id);
        let status = version_status(&self.status)?;
        // Findings belong to the publisher only. A system rejection carries the rejection; any
        // other version carries the warnings of `warn` rules until it is approved (5.13).
        let findings = self.scan_findings_json.as_deref().filter(|_| for_owner);
        let system_rejected = self.reject_source.as_deref() == Some("system");
        let approved = matches!(
            status,
            ApiSkillVersionStatus::Active | ApiSkillVersionStatus::Blocked
        );
        let target_scope = ApiSkillScope::from_db_str(&self.target_scope);
        Ok(SkillVersionDto {
            status,
            version_number: self.version_number.map(|n| n.max(0) as u32),
            publisher: self.publisher_id.map(|id| SkillPersonDto {
                id,
                login_id: self.publisher_login_id.unwrap_or_default(),
                name: self.publisher_name.unwrap_or_default(),
            }),
            base_version_id: self.base_version_id,
            rejection_reason: self.reject_reason.filter(|_| for_owner),
            auto_rejection: findings
                .filter(|_| system_rejected)
                .and_then(|json| serde_json::from_str(json).ok()),
            scan_warnings: findings
                .filter(|_| !system_rejected && !approved)
                .and_then(|json| serde_json::from_str(json).ok()),
            target_scope,
            group_reviews,
            id: self.id,
            skill_id: self.skill_id,
            bundle_digest: self.bundle_digest,
            archive_sha256: self.archive_sha256,
            compressed_bytes: self.compressed_bytes.max(0) as u64,
            manifest: serde_json::from_str(&self.manifest_json).unwrap_or(Value::Null),
            release_notes: self.release_notes,
            created_at: self.created_at,
        })
    }
}

fn version_blocked() -> ApiError {
    ApiError::forbidden(
        "version_blocked",
        "This skill version has been blocked by an administrator",
    )
}

fn version_not_approved() -> ApiError {
    ApiError::forbidden(
        "version_not_approved",
        "This skill version has not been approved for sharing",
    )
}

/// Content and keys are issued for `ACTIVE` versions only. An unapproved version does not exist
/// for anyone but its publisher; not even the skill's owner sees a contribution before it is
/// approved (ADR-0017).
fn require_distributable(status: &str, is_publisher: bool) -> Result<(), ApiError> {
    match version_status(status)? {
        ApiSkillVersionStatus::Active => Ok(()),
        ApiSkillVersionStatus::Blocked => Err(version_blocked()),
        _ if is_publisher => Err(version_not_approved()),
        _ => Err(ApiError::not_found()),
    }
}

/// Lists and searches skills with an approved version. `mine=true` lists the caller's own skills
/// in any review state.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/skills",
    tag = "synapse-lab-sharing",
    params(
        ("q" = Option<String>, Query, description = "Case-insensitive bundle name search"),
        ("mine" = Option<bool>, Query, description = "Only the caller's skills, including unapproved ones"),
        ("sort" = Option<String>, Query, description = "`recent` (default, newest first), `popular` (by `popularityRank`) or `name`. A `cursor` only works with the `sort` it came from"),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")
    ),
    responses(
        (status = 403, description = "Skill access is switched off (`skill_access_denied`)", body = ErrorBody),
        (status = 200, description = "Paginated skill catalog", body = SkillListResponse),
        (status = 422, description = "Unknown `sort`, or a `cursor` from another `sort` (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_skills_list(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Query(query): Query<SkillsCatalogQuery>,
) -> Result<Json<SkillListResponse>, ApiError> {
    let mine = match query.mine.as_deref() {
        None | Some("" | "false") => false,
        Some("true") => true,
        Some(_) => {
            return Err(ApiError::bad_request(
                "validation_error",
                "mine must be true or false",
            ))
        }
    };
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));

    let sort = match query.sort.as_deref() {
        None | Some("" | "recent") => "recent",
        Some("popular") => "popular",
        Some("name") => "name",
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                "sort must be recent, popular or name",
            ))
        }
    };
    let cursor = decode_sorted_cursor(query.cursor.as_deref(), sort)?;

    let vis_v = version_visible_sql("s", "v", "?3");
    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        ),
    >(&format!(
        r#"SELECT s.id, s.name, s.owner_id, s.visibility, s.created_at, s.contribution_policy,
                  COALESCE(u.login_id, ''), COALESCE(u.name, '')
           FROM skills s
           LEFT JOIN users u ON u.id = s.owner_id
           WHERE s.deleted_at IS NULL
             AND (s.status = 'ACTIVE' OR ?2 IS NOT NULL)
             AND (?1 IS NULL OR LOWER(s.name) LIKE ?1)
             AND CASE
                   WHEN ?2 IS NULL THEN EXISTS (
                     SELECT 1 FROM skill_versions v
                     WHERE v.skill_id = s.id AND v.status IN ('ACTIVE', 'BLOCKED')
                       AND (s.owner_id = ?3 OR {vis_v}))
                   ELSE s.owner_id = ?2
                        OR EXISTS (SELECT 1 FROM skill_versions p
                                   WHERE p.skill_id = s.id AND p.published_by = ?2)
                 END"#
    ))
    .bind(&q_like)
    .bind(mine.then_some(auth.user_id.as_str()))
    .bind(&auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list skills"))?;

    // The catalog is small, so every sort is applied in memory over the filtered rows. Each row
    // gets a sort key; `recent` runs newest first, the others ascending.
    let mut stats = load_stats(&state.db, state.clock.now_unix()).await?;
    let mut keyed: Vec<(String, _)> = rows
        .into_iter()
        .map(|row| {
            let key = match sort {
                "popular" => {
                    let rank = stats
                        .get(&row.0)
                        .and_then(|s| s.popularity_rank)
                        .unwrap_or(u32::MAX);
                    format!("{rank:010}|{}", row.4)
                }
                "name" => row.1.to_lowercase(),
                _ => row.4.clone(),
            };
            (key, row)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1 .0.cmp(&b.1 .0)));
    if sort == "recent" {
        keyed.reverse();
    }
    if let Some((cursor_key, cursor_id)) = &cursor {
        keyed.retain(|(key, row)| {
            let order = key
                .as_str()
                .cmp(cursor_key.as_str())
                .then_with(|| row.0.as_str().cmp(cursor_id.as_str()));
            if sort == "recent" {
                order.is_lt()
            } else {
                order.is_gt()
            }
        });
    }

    let has_more = keyed.len() > PAGE_SIZE;
    let mut items = Vec::with_capacity(keyed.len().min(PAGE_SIZE));
    let mut last_key = None;
    for (key, (id, name, owner_id, visibility, created_at, policy, owner_login, owner_name)) in
        keyed.into_iter().take(PAGE_SIZE)
    {
        last_key = Some(key);
        let latest_vis = version_visible_sql("s", "v", "?2");
        let latest = sqlx::query_as::<_, (String, String, Option<i64>, Option<String>)>(&format!(
            r#"SELECT v.id, v.manifest_json, v.version_number, v.approved_at
               FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               WHERE v.skill_id = ?1 AND v.status = 'ACTIVE'
                 AND (s.owner_id = ?2 OR {latest_vis})
               ORDER BY v.version_number DESC, v.created_at DESC, v.id DESC
               LIMIT 1"#
        ))
        .bind(&id)
        .bind(&auth.user_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("latest skill version"))?;

        let (latest_version_id, latest_version_number, description, updated_at) = match latest {
            Some((ver_id, manifest_json, number, approved_at)) => {
                let desc = serde_json::from_str::<Value>(&manifest_json)
                    .ok()
                    .and_then(|v| {
                        v.get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                (
                    Some(ver_id),
                    number.map(|n| n.max(0) as u32),
                    desc,
                    approved_at.unwrap_or_else(|| created_at.clone()),
                )
            }
            None => (None, None, None, created_at.clone()),
        };

        let allowed_groups = if visibility == "groups" {
            load_skill_allowed_groups(&state.db, &id).await?
        } else {
            Vec::new()
        };

        let latest_request = if mine {
            latest_request(&state, &id, &auth.user_id).await?
        } else {
            None
        };

        items.push(SkillSummaryDto {
            owner: SkillPersonDto {
                id: owner_id.clone(),
                login_id: owner_login,
                name: owner_name,
            },
            contribution_policy: policy_from_db(&policy)?,
            latest_version_number,
            updated_at,
            stats: stats.remove(&id).unwrap_or_else(empty_stats),
            id,
            name,
            owner_id,
            visibility,
            allowed_groups,
            latest_version_id,
            description,
            created_at,
            latest_request,
        });
    }

    let next_cursor = if has_more {
        items.last().zip(last_key).map(|(s, key)| {
            if sort == "recent" {
                encode_cursor(&s.created_at, &s.id)
            } else {
                encode_sorted_cursor(sort, &key, &s.id)
            }
        })
    } else {
        None
    };

    Ok(Json(SkillListResponse { items, next_cursor }))
}

fn policy_to_db(policy: ApiContributionPolicy) -> &'static str {
    match policy {
        ApiContributionPolicy::OwnerOnly => "owner_only",
        ApiContributionPolicy::Open => "open",
    }
}

fn invalid_base_version() -> ApiError {
    ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_base_version",
        "baseVersionId is not a version of this skill",
    )
}

/// The base must be a version of the skill that the caller may know about: an approved one or one
/// they published. Anything else looks like an unknown id, so nothing is revealed.
async fn check_base_version(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    skill_id: &str,
    base_version_id: &str,
    caller_id: &str,
) -> Result<(), ApiError> {
    let (found,): (bool,) = sqlx::query_as(
        r#"SELECT EXISTS(SELECT 1 FROM skill_versions
                         WHERE id = ?1 AND skill_id = ?2
                           AND (status IN ('ACTIVE', 'BLOCKED') OR published_by = ?3))"#,
    )
    .bind(base_version_id)
    .bind(skill_id)
    .bind(caller_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|_| ApiError::internal("check base version"))?;
    if found {
        Ok(())
    } else {
        Err(invalid_base_version())
    }
}

fn policy_from_db(raw: &str) -> Result<ApiContributionPolicy, ApiError> {
    match raw {
        "owner_only" => Ok(ApiContributionPolicy::OwnerOnly),
        "open" => Ok(ApiContributionPolicy::Open),
        _ => Err(ApiError::internal("unknown contribution policy")),
    }
}

/// The newest version the caller may know about: an approved one, or one the caller published. A
/// contribution waiting for approval is not the owner's to see.
async fn latest_request(
    state: &AppState,
    skill_id: &str,
    caller_id: &str,
) -> Result<Option<SkillRequestDto>, ApiError> {
    sqlx::query_as::<_, (String, String, Option<String>, String)>(
        r#"SELECT id, status,
                  CASE WHEN published_by = ?2 THEN reject_reason END, created_at
           FROM skill_versions
           WHERE skill_id = ?1 AND (status IN ('ACTIVE', 'BLOCKED') OR published_by = ?2)
           ORDER BY created_at DESC, rowid DESC
           LIMIT 1"#,
    )
    .bind(skill_id)
    .bind(caller_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("latest share request"))?
    .map(|(version_id, status, rejection_reason, requested_at)| {
        Ok(SkillRequestDto {
            status: version_status(&status)?,
            version_id,
            rejection_reason,
            requested_at,
        })
    })
    .transpose()
}

/// Returns skill details and versions (with manifest).
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/skills/{id}",
    tag = "synapse-lab-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    responses(
        (status = 403, description = "Skill access is switched off (`skill_access_denied`)", body = ErrorBody),
        (status = 200, description = "Skill details", body = SkillDetailResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_detail(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path(skill_id): Path<String>,
) -> Result<Json<SkillDetailResponse>, ApiError> {
    #[allow(clippy::type_complexity)]
    let skill_row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        ),
    >(
        r#"SELECT s.id, s.name, s.owner_id, s.visibility, s.created_at, s.contribution_policy,
                  COALESCE(u.login_id, ''), COALESCE(u.name, '')
           FROM skills s
           LEFT JOIN users u ON u.id = s.owner_id
           WHERE s.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill detail lookup"))?;

    let Some((id, name, owner_id, visibility, created_at, policy, owner_login, owner_name)) =
        skill_row
    else {
        return Err(ApiError::not_found());
    };

    let can_manage = owner_id == auth.user_id;
    // An inactive skill is shown only to those who already have it or published a version.
    let disabled = is_skill_disabled(&state.db, &id).await?;
    if disabled
        && !holds_skill(&state.db, &id, &auth.user_id).await?
        && !has_published_version(&state.db, &id, &auth.user_id).await?
    {
        return Err(ApiError::not_found());
    }
    let vis_v = version_visible_sql("s", "v", "?2");
    let (has_visible_approved,): (bool,) = sqlx::query_as(&format!(
        r#"SELECT EXISTS(
             SELECT 1 FROM skill_versions v
             JOIN skills s ON s.id = v.skill_id
             WHERE v.skill_id = ?1 AND v.status IN ('ACTIVE', 'BLOCKED')
               AND {vis_v}
           )"#
    ))
    .bind(&id)
    .bind(&auth.user_id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| ApiError::internal("check visible approved version"))?;

    // A skill exists for others once a version is approved and visible in their group scope.
    if !can_manage
        && !has_visible_approved
        && !has_published_version(&state.db, &id, &auth.user_id).await?
    {
        return Err(ApiError::not_found());
    }

    // Unapproved versions belong to their publisher alone; approved versions must be visible
    // to the caller's group scope (unless caller is owner).
    let version_rows = sqlx::query_as::<_, VersionRow>(&format!(
        r#"{VERSION_SELECT}
           WHERE skill_id = ?1 AND (status IN ('ACTIVE', 'BLOCKED') OR published_by = ?2)
           ORDER BY created_at DESC, id DESC"#
    ))
    .bind(&id)
    .bind(&auth.user_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill versions lookup"))?;

    let mut versions = Vec::with_capacity(version_rows.len());
    for row in version_rows {
        let is_publisher = row.publisher_id.as_deref() == Some(auth.user_id.as_str());
        let is_approved = matches!(row.status.as_str(), "ACTIVE" | "BLOCKED");
        if is_approved
            && !can_manage
            && !is_publisher
            && !is_version_visible_to_user(&state.db, &id, &row.id, &auth.user_id).await?
        {
            continue;
        }
        let group_reviews = if (can_manage || is_publisher) && row.target_scope == "groups" {
            load_version_group_reviews(&state.db, &row.id, None).await?
        } else {
            Vec::new()
        };
        versions.push(row.into_dto(&auth.user_id, group_reviews)?);
    }

    let allowed_groups = if visibility == "groups" {
        load_skill_allowed_groups(&state.db, &id).await?
    } else {
        Vec::new()
    };

    let stats = load_stats(&state.db, state.clock.now_unix())
        .await?
        .remove(&id)
        .unwrap_or_else(empty_stats);

    // Only the owner learns of a deletion request, whoever made it. Requests made within the same
    // second are told apart by insertion order (`rowid`), since IDs are random.
    let deletion_request = if can_manage {
        sqlx::query_as::<_, (String, String, String, Option<String>, String)>(
            r#"SELECT id, status, reason, decision_reason, created_at
               FROM skill_deletion_requests
               WHERE skill_id = ?
               ORDER BY created_at DESC, rowid DESC LIMIT 1"#,
        )
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("deletion request lookup"))?
        .map(|(rid, status, reason, decision_reason, requested_at)| {
            Ok::<_, ApiError>(SkillDeletionRequestDto {
                id: rid,
                status: deletion_status_from_db(&status)?,
                reason,
                decision_reason,
                requested_at,
            })
        })
        .transpose()?
    } else {
        None
    };

    Ok(Json(SkillDetailResponse {
        owner: SkillPersonDto {
            id: owner_id.clone(),
            login_id: owner_login,
            name: owner_name,
        },
        contribution_policy: policy_from_db(&policy)?,
        stats,
        id,
        name,
        owner_id,
        visibility,
        allowed_groups,
        can_manage,
        created_at,
        disabled,
        versions,
        deletion_request,
    }))
}

/// Validates and deduplicates `target_group_ids` for a `groups`-scoped upload reservation:
/// every group must exist (not deleted) and the caller must belong to every selected group.
async fn validate_caller_target_groups_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    user_id: &str,
    raw_ids: &[String],
) -> Result<Vec<String>, ApiError> {
    let mut ids = Vec::new();
    for raw in raw_ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !ids.iter().any(|existing: &String| existing == trimmed) {
            ids.push(trimmed.to_owned());
        }
    }
    if ids.is_empty() {
        return Err(ApiError::bad_request(
            "validation_error",
            "targetGroupIds must include at least one group when targetScope is 'groups'",
        ));
    }
    for gid in &ids {
        let exists: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM groups WHERE id = ? AND deleted_at IS NULL AND disabled_at IS NULL",
        )
        .bind(gid)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("check target group exists"))?;
        if exists.is_none() {
            return Err(ApiError::bad_request(
                "invalid_group",
                "Selected target group does not exist",
            ));
        }
        let is_member: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM group_members WHERE group_id = ? AND user_id = ?")
                .bind(gid)
                .bind(user_id)
                .fetch_optional(&mut **tx)
                .await
                .map_err(|_| ApiError::internal("check caller group membership"))?;
        if is_member.is_none() {
            return Err(ApiError::forbidden(
                "not_group_member",
                "You can only deploy a skill to groups you belong to",
            ));
        }
    }
    Ok(ids)
}

/// Reserves a server-issued `packageId` (`skillId`) and `versionId` for 30 minutes (`Idempotency-Key` supported).
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/skills/uploads",
    tag = "synapse-lab-sharing",
    request_body = SkillUploadReserveRequest,
    responses(
        (status = 201, description = "Upload reservation issued", body = SkillUploadReserveResponse),
        (status = 400, description = "Invalid bundle name", body = ErrorBody),
        (status = 401, description = "Session revoked or unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), or the caller is not the owner of a skill whose policy is `owner_only` (`not_skill_owner`)", body = ErrorBody),
        (status = 404, description = "`skillId` is unknown, or has no approved version and the caller does not own it", body = ErrorBody),
        (status = 409, description = "Skill name taken (`skill_name_taken`), a version already waits for approval (`skill_review_pending`, which says only that one exists), or idempotency conflict", body = ErrorBody),
        (status = 422, description = "`baseVersionId` is not a version of the skill (`invalid_base_version`)", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_reserve(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    headers: HeaderMap,
    ApiJson(req): ApiJson<SkillUploadReserveRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let route = "POST /v1/synapse-lab/skills/uploads";
    let idem_key = extract_idempotency_key(&headers);
    let req_hash = hash_json_payload(&req);

    if let Some(ref key) = idem_key {
        if let Some((status, body_json)) =
            lookup_idempotency(&state.db, &auth.user_id, route, key, &req_hash).await?
        {
            let parsed: SkillUploadReserveResponse = serde_json::from_str(&body_json)
                .map_err(|_| ApiError::internal("decode idempotent reserve"))?;
            return Ok((status, Json(parsed)));
        }
    }

    validate_bundle_name(&req.name)
        .map_err(|e| ApiError::bad_request("invalid_bundle_name", e.to_string()))?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let expires_unix = now_unix + UPLOAD_RESERVATION_TTL_SECONDS;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin upload reserve tx"))?;

    let (skill_id, target_scope, target_group_ids) = if let Some(ref existing_skill_id) =
        req.skill_id
    {
        let row = sqlx::query_as::<_, (String, String, String, String)>(
            "SELECT owner_id, name, contribution_policy, visibility FROM skills WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(existing_skill_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup target skill"))?;

        let Some((owner_id, existing_name, policy, current_visibility)) = row else {
            return Err(ApiError::not_found());
        };
        let is_owner = owner_id == auth.user_id;
        // The owner always may. Anyone else only on a skill with an approved version visible to
        // them whose policy is `open`.
        if !is_owner {
            let vis_v = version_visible_sql("s", "v", "?2");
            let (visible_approved,): (bool,) = sqlx::query_as(&format!(
                r#"SELECT EXISTS(
                     SELECT 1 FROM skill_versions v
                     JOIN skills s ON s.id = v.skill_id
                     WHERE v.skill_id = ?1 AND v.status IN ('ACTIVE', 'BLOCKED') AND {vis_v}
                   )"#
            ))
            .bind(existing_skill_id)
            .bind(&auth.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("check contributor visibility"))?;
            if !visible_approved {
                return Err(ApiError::not_found());
            }
            if policy_from_db(&policy)? != ApiContributionPolicy::Open {
                return Err(ApiError::forbidden(
                    "not_skill_owner",
                    "Only the skill owner can publish a new version",
                ));
            }
            // Non-owner contributors cannot expand or alter an existing skill's deployment scope.
            if req.target_scope.is_some()
                || req.target_group_ids.as_ref().is_some_and(|v| !v.is_empty())
            {
                return Err(ApiError::forbidden(
                    "forbidden",
                    "Contributors cannot change an existing skill's deployment scope",
                ));
            }
        }
        if existing_name != req.name {
            return Err(ApiError::bad_request(
                "skill_name_mismatch",
                "Bundle name must match the existing skill name",
            ));
        }
        if is_skill_disabled(&mut *tx, existing_skill_id).await? {
            return Err(skill_disabled());
        }
        if has_pending_version(&mut *tx, existing_skill_id).await? {
            return Err(review_pending());
        }
        if has_pending_deletion_request(&mut *tx, existing_skill_id).await? {
            return Err(deletion_pending());
        }
        if let Some(ref base) = req.base_version_id {
            check_base_version(&mut tx, existing_skill_id, base, &auth.user_id).await?;
        }

        // Resolve target scope for this new version.
        let (scope, group_ids) = if !is_owner
            || (req.target_scope.is_none()
                && req.target_group_ids.as_ref().map_or(true, Vec::is_empty))
        {
            if current_visibility == "groups" {
                let scoped: Vec<(String,)> = sqlx::query_as(
                    r#"SELECT sgs.group_id
                       FROM skill_group_scopes sgs
                       JOIN groups g ON g.id = sgs.group_id
                       WHERE sgs.skill_id = ? AND g.deleted_at IS NULL
                       ORDER BY LOWER(g.name) ASC, g.id ASC"#,
                )
                .bind(existing_skill_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("load inherited skill group scopes"))?;
                let inherited: Vec<String> = scoped.into_iter().map(|(id,)| id).collect();
                if inherited.is_empty() {
                    return Err(ApiError::bad_request(
                        "validation_error",
                        "Skill has no active target groups; specify targetScope and targetGroupIds",
                    ));
                }
                (ApiSkillScope::Groups, Some(inherited))
            } else {
                (ApiSkillScope::Org, None)
            }
        } else {
            let requested_scope = req.target_scope.unwrap_or_else(|| {
                if req.target_group_ids.as_ref().is_some_and(|v| !v.is_empty()) {
                    ApiSkillScope::Groups
                } else {
                    ApiSkillScope::Org
                }
            });
            match requested_scope {
                ApiSkillScope::Org => (ApiSkillScope::Org, None),
                ApiSkillScope::Groups => {
                    let raw = req.target_group_ids.as_deref().unwrap_or(&[]);
                    let valid =
                        validate_caller_target_groups_tx(&mut tx, &auth.user_id, raw).await?;
                    (ApiSkillScope::Groups, Some(valid))
                }
            }
        };
        (existing_skill_id.clone(), scope, group_ids)
    } else {
        if req.base_version_id.is_some() {
            return Err(invalid_base_version());
        }
        let requested_scope = req.target_scope.unwrap_or_else(|| {
            if req.target_group_ids.as_ref().is_some_and(|v| !v.is_empty()) {
                ApiSkillScope::Groups
            } else {
                ApiSkillScope::Org
            }
        });
        let (scope, group_ids) = match requested_scope {
            ApiSkillScope::Org => {
                if req.target_group_ids.as_ref().is_some_and(|v| !v.is_empty()) {
                    return Err(ApiError::bad_request(
                        "validation_error",
                        "targetGroupIds cannot be set when targetScope is 'org'",
                    ));
                }
                (ApiSkillScope::Org, None)
            }
            ApiSkillScope::Groups => {
                let raw = req.target_group_ids.as_deref().unwrap_or(&[]);
                let valid = validate_caller_target_groups_tx(&mut tx, &auth.user_id, raw).await?;
                (ApiSkillScope::Groups, Some(valid))
            }
        };

        // Ensure bundle name is unique across non-deleted skills and active unexpired reservations.
        let taken_skill = sqlx::query_as::<_, (i64,)>(
            "SELECT 1 FROM skills WHERE name = ? AND deleted_at IS NULL LIMIT 1",
        )
        .bind(&req.name)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("check skill name"))?;
        if taken_skill.is_some() {
            return Err(ApiError::conflict(
                "skill_name_taken",
                "A skill with this bundle name already exists",
            ));
        }

        let taken_upload = sqlx::query_as::<_, (i64,)>(
            r#"SELECT 1 FROM skill_uploads
               WHERE name = ?
                 AND status IN ('RESERVED', 'UPLOADED')
                 AND CAST(expires_at AS INTEGER) > ?
               LIMIT 1"#,
        )
        .bind(&req.name)
        .bind(now_unix)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("check upload reservation name"))?;
        if taken_upload.is_some() {
            return Err(ApiError::conflict(
                "skill_name_taken",
                "This bundle name is currently reserved by an active upload",
            ));
        }

        (generate_prefixed_id("pkg"), scope, group_ids)
    };

    let target_group_ids_json = target_group_ids
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|_| ApiError::internal("serialize target group ids"))?;

    let upload_id = generate_prefixed_id("upl");
    let version_id = generate_prefixed_id("ver");

    sqlx::query(
        r#"INSERT INTO skill_uploads
           (id, user_id, skill_id, version_id, name, status, expires_at, created_at,
            base_version_id, contribution_policy, target_scope, target_group_ids_json)
           VALUES (?, ?, ?, ?, ?, 'RESERVED', ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&upload_id)
    .bind(&auth.user_id)
    .bind(&skill_id)
    .bind(&version_id)
    .bind(&req.name)
    .bind(expires_unix.to_string())
    .bind(&now_iso)
    .bind(&req.base_version_id)
    // Only a new skill takes a policy here; for a new version it is ignored.
    .bind(req.skill_id.is_none().then(|| {
        policy_to_db(
            req.contribution_policy
                .unwrap_or(ApiContributionPolicy::OwnerOnly),
        )
    }))
    .bind(target_scope.as_db_str())
    .bind(&target_group_ids_json)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill_uploads"))?;

    let resp = SkillUploadReserveResponse {
        upload_id,
        skill_id,
        version_id,
        expires_at: format_unix_utc(expires_unix),
    };

    if let Some(ref key) = idem_key {
        let body_json = serde_json::to_string(&resp).unwrap_or_default();
        let exp = (now_unix + IDEMPOTENCY_TTL_SECONDS).to_string();
        sqlx::query(
            r#"INSERT OR IGNORE INTO idempotency_keys
               (scope_key, route, idempotency_key, request_hash, response_status, response_body_json, expires_at)
               VALUES (?, ?, ?, ?, 201, ?, ?)"#,
        )
        .bind(&auth.user_id)
        .bind(route)
        .bind(key)
        .bind(&req_hash)
        .bind(&body_json)
        .bind(&exp)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save reserve idempotency"))?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit upload reserve"))?;

    Ok((StatusCode::CREATED, Json(resp)))
}

/// Uploads the skill bundle `.tar.gz` bytes and immediately encrypts them in memory
/// before storing only ciphertext as a temporary blob.
#[utoipa::path(
    put,
    path = "/v1/synapse-lab/skills/uploads/{id}/content",
    tag = "synapse-lab-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    responses(
        (status = 403, description = "Skill access is switched off (`skill_access_denied`)", body = ErrorBody),
        (status = 204, description = "Encrypted archive staged for finalize"),
        (status = 400, description = "Empty upload or invalid state", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "Upload reservation not found or expired", body = ErrorBody),
        (status = 413, description = "Archive exceeds 40 MiB limit", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_content(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path(upload_id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad_request(
            "validation_error",
            "Upload body must not be empty",
        ));
    }
    if body.len() > MAX_COMPRESSED_BYTES {
        return Err(ApiError::payload_too_large(
            "Skill archive exceeds maximum compressed size of 40 MiB",
        ));
    }

    let now_unix = state.clock.now_unix();
    let row = sqlx::query_as::<_, (String, String, String, Option<String>)>(
        "SELECT user_id, status, expires_at, temp_blob_sha256 FROM skill_uploads WHERE id = ?",
    )
    .bind(&upload_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("lookup upload for content"))?;

    let Some((owner_id, status, expires_str, old_temp_blob)) = row else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        return Err(ApiError::forbidden(
            "forbidden",
            "Upload reservation belongs to another user",
        ));
    }
    if status == "FINALIZED" || status == "EXPIRED" {
        return Err(ApiError::conflict(
            "upload_already_closed",
            "Upload reservation is already finalized or expired",
        ));
    }
    if expires_str.parse::<i64>().unwrap_or(0) <= now_unix {
        return Err(ApiError::not_found());
    }

    // Encrypt immediately in RAM before touching disk; server never stores plaintext temp files.
    let temp_key = generate_content_key();
    let aad = temp_upload_aad(&upload_id);
    let ciphertext = encrypt_content(&temp_key, &aad, &body)
        .map_err(|_| ApiError::internal("encrypt temporary upload"))?;
    let wrapped_temp_key = state
        .master_keys
        .wrap_content_key(&temp_key, &aad)
        .map_err(|_| ApiError::internal("wrap temporary upload key"))?;
    let wrapped_json = serde_json::to_string(&wrapped_temp_key)
        .map_err(|_| ApiError::internal("serialize temp wrapped key"))?;

    let temp_blob_sha = state
        .blobs
        .put_ciphertext(&ciphertext)
        .await
        .map_err(|_| ApiError::internal("store temporary ciphertext"))?;

    let updated = sqlx::query(
        r#"UPDATE skill_uploads
           SET temp_blob_sha256 = ?, temp_wrapped_key_json = ?, status = 'UPLOADED'
           WHERE id = ? AND user_id = ? AND status IN ('RESERVED', 'UPLOADED')"#,
    )
    .bind(&temp_blob_sha)
    .bind(&wrapped_json)
    .bind(&upload_id)
    .bind(&auth.user_id)
    .execute(&state.db)
    .await
    .map_err(|_| ApiError::internal("update upload content metadata"))?;

    if updated.rows_affected() == 0 {
        let _ = state.blobs.delete_ciphertext(&temp_blob_sha).await;
        return Err(ApiError::conflict(
            "upload_already_closed",
            "Upload reservation state changed concurrently",
        ));
    }

    if let Some(old_sha) = old_temp_blob {
        if old_sha != temp_blob_sha {
            let _ = state.blobs.delete_ciphertext(&old_sha).await;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

/// Re-verifies the uploaded Orca bundle completely in memory (bounded by concurrency semaphore),
/// re-encrypts under a fresh version content key, and commits it as a `PENDING` share request with
/// its history and audit log. Nobody receives the version until an administrator approves it.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/skills/uploads/{id}/finalize",
    tag = "synapse-lab-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    request_body = SkillUploadFinalizeRequest,
    responses(
        (status = 403, description = "Skill access is switched off (`skill_access_denied`)", body = ErrorBody),
        (status = 200, description = "Skill version stored. `status` is `PENDING` (waiting for approval) or, when the secret scan found something, `REJECTED` with `autoRejection` (rule, file and line of each finding, never the value). A rejected version is not in the approval queue and a new version can be uploaded at once", body = SkillVersionDto),
        (status = 400, description = "Archive verification or checksum failed", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "Idempotency, state, or pending share request conflict", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_finalize(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    headers: HeaderMap,
    Path(upload_id): Path<String>,
    ApiJson(req): ApiJson<SkillUploadFinalizeRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let route = format!("POST /v1/synapse-lab/skills/uploads/{upload_id}/finalize");
    let idem_key = extract_idempotency_key(&headers);
    let req_hash = hash_json_payload(&req);

    if let Some(ref key) = idem_key {
        if let Some((status, body_json)) =
            lookup_idempotency(&state.db, &auth.user_id, &route, key, &req_hash).await?
        {
            let parsed: SkillVersionDto = serde_json::from_str(&body_json)
                .map_err(|_| ApiError::internal("decode idempotent finalize"))?;
            return Ok((status, Json(parsed)));
        }
    }

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
        ),
    >(
        r#"SELECT user_id, skill_id, version_id, name, status, expires_at,
                  temp_blob_sha256, temp_wrapped_key_json, base_version_id, contribution_policy,
                  target_scope, target_group_ids_json
           FROM skill_uploads
           WHERE id = ?"#,
    )
    .bind(&upload_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("lookup upload for finalize"))?;

    let Some((
        owner_id,
        skill_id,
        version_id,
        bundle_name,
        status,
        expires_str,
        temp_blob_opt,
        temp_key_json_opt,
        base_version_id,
        upload_policy,
        upload_target_scope,
        upload_target_groups_json,
    )) = row
    else {
        return Err(ApiError::not_found());
    };
    let parsed_target_scope =
        ApiSkillScope::from_db_str(&upload_target_scope).unwrap_or(ApiSkillScope::Org);
    let parsed_target_groups: Vec<String> = upload_target_groups_json
        .as_deref()
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_default();

    if owner_id != auth.user_id {
        return Err(ApiError::forbidden(
            "forbidden",
            "Upload reservation belongs to another user",
        ));
    }
    if expires_str.parse::<i64>().unwrap_or(0) <= now_unix {
        return Err(ApiError::not_found());
    }
    if status != "UPLOADED" {
        return Err(ApiError::conflict(
            "upload_not_ready",
            "Archive content must be uploaded before finalizing",
        ));
    }

    let (Some(temp_blob_sha), Some(temp_key_json)) = (temp_blob_opt, temp_key_json_opt) else {
        return Err(ApiError::conflict(
            "upload_not_ready",
            "Temporary encrypted blob missing",
        ));
    };

    if has_pending_version(&state.db, &skill_id).await? {
        return Err(review_pending());
    }

    // Guard in-memory archive decryption + verification with semaphore to prevent concurrent OOM.
    let permit = state
        .archive_validation_permits
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("archive validation semaphore closed"))?;

    let temp_ct = state
        .blobs
        .get_ciphertext(&temp_blob_sha)
        .await
        .map_err(|_| ApiError::internal("read temporary ciphertext"))?;
    let temp_wrapped: WrappedKey = serde_json::from_str(&temp_key_json)
        .map_err(|_| ApiError::internal("parse temp wrapped key"))?;
    let temp_aad = temp_upload_aad(&upload_id);
    let temp_key = state
        .master_keys
        .unwrap_content_key(&temp_wrapped, &temp_aad)
        .map_err(|_| ApiError::internal("unwrap temp upload key"))?;
    let plaintext = decrypt_content(&temp_key, &temp_aad, &temp_ct)
        .map_err(|_| ApiError::internal("decrypt temp upload"))?;

    if plaintext.len() as u64 != req.compressed_bytes {
        return Err(ApiError::bad_request(
            "archive_size_mismatch",
            format!(
                "Uploaded archive size ({}) does not match compressedBytes ({})",
                plaintext.len(),
                req.compressed_bytes
            ),
        ));
    }
    let computed_archive_sha = sha256_hex(&plaintext);
    if computed_archive_sha != req.archive_sha256 {
        return Err(ApiError::bad_request(
            "archive_checksum_mismatch",
            "Uploaded archive SHA-256 does not match archiveSha256",
        ));
    }

    let verified = verify_bundle(
        &plaintext,
        Some(ExpectedReservation {
            package_id: &skill_id,
            version_id: &version_id,
            bundle_name: &bundle_name,
        }),
    )
    .map_err(|e| ApiError::bad_request("invalid_skill_package", e.to_string()))?;

    // Secret scan (ADR-0021, 5.13): in memory, over the plaintext, before anything is stored, on a
    // blocking thread and within a time budget. A finding of a `reject` rule rejects the version;
    // findings of `warn` rules only travel with it. Only paths, lines and rule IDs are kept, never
    // the matched text.
    let rules = load_rules(&state.db).await?;
    let rules_version = rules.version;
    let budget = Duration::from_millis(state.secret_scan_budget_ms.load(Ordering::Relaxed));
    let (plaintext, scanned) = tokio::task::spawn_blocking(move || {
        let scanned = scan_archive(&rules, &plaintext, budget);
        (plaintext, scanned)
    })
    .await
    .map_err(|_| ApiError::internal("run secret scan"))?;
    let scan = match scanned {
        Ok(scan) => scan,
        Err(ScanFailure::Timeout) => {
            drop(plaintext);
            drop(permit);
            record_scan_timeout(&state, &auth.user_id, &skill_id, &version_id, rules_version)
                .await?;
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "secret_scan_timeout",
                "The secret scan did not finish in time; finalize the same upload again later",
            ));
        }
        Err(ScanFailure::Archive) => {
            return Err(ApiError::internal("read archive for secret scan"))
        }
    };
    let (rejection, scan_warnings) = if scan.reject.total > 0 {
        // The version is rejected anyway, so its warnings are not kept.
        (Some(scan.reject.into_rejection(rules_version)), None)
    } else if scan.warn.total > 0 {
        (None, Some(scan.warn.into_warnings(rules_version)))
    } else {
        (None, None)
    };

    // Encrypt finalized archive under a brand-new per-version content key with target-bound AAD.
    // A rejected version gets no ciphertext at all: nobody will read it, and the secret must not
    // stay on the server.
    let sealed = if rejection.is_none() {
        let final_key = generate_content_key();
        let final_aad = skill_aad(&skill_id, &version_id);
        let final_ct = encrypt_content(&final_key, &final_aad, &plaintext)
            .map_err(|_| ApiError::internal("encrypt finalized skill archive"))?;
        let final_wrapped = state
            .master_keys
            .wrap_content_key(&final_key, &final_aad)
            .map_err(|_| ApiError::internal("wrap finalized content key"))?;
        let final_wrapped_json = serde_json::to_string(&final_wrapped)
            .map_err(|_| ApiError::internal("serialize finalized wrapped key"))?;
        Some((final_ct, final_wrapped_json))
    } else {
        None
    };
    let manifest_json = serde_json::to_string(&verified.manifest)
        .map_err(|_| ApiError::internal("serialize manifest"))?;
    let manifest_val = serde_json::to_value(&verified.manifest).unwrap_or(Value::Null);

    // Explicitly release zeroizing plaintext buffer and validation permit before DB transaction.
    drop(plaintext);
    drop(permit);

    let (final_blob_sha, final_wrapped_json) = match sealed {
        Some((final_ct, final_wrapped_json)) => (
            state
                .blobs
                .put_ciphertext(&final_ct)
                .await
                .map_err(|_| ApiError::internal("store finalized skill ciphertext"))?,
            final_wrapped_json,
        ),
        None => (String::new(), "{}".to_owned()),
    };
    let rejection_reason = rejection.as_ref().map(summarize);

    let mut resp = SkillVersionDto {
        id: version_id,
        skill_id,
        bundle_digest: verified.manifest.bundle_digest,
        archive_sha256: verified.archive_sha256,
        compressed_bytes: verified.compressed_bytes as u64,
        manifest: manifest_val,
        release_notes: req.release_notes,
        version_number: None,
        publisher: Some(SkillPersonDto {
            id: auth.user_id.clone(),
            login_id: auth.login_id.clone(),
            name: auth.name.clone(),
        }),
        base_version_id: base_version_id.clone(),
        status: if rejection.is_some() {
            ApiSkillVersionStatus::Rejected
        } else {
            ApiSkillVersionStatus::Pending
        },
        rejection_reason,
        auto_rejection: rejection,
        scan_warnings,
        target_scope: Some(parsed_target_scope),
        group_reviews: Vec::new(),
        created_at: now_iso,
    };
    let request = ShareRequest {
        upload_id: &upload_id,
        bundle_name: &bundle_name,
        blob_sha: &final_blob_sha,
        manifest_json: &manifest_json,
        wrapped_key_json: &final_wrapped_json,
        idempotency: idem_key
            .as_deref()
            .map(|key| (route.as_str(), key, req_hash.as_str())),
        version: &resp,
        contribution_policy: upload_policy.as_deref(),
        target_scope: parsed_target_scope,
        target_group_ids: &parsed_target_groups,
    };
    if let Err(err) = commit_share_request(&state, &auth.user_id, now_unix, request).await {
        // Nothing refers to the new ciphertext when the request was not recorded.
        if !final_blob_sha.is_empty() {
            let _ = state.blobs.delete_ciphertext(&final_blob_sha).await;
        }
        return Err(err);
    }

    if parsed_target_scope == ApiSkillScope::Groups {
        resp.group_reviews = load_version_group_reviews(&state.db, &resp.id, None).await?;
    }

    // Clean up temporary encrypted upload blob now that finalized ciphertext is committed.
    if temp_blob_sha != final_blob_sha {
        let _ = state.blobs.delete_ciphertext(&temp_blob_sha).await;
    }

    Ok((StatusCode::OK, Json(resp)))
}

/// Records a finalization the secret scan could not finish in time (5.13). Nothing else changes:
/// the upload stays ready, so the same request can be sent again.
async fn record_scan_timeout(
    state: &AppState,
    user_id: &str,
    skill_id: &str,
    version_id: &str,
    rules_version: u32,
) -> Result<(), ApiError> {
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin scan timeout audit tx"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(user_id),
        "skill.secret_scan_timeout",
        "skill",
        Some(skill_id),
        None,
        "FAILURE",
        Some(&json!({ "versionId": version_id, "rulesVersion": rules_version })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit scan timeout audit"))
}

struct ShareRequest<'a> {
    upload_id: &'a str,
    bundle_name: &'a str,
    blob_sha: &'a str,
    manifest_json: &'a str,
    wrapped_key_json: &'a str,
    /// Route, key, and request hash.
    idempotency: Option<(&'a str, &'a str, &'a str)>,
    version: &'a SkillVersionDto,
    /// Policy a new skill starts with; ignored when the skill exists.
    contribution_policy: Option<&'a str>,
    target_scope: ApiSkillScope,
    target_group_ids: &'a [String],
}

/// Stores a finalized upload as a pending version: skill, version, history, audit log and the
/// idempotent response commit together.
async fn commit_share_request(
    state: &AppState,
    user_id: &str,
    now_unix: i64,
    request: ShareRequest<'_>,
) -> Result<(), ApiError> {
    let version = request.version;
    let skill_id = version.skill_id.as_str();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin finalize tx"))?;

    // Claiming the upload first takes the write lock, so the checks below hold until commit.
    let finalized_upload = sqlx::query(
        r#"UPDATE skill_uploads
           SET status = 'FINALIZED', temp_blob_sha256 = NULL, temp_wrapped_key_json = NULL
           WHERE id = ? AND status = 'UPLOADED'"#,
    )
    .bind(request.upload_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("mark upload finalized"))?;
    if finalized_upload.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "upload_already_closed",
            "Upload was already finalized concurrently",
        ));
    }

    // Upsert skills table (verify ownership if skill already exists)
    let existing_skill = sqlx::query_as::<_, (String, String)>(
        "SELECT owner_id, contribution_policy FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check skill in finalize"))?;

    match existing_skill {
        Some((existing_owner, policy)) => {
            // Checked again here: the policy may have changed since the reservation.
            if existing_owner != user_id
                && (policy_from_db(&policy)? != ApiContributionPolicy::Open
                    || !has_approved_version(&mut *tx, skill_id).await?)
            {
                return Err(ApiError::forbidden(
                    "not_skill_owner",
                    "Only the skill owner can publish a new version",
                ));
            }
            if is_skill_disabled(&mut *tx, skill_id).await? {
                return Err(skill_disabled());
            }
            if has_pending_version(&mut *tx, skill_id).await? {
                return Err(review_pending());
            }
            // A new version invalidates admin owner/delete decisions made on the older state.
            sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
                .bind(skill_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("bump skill version"))?;
            // Supersede any remaining pending per-group reviews on older (partially-approved)
            // versions so queues never accumulate stale reviews alongside the new version.
            sqlx::query(
                r#"UPDATE skill_version_group_reviews
                   SET status = 'WITHDRAWN', decided_by = ?, decision_reason = 'superseded by new version',
                       decided_at = ?, version = version + 1
                   WHERE status = 'PENDING'
                     AND version_id IN (SELECT id FROM skill_versions WHERE skill_id = ?)"#,
            )
            .bind(user_id)
            .bind(&version.created_at)
            .bind(skill_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("withdraw superseded group reviews"))?;
        }
        None => {
            let insert_skill = sqlx::query(
                r#"INSERT INTO skills
                   (id, owner_id, name, visibility, status, created_at, contribution_policy)
                   VALUES (?, ?, ?, ?, 'ACTIVE', ?, ?)"#,
            )
            .bind(skill_id)
            .bind(user_id)
            .bind(request.bundle_name)
            .bind(request.target_scope.as_db_str())
            .bind(&version.created_at)
            .bind(request.contribution_policy.unwrap_or("owner_only"))
            .execute(&mut *tx)
            .await;
            if let Err(err) = insert_skill {
                if err.to_string().contains("UNIQUE") {
                    return Err(ApiError::conflict(
                        "skill_name_taken",
                        "A skill with this bundle name already exists",
                    ));
                }
                return Err(ApiError::internal("insert skill"));
            }
        }
    }

    // A version the secret scan rejected is born REJECTED by the system and never pending.
    // A version with findings of `warn` rules is pending as usual and keeps them for the publisher
    // and the approver; `reject_source` tells the two kinds of findings apart.
    let auto_rejection = version.auto_rejection.as_ref();
    let findings_json = match (auto_rejection, version.scan_warnings.as_ref()) {
        (Some(rejection), _) => Some(serde_json::to_string(rejection)),
        (None, Some(warnings)) => Some(serde_json::to_string(warnings)),
        (None, None) => None,
    }
    .transpose()
    .map_err(|_| ApiError::internal("serialize scan findings"))?;
    sqlx::query(
        r#"INSERT INTO skill_versions
           (id, skill_id, bundle_digest, archive_sha256, blob_sha256, compressed_bytes,
            manifest_json, wrapped_key_json, release_notes, status, published_by, created_at,
            base_version_id, reject_reason, reject_source, scan_findings_json, closed_at,
            target_scope)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&version.id)
    .bind(skill_id)
    .bind(&version.bundle_digest)
    .bind(&version.archive_sha256)
    .bind(request.blob_sha)
    .bind(version.compressed_bytes as i64)
    .bind(request.manifest_json)
    .bind(request.wrapped_key_json)
    .bind(&version.release_notes)
    .bind(if auto_rejection.is_some() {
        "REJECTED"
    } else {
        "PENDING"
    })
    .bind(user_id)
    .bind(&version.created_at)
    .bind(&version.base_version_id)
    .bind(auto_rejection.and(version.rejection_reason.as_deref()))
    .bind(auto_rejection.map(|_| "system"))
    .bind(&findings_json)
    // The retention period of a rejected version starts here.
    .bind(auto_rejection.map(|_| format_unix_utc(now_unix)))
    .bind(request.target_scope.as_db_str())
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill_version"))?;

    if auto_rejection.is_none() && request.target_scope == ApiSkillScope::Groups {
        let mut active_count = 0usize;
        for gid in request.target_group_ids {
            let active: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM groups WHERE id = ? AND deleted_at IS NULL")
                    .bind(gid)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|_| ApiError::internal("check target group active on finalize"))?;
            if active.is_some() {
                sqlx::query(
                    r#"INSERT OR IGNORE INTO skill_version_group_reviews
                       (version_id, group_id, status, created_at, version)
                       VALUES (?, ?, 'PENDING', ?, 1)"#,
                )
                .bind(&version.id)
                .bind(gid)
                .bind(&version.created_at)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("insert skill version group review"))?;
                active_count += 1;
            }
        }
        if active_count == 0 {
            return Err(ApiError::bad_request(
                "invalid_group",
                "None of the target groups remain active",
            ));
        }
    }

    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: Some(&version.id),
            action: ReviewAction::Requested,
            scope: None,
            reason: None,
            actor_id: Some(user_id),
        },
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(user_id),
        "skill.publish",
        "skill_version",
        Some(&version.id),
        None,
        "SUCCESS",
        Some(&json!({
            "skillId": skill_id,
            "bundleName": request.bundle_name,
            "bundleDigest": version.bundle_digest,
        })),
    )
    .await?;

    if let Some(rejection) = auto_rejection {
        record_auto_rejection_tx(
            &mut tx,
            now_unix,
            user_id,
            request.bundle_name,
            version,
            rejection,
        )
        .await?;
    }

    if let Some((route, key, req_hash)) = request.idempotency {
        let body_json = serde_json::to_string(version).unwrap_or_default();
        let exp = (now_unix + IDEMPOTENCY_TTL_SECONDS).to_string();
        sqlx::query(
            r#"INSERT OR IGNORE INTO idempotency_keys
               (scope_key, route, idempotency_key, request_hash, response_status, response_body_json, expires_at)
               VALUES (?, ?, ?, ?, 200, ?, ?)"#,
        )
        .bind(user_id)
        .bind(route)
        .bind(key)
        .bind(req_hash)
        .bind(&body_json)
        .bind(&exp)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save finalize idempotency"))?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit finalize"))
}

/// Records the system's rejection in the transaction that stores the version: history, audit log
/// and the publisher's notification. Everything written here names rules, files and lines only.
async fn record_auto_rejection_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    now_unix: i64,
    publisher_id: &str,
    bundle_name: &str,
    version: &SkillVersionDto,
    rejection: &SkillAutoRejectionDto,
) -> Result<(), ApiError> {
    let reason = version.rejection_reason.as_deref().unwrap_or_default();
    record_review_tx(
        tx,
        now_unix,
        ReviewEntry {
            skill_id: &version.skill_id,
            version_id: Some(&version.id),
            action: ReviewAction::AutoRejected,
            scope: None,
            reason: Some(reason),
            actor_id: None,
        },
    )
    .await?;

    let mut rule_ids: Vec<&str> = rejection
        .findings
        .iter()
        .map(|f| f.rule_id.as_str())
        .collect();
    rule_ids.sort_unstable();
    rule_ids.dedup();
    record_audit_tx(
        tx,
        now_unix,
        None,
        "skill.version_auto_reject",
        "skill_version",
        Some(&version.id),
        None,
        "SUCCESS",
        Some(&json!({
            "skillId": version.skill_id,
            "bundleName": bundle_name,
            "publisherId": publisher_id,
            "rulesVersion": rejection.rules_version,
            "totalFindings": rejection.total_findings,
            "ruleIds": rule_ids,
        })),
    )
    .await?;

    notify_tx(
        tx,
        now_unix,
        publisher_id,
        "skill.version_rejected",
        "스킬이 자동 반려되었습니다",
        reason,
        Some(&skill_ref(&version.skill_id, Some(&version.id))),
    )
    .await?;
    Ok(())
}

/// Cancels the caller's own pending share request.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/skills/{id}/versions/{version_id}/withdraw",
    tag = "synapse-lab-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (status = 200, description = "Share request withdrawn", body = SkillVersionDto),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), or not skill owner", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "The version is not pending", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_withdraw(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<Json<SkillVersionDto>, ApiError> {
    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin withdraw tx"))?;
    // Writing first takes the write lock, so an administrator cannot decide in between.
    sqlx::query("UPDATE skill_versions SET version = version WHERE id = ? AND skill_id = ?")
        .bind(&version_id)
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock withdrawn version"))?;
    let current = sqlx::query_as::<_, (String, String)>(
        r#"SELECT v.status, COALESCE(v.published_by, s.owner_id) FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.id = ? AND v.skill_id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&version_id)
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup withdrawn version"))?;
    let Some((status, publisher_id)) = current else {
        return Err(ApiError::not_found());
    };
    let status = version_status(&status)?;
    // Only the publisher cancels a request; to everyone else an unapproved version is unknown.
    if publisher_id != auth.user_id {
        return Err(match status {
            ApiSkillVersionStatus::Active | ApiSkillVersionStatus::Blocked => ApiError::forbidden(
                "not_skill_owner",
                "Only the publisher can withdraw a share request",
            ),
            _ => ApiError::not_found(),
        });
    }
    if status != ApiSkillVersionStatus::Pending {
        return Err(ApiError::conflict(
            "invalid_status_transition",
            "Skill version is not PENDING",
        ));
    }

    sqlx::query(
        "UPDATE skill_versions SET status = 'WITHDRAWN', closed_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(format_unix_utc(now_unix))
    .bind(&version_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("withdraw version"))?;
    sqlx::query(
        r#"UPDATE skill_version_group_reviews
           SET status = 'WITHDRAWN', decided_by = ?, decided_at = ?, version = version + 1
           WHERE version_id = ? AND status = 'PENDING'"#,
    )
    .bind(&auth.user_id)
    .bind(format_unix_utc(now_unix))
    .bind(&version_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("withdraw version group reviews"))?;
    sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("bump skill version"))?;
    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id: &skill_id,
            version_id: Some(&version_id),
            action: ReviewAction::Withdrawn,
            scope: None,
            reason: None,
            actor_id: Some(&auth.user_id),
        },
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.version_withdraw",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id })),
    )
    .await?;
    let withdrawn_row = sqlx::query_as::<_, VersionRow>(&format!("{VERSION_SELECT} WHERE id = ?"))
        .bind(&version_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("read withdrawn version"))?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit withdraw"))?;
    let group_reviews = if withdrawn_row.target_scope == "groups" {
        load_version_group_reviews(&state.db, &version_id, None).await?
    } else {
        Vec::new()
    };
    let withdrawn = withdrawn_row.into_dto(&auth.user_id, group_reviews)?;
    Ok(Json(withdrawn))
}

/// Downloads the skill archive in plaintext (`application/octet-stream`). The server decrypts it
/// in memory and records the download in `audit_logs` before any byte is returned (ADR-0011).
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/skills/{id}/versions/{version_id}/content",
    tag = "synapse-lab-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (
            status = 200,
            description = "Skill archive plaintext",
            headers(
                ("X-Skill-Archive-Sha256" = String, description = "SHA-256 of the archive, as in the manifest"),
                ("X-Skill-Version-Id" = String, description = "Version the archive belongs to")
            )
        ),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), the version is blocked, or the owner asked for an unapproved version", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_content(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<_, (String, String, String, String, String, String)>(
        r#"SELECT v.blob_sha256, v.status, s.owner_id, v.wrapped_key_json, v.archive_sha256,
                  COALESCE(v.published_by, '')
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill version content lookup"))?;

    let Some((blob_sha256, status, owner_id, wrapped_key_json, archive_sha256, published_by)) = row
    else {
        return Err(ApiError::not_found());
    };
    if matches!(status.as_str(), "ACTIVE" | "BLOCKED")
        && owner_id != auth.user_id
        && !is_version_visible_to_user(&state.db, &skill_id, &version_id, &auth.user_id).await?
    {
        return Err(ApiError::not_found());
    }
    require_distributable(&status, published_by == auth.user_id)?;
    if published_by != auth.user_id
        && is_skill_disabled(&state.db, &skill_id).await?
        && !holds_skill(&state.db, &skill_id, &auth.user_id).await?
    {
        return Err(skill_disabled());
    }

    // Each permit holds one decrypted archive in memory, the same bound as upload validation.
    let _permit = state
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

    // Commit the audit record first: if it cannot be written, no plaintext is returned.
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin download audit tx"))?;
    record_audit_tx(
        &mut tx,
        state.clock.now_unix(),
        Some(&auth.user_id),
        "skill.download",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({
            "skillId": skill_id,
            "bytes": archive.len(),
        })),
    )
    .await?;
    // The count is part of the same transaction as the audit record (design 6).
    record_download_tx(
        &mut tx,
        state.clock.now_unix(),
        &skill_id,
        &version_id,
        &auth.user_id,
        &owner_id,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit download audit"))?;

    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(v) = HeaderValue::from_str(&archive_sha256) {
        headers.insert(HeaderName::from_static("x-skill-archive-sha256"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&version_id) {
        headers.insert(HeaderName::from_static("x-skill-version-id"), v);
    }

    Ok((StatusCode::OK, headers, archive.to_vec()))
}
