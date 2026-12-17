//! Reading a version's files before installing, and the installed-skill status check
//! (`docs/skill-registry-design.md` 5.5, 5.9).
//!
//! Reading files is not a download: it is not counted in the statistics and it is audit logged as
//! `skill.file_view`. Plaintext is decrypted in memory only; nothing is written to disk.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use synapse_lab_crypto::{decrypt_content, skill_aad, WrappedKey};
use synapse_lab_skill_package::limits::{MAX_SINGLE_FILE_BYTES, SKILLS_PREFIX};
use synapse_lab_skill_package::tar_ustar::parse_gzip_ustar;
use synapse_lab_skill_package::{BundleManifest, FileClassification};

use crate::auth_extractors::{record_audit_tx, SkillAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::skill_review::{
    holds_skill, is_skill_disabled, is_version_visible_to_user, skill_disabled, version_visible_sql,
};
use crate::state::AppState;

const MAX_STATUS_ITEMS: usize = 200;

/// What a version row says about who may read it.
struct VersionAccess {
    blob_sha256: String,
    wrapped_key_json: String,
    manifest_json: String,
}

/// Loads a version for reading its files. `ACTIVE` is open to every approved user; `BLOCKED` is
/// refused; any other state exists only for the version's publisher (`403 version_not_approved`)
/// and is a `404` for everyone else.
async fn load_readable_version(
    state: &AppState,
    caller_id: &str,
    skill_id: &str,
    version_id: &str,
) -> Result<VersionAccess, ApiError> {
    let row = sqlx::query_as::<_, (String, String, String, String, Option<String>, String)>(
        r#"SELECT v.blob_sha256, v.wrapped_key_json, v.manifest_json, v.status, v.published_by, s.owner_id
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(skill_id)
    .bind(version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill version files lookup"))?;
    let Some((blob_sha256, wrapped_key_json, manifest_json, status, published_by, owner_id)) = row
    else {
        return Err(ApiError::not_found());
    };
    let is_owner = owner_id == caller_id;
    match status.as_str() {
        "ACTIVE" => {
            if !is_owner
                && !is_version_visible_to_user(&state.db, skill_id, version_id, caller_id).await?
            {
                return Err(ApiError::not_found());
            }
        }
        "BLOCKED" => {
            if !is_owner
                && !is_version_visible_to_user(&state.db, skill_id, version_id, caller_id).await?
            {
                return Err(ApiError::not_found());
            }
            return Err(ApiError::forbidden(
                "version_blocked",
                "This skill version has been blocked by an administrator",
            ));
        }
        _ if published_by.as_deref() == Some(caller_id) => {
            return Err(ApiError::forbidden(
                "version_not_approved",
                "This skill version has not been approved for sharing",
            ))
        }
        _ => return Err(ApiError::not_found()),
    }
    // Reading before installing is for new installs, which an inactive skill does not take.
    if is_skill_disabled(&state.db, skill_id).await?
        && !holds_skill(&state.db, skill_id, caller_id).await?
    {
        return Err(skill_disabled());
    }
    Ok(VersionAccess {
        blob_sha256,
        wrapped_key_json,
        manifest_json,
    })
}

fn parse_manifest(raw: &str) -> Result<BundleManifest, ApiError> {
    serde_json::from_str(raw).map_err(|_| ApiError::internal("parse stored manifest"))
}

#[derive(Debug, Deserialize)]
pub struct FileContentQuery {
    pub path: String,
}

/// Lists the files of a version's bundle without downloading the archive.
///
/// Same visibility as downloading: `ACTIVE` for every approved user, `BLOCKED` is refused, an
/// unapproved version is visible only to its publisher. Not counted as a download.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/skills/{id}/versions/{version_id}/files",
    tag = "synapse-lab-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (status = 200, description = "Files grouped by bundled skill", body = SkillFilesResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), the version is blocked (`version_blocked`), or the publisher asked for a version not yet approved (`version_not_approved`)", body = ErrorBody),
        (status = 404, description = "Skill or version not found, or not visible to the caller", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_files(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<Json<SkillFilesResponse>, ApiError> {
    let version = load_readable_version(&state, &auth.user_id, &skill_id, &version_id).await?;
    // The manifest already lists every file, so nothing is decrypted for a listing.
    let manifest = parse_manifest(&version.manifest_json)?;
    let skills = manifest
        .skills
        .into_iter()
        .map(|skill| {
            let files = skill
                .files
                .into_iter()
                .map(|file| SkillFileDto {
                    path: format!("{SKILLS_PREFIX}{}/{}", skill.name, file.path),
                    size: file.size,
                    executable: file.executable,
                    classification: file.classification.as_str().to_owned(),
                })
                .collect();
            SkillBundledSkillFilesDto {
                name: skill.name,
                files,
            }
        })
        .collect();
    Ok(Json(SkillFilesResponse { version_id, skills }))
}

/// Returns one text file of a version as plain text. The plaintext is decrypted in memory only and
/// every successful read is audit logged as `skill.file_view`; it is not a download.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/skills/{id}/versions/{version_id}/files/content",
    tag = "synapse-lab-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID"),
        ("path" = String, Query, description = "File path inside the bundle, as listed by `files`")
    ),
    responses(
        (status = 200, description = "File text", content_type = "text/plain; charset=utf-8", body = String),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off, the version is blocked, or not yet approved (as for `files`)", body = ErrorBody),
        (status = 404, description = "Skill, version or file not found, or not visible to the caller", body = ErrorBody),
        (status = 413, description = "The file is larger than 4 MiB", body = ErrorBody),
        (status = 415, description = "The file is binary (`binary_file`)", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_file_content(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
    Query(query): Query<FileContentQuery>,
) -> Result<impl IntoResponse, ApiError> {
    let version = load_readable_version(&state, &auth.user_id, &skill_id, &version_id).await?;

    // The path is only compared with names from the manifest and the archive; it never reaches the
    // file system.
    let manifest = parse_manifest(&version.manifest_json)?;
    let wanted = query.path;
    let file = manifest
        .skills
        .iter()
        .flat_map(|skill| {
            skill
                .files
                .iter()
                .map(move |file| (format!("{SKILLS_PREFIX}{}/{}", skill.name, file.path), file))
        })
        .find(|(path, _)| *path == wanted)
        .map(|(_, file)| file)
        .ok_or_else(ApiError::not_found)?;
    if file.classification != FileClassification::Text {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "binary_file",
            "Binary files cannot be read",
        ));
    }
    if file.size > MAX_SINGLE_FILE_BYTES as u64 {
        return Err(ApiError::payload_too_large("File is larger than 4 MiB"));
    }

    // Each permit holds one decrypted archive in memory, the same bound as upload validation.
    let permit = state
        .archive_validation_permits
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| ApiError::service_unavailable("archive validation semaphore closed"))?;
    let ciphertext = state
        .blobs
        .get_ciphertext(&version.blob_sha256)
        .await
        .map_err(|_| ApiError::internal("read skill ciphertext"))?;
    let wrapped: WrappedKey = serde_json::from_str(&version.wrapped_key_json)
        .map_err(|_| ApiError::internal("parse skill wrapped key"))?;
    let aad = skill_aad(&skill_id, &version_id);
    let content_key = state
        .master_keys
        .unwrap_content_key(&wrapped, &aad)
        .map_err(|_| ApiError::internal("unwrap skill content key"))?;
    let archive = decrypt_content(&content_key, &aad, &ciphertext)
        .map_err(|_| ApiError::internal("decrypt skill archive"))?;

    let target = wanted.clone();
    let entry = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        parse_gzip_ustar(&archive).map(|entries| entries.into_iter().find(|e| e.path == target))
    })
    .await
    .map_err(|_| ApiError::internal("join archive reader"))?
    .map_err(|_| ApiError::internal("parse stored skill archive"))?
    .ok_or_else(ApiError::not_found)?;
    let text = String::from_utf8(entry.data.to_vec())
        .map_err(|_| ApiError::internal("decode text file"))?;

    // Commit the audit record first: if it cannot be written, no plaintext is returned.
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin file view audit"))?;
    record_audit_tx(
        &mut tx,
        state.clock.now_unix(),
        Some(&auth.user_id),
        "skill.file_view",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "path": wanted })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit file view audit"))?;

    Ok((
        [
            (CONTENT_TYPE, "text/plain; charset=utf-8"),
            (CACHE_CONTROL, "no-store"),
        ],
        text,
    ))
}

