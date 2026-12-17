//! Privacy terms by version (`/admin/api/terms*`, ADR-0029). The console calls this "약관 관리".
//!
//! Only `SYSTEM_ADMIN` reaches these endpoints. A version moves one way: unpublished → in force →
//! retired. Unpublished terms can be edited and deleted, retired terms can be deleted, and the
//! terms in force can be neither. `seq`, the publication order, is given when a version is
//! published. Every change is audited in the same transaction and never writes the text itself;
//! `revision` stops an administrator from publishing or deleting text that was changed after it
//! was read.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use sqlx::{FromRow, Sqlite, Transaction};
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason, AdminRole};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::AppState;

const MAX_VERSION_CHARS: usize = 40;
const MAX_TEXT_CHARS: usize = 10_000;

const TERMS_SELECT: &str = r#"
SELECT t.id, t.version, t.text, t.seq, t.revision,
       (SELECT login_id FROM users WHERE id = t.created_by) AS created_by_login_id,
       (SELECT name FROM users WHERE id = t.created_by) AS created_by_name,
       t.created_at, t.updated_at, t.published_at, t.retired_at
FROM terms_versions t
"#;

#[derive(Debug, Clone, FromRow)]
struct TermsRow {
    id: String,
    version: String,
    text: String,
    seq: Option<i64>,
    revision: i64,
    created_by_login_id: Option<String>,
    created_by_name: Option<String>,
    created_at: String,
    updated_at: String,
    published_at: Option<String>,
    retired_at: Option<String>,
}

impl TermsRow {
    fn status(&self) -> ApiTermsStatus {
        match (&self.published_at, &self.retired_at) {
            (None, _) => ApiTermsStatus::Unpublished,
            (Some(_), None) => ApiTermsStatus::Published,
            (Some(_), Some(_)) => ApiTermsStatus::Retired,
        }
    }

    fn into_dto(self) -> TermsVersionDto {
        TermsVersionDto {
            status: self.status(),
            id: self.id,
            version: self.version,
            text: self.text,
            seq: self.seq,
            created_at: self.created_at,
            created_by_login_id: self.created_by_login_id,
            created_by_name: self.created_by_name,
            updated_at: self.updated_at,
            published_at: self.published_at,
            retired_at: self.retired_at,
            revision: self.revision,
        }
    }
}

fn invalid(message: &str) -> ApiError {
    ApiError::bad_request("validation_error", message.to_owned())
}

fn changed() -> ApiError {
    ApiError::conflict("terms_changed", "The terms were changed meanwhile")
}

fn version_exists() -> ApiError {
    ApiError::conflict(
        "terms_version_exists",
        "Other terms already use this version name",
    )
}

fn checked_version(version: &str) -> Result<String, ApiError> {
    let version = version.trim();
    if version.is_empty()
        || version.chars().count() > MAX_VERSION_CHARS
        || version.chars().any(char::is_control)
    {
        return Err(invalid("version must be 1 to 40 characters on one line"));
    }
    Ok(version.to_owned())
}

fn checked_text(text: &str) -> Result<String, ApiError> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_TEXT_CHARS
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(invalid("text must be 1 to 10000 characters"));
    }
    Ok(text.to_owned())
}

/// A failed write that broke the unique version name. Only the name has a unique index that an
/// edit or an insert can break.
fn is_name_taken(err: &sqlx::Error) -> bool {
    err.to_string().contains("UNIQUE")
}

async fn fetch_terms(
    tx: &mut Transaction<'_, Sqlite>,
    id: &str,
) -> Result<Option<TermsRow>, ApiError> {
    sqlx::query_as::<_, TermsRow>(&format!("{TERMS_SELECT} WHERE t.id = ?"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|_| ApiError::internal("load terms version"))
}

#[allow(clippy::too_many_arguments)]
async fn audit_terms(
    tx: &mut Transaction<'_, Sqlite>,
    now_unix: i64,
    admin: &AdminAuth,
    action: &str,
    terms_id: &str,
    metadata: serde_json::Value,
) -> Result<(), ApiError> {
    record_audit_tx(
        tx,
        now_unix,
        Some(&admin.user_id),
        action,
        "terms_version",
        Some(terms_id),
        None,
        "SUCCESS",
        Some(&metadata),
    )
    .await
}

/// Lists every terms version: the one in force, the unpublished ones (newest first), then the
/// retired ones (highest `seq` first).
#[utoipa::path(
    get,
    path = "/admin/api/terms",
    tag = "admin-terms",
    responses(
        (status = 200, description = "Every terms version", body = TermsListResponse),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody)
    )
)]
pub async fn admin_terms_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<TermsListResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let rows = sqlx::query_as::<_, TermsRow>(&format!(
        r#"{TERMS_SELECT}
           ORDER BY CASE WHEN t.published_at IS NOT NULL AND t.retired_at IS NULL THEN 0
                         WHEN t.published_at IS NULL THEN 1 ELSE 2 END,
                    CASE WHEN t.published_at IS NULL THEN t.created_at END DESC,
                    t.seq DESC, t.rowid DESC"#
    ))
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list terms versions"))?;
    Ok(Json(TermsListResponse {
        items: rows.into_iter().map(TermsRow::into_dto).collect(),
    }))
}

