//! Appointing and releasing deputy approvers (`/admin/api/delegates*`). System administrators
//! only; both changes need recent password re-authentication.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;
use sqlx::FromRow;
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{
    format_unix_utc, parse_utc_timestamp, AdminRole, DelegateKind, DomainError, UserStatus,
};

use crate::auth_extractors::{record_audit_tx, AdminAuth};
use crate::delegation::ACTIVE_APPOINTMENT;
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::AppState;

#[derive(FromRow)]
struct DelegateRow {
    id: String,
    kind: String,
    user_id: String,
    login_id: String,
    name: String,
    user_status: String,
    expires_at: Option<String>,
    granted_by_login_id: Option<String>,
    granted_at: String,
}

const DELEGATE_SELECT: &str = r#"
SELECT d.id, d.kind, d.user_id, u.login_id, COALESCE(u.name, '') AS name,
       u.status AS user_status, d.expires_at,
       CASE WHEN g.status = 'DELETED' THEN NULL ELSE g.login_id END AS granted_by_login_id,
       d.granted_at
FROM approval_delegates d
JOIN users u ON u.id = d.user_id
LEFT JOIN users g ON g.id = d.granted_by
"#;

impl DelegateRow {
    fn into_dto(self) -> Result<DelegateDto, ApiError> {
        Ok(DelegateDto {
            kind: DelegateKind::from_db_str(&self.kind)
                .ok_or_else(|| ApiError::internal("unknown deputy kind"))?
                .into(),
            user_status: UserStatus::from_db_str(&self.user_status)
                .unwrap_or(UserStatus::Deleted)
                .into(),
            id: self.id,
            user_id: self.user_id,
            login_id: self.login_id,
            name: self.name,
            expires_at: self.expires_at,
            granted_by_login_id: self.granted_by_login_id,
            granted_at: self.granted_at,
        })
    }
}

/// Lists the appointments currently in effect.
#[utoipa::path(
    get,
    path = "/admin/api/delegates",
    tag = "admin-delegates",
    responses(
        (status = 200, description = "Appointments in effect", body = DelegateListResponse),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin", body = ErrorBody)
    )
)]
pub async fn admin_delegates_list(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
) -> Result<Json<DelegateListResponse>, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let items = sqlx::query_as::<_, DelegateRow>(&format!(
        "{DELEGATE_SELECT} WHERE {ACTIVE_APPOINTMENT} ORDER BY d.kind DESC, d.granted_at, d.id"
    ))
    .bind(format_unix_utc(state.clock.now_unix()))
    .fetch_all(&state.db)
    .await
    .map_err(|_| ApiError::internal("list deputies"))?
    .into_iter()
    .map(DelegateRow::into_dto)
    .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(DelegateListResponse { items }))
}

/// Appoints an `ACTIVE` user as a deputy approver, optionally until a given time.
#[utoipa::path(
    post,
    path = "/admin/api/delegates",
    tag = "admin-delegates",
    request_body = DelegateCreateRequest,
    responses(
        (status = 201, description = "Deputy appointed", body = DelegateDto),
        (status = 400, description = "Invalid kind, end time, or target", body = ErrorBody),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth; not oneself", body = ErrorBody),
        (status = 409, description = "Already appointed for this kind", body = ErrorBody)
    )
)]
pub async fn admin_delegates_create(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    ApiJson(req): ApiJson<DelegateCreateRequest>,
) -> Result<impl IntoResponse, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;
    let kind = DelegateKind::from_db_str(&req.kind).ok_or(DomainError::Validation {
        field: "kind",
        reason: "must be user or skill",
    })?;
    if let Some(ref raw) = req.expires_at {
        if !parse_utc_timestamp(raw).is_some_and(|ts| ts > now_unix) {
            return Err(DomainError::Validation {
                field: "expiresAt",
                reason: "must be a future time like 2026-12-20T14:59:59Z",
            }
            .into());
        }
    }
    let login_id = req.login_id.trim().to_ascii_lowercase();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin appoint tx"))?;
    // Writing first takes the write lock; lapsed appointments also stop blocking a new one.
    sqlx::query("DELETE FROM approval_delegates WHERE expires_at <= ?")
        .bind(&now_iso)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("clear lapsed appointments"))?;
    let target = sqlx::query_as::<_, (String,)>(
        "SELECT id FROM users WHERE login_id = ? AND status = 'ACTIVE'",
    )
    .bind(&login_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup deputy"))?;
    let Some((user_id,)) = target else {
        return Err(ApiError::bad_request(
            "invalid_delegate_target",
            "A deputy must be an ACTIVE user",
        ));
    };
    if user_id == admin.user_id {
        return Err(DomainError::SelfActionForbidden.into());
    }

    let id = generate_prefixed_id("dlg");
    let inserted = sqlx::query(
        r#"INSERT INTO approval_delegates (id, user_id, kind, expires_at, granted_by, granted_at)
           VALUES (?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&id)
    .bind(&user_id)
    .bind(kind.as_db_str())
    .bind(&req.expires_at)
    .bind(&admin.user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(ApiError::conflict(
                "delegate_exists",
                "This user is already a deputy for this kind",
            ))
        }
        Err(_) => return Err(ApiError::internal("insert deputy")),
    }
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "approval_delegate.grant",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({
            "delegateId": id,
            "kind": kind.as_db_str(),
            "expiresAt": req.expires_at,
        })),
    )
    .await?;
    let appointed = sqlx::query_as::<_, DelegateRow>(&format!("{DELEGATE_SELECT} WHERE d.id = ?"))
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("read appointed deputy"))?
        .into_dto()?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit appoint"))?;
    Ok((StatusCode::CREATED, Json(appointed)))
}

/// Releases an appointment. It stops counting from the next request.
#[utoipa::path(
    delete,
    path = "/admin/api/delegates/{delegate_id}",
    tag = "admin-delegates",
    params(("delegate_id" = String, Path, description = "Appointment ID")),
    responses(
        (status = 204, description = "Deputy released"),
        (status = 401, description = "Admin login required", body = ErrorBody),
        (status = 403, description = "Requires SystemAdmin and recent reauth", body = ErrorBody),
        (status = 404, description = "No such appointment in effect", body = ErrorBody)
    )
)]
pub async fn admin_delegates_delete(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(delegate_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    admin.require_role(&[AdminRole::SystemAdmin])?;
    let now_unix = state.clock.now_unix();
    admin.require_recent_reauth(now_unix)?;

    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin release tx"))?;
    let released = sqlx::query_as::<_, (String, String)>(&format!(
        "DELETE FROM approval_delegates WHERE id = ? AND {ACTIVE_APPOINTMENT} RETURNING user_id, kind"
    ))
    .bind(&delegate_id)
    .bind(format_unix_utc(now_unix))
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("release deputy"))?;
    let Some((user_id, kind)) = released else {
        return Err(ApiError::not_found());
    };
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&admin.user_id),
        "approval_delegate.revoke",
        "user",
        Some(&user_id),
        None,
        "SUCCESS",
        Some(&json!({ "delegateId": delegate_id, "kind": kind, "cause": "released" })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit release"))?;
    Ok(StatusCode::NO_CONTENT)
}
