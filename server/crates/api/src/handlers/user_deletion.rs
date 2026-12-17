//! Account deletion requests, account holder side (`docs/user-approval.md` 4, 6; ADR-0027).
//!
//! An `ACTIVE` account holder asks for their account to be deleted with a reason, reads the
//! latest request and withdraws it while it is pending. The account stays in use until a system
//! administrator decides. Skill access (ADR-0011) does not matter here.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use sqlx::FromRow;
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason};

use crate::auth_extractors::{record_audit_tx, AppAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::state::AppState;

pub(crate) fn closed_request() -> ApiError {
    ApiError::conflict(
        "deletion_request_closed",
        "The deletion request has already been decided or withdrawn",
    )
}

#[derive(Debug, FromRow)]
struct RequestRow {
    id: String,
    status: String,
    reason: String,
    decision_reason: Option<String>,
    created_at: String,
    closed_at: Option<String>,
}

impl RequestRow {
    fn into_dto(self) -> Result<UserDeletionRequestDto, ApiError> {
        let status = match self.status.as_str() {
            "PENDING" => ApiDeletionRequestStatus::Pending,
            "APPROVED" => ApiDeletionRequestStatus::Approved,
            "REJECTED" => ApiDeletionRequestStatus::Rejected,
            "WITHDRAWN" => ApiDeletionRequestStatus::Withdrawn,
            _ => return Err(ApiError::internal("unknown deletion request status")),
        };
        Ok(UserDeletionRequestDto {
            id: self.id,
            status,
            reason: self.reason,
            decision_reason: self.decision_reason,
            requested_at: self.created_at,
            closed_at: self.closed_at,
        })
    }
}

/// Returns the caller's latest account deletion request, or none.
#[utoipa::path(
    get,
    path = "/v1/synapse-lab/me/deletion-request",
    tag = "synapse-lab-auth",
    responses(
        (status = 200, description = "The latest request; `request` is absent when there is none", body = UserDeletionRequestStateResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody)
    )
)]
pub async fn v1_me_deletion_request_get(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
) -> Result<Json<UserDeletionRequestStateResponse>, ApiError> {
    let row = sqlx::query_as::<_, RequestRow>(
        r#"SELECT id, status, reason, decision_reason, created_at, closed_at
           FROM user_deletion_requests
           WHERE user_id = ?
           ORDER BY created_at DESC, rowid DESC
           LIMIT 1"#,
    )
    .bind(&auth.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| ApiError::internal("load own deletion request"))?;
    Ok(Json(UserDeletionRequestStateResponse {
        request: row.map(RequestRow::into_dto).transpose()?,
    }))
}

/// Asks a system administrator to delete the caller's account. The account stays in use while
/// the request is pending, and an account has at most one pending request.
///
/// The request, the audit record (`user.delete_request`) and the pending count are written in
/// one transaction. The decision history shows the step as `DELETE_REQUESTED`.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/me/deletion-request",
    tag = "synapse-lab-auth",
    request_body = UserDeletionRequestCreate,
    responses(
        (status = 201, description = "Request created and waiting for a system administrator", body = UserDeletionRequestResponse),
        (status = 400, description = "Reason missing or longer than 500 characters (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "A request is already pending (`deletion_request_pending`)", body = ErrorBody)
    )
)]
pub async fn v1_me_deletion_request_create(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    ApiJson(body): ApiJson<UserDeletionRequestCreate>,
) -> Result<(StatusCode, Json<UserDeletionRequestResponse>), ApiError> {
    let reason = validate_mandatory_reason(Some(&body.reason))?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin user deletion request tx"))?;
    // Writing first takes the write lock, so the status check and the insert see the same state.
    let locked =
        sqlx::query("UPDATE users SET version = version WHERE id = ? AND status = 'ACTIVE'")
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lock user for deletion request"))?;
    if locked.rows_affected() == 0 {
        return Err(ApiError::unauthorized(
            "session_revoked",
            "Session has been terminated",
        ));
    }
    let pending: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM user_deletion_requests WHERE user_id = ? AND status = 'PENDING'",
    )
    .bind(&auth.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending user deletion request"))?;
    if pending.is_some() {
        return Err(ApiError::conflict(
            "deletion_request_pending",
            "A deletion request for this account is already waiting for a decision",
        ));
    }

    let request_id = generate_prefixed_id("udr");
    sqlx::query(
        r#"INSERT INTO user_deletion_requests (id, user_id, reason, created_at)
           VALUES (?, ?, ?, ?)"#,
    )
    .bind(&request_id)
    .bind(&auth.user_id)
    .bind(&reason)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert user deletion request"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "user.delete_request",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit user deletion request"))?;

    Ok((
        StatusCode::CREATED,
        Json(UserDeletionRequestResponse {
            request: UserDeletionRequestDto {
                id: request_id,
                status: ApiDeletionRequestStatus::Pending,
                reason,
                decision_reason: None,
                requested_at: now_iso,
                closed_at: None,
            },
        }),
    ))
}

/// Withdraws the caller's pending account deletion request. The request and the audit record
/// (`user.delete_withdraw`) are written in one transaction; the decision history shows the step
/// as `DELETE_REQUEST_WITHDRAWN`.
#[utoipa::path(
    delete,
    path = "/v1/synapse-lab/me/deletion-request/{request_id}",
    tag = "synapse-lab-auth",
    params(("request_id" = String, Path, description = "Deletion request ID")),
    responses(
        (status = 204, description = "Request withdrawn"),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 404, description = "No such request of the caller", body = ErrorBody),
        (status = 409, description = "The request is already decided or withdrawn (`deletion_request_closed`)", body = ErrorBody)
    )
)]
pub async fn v1_me_deletion_request_withdraw(
    State(state): State<Arc<AppState>>,
    auth: AppAuth,
    Path(request_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin user deletion withdraw tx"))?;
    sqlx::query("UPDATE users SET version = version WHERE id = ?")
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock user for deletion withdraw"))?;
    let request: Option<(String,)> =
        sqlx::query_as("SELECT status FROM user_deletion_requests WHERE id = ? AND user_id = ?")
            .bind(&request_id)
            .bind(&auth.user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup user deletion request"))?;
    match request {
        None => return Err(ApiError::not_found()),
        Some((status,)) if status != "PENDING" => return Err(closed_request()),
        Some(_) => {}
    }
    sqlx::query(
        r#"UPDATE user_deletion_requests
           SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&now_iso)
    .bind(&request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("withdraw user deletion request"))?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "user.delete_withdraw",
        "user",
        Some(&auth.user_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit user deletion withdraw"))?;
    Ok(StatusCode::NO_CONTENT)
}