/// Adds terms as unpublished. They reach no signup until they are published.
#[utoipa::path(
    post,
    path = "/admin/api/terms",
    tag = "admin-terms",
    request_body = TermsCreateRequest,
    responses(
        (status = 201, description = "Terms added, unpublished", body = TermsVersionDto),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody),
        (status = 409, description = "The version name is taken (`terms_version_exists`)", body = ErrorBody)
    )
)]
pub async fn admin_terms_create(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<TermsCreateRequest>,
) -> Result<(StatusCode, Json<TermsVersionDto>), ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let version = checked_version(&req.version)?;
    let text = checked_text(&req.text)?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let id = generate_prefixed_id("terms");
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin terms tx"))?;
    sqlx::query(
        r#"INSERT INTO terms_versions
           (id, version, text, seq, revision, created_by, created_at, updated_at)
           VALUES (?, ?, ?, NULL, 1, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(&version)
    .bind(&text)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if is_name_taken(&e) {
            version_exists()
        } else {
            ApiError::internal("insert terms version")
        }
    })?;
    let row = fetch_terms(&mut tx, &id)
        .await?
        .ok_or_else(|| ApiError::internal("read new terms version"))?;
    audit_terms(
        &mut tx,
        now_unix,
        &admin,
        "terms.create",
        &id,
        json!({ "version": version }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit terms"))?;
    Ok((StatusCode::CREATED, Json(row.into_dto())))
}

/// Edits the name and text of unpublished terms.
#[utoipa::path(
    patch,
    path = "/admin/api/terms/{id}",
    tag = "admin-terms",
    params(("id" = String, Path, description = "Terms version ID")),
    request_body = TermsUpdateRequest,
    responses(
        (status = 200, description = "Terms changed", body = TermsVersionDto),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody),
        (status = 404, description = "Unknown terms", body = ErrorBody),
        (status = 409, description = "Published terms (`terms_not_editable`), a taken name (`terms_version_exists`) or terms changed meanwhile (`terms_changed`)", body = ErrorBody)
    )
)]
pub async fn admin_terms_update(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<TermsUpdateRequest>,
) -> Result<Json<TermsVersionDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let version = checked_version(&req.version)?;
    let text = checked_text(&req.text)?;

    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin terms tx"))?;
    let Some(before) = fetch_terms(&mut tx, &id).await? else {
        return Err(ApiError::not_found());
    };
    if before.status() != ApiTermsStatus::Unpublished {
        return Err(ApiError::conflict(
            "terms_not_editable",
            "Published terms cannot be edited; add new terms instead",
        ));
    }
    if before.revision != req.revision {
        return Err(changed());
    }
    let updated = sqlx::query(
        r#"UPDATE terms_versions
           SET version = ?, text = ?, revision = revision + 1, updated_at = ?
           WHERE id = ? AND revision = ? AND published_at IS NULL"#,
    )
    .bind(&version)
    .bind(&text)
    .bind(&now_iso)
    .bind(&id)
    .bind(req.revision)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if is_name_taken(&e) {
            version_exists()
        } else {
            ApiError::internal("update terms version")
        }
    })?;
    if updated.rows_affected() != 1 {
        return Err(changed());
    }
    let row = fetch_terms(&mut tx, &id)
        .await?
        .ok_or_else(|| ApiError::internal("read changed terms version"))?;
    audit_terms(
        &mut tx,
        now_unix,
        &admin,
        "terms.update",
        &id,
        json!({
            "fromVersion": before.version,
            "toVersion": version,
            "textChanged": before.text != text,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit terms"))?;
    Ok(Json(row.into_dto()))
}

/// Publishes unpublished terms: they get the next `seq` and become the terms signups show, and
/// the terms in force are retired.
#[utoipa::path(
    post,
    path = "/admin/api/terms/{id}/publish",
    tag = "admin-terms",
    params(("id" = String, Path, description = "Terms version ID")),
    request_body = TermsPublishRequest,
    responses(
        (status = 200, description = "Terms published", body = TermsVersionDto),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody),
        (status = 404, description = "Unknown terms", body = ErrorBody),
        (status = 409, description = "Already published or retired (`terms_not_publishable`) or changed meanwhile (`terms_changed`)", body = ErrorBody)
    )
)]
pub async fn admin_terms_publish(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<TermsPublishRequest>,
) -> Result<Json<TermsVersionDto>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin terms tx"))?;
    let Some(target) = fetch_terms(&mut tx, &id).await? else {
        return Err(ApiError::not_found());
    };
    if target.status() != ApiTermsStatus::Unpublished {
        return Err(ApiError::conflict(
            "terms_not_publishable",
            "Only unpublished terms can be published; add new terms instead",
        ));
    }
    if target.revision != req.revision {
        return Err(changed());
    }
    let retired: Option<(String, Option<i64>)> = sqlx::query_as(
        r#"UPDATE terms_versions
           SET retired_at = ?, revision = revision + 1, updated_at = ?
           WHERE published_at IS NOT NULL AND retired_at IS NULL
           RETURNING version, seq"#,
    )
    .bind(&now_iso)
    .bind(&now_iso)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("retire terms in force"))?;
    let published = sqlx::query(
        r#"UPDATE terms_versions
           SET published_at = ?, updated_at = ?, revision = revision + 1,
               seq = (SELECT COALESCE(MAX(seq), 0) + 1 FROM terms_versions)
           WHERE id = ? AND revision = ? AND published_at IS NULL"#,
    )
    .bind(&now_iso)
    .bind(&now_iso)
    .bind(&id)
    .bind(req.revision)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("publish terms version"))?;
    if published.rows_affected() != 1 {
        return Err(changed());
    }
    let row = fetch_terms(&mut tx, &id)
        .await?
        .ok_or_else(|| ApiError::internal("read published terms version"))?;
    audit_terms(
        &mut tx,
        now_unix,
        &admin,
        "terms.publish",
        &id,
        json!({
            "version": row.version,
            "seq": row.seq,
            "retiredVersion": retired.as_ref().map(|(v, _)| v),
            "retiredSeq": retired.as_ref().and_then(|(_, s)| *s),
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit terms"))?;
    Ok(Json(row.into_dto()))
}

/// Deletes unpublished or retired terms. Agreements keep their own copy of the text they agreed to.
#[utoipa::path(
    delete,
    path = "/admin/api/terms/{id}",
    tag = "admin-terms",
    params(("id" = String, Path, description = "Terms version ID")),
    request_body = TermsDeleteRequest,
    responses(
        (status = 204, description = "Terms deleted"),
        (status = 400, description = "Invalid fields (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Admin session missing or expired", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody),
        (status = 404, description = "Unknown terms", body = ErrorBody),
        (status = 409, description = "The terms are in force (`terms_published`) or changed meanwhile (`terms_changed`)", body = ErrorBody)
    )
)]
pub async fn admin_terms_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<TermsDeleteRequest>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let reason = validate_mandatory_reason(Some(&req.reason))?;

    let now_unix = state.clock.now_unix();
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin terms tx"))?;
    let Some(row) = fetch_terms(&mut tx, &id).await? else {
        return Err(ApiError::not_found());
    };
    let status = row.status();
    if status == ApiTermsStatus::Published {
        return Err(ApiError::conflict(
            "terms_published",
            "The terms in force cannot be deleted; publish other terms first",
        ));
    }
    if row.revision != req.revision {
        return Err(changed());
    }
    let deleted = sqlx::query(
        r#"DELETE FROM terms_versions
           WHERE id = ? AND revision = ? AND (published_at IS NULL OR retired_at IS NOT NULL)"#,
    )
    .bind(&id)
    .bind(req.revision)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("delete terms version"))?;
    if deleted.rows_affected() != 1 {
        return Err(changed());
    }
    audit_terms(
        &mut tx,
        now_unix,
        &admin,
        "terms.delete",
        &id,
        json!({
            "version": row.version,
            "seq": row.seq,
            "status": status,
            "reason": reason,
        }),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit terms"))?;
    Ok(StatusCode::NO_CONTENT)
}
