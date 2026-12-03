use std::sync::Arc;

use adehone_crypto::{
    decrypt_content, encrypt_content, generate_content_key, generate_prefixed_id, hpke_context,
    seal_key_for_device, skill_aad, WrappedKey,
};
use adehone_domain::format_unix_utc;
use adehone_skill_package::limits::MAX_COMPRESSED_BYTES;
use adehone_skill_package::naming::validate_bundle_name;
use adehone_skill_package::{sha256_hex, verify_bundle, ExpectedReservation};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderName, HeaderValue, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth_extractors::{record_audit_tx, AppAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::idempotency::{
    extract_idempotency_key, hash_json_payload, lookup_idempotency, IDEMPOTENCY_TTL_SECONDS,
};
use crate::pagination::{decode_cursor, encode_cursor};
use crate::skill_review::{
    has_approved_version, has_pending_version, record_review_tx, record_skill_deletion_tx,
    review_pending, ReviewAction, ReviewEntry,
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
}

const VERSION_SELECT: &str = r#"
SELECT id, skill_id, bundle_digest, archive_sha256, compressed_bytes, manifest_json,
       release_notes, status, reject_reason, created_at
FROM skill_versions
"#;

fn version_status(raw: &str) -> Result<ApiSkillVersionStatus, ApiError> {
    ApiSkillVersionStatus::from_db_str(raw)
        .ok_or_else(|| ApiError::internal("unknown skill version status"))
}

impl VersionRow {
    /// The rejection reason is only for the owner.
    fn into_dto(self, for_owner: bool) -> Result<SkillVersionDto, ApiError> {
        Ok(SkillVersionDto {
            status: version_status(&self.status)?,
            rejection_reason: self.reject_reason.filter(|_| for_owner),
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
/// for anyone but its owner.
fn require_distributable(status: &str, is_owner: bool) -> Result<(), ApiError> {
    match version_status(status)? {
        ApiSkillVersionStatus::Active => Ok(()),
        ApiSkillVersionStatus::Blocked => Err(version_blocked()),
        _ if is_owner => Err(version_not_approved()),
        _ => Err(ApiError::not_found()),
    }
}

/// Refuses a caller who does not own the skill, without revealing a skill they cannot see.
async fn not_owner_error(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    skill_id: &str,
    message: &str,
) -> ApiError {
    match has_approved_version(&mut **tx, skill_id).await {
        Ok(true) => ApiError::forbidden("not_skill_owner", message),
        Ok(false) => ApiError::not_found(),
        Err(err) => err,
    }
}

/// Lists and searches skills with an approved version. `mine=true` lists the caller's own skills
/// in any review state.
#[utoipa::path(
    get,
    path = "/v1/adehone/skills",
    tag = "adehone-sharing",
    params(
        ("q" = Option<String>, Query, description = "Case-insensitive bundle name search"),
        ("mine" = Option<bool>, Query, description = "Only the caller's skills, including unapproved ones"),
        ("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")
    ),
    responses(
        (status = 200, description = "Paginated skill catalog", body = SkillListResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_skills_list(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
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

    let (cursor_created_at, cursor_id) = decode_cursor(query.cursor.as_deref())?;

    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<_, (String, String, String, String, String)>(
        r#"SELECT id, name, owner_id, visibility, created_at
           FROM skills
           WHERE deleted_at IS NULL
             AND status = 'ACTIVE'
             AND (?1 IS NULL OR LOWER(name) LIKE ?1)
             AND (?2 IS NULL OR created_at < ?2 OR (created_at = ?2 AND id < ?3))
             AND CASE
                   WHEN ?4 IS NULL THEN EXISTS (
                     SELECT 1 FROM skill_versions v
                     WHERE v.skill_id = skills.id AND v.status IN ('ACTIVE', 'BLOCKED'))
                   ELSE owner_id = ?4
                 END
           ORDER BY created_at DESC, id DESC
           LIMIT 51"#,
    )
    .bind(&q_like)
    .bind(&cursor_created_at)
    .bind(&cursor_id)
    .bind(mine.then_some(auth.user_id.as_str()))
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list skills"))?;

    let has_more = rows.len() > 50;
    let mut items = Vec::with_capacity(rows.len().min(50));
    for (id, name, owner_id, visibility, created_at) in rows.into_iter().take(50) {
        let latest = sqlx::query_as::<_, (String, String)>(
            r#"SELECT id, manifest_json
               FROM skill_versions
               WHERE skill_id = ? AND status = 'ACTIVE'
               ORDER BY created_at DESC, id DESC
               LIMIT 1"#,
        )
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("latest skill version"))?;

        let (latest_version_id, description) = match latest {
            Some((ver_id, manifest_json)) => {
                let desc = serde_json::from_str::<Value>(&manifest_json)
                    .ok()
                    .and_then(|v| {
                        v.get("description")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                (Some(ver_id), desc)
            }
            None => (None, None),
        };

        let latest_request = if mine {
            latest_request(&state, &id).await?
        } else {
            None
        };

        items.push(SkillSummaryDto {
            id,
            name,
            owner_id,
            visibility,
            latest_version_id,
            description,
            created_at,
            latest_request,
        });
    }

    let next_cursor = if has_more {
        items.last().map(|s| encode_cursor(&s.created_at, &s.id))
    } else {
        None
    };

    Ok(Json(SkillListResponse { items, next_cursor }))
}

async fn latest_request(
    state: &AppState,
    skill_id: &str,
) -> Result<Option<SkillRequestDto>, ApiError> {
    sqlx::query_as::<_, (String, String, Option<String>, String)>(
        r#"SELECT id, status, reject_reason, created_at
           FROM skill_versions
           WHERE skill_id = ?
           ORDER BY created_at DESC, rowid DESC
           LIMIT 1"#,
    )
    .bind(skill_id)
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

/// Returns skill details, versions (with manifest), and shares.
#[utoipa::path(
    get,
    path = "/v1/adehone/skills/{id}",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    responses(
        (status = 200, description = "Skill details", body = SkillDetailResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_detail(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(skill_id): Path<String>,
) -> Result<Json<SkillDetailResponse>, ApiError> {
    let skill_row = sqlx::query_as::<_, (String, String, String, String, String)>(
        "SELECT id, name, owner_id, visibility, created_at FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&skill_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill detail lookup"))?;

    let Some((id, name, owner_id, visibility, created_at)) = skill_row else {
        return Err(ApiError::not_found());
    };

    let can_manage = owner_id == auth.user_id;
    if !can_manage && !has_approved_version(&state.db, &id).await? {
        return Err(ApiError::not_found());
    }

    let versions = sqlx::query_as::<_, VersionRow>(&format!(
        r#"{VERSION_SELECT}
           WHERE skill_id = ?1 AND (?2 OR status IN ('ACTIVE', 'BLOCKED'))
           ORDER BY created_at DESC, id DESC"#
    ))
    .bind(&id)
    .bind(can_manage)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill versions lookup"))?
    .into_iter()
    .map(|row| row.into_dto(can_manage))
    .collect::<Result<Vec<_>, _>>()?;

    let shares = if can_manage {
        let share_rows = sqlx::query_as::<
            _,
            (
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
                String,
            ),
        >(
            r#"SELECT id, pinned_version_id, created_by, expires_at, revoked_at, created_at
               FROM skill_shares
               WHERE skill_id = ?
               ORDER BY created_at DESC"#,
        )
        .bind(&id)
        .fetch_all(&state.db)
        .await
        .map_err(|_| ApiError::internal("skill shares lookup"))?;

        share_rows
            .into_iter()
            .map(
                |(sid, pinned_version_id, created_by, expires_at, revoked_at, s_created)| {
                    SkillShareSummaryDto {
                        id: sid,
                        skill_id: id.clone(),
                        pinned_version_id,
                        created_by,
                        expires_at: expires_at
                            .and_then(|s| s.parse::<i64>().ok())
                            .map(format_unix_utc),
                        revoked_at,
                        created_at: s_created,
                    }
                },
            )
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(SkillDetailResponse {
        id,
        name,
        owner_id,
        visibility,
        can_manage,
        created_at,
        versions,
        shares,
    }))
}

/// Reserves a server-issued `packageId` (`skillId`) and `versionId` for 30 minutes (`Idempotency-Key` supported).
#[utoipa::path(
    post,
    path = "/v1/adehone/skills/uploads",
    tag = "adehone-sharing",
    request_body = SkillUploadReserveRequest,
    responses(
        (status = 201, description = "Upload reservation issued", body = SkillUploadReserveResponse),
        (status = 400, description = "Invalid bundle name", body = ErrorBody),
        (status = 401, description = "Session revoked or unauthorized", body = ErrorBody),
        (status = 403, description = "Not owner of target skillId", body = ErrorBody),
        (status = 409, description = "Skill name taken, a share request already pending, or idempotency conflict", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_reserve(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    headers: HeaderMap,
    Json(req): Json<SkillUploadReserveRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let route = "POST /v1/adehone/skills/uploads";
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

    let skill_id = if let Some(ref existing_skill_id) = req.skill_id {
        let row = sqlx::query_as::<_, (String, String)>(
            "SELECT owner_id, name FROM skills WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(existing_skill_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup target skill"))?;

        let Some((owner_id, existing_name)) = row else {
            return Err(ApiError::not_found());
        };
        if owner_id != auth.user_id {
            return Err(not_owner_error(
                &mut tx,
                existing_skill_id,
                "Only the skill owner can publish a new version",
            )
            .await);
        }
        if existing_name != req.name {
            return Err(ApiError::bad_request(
                "skill_name_mismatch",
                "Bundle name must match the existing skill name",
            ));
        }
        if has_pending_version(&mut *tx, existing_skill_id).await? {
            return Err(review_pending());
        }
        existing_skill_id.clone()
    } else {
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

        generate_prefixed_id("pkg")
    };

    let upload_id = generate_prefixed_id("upl");
    let version_id = generate_prefixed_id("ver");

    sqlx::query(
        r#"INSERT INTO skill_uploads
           (id, user_id, skill_id, version_id, name, status, expires_at, created_at)
           VALUES (?, ?, ?, ?, ?, 'RESERVED', ?, ?)"#,
    )
    .bind(&upload_id)
    .bind(&auth.user_id)
    .bind(&skill_id)
    .bind(&version_id)
    .bind(&req.name)
    .bind(expires_unix.to_string())
    .bind(&now_iso)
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
    path = "/v1/adehone/skills/uploads/{id}/content",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    responses(
        (status = 204, description = "Encrypted archive staged for finalize"),
        (status = 400, description = "Empty upload or invalid state", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "Upload reservation not found or expired", body = ErrorBody),
        (status = 413, description = "Archive exceeds 40 MiB limit", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_content(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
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
    path = "/v1/adehone/skills/uploads/{id}/finalize",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    request_body = SkillUploadFinalizeRequest,
    responses(
        (status = 200, description = "Skill version stored and waiting for approval", body = SkillVersionDto),
        (status = 400, description = "Archive verification or checksum failed", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "Idempotency, state, or pending share request conflict", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_finalize(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    headers: HeaderMap,
    Path(upload_id): Path<String>,
    Json(req): Json<SkillUploadFinalizeRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let route = format!("POST /v1/adehone/skills/uploads/{upload_id}/finalize");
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
        ),
    >(
        r#"SELECT user_id, skill_id, version_id, name, status, expires_at,
                  temp_blob_sha256, temp_wrapped_key_json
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
    )) = row
    else {
        return Err(ApiError::not_found());
    };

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

    // Encrypt finalized archive under a brand-new per-version content key with target-bound AAD.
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
    let manifest_json = serde_json::to_string(&verified.manifest)
        .map_err(|_| ApiError::internal("serialize manifest"))?;
    let manifest_val = serde_json::to_value(&verified.manifest).unwrap_or(Value::Null);

    // Explicitly release zeroizing plaintext buffer and validation permit before DB transaction.
    drop(plaintext);
    drop(permit);

    let final_blob_sha = state
        .blobs
        .put_ciphertext(&final_ct)
        .await
        .map_err(|_| ApiError::internal("store finalized skill ciphertext"))?;

    let resp = SkillVersionDto {
        id: version_id,
        skill_id,
        bundle_digest: verified.manifest.bundle_digest,
        archive_sha256: verified.archive_sha256,
        compressed_bytes: verified.compressed_bytes as u64,
        manifest: manifest_val,
        release_notes: req.release_notes,
        status: ApiSkillVersionStatus::Pending,
        rejection_reason: None,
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
    };
    if let Err(err) = commit_share_request(&state, &auth.user_id, now_unix, request).await {
        // Nothing refers to the new ciphertext when the request was not recorded.
        let _ = state.blobs.delete_ciphertext(&final_blob_sha).await;
        return Err(err);
    }

    // Clean up temporary encrypted upload blob now that finalized ciphertext is committed.
    if temp_blob_sha != final_blob_sha {
        let _ = state.blobs.delete_ciphertext(&temp_blob_sha).await;
    }

    Ok((StatusCode::OK, Json(resp)))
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
    let existing_skill = sqlx::query_as::<_, (String,)>(
        "SELECT owner_id FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check skill in finalize"))?;

    match existing_skill {
        Some((existing_owner,)) => {
            if existing_owner != user_id {
                return Err(ApiError::forbidden(
                    "not_skill_owner",
                    "Only the skill owner can publish a new version",
                ));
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
        }
        None => {
            let insert_skill = sqlx::query(
                r#"INSERT INTO skills (id, owner_id, name, visibility, status, created_at)
                   VALUES (?, ?, ?, 'org', 'ACTIVE', ?)"#,
            )
            .bind(skill_id)
            .bind(user_id)
            .bind(request.bundle_name)
            .bind(&version.created_at)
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

    sqlx::query(
        r#"INSERT INTO skill_versions
           (id, skill_id, bundle_digest, archive_sha256, blob_sha256, compressed_bytes,
            manifest_json, wrapped_key_json, release_notes, status, published_by, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'PENDING', ?, ?)"#,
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
    .bind(user_id)
    .bind(&version.created_at)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill_version"))?;

    record_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id,
            version_id: Some(&version.id),
            action: ReviewAction::Requested,
            scope: None,
            reason: None,
            actor_id: user_id,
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

/// Cancels the caller's own pending share request.
#[utoipa::path(
    post,
    path = "/v1/adehone/skills/{id}/versions/{version_id}/withdraw",
    tag = "adehone-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (status = 200, description = "Share request withdrawn", body = SkillVersionDto),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not skill owner", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody),
        (status = 409, description = "The version is not pending", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_withdraw(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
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
        r#"SELECT v.status, s.owner_id FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.id = ? AND v.skill_id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&version_id)
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup withdrawn version"))?;
    let Some((status, owner_id)) = current else {
        return Err(ApiError::not_found());
    };
    let status = version_status(&status)?;
    if owner_id != auth.user_id {
        return Err(match status {
            ApiSkillVersionStatus::Active | ApiSkillVersionStatus::Blocked => ApiError::forbidden(
                "not_skill_owner",
                "Only the skill owner can withdraw a share request",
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
            actor_id: &auth.user_id,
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
    let withdrawn = sqlx::query_as::<_, VersionRow>(&format!("{VERSION_SELECT} WHERE id = ?"))
        .bind(&version_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("read withdrawn version"))?
        .into_dto(true)?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit withdraw"))?;
    Ok(Json(withdrawn))
}

/// Downloads the encrypted skill archive ciphertext (`application/octet-stream`).
#[utoipa::path(
    get,
    path = "/v1/adehone/skills/{id}/versions/{version_id}/content",
    tag = "adehone-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (status = 200, description = "Encrypted skill archive ciphertext"),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill version is blocked, or the owner asked for an unapproved version", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_content(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let row = sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT v.blob_sha256, v.status, s.owner_id
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill version content lookup"))?;

    let Some((blob_sha256, status, owner_id)) = row else {
        return Err(ApiError::not_found());
    };
    require_distributable(&status, owner_id == auth.user_id)?;

    let ciphertext = state
        .blobs
        .get_ciphertext(&blob_sha256)
        .await
        .map_err(|_| ApiError::internal("read skill ciphertext"))?;

    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    if let Ok(v) = HeaderValue::from_str(&blob_sha256) {
        headers.insert(HeaderName::from_static("x-skill-blob-sha256"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&version_id) {
        headers.insert(HeaderName::from_static("x-skill-version-id"), v);
    }

    Ok((StatusCode::OK, headers, ciphertext))
}

/// Issues a device-bound RFC 9180 HPKE sealed content key for an active skill version
/// and records the key issuance in `audit_logs`.
#[utoipa::path(
    post,
    path = "/v1/adehone/skills/{id}/versions/{version_id}/key",
    tag = "adehone-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("version_id" = String, Path, description = "Skill version ID")
    ),
    responses(
        (status = 200, description = "Device-bound HPKE sealed content key", body = HpkeKeyDeliveryResponse),
        (status = 401, description = "Unauthorized or revoked user/device", body = ErrorBody),
        (status = 403, description = "Skill version is blocked, or the owner asked for an unapproved version", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_key(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    let row = sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT v.wrapped_key_json, v.status, s.owner_id
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill key lookup"))?;

    let Some((wrapped_key_json, status, owner_id)) = row else {
        return Err(ApiError::not_found());
    };
    require_distributable(&status, owner_id == auth.user_id)?;

    let (pub_b64,): (String,) =
        sqlx::query_as("SELECT public_key_b64 FROM devices WHERE id = ? AND revoked_at IS NULL")
            .bind(&auth.device_id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| ApiError::unauthorized("session_revoked", "Device is revoked"))?;

    let device_pk = B64
        .decode(pub_b64.trim())
        .map_err(|_| ApiError::bad_request("invalid_device_key", "Device public key is invalid"))?;

    let wrapped: WrappedKey = serde_json::from_str(&wrapped_key_json)
        .map_err(|_| ApiError::internal("parse skill wrapped key"))?;
    let aad = skill_aad(&skill_id, &version_id);
    let content_key = state
        .master_keys
        .unwrap_content_key(&wrapped, &aad)
        .map_err(|_| ApiError::internal("unwrap skill content key"))?;

    let ctx = hpke_context(&state.server_id, &auth.device_id, &skill_id, &version_id);
    let sealed = seal_key_for_device(&device_pk, &ctx, &content_key).map_err(|_| {
        ApiError::bad_request(
            "invalid_device_key",
            "Failed to seal content key to device X25519 public key",
        )
    })?;

    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin key audit tx"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.key_issue",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "deviceId": auth.device_id })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit key audit"))?;

    Ok(Json(HpkeKeyDeliveryResponse {
        encapped_key_b64: sealed.encapped_key_b64,
        ciphertext_b64: sealed.ciphertext_b64,
        revision: None,
    }))
}

/// Creates a share link for a skill (`Idempotency-Key` supported; login still required to resolve).
#[utoipa::path(
    post,
    path = "/v1/adehone/skills/{id}/shares",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = SkillShareCreateRequest,
    responses(
        (status = 201, description = "Share link created", body = SkillShareSummaryDto),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not skill owner, or the pinned version is blocked or unapproved", body = ErrorBody),
        (status = 404, description = "Skill or pinned version not found", body = ErrorBody),
        (status = 409, description = "No version has been approved yet, or idempotency conflict", body = ErrorBody)
    )
)]
pub async fn v1_skill_share_create(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    headers: HeaderMap,
    Path(skill_id): Path<String>,
    Json(req): Json<SkillShareCreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let route = format!("POST /v1/adehone/skills/{skill_id}/shares");
    let idem_key = extract_idempotency_key(&headers);
    let req_hash = hash_json_payload(&req);

    if let Some(ref key) = idem_key {
        if let Some((status, body_json)) =
            lookup_idempotency(&state.db, &auth.user_id, &route, key, &req_hash).await?
        {
            let parsed: SkillShareSummaryDto = serde_json::from_str(&body_json)
                .map_err(|_| ApiError::internal("decode idempotent share"))?;
            return Ok((status, Json(parsed)));
        }
    }

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let expires_unix = req
        .expires_in_hours
        .map(|h| now_unix + i64::from(h.clamp(1, 24 * 365)) * 3600);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin share create tx"))?;

    let skill_row = sqlx::query_as::<_, (String,)>(
        "SELECT owner_id FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup skill for share"))?;
    let Some((owner_id,)) = skill_row else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        return Err(not_owner_error(
            &mut tx,
            &skill_id,
            "Only the skill owner can create share links",
        )
        .await);
    }
    if !has_approved_version(&mut *tx, &skill_id).await? {
        return Err(ApiError::conflict(
            "skill_not_approved",
            "Share links can be created once a version has been approved",
        ));
    }

    if let Some(ref pinned_id) = req.pinned_version_id {
        let ver_row = sqlx::query_as::<_, (String,)>(
            "SELECT status FROM skill_versions WHERE id = ? AND skill_id = ?",
        )
        .bind(pinned_id)
        .bind(&skill_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lookup pinned version"))?;
        let Some((v_status,)) = ver_row else {
            return Err(ApiError::not_found());
        };
        require_distributable(&v_status, true)?;
    }

    let share_id = generate_prefixed_id("shr");
    let expires_db = expires_unix.map(|ts| ts.to_string());

    sqlx::query(
        r#"INSERT INTO skill_shares (id, skill_id, pinned_version_id, created_by, expires_at, revoked_at, created_at)
           VALUES (?, ?, ?, ?, ?, NULL, ?)"#,
    )
    .bind(&share_id)
    .bind(&skill_id)
    .bind(&req.pinned_version_id)
    .bind(&auth.user_id)
    .bind(&expires_db)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill_share"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill_share.create",
        "skill_share",
        Some(&share_id),
        None,
        "SUCCESS",
        Some(&json!({ "skillId": skill_id, "pinnedVersionId": req.pinned_version_id })),
    )
    .await?;

    let resp = SkillShareSummaryDto {
        id: share_id,
        skill_id,
        pinned_version_id: req.pinned_version_id,
        created_by: auth.user_id.clone(),
        expires_at: expires_unix.map(format_unix_utc),
        revoked_at: None,
        created_at: now_iso,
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
        .bind(&route)
        .bind(key)
        .bind(&req_hash)
        .bind(&body_json)
        .bind(&exp)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save share idempotency"))?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit share create"))?;

    Ok((StatusCode::CREATED, Json(resp)))
}

/// Resolves a share link target (authentication required per D1).
#[utoipa::path(
    get,
    path = "/v1/adehone/skill-shares/{share_id}",
    tag = "adehone-sharing",
    params(("share_id" = String, Path, description = "Share link ID")),
    responses(
        (status = 200, description = "Resolved share link and target skill version", body = SkillShareResolveResponse),
        (status = 401, description = "Login required", body = ErrorBody),
        (status = 403, description = "Target version blocked", body = ErrorBody),
        (status = 404, description = "Share link not found, revoked, or expired", body = ErrorBody)
    )
)]
pub async fn v1_skill_share_resolve(
    State(state): State<Arc<AppState>>,
    _auth: AppAuth,
    Path(share_id): Path<String>,
) -> Result<Json<SkillShareResolveResponse>, ApiError> {
    let now_unix = state.clock.now_unix();

    #[allow(clippy::type_complexity)]
    let row = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        r#"SELECT sh.id, sh.skill_id, s.name, sh.pinned_version_id, sh.created_by,
                  sh.expires_at, sh.revoked_at, sh.created_at
           FROM skill_shares sh
           JOIN skills s ON s.id = sh.skill_id
           WHERE sh.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&share_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("resolve share"))?;

    let Some((
        id,
        skill_id,
        skill_name,
        pinned_version_id,
        created_by,
        expires_at_db,
        revoked_at,
        created_at,
    )) = row
    else {
        return Err(ApiError::not_found());
    };

    if revoked_at.is_some() {
        return Err(ApiError::not_found());
    }
    if let Some(ref exp_str) = expires_at_db {
        if exp_str.parse::<i64>().unwrap_or(0) <= now_unix {
            return Err(ApiError::not_found());
        }
    }

    let ver_row = if let Some(ref pinned) = pinned_version_id {
        sqlx::query_as::<_, VersionRow>(&format!("{VERSION_SELECT} WHERE id = ? AND skill_id = ?"))
            .bind(pinned)
            .bind(&skill_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| ApiError::internal("resolve pinned version"))?
    } else {
        sqlx::query_as::<_, VersionRow>(&format!(
            r#"{VERSION_SELECT}
               WHERE skill_id = ? AND status = 'ACTIVE'
               ORDER BY created_at DESC, id DESC
               LIMIT 1"#
        ))
        .bind(&skill_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("resolve latest version"))?
    };

    let Some(ver_row) = ver_row else {
        return Err(ApiError::not_found());
    };
    // A link never reveals a version that was not approved.
    require_distributable(&ver_row.status, false)?;
    let version = ver_row.into_dto(false)?;

    let share = SkillShareSummaryDto {
        id,
        skill_id: skill_id.clone(),
        pinned_version_id,
        created_by,
        expires_at: expires_at_db
            .and_then(|s| s.parse::<i64>().ok())
            .map(format_unix_utc),
        revoked_at: None,
        created_at,
    };

    Ok(Json(SkillShareResolveResponse {
        share,
        skill_id,
        skill_name,
        version,
    }))
}

/// Revokes a skill share link (share creator or skill owner).
#[utoipa::path(
    delete,
    path = "/v1/adehone/skill-shares/{share_id}",
    tag = "adehone-sharing",
    params(("share_id" = String, Path, description = "Share link ID")),
    responses(
        (status = 204, description = "Share link revoked"),
        (status = 403, description = "Not authorized to revoke share", body = ErrorBody),
        (status = 404, description = "Share link not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_share_revoke(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(share_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin share revoke tx"))?;

    let row = sqlx::query_as::<_, (String, String)>(
        r#"SELECT sh.created_by, s.owner_id
           FROM skill_shares sh
           JOIN skills s ON s.id = sh.skill_id
           WHERE sh.id = ? AND sh.revoked_at IS NULL"#,
    )
    .bind(&share_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup share for revoke"))?;

    let Some((created_by, owner_id)) = row else {
        return Err(ApiError::not_found());
    };
    if auth.user_id != created_by && auth.user_id != owner_id {
        return Err(ApiError::forbidden(
            "forbidden",
            "Only the share creator or skill owner can revoke this share link",
        ));
    }

    sqlx::query("UPDATE skill_shares SET revoked_at = ?, version = version + 1 WHERE id = ?")
        .bind(&now_iso)
        .bind(&share_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("revoke share"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill_share.revoke",
        "skill_share",
        Some(&share_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit share revoke"))?;
    Ok(StatusCode::NO_CONTENT)
}

/// Soft-deletes a skill owned by the authenticated user and revokes its active share links.
#[utoipa::path(
    delete,
    path = "/v1/adehone/skills/{id}",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    responses(
        (status = 204, description = "Skill deleted"),
        (status = 403, description = "Not skill owner", body = ErrorBody),
        (status = 404, description = "Skill not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_delete(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(skill_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin skill delete tx"))?;

    let row = sqlx::query_as::<_, (String,)>(
        "SELECT owner_id FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup skill for delete"))?;

    let Some((owner_id,)) = row else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        return Err(not_owner_error(
            &mut tx,
            &skill_id,
            "Only the skill owner can delete this skill",
        )
        .await);
    }

    sqlx::query(
        "UPDATE skills SET status = 'DELETED', deleted_at = ?, version = version + 1 WHERE id = ?",
    )
    .bind(&now_iso)
    .bind(&skill_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("soft delete skill"))?;

    sqlx::query("UPDATE skill_shares SET revoked_at = ?, version = version + 1 WHERE skill_id = ? AND revoked_at IS NULL")
        .bind(&now_iso)
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("revoke shares on skill delete"))?;

    let withdrawn = record_skill_deletion_tx(
        &mut tx,
        now_unix,
        &skill_id,
        &auth.user_id,
        ReviewAction::OwnerDeleted,
        None,
    )
    .await?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.delete",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        withdrawn
            .map(|version_id| json!({ "withdrawnVersionId": version_id }))
            .as_ref(),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill delete"))?;
    Ok(StatusCode::NO_CONTENT)
}