/// Asks the current state of installed skill versions in one call. Read only. Answers `NOT_FOUND`
/// for anything the caller could not see, so unapproved skills are not revealed.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/skills/status",
    tag = "synapse-lab-sharing",
    request_body = SkillStatusRequest,
    responses(
        (status = 200, description = "One entry per requested item, in request order", body = SkillStatusResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`)", body = ErrorBody),
        (status = 422, description = "More than 200 items (`validation_error`)", body = ErrorBody)
    )
)]
pub async fn v1_skills_status(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    ApiJson(body): ApiJson<SkillStatusRequest>,
) -> Result<Json<SkillStatusResponse>, ApiError> {
    if body.items.len() > MAX_STATUS_ITEMS {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
            "At most 200 items can be asked at once",
        ));
    }
    let mut items = Vec::with_capacity(body.items.len());
    for item in body.items {
        items.push(skill_status(&state, &auth.user_id, item).await?);
    }
    Ok(Json(SkillStatusResponse { items }))
}

/// A skill is only known to this API once a version of it has been approved and is visible to the
/// caller's group scope. Removing a user from a group or narrowing a skill's group scope hides
/// the skill (`NOT_FOUND`) so the client clears its local cache.
async fn skill_status(
    state: &AppState,
    caller_id: &str,
    item: SkillStatusQueryItem,
) -> Result<SkillStatusItem, ApiError> {
    let vis = version_visible_sql("s", "v", "?2");
    let skill = sqlx::query_as::<_, (Option<String>, String, bool, bool)>(&format!(
        r#"SELECT s.deleted_at, s.owner_id,
                      EXISTS (SELECT 1 FROM skill_versions v
                              WHERE v.skill_id = s.id AND v.status IN ('ACTIVE', 'BLOCKED')),
                      EXISTS (SELECT 1 FROM skill_versions v
                              WHERE v.skill_id = s.id AND v.status IN ('ACTIVE', 'BLOCKED')
                                AND (s.owner_id = ?2 OR {vis}))
               FROM skills s WHERE s.id = ?1"#
    ))
    .bind(&item.skill_id)
    .bind(caller_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill status lookup"))?;
    let (skill_state, is_owner) = match skill {
        Some((None, owner_id, true, true)) => {
            // An installed copy of an inactive skill stays in use (ADR-0047).
            let state = if is_skill_disabled(&state.db, &item.skill_id).await? {
                ApiSkillState::Disabled
            } else {
                ApiSkillState::Active
            };
            (state, owner_id == caller_id)
        }
        Some((Some(_), owner_id, true, _)) => (ApiSkillState::Deleted, owner_id == caller_id),
        _ => (ApiSkillState::NotFound, false),
    };

    let installed = sqlx::query_as::<_, (String, Option<i64>)>(
        "SELECT status, version_number FROM skill_versions WHERE id = ? AND skill_id = ?",
    )
    .bind(&item.version_id)
    .bind(&item.skill_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill version status lookup"))?;
    let installed_visible = if skill_state != ApiSkillState::NotFound
        && skill_state != ApiSkillState::Deleted
        && !is_owner
    {
        is_version_visible_to_user(&state.db, &item.skill_id, &item.version_id, caller_id).await?
    } else {
        skill_state != ApiSkillState::NotFound
    };
    let (version_status, installed_number) = match installed {
        Some((status, number)) if installed_visible => match status.as_str() {
            "ACTIVE" => (ApiSkillVersionState::Active, number),
            "BLOCKED" => (ApiSkillVersionState::Blocked, number),
            _ => (ApiSkillVersionState::NotFound, None),
        },
        _ => (ApiSkillVersionState::NotFound, None),
    };

    let latest = if skill_state == ApiSkillState::Active {
        sqlx::query_as::<_, (String, Option<i64>)>(&format!(
            r#"SELECT v.id, v.version_number
               FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               WHERE v.skill_id = ?1 AND v.status = 'ACTIVE'
                 AND (s.owner_id = ?2 OR {vis})
               ORDER BY v.version_number DESC, v.created_at DESC, v.id DESC LIMIT 1"#
        ))
        .bind(&item.skill_id)
        .bind(caller_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("latest skill version lookup"))?
    } else {
        None
    };
    let update_available = match (&latest, installed_number) {
        (Some((latest_id, Some(latest_number))), Some(installed_number)) => {
            *latest_id != item.version_id && *latest_number > installed_number
        }
        _ => false,
    };
    Ok(SkillStatusItem {
        skill_id: item.skill_id,
        version_id: item.version_id,
        skill_state,
        version_status,
        latest_version_number: latest
            .as_ref()
            .and_then(|(_, n)| n.map(|n| n.max(0) as u32)),
        latest_version_id: latest.map(|(id, _)| id),
        update_available,
    })
}
