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
use sha2::{Digest, Sha256};

use crate::auth_extractors::{record_audit_tx, AppAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::state::AppState;

const UPLOAD_RESERVATION_TTL_SECONDS: i64 = 30 * 60; // 30 minutes
const IDEMPOTENCY_TTL_SECONDS: i64 = 24 * 3600; // 24 hours

fn extract_idempotency_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn hash_json_payload<T: serde::Serialize>(payload: &T) -> String {
    let mut hasher = Sha256::new();
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    hasher.update(&bytes);
    hex::encode(hasher.finalize())
}

async fn lookup_idempotency(
    state: &AppState,
    scope_key: &str,
    route: &str,
    key: &str,
    req_hash: &str,
) -> Result<Option<(StatusCode, String)>, ApiError> {
    let existing = sqlx::query_as::<_, (String, i64, String)>(
        r#"SELECT request_hash, response_status, response_body_json
           FROM idempotency_keys
           WHERE scope_key = ? AND route = ? AND idempotency_key = ?"#,
    )
    .bind(scope_key)
    .bind(route)
    .bind(key)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("idempotency lookup"))?;

    if let Some((stored_hash, stored_status, stored_body)) = existing {
        if stored_hash != req_hash {
            return Err(ApiError::conflict(
                "idempotency_conflict",
                "Idempotency-Key was already used with a different request payload",
            ));
        }
        let status = StatusCode::from_u16(stored_status as u16).unwrap_or(StatusCode::OK);
        return Ok(Some((status, stored_body)));
    }
    Ok(None)
}

fn temp_upload_aad(upload_id: &str) -> Vec<u8> {
    format!("adehone:v1:skill-upload:{upload_id}").into_bytes()
}

#[derive(Debug, Deserialize)]
pub struct SkillsCatalogQuery {
    pub q: Option<String>,
    pub cursor: Option<String>,
}

