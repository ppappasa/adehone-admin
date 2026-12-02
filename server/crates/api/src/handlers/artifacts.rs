//! Encrypted artifact API (`/v1/adehone/artifacts*`, Stage 4).
//!
//! Only the latest revision is stored. Every update encrypts the new content under a new
//! content key bound to `adehone:v1:artifact:{id}:{revision}` and removes the previous ciphertext,
//! so a stale key can never open a newer revision (and vice versa).

use std::sync::Arc;

use adehone_crypto::{
    artifact_aad, encrypt_content, generate_content_key, generate_prefixed_id, hpke_context,
    seal_key_for_device, WrappedKey,
};
use adehone_domain::{
    format_unix_utc, validate_artifact_content_type, validate_artifact_file_name,
    validate_artifact_size, validate_artifact_title, MAX_ARTIFACT_BYTES,
};
use adehone_storage::StorageError;
use axum::extract::{Path, Query, State};
use axum::http::header::{HeaderName, HeaderValue, CONTENT_TYPE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::auth_extractors::{record_audit_tx, AppAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::idempotency::{
    claim_idempotency_tx, complete_idempotency_tx, extract_idempotency_key, hash_json_payload,
    lookup_idempotency, Claim, IDEMPOTENCY_TTL_SECONDS,
};
use crate::pagination::{decode_cursor, encode_cursor, PAGE_SIZE};
use crate::state::AppState;

/// Roles that manage every artifact (`docs/user-approval.md` §9, "스킬·아티팩트 관리").
const ARTIFACT_ADMIN_ROLES: &str = "('SYSTEM_ADMIN', 'SKILL_ADMIN')";

#[derive(sqlx::FromRow)]
struct MetadataRow {
    id: String,
    owner_id: String,
    title: Option<String>,
    file_name: String,
    content_type: String,
    revision: i64,
    created_at: String,
    updated_at: String,
}

impl From<MetadataRow> for ArtifactMetadataDto {
    fn from(row: MetadataRow) -> Self {
        Self {
            id: row.id,
            owner_id: row.owner_id,
            title: row.title,
            file_name: row.file_name,
            content_type: row.content_type,
            revision: row.revision,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

/// Live (not deleted, not expired) artifact state needed to authorize and serve a request.
#[derive(sqlx::FromRow)]
struct LiveRow {
    owner_id: String,
    revision: i64,
    blob_sha256: String,
    wrapped_key_json: String,
}

const LIVE_ARTIFACT: &str = r#"
SELECT owner_id, revision, blob_sha256, wrapped_key_json
FROM artifacts
WHERE id = ? AND deleted_at IS NULL
  AND (expires_at IS NULL OR CAST(expires_at AS INTEGER) > ?)
"#;

async fn load_live(db: &SqlitePool, id: &str, now_unix: i64) -> Result<LiveRow, ApiError> {
    sqlx::query_as::<_, LiveRow>(LIVE_ARTIFACT)
        .bind(id)
        .bind(now_unix)
        .fetch_optional(db)
        .await
        .map_err(|_| ApiError::internal("artifact lookup"))?
        .ok_or_else(ApiError::not_found)
}

fn revision_error(code: &str, message: &str, current: i64) -> ApiError {
    ApiError::conflict(code, message).with_details(json!({ "currentRevision": current }))
}

/// Owner, or a user holding an artifact admin role. Returns `true` when acting as admin.
async fn authorize_mutation(
    db: &SqlitePool,
    auth: &AppAuth,
    owner_id: &str,
) -> Result<bool, ApiError> {
    if auth.user_id == owner_id {
        return Ok(false);
    }
    let admin = sqlx::query_as::<_, (i64,)>(&format!(
        "SELECT 1 FROM admin_roles WHERE user_id = ? AND role IN {ARTIFACT_ADMIN_ROLES} LIMIT 1"
    ))
    .bind(&auth.user_id)
    .fetch_optional(db)
    .await
    .map_err(|_| ApiError::internal("artifact admin lookup"))?;
    if admin.is_some() {
        Ok(true)
    } else {
        Err(ApiError::forbidden(
            "not_artifact_owner",
            "Only the artifact owner or an administrator can change this artifact",
        ))
    }
}

struct Encrypted {
    blob_sha256: String,
    wrapped_key_json: String,
}

/// Encrypts `content` for one revision and stores only the ciphertext.
async fn encrypt_and_store(
    state: &AppState,
    artifact_id: &str,
    revision: i64,
    content: &str,
) -> Result<Encrypted, ApiError> {
    let key = generate_content_key();
    let aad = artifact_aad(artifact_id, revision);
    let ciphertext = encrypt_content(&key, &aad, content.as_bytes())
        .map_err(|_| ApiError::internal("encrypt artifact"))?;
    let wrapped = state
        .master_keys
        .wrap_content_key(&key, &aad)
        .map_err(|_| ApiError::internal("wrap artifact key"))?;
    let wrapped_key_json = serde_json::to_string(&wrapped)
        .map_err(|_| ApiError::internal("serialize artifact key"))?;
    let blob_sha256 = state
        .blobs
        .put_ciphertext(&ciphertext)
        .await
        .map_err(|_| ApiError::internal("store artifact ciphertext"))?;
    Ok(Encrypted {
        blob_sha256,
        wrapped_key_json,
    })
}

async fn discard_blob(state: &AppState, blob_sha256: &str) {
    let _ = state.blobs.delete_ciphertext(blob_sha256).await;
}

struct ValidatedInput {
    title: Option<String>,
}

fn validate_input(
    content: &str,
    content_type: &str,
    file_name: &str,
    title: Option<&str>,
) -> Result<ValidatedInput, ApiError> {
    validate_artifact_content_type(content_type)?;
    validate_artifact_file_name(file_name)?;
    let title = validate_artifact_title(title)?;
    validate_artifact_size(content.len())?;
    if content.len() > MAX_ARTIFACT_BYTES {
        return Err(ApiError::payload_too_large(
            "Artifact content exceeds the maximum size of 10 MiB",
        ));
    }
    Ok(ValidatedInput { title })
}

#[derive(Debug, Deserialize)]
pub struct ArtifactListQuery {
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ArtifactContentQuery {
    pub revision: Option<i64>,
}

/// Lists artifacts visible to every approved user, newest first.
#[utoipa::path(
    get,
    path = "/v1/adehone/artifacts",
    tag = "adehone-sharing",
    params(("cursor" = Option<String>, Query, description = "Opaque cursor from `nextCursor`")),
    responses(
        (status = 200, description = "Paginated artifact metadata including `revision`", body = ArtifactListResponse),
        (status = 400, description = "Invalid cursor", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_artifacts_list(
    State(state): State<Arc<AppState>>,
    _auth: AppAuth,
    Query(query): Query<ArtifactListQuery>,
) -> Result<Json<ArtifactListResponse>, ApiError> {
    let (after_created, after_id) = decode_cursor(query.cursor.as_deref())?;
    let mut rows = sqlx::query_as::<_, MetadataRow>(
        r#"SELECT id, owner_id, title, file_name, content_type, revision, created_at, updated_at
           FROM artifacts
           WHERE deleted_at IS NULL
             AND (expires_at IS NULL OR CAST(expires_at AS INTEGER) > ?1)
             AND (?2 IS NULL OR created_at < ?2 OR (created_at = ?2 AND id < ?3))
           ORDER BY created_at DESC, id DESC
           LIMIT 51"#,
    )
    .bind(state.clock.now_unix())
    .bind(&after_created)
    .bind(&after_id)
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list artifacts"))?;

    let has_more = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_cursor(&row.created_at, &row.id));
    Ok(Json(ArtifactListResponse {
        items: rows.into_iter().map(Into::into).collect(),
        next_cursor,
    }))
}

/// Encrypts and stores a new artifact at revision 1 (`Idempotency-Key` supported).
#[utoipa::path(
    post,
    path = "/v1/adehone/artifacts",
    tag = "adehone-sharing",
    params(("Idempotency-Key" = Option<String>, Header, description = "Replays the first result for the same request")),
    request_body = ArtifactCreateRequest,
    responses(
        (status = 201, description = "Artifact created", body = ArtifactMetadataDto),
        (status = 400, description = "Invalid content type, file name, title, or empty content", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "Idempotency-Key reused with a different request", body = ErrorBody),
        (status = 413, description = "Content exceeds 10 MiB", body = ErrorBody)
    )
)]
pub async fn v1_artifact_create(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    headers: HeaderMap,
    Json(req): Json<ArtifactCreateRequest>,
) -> Result<(StatusCode, Json<ArtifactMetadataDto>), ApiError> {
    let route = "POST /v1/adehone/artifacts";
    let idem_key = extract_idempotency_key(&headers);
    let req_hash = hash_json_payload(&req);

    if let Some(ref key) = idem_key {
        if let Some(replay) = replay_created(&state, &auth.user_id, route, key, &req_hash).await? {
            return Ok(replay);
        }
    }

    let input = validate_input(
        &req.content,
        &req.content_type,
        &req.file_name,
        req.title.as_deref(),
    )?;
    let id = generate_prefixed_id("art");
    let stored = encrypt_and_store(&state, &id, 1, &req.content).await?;

    let inserted = insert_artifact(
        &state,
        &auth,
        &id,
        &req,
        input.title,
        &stored,
        idem_key
            .as_deref()
            .map(|key| (route, key, req_hash.as_str())),
    )
    .await;
    match inserted {
        Ok(Some(dto)) => Ok((StatusCode::CREATED, Json(dto))),
        Ok(None) => {
            // A concurrent identical request committed first; return its result.
            discard_blob(&state, &stored.blob_sha256).await;
            let key = idem_key.as_deref().unwrap_or_default();
            replay_created(&state, &auth.user_id, route, key, &req_hash)
                .await?
                .ok_or_else(|| ApiError::internal("idempotent create vanished"))
        }
        Err(err) => {
            discard_blob(&state, &stored.blob_sha256).await;
            Err(err)
        }
    }
}

async fn replay_created(
    state: &AppState,
    user_id: &str,
    route: &str,
    key: &str,
    req_hash: &str,
) -> Result<Option<(StatusCode, Json<ArtifactMetadataDto>)>, ApiError> {
    let Some((status, body_json)) =
        lookup_idempotency(&state.db, user_id, route, key, req_hash).await?
    else {
        return Ok(None);
    };
    let dto: ArtifactMetadataDto = serde_json::from_str(&body_json)
        .map_err(|_| ApiError::internal("decode idempotent artifact"))?;
    Ok(Some((status, Json(dto))))
}

/// Inserts the artifact, its audit record, and the idempotency result in one transaction.
/// Returns `None` when the idempotency key was already claimed.
async fn insert_artifact(
    state: &AppState,
    auth: &AppAuth,
    id: &str,
    req: &ArtifactCreateRequest,
    title: Option<String>,
    stored: &Encrypted,
    idempotency: Option<(&str, &str, &str)>,
) -> Result<Option<ArtifactMetadataDto>, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin artifact create tx"))?;

    if let Some((route, key, req_hash)) = idempotency {
        let claim = claim_idempotency_tx(
            &mut tx,
            &auth.user_id,
            route,
            key,
            req_hash,
            now_unix + IDEMPOTENCY_TTL_SECONDS,
        )
        .await?;
        if matches!(claim, Claim::Duplicate) {
            return Ok(None);
        }
    }

    sqlx::query(
        r#"INSERT INTO artifacts
           (id, owner_id, title, file_name, content_type, revision, blob_sha256,
            wrapped_key_json, expires_at, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, 1, ?, ?, NULL, ?, ?)"#,
    )
    .bind(id)
    .bind(&auth.user_id)
    .bind(&title)
    .bind(&req.file_name)
    .bind(&req.content_type)
    .bind(&stored.blob_sha256)
    .bind(&stored.wrapped_key_json)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert artifact"))?;

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "artifact.create",
        "artifact",
        Some(id),
        None,
        "SUCCESS",
        Some(&json!({
            "contentType": req.content_type,
            "sizeBytes": req.content.len(),
            "revision": 1,
        })),
    )
    .await?;

    let dto = ArtifactMetadataDto {
        id: id.to_owned(),
        owner_id: auth.user_id.clone(),
        title,
        file_name: req.file_name.clone(),
        content_type: req.content_type.clone(),
        revision: 1,
        created_at: now_iso.clone(),
        updated_at: now_iso,
    };
    if let Some((route, key, _)) = idempotency {
        let body_json = serde_json::to_string(&dto).unwrap_or_default();
        complete_idempotency_tx(
            &mut tx,
            &auth.user_id,
            route,
            key,
            StatusCode::CREATED,
            &body_json,
        )
        .await?;
    }
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit artifact create"))?;
    Ok(Some(dto))
}

/// Replaces the content with a new revision encrypted under a new content key.
/// Owner, or a user holding the SystemAdmin or SkillAdmin role.
#[utoipa::path(
    put,
    path = "/v1/adehone/artifacts/{id}",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Artifact ID")),
    request_body = ArtifactUpdateRequest,
    responses(
        (status = 200, description = "Artifact updated with the next revision", body = ArtifactMetadataDto),
        (status = 400, description = "Invalid content type, file name, title, or empty content", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the owner or an admin", body = ErrorBody),
        (status = 404, description = "Artifact not found", body = ErrorBody),
        (status = 409, description = "`expectedRevision` is stale; `details.currentRevision` holds the latest", body = ErrorBody),
        (status = 413, description = "Content exceeds 10 MiB", body = ErrorBody)
    )
)]
pub async fn v1_artifact_update(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(id): Path<String>,
    Json(req): Json<ArtifactUpdateRequest>,
) -> Result<Json<ArtifactMetadataDto>, ApiError> {
    let input = validate_input(
        &req.content,
        &req.content_type,
        &req.file_name,
        req.title.as_deref(),
    )?;
    let now_unix = state.clock.now_unix();
    let current = load_live(&state.db, &id, now_unix).await?;
    let as_admin = authorize_mutation(&state.db, &auth, &current.owner_id).await?;
    if current.revision != req.expected_revision {
        return Err(revision_error(
            "revision_conflict",
            "expectedRevision is stale; reload the artifact and retry",
            current.revision,
        ));
    }

    let next_revision = current.revision + 1;
    let stored = encrypt_and_store(&state, &id, next_revision, &req.content).await?;
    match commit_update(
        &state,
        &auth,
        &id,
        &req,
        input.title,
        &stored,
        &current,
        next_revision,
        as_admin,
    )
    .await
    {
        Ok(dto) => {
            // The previous revision's ciphertext is no longer reachable by any key.
            discard_blob(&state, &current.blob_sha256).await;
            Ok(Json(dto))
        }
        Err(err) => {
            discard_blob(&state, &stored.blob_sha256).await;
            Err(err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn commit_update(
    state: &AppState,
    auth: &AppAuth,
    id: &str,
    req: &ArtifactUpdateRequest,
    title: Option<String>,
    stored: &Encrypted,
    current: &LiveRow,
    next_revision: i64,
    as_admin: bool,
) -> Result<ArtifactMetadataDto, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin artifact update tx"))?;

    // The revision and owner guards make a concurrent update or transfer fail instead of racing.
    let updated = sqlx::query(
        r#"UPDATE artifacts
           SET title = ?, file_name = ?, content_type = ?, revision = ?,
               blob_sha256 = ?, wrapped_key_json = ?, updated_at = ?
           WHERE id = ? AND revision = ? AND owner_id = ? AND deleted_at IS NULL"#,
    )
    .bind(&title)
    .bind(&req.file_name)
    .bind(&req.content_type)
    .bind(next_revision)
    .bind(&stored.blob_sha256)
    .bind(&stored.wrapped_key_json)
    .bind(&now_iso)
    .bind(id)
    .bind(current.revision)
    .bind(&current.owner_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("update artifact"))?;
    if updated.rows_affected() == 0 {
        drop(tx);
        let latest = load_live(&state.db, id, now_unix).await?;
        return Err(revision_error(
            "revision_conflict",
            "The artifact changed concurrently; reload it and retry",
            latest.revision,
        ));
    }

    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "artifact.update",
        "artifact",
        Some(id),
        None,
        "SUCCESS",
        Some(&json!({
            "contentType": req.content_type,
            "sizeBytes": req.content.len(),
            "revision": next_revision,
            "asAdmin": as_admin,
        })),
    )
    .await?;

    let (owner_id, created_at): (String, String) =
        sqlx::query_as("SELECT owner_id, created_at FROM artifacts WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("reload updated artifact"))?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit artifact update"))?;

    Ok(ArtifactMetadataDto {
        id: id.to_owned(),
        owner_id,
        title,
        file_name: req.file_name.clone(),
        content_type: req.content_type.clone(),
        revision: next_revision,
        created_at,
        updated_at: now_iso,
    })
}

/// Deletes an artifact and its ciphertext. Owner, or SystemAdmin/SkillAdmin.
#[utoipa::path(
    delete,
    path = "/v1/adehone/artifacts/{id}",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Artifact ID")),
    responses(
        (status = 204, description = "Artifact deleted"),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Not the owner or an admin", body = ErrorBody),
        (status = 404, description = "Artifact not found", body = ErrorBody)
    )
)]
pub async fn v1_artifact_delete(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT owner_id, blob_sha256 FROM artifacts WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("artifact delete lookup"))?;
    let Some((owner_id, blob_sha256)) = row else {
        return Err(ApiError::not_found());
    };
    let as_admin = authorize_mutation(&state.db, &auth, &owner_id).await?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin artifact delete tx"))?;
    let deleted = sqlx::query(
        "UPDATE artifacts SET deleted_at = ? WHERE id = ? AND owner_id = ? AND deleted_at IS NULL",
    )
    .bind(format_unix_utc(now_unix))
    .bind(&id)
    .bind(&owner_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("delete artifact"))?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "artifact.delete",
        "artifact",
        Some(&id),
        None,
        "SUCCESS",
        Some(&json!({ "asAdmin": as_admin })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit artifact delete"))?;

    discard_blob(&state, &blob_sha256).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Downloads the encrypted content (`application/octet-stream`) of the latest revision.
#[utoipa::path(
    get,
    path = "/v1/adehone/artifacts/{id}/content",
    tag = "adehone-sharing",
    params(
        ("id" = String, Path, description = "Artifact ID"),
        ("revision" = Option<i64>, Query, description = "Revision the client expects; the latest when omitted")
    ),
    responses(
        (
            status = 200,
            description = "Encrypted artifact ciphertext",
            headers(
                ("X-Artifact-Revision" = i64, description = "Revision of the returned ciphertext"),
                ("X-Artifact-Blob-Sha256" = String, description = "SHA-256 of the ciphertext")
            )
        ),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "Artifact not found or expired", body = ErrorBody),
        (status = 409, description = "Only the latest revision is stored; `details.currentRevision` holds it", body = ErrorBody)
    )
)]
pub async fn v1_artifact_content(
    State(state): State<Arc<AppState>>,
    _auth: AppAuth,
    Path(id): Path<String>,
    Query(query): Query<ArtifactContentQuery>,
) -> Result<impl IntoResponse, ApiError> {
    // An update replaces the ciphertext file, so a read that raced with one retries on the new row.
    for _ in 0..3 {
        let row = load_live(&state.db, &id, state.clock.now_unix()).await?;
        if query.revision.is_some_and(|wanted| wanted != row.revision) {
            return Err(revision_error(
                "revision_mismatch",
                "Only the latest revision is stored",
                row.revision,
            ));
        }
        let ciphertext = match state.blobs.get_ciphertext(&row.blob_sha256).await {
            Ok(bytes) => bytes,
            Err(StorageError::BlobNotFound(_)) => continue,
            Err(_) => return Err(ApiError::internal("read artifact ciphertext")),
        };

        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        headers.insert(
            HeaderName::from_static("x-artifact-revision"),
            HeaderValue::from(row.revision),
        );
        if let Ok(v) = HeaderValue::from_str(&row.blob_sha256) {
            headers.insert(HeaderName::from_static("x-artifact-blob-sha256"), v);
        }
        return Ok((StatusCode::OK, headers, ciphertext));
    }
    Err(ApiError::internal("artifact ciphertext missing"))
}