/// Lists and searches organization skills visible to authenticated active users.
#[utoipa::path(
    get,
    path = "/v1/adehone/skills",
    tag = "adehone-sharing",
    responses(
        (status = 200, description = "Paginated skill catalog", body = SkillListResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_skills_list(
    State(state): State<Arc<AppState>>,
    _auth: AppAuth,
    Query(query): Query<SkillsCatalogQuery>,
) -> Result<Json<SkillListResponse>, ApiError> {
    let q_like = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));

    #[allow(clippy::type_complexity)]
    let rows = sqlx::query_as::<_, (String, String, String, String, String)>(
        r#"SELECT id, name, owner_id, visibility, created_at
           FROM skills
           WHERE deleted_at IS NULL
             AND status = 'ACTIVE'
             AND (?1 IS NULL OR LOWER(name) LIKE ?1)
             AND (?2 IS NULL OR id > ?2)
           ORDER BY created_at DESC, id ASC
           LIMIT 51"#,
    )
    .bind(&q_like)
    .bind(&query.cursor)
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

        items.push(SkillSummaryDto {
            id,
            name,
            owner_id,
            visibility,
            latest_version_id,
            description,
            created_at,
        });
    }

    let next_cursor = if has_more {
        items.last().map(|s| s.id.clone())
    } else {
        None
    };

    Ok(Json(SkillListResponse { items, next_cursor }))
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

    #[allow(clippy::type_complexity)]
    let ver_rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            i64,
            String,
            Option<String>,
            String,
            String,
        ),
    >(
        r#"SELECT id, bundle_digest, archive_sha256, compressed_bytes, manifest_json,
                  release_notes, status, created_at
           FROM skill_versions
           WHERE skill_id = ?
           ORDER BY created_at DESC, id DESC"#,
    )
    .bind(&id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill versions lookup"))?;

    let versions = ver_rows
        .into_iter()
        .map(
            |(
                ver_id,
                bundle_digest,
                archive_sha256,
                compressed_bytes,
                manifest_json,
                release_notes,
                status,
                ver_created_at,
            )| SkillVersionDto {
                id: ver_id,
                skill_id: id.clone(),
                bundle_digest,
                archive_sha256,
                compressed_bytes: compressed_bytes.max(0) as u64,
                manifest: serde_json::from_str(&manifest_json).unwrap_or(Value::Null),
                release_notes,
                status,
                created_at: ver_created_at,
            },
        )
        .collect();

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
        (status = 409, description = "Skill name taken or idempotency conflict", body = ErrorBody)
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
            lookup_idempotency(&state, &auth.user_id, route, key, &req_hash).await?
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
            return Err(ApiError::forbidden(
                "not_skill_owner",
                "Only the skill owner can publish a new version",
            ));
        }
        if existing_name != req.name {
            return Err(ApiError::bad_request(
                "skill_name_mismatch",
                "Bundle name must match the existing skill name",
            ));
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
/// re-encrypts under a fresh version content key, commits metadata + audit log, and deletes the temp blob.
#[utoipa::path(
    post,
    path = "/v1/adehone/skills/uploads/{id}/finalize",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    request_body = SkillUploadFinalizeRequest,
    responses(
        (status = 200, description = "Skill version finalized", body = SkillVersionDto),
        (status = 400, description = "Archive verification or checksum failed", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "Idempotency or state conflict", body = ErrorBody)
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
            lookup_idempotency(&state, &auth.user_id, &route, key, &req_hash).await?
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

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin finalize tx"))?;

    // Upsert skills table (verify ownership if skill already exists)
    let existing_skill = sqlx::query_as::<_, (String,)>(
        "SELECT owner_id FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check skill in finalize"))?;

    match existing_skill {
        Some((existing_owner,)) => {
            if existing_owner != auth.user_id {
                return Err(ApiError::forbidden(
                    "not_skill_owner",
                    "Only the skill owner can publish a new version",
                ));
            }
            // A new version invalidates admin owner/delete decisions made on the older state.
            sqlx::query("UPDATE skills SET version = version + 1 WHERE id = ?")
                .bind(&skill_id)
                .execute(&mut *tx)
                .await
                .map_err(|_| ApiError::internal("bump skill version"))?;
        }
        None => {
            let insert_skill = sqlx::query(
                r#"INSERT INTO skills (id, owner_id, name, visibility, status, created_at)
                   VALUES (?, ?, ?, 'org', 'ACTIVE', ?)"#,
            )
            .bind(&skill_id)
            .bind(&auth.user_id)
            .bind(&bundle_name)
            .bind(&now_iso)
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
            manifest_json, wrapped_key_json, release_notes, status, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'ACTIVE', ?)"#,
    )
    .bind(&version_id)
    .bind(&skill_id)
    .bind(&verified.manifest.bundle_digest)
    .bind(&verified.archive_sha256)
    .bind(&final_blob_sha)
    .bind(verified.compressed_bytes as i64)
    .bind(&manifest_json)
    .bind(&final_wrapped_json)
    .bind(&req.release_notes)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert skill_version"))?;

    let finalized_upload = sqlx::query(
        r#"UPDATE skill_uploads
           SET status = 'FINALIZED', temp_blob_sha256 = NULL, temp_wrapped_key_json = NULL
           WHERE id = ? AND status = 'UPLOADED'"#,
    )
    .bind(&upload_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("mark upload finalized"))?;
    if finalized_upload.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "upload_already_closed",
            "Upload was already finalized concurrently",
        ));
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.publish",
        "skill_version",
        Some(&version_id),
        None,
        "SUCCESS",
        Some(&json!({
            "skillId": skill_id,
            "bundleName": bundle_name,
            "bundleDigest": verified.manifest.bundle_digest,
        })),
    )
    .await?;

    let resp = SkillVersionDto {
        id: version_id,
        skill_id,
        bundle_digest: verified.manifest.bundle_digest,
        archive_sha256: verified.archive_sha256,
        compressed_bytes: verified.compressed_bytes as u64,
        manifest: manifest_val,
        release_notes: req.release_notes,
        status: "ACTIVE".into(),
        created_at: now_iso,
    };

    if let Some(ref key) = idem_key {
        let body_json = serde_json::to_string(&resp).unwrap_or_default();
        let exp = (now_unix + IDEMPOTENCY_TTL_SECONDS).to_string();
        sqlx::query(
            r#"INSERT OR IGNORE INTO idempotency_keys
               (scope_key, route, idempotency_key, request_hash, response_status, response_body_json, expires_at)
               VALUES (?, ?, ?, ?, 200, ?, ?)"#,
        )
        .bind(&auth.user_id)
        .bind(&route)
        .bind(key)
        .bind(&req_hash)
        .bind(&body_json)
        .bind(&exp)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("save finalize idempotency"))?;
    }

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit finalize"))?;

    // Clean up temporary encrypted upload blob now that finalized ciphertext is committed.
    if temp_blob_sha != final_blob_sha {
        let _ = state.blobs.delete_ciphertext(&temp_blob_sha).await;
    }

    Ok((StatusCode::OK, Json(resp)))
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
        (status = 403, description = "Skill version is blocked", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_content(
    State(state): State<Arc<AppState>>,
    _auth: AppAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<impl IntoResponse, ApiError> {
    let row = sqlx::query_as::<_, (String, String)>(
        r#"SELECT v.blob_sha256, v.status
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill version content lookup"))?;

    let Some((blob_sha256, status)) = row else {
        return Err(ApiError::not_found());
    };
    if status != "ACTIVE" {
        return Err(ApiError::forbidden(
            "version_blocked",
            "This skill version has been blocked by an administrator",
        ));
    }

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
        (status = 403, description = "Skill version is blocked", body = ErrorBody),
        (status = 404, description = "Skill or version not found", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_key(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path((skill_id, version_id)): Path<(String, String)>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    let row = sqlx::query_as::<_, (String, String)>(
        r#"SELECT v.wrapped_key_json, v.status
           FROM skill_versions v
           JOIN skills s ON s.id = v.skill_id
           WHERE v.skill_id = ? AND v.id = ? AND s.deleted_at IS NULL"#,
    )
    .bind(&skill_id)
    .bind(&version_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("skill key lookup"))?;

    let Some((wrapped_key_json, status)) = row else {
        return Err(ApiError::not_found());
    };
    if status != "ACTIVE" {
        return Err(ApiError::forbidden(
            "version_blocked",
            "This skill version has been blocked by an administrator",
        ));
    }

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
        (status = 403, description = "Not skill owner", body = ErrorBody),
        (status = 404, description = "Skill or pinned version not found", body = ErrorBody)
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
            lookup_idempotency(&state, &auth.user_id, &route, key, &req_hash).await?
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
        return Err(ApiError::forbidden(
            "not_skill_owner",
            "Only the skill owner can create share links",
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
        if v_status != "ACTIVE" {
            return Err(ApiError::forbidden(
                "version_blocked",
                "Cannot pin a share link to a blocked version",
            ));
        }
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

    #[allow(clippy::type_complexity)]
    let ver_row: Option<(
        String,
        String,
        String,
        i64,
        String,
        Option<String>,
        String,
        String,
    )> = if let Some(ref pinned) = pinned_version_id {
        sqlx::query_as(
            r#"SELECT id, bundle_digest, archive_sha256, compressed_bytes, manifest_json,
                          release_notes, status, created_at
                   FROM skill_versions
                   WHERE id = ? AND skill_id = ?"#,
        )
        .bind(pinned)
        .bind(&skill_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("resolve pinned version"))?
    } else {
        sqlx::query_as(
            r#"SELECT id, bundle_digest, archive_sha256, compressed_bytes, manifest_json,
                          release_notes, status, created_at
                   FROM skill_versions
                   WHERE skill_id = ? AND status = 'ACTIVE'
                   ORDER BY created_at DESC, id DESC
                   LIMIT 1"#,
        )
        .bind(&skill_id)
        .fetch_optional(&state.db)
        .await
        .map_err(|_| ApiError::internal("resolve latest version"))?
    };

    let Some((
        ver_id,
        bundle_digest,
        archive_sha256,
        compressed_bytes,
        manifest_json,
        release_notes,
        ver_status,
        ver_created_at,
    )) = ver_row
    else {
        return Err(ApiError::not_found());
    };

    if ver_status != "ACTIVE" {
        return Err(ApiError::forbidden(
            "version_blocked",
            "Target skill version has been blocked by an administrator",
        ));
    }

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
        skill_id: skill_id.clone(),
        skill_name,
        version: SkillVersionDto {
            id: ver_id,
            skill_id,
            bundle_digest,
            archive_sha256,
            compressed_bytes: compressed_bytes.max(0) as u64,
            manifest: serde_json::from_str(&manifest_json).unwrap_or(Value::Null),
            release_notes,
            status: ver_status,
            created_at: ver_created_at,
        },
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
        return Err(ApiError::forbidden(
            "not_skill_owner",
            "Only the skill owner can delete this skill",
        ));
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

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.delete",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        None,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit skill delete"))?;
    Ok(StatusCode::NO_CONTENT)
}