/// Issues a device-bound RFC 9180 HPKE sealed content key for a revision and audit logs it.
#[utoipa::path(
    post,
    path = "/v1/adehone/artifacts/{id}/key",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Artifact ID")),
    request_body = ArtifactKeyRequest,
    responses(
        (status = 200, description = "Sealed key and the `revision` it opens", body = HpkeKeyDeliveryResponse),
        (status = 401, description = "Unauthorized or revoked user/device", body = ErrorBody),
        (status = 404, description = "Artifact not found or expired", body = ErrorBody),
        (status = 409, description = "Only the latest revision is stored; `details.currentRevision` holds it", body = ErrorBody)
    )
)]
pub async fn v1_artifact_key(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(id): Path<String>,
    Json(req): Json<ArtifactKeyRequest>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    let row = load_live(&state.db, &id, state.clock.now_unix()).await?;
    if req.revision.is_some_and(|wanted| wanted != row.revision) {
        return Err(revision_error(
            "revision_mismatch",
            "Only the latest revision is stored",
            row.revision,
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

    let wrapped: WrappedKey = serde_json::from_str(&row.wrapped_key_json)
        .map_err(|_| ApiError::internal("parse artifact wrapped key"))?;
    let content_key = state
        .master_keys
        .unwrap_content_key(&wrapped, &artifact_aad(&id, row.revision))
        .map_err(|_| ApiError::internal("unwrap artifact content key"))?;
    let ctx = hpke_context(
        &state.server_id,
        &auth.device_id,
        &id,
        &row.revision.to_string(),
    );
    let sealed = seal_key_for_device(&device_pk, &ctx, &content_key).map_err(|_| {
        ApiError::bad_request(
            "invalid_device_key",
            "Failed to seal content key to device X25519 public key",
        )
    })?;

    let mut tx: Transaction<'_, Sqlite> = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin artifact key audit tx"))?;
    record_audit_tx(
        &mut tx,
        state.clock.now_unix(),
        Some(&auth.user_id),
        "artifact.key_issue",
        "artifact",
        Some(&id),
        None,
        "SUCCESS",
        Some(&json!({ "deviceId": auth.device_id, "revision": row.revision })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit artifact key audit"))?;

    Ok(Json(HpkeKeyDeliveryResponse {
        encapped_key_b64: sealed.encapped_key_b64,
        ciphertext_b64: sealed.ciphertext_b64,
        revision: Some(row.revision),
    }))
}
