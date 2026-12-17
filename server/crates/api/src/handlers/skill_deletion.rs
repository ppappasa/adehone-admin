//! Skill deletion requests, owner side (`docs/skill-registry-design.md` 4.6, 5.8, ADR-0018).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::json;
use synapse_lab_crypto::generate_prefixed_id;
use synapse_lab_domain::{format_unix_utc, validate_mandatory_reason};

use crate::auth_extractors::{record_audit_tx, SkillAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::skill_review::{
    has_approved_version, record_deletion_request_review_tx, ReviewAction, ReviewEntry,
};
use crate::state::AppState;

/// Refuses a caller who does not own the skill, without revealing a skill they cannot see.
async fn not_owner(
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

pub(crate) fn closed_request() -> ApiError {
    ApiError::conflict(
        "deletion_request_closed",
        "The deletion request has already been decided or withdrawn",
    )
}

/// Asks an administrator to delete a skill. Only the current owner may, and only for a skill
/// that has an approved version. The skill stays in use while the request is pending, and
/// reserving a new version then fails with `409 skill_deletion_pending`.
///
/// The request, its history entry (`DELETE_REQUESTED`), the audit record
/// (`skill.delete_request`) and the pending count are written in one transaction.
#[utoipa::path(
    post,
    path = "/v1/synapse-lab/skills/{id}/deletion-requests",
    tag = "synapse-lab-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = SkillDeletionRequestCreate,
    responses(
        (status = 201, description = "Request created and waiting for an administrator", body = SkillDeletionRequestResponse),
        (status = 400, description = "Reason missing or longer than 500 characters (`validation_error`)", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), or the caller is not the owner (`not_skill_owner`)", body = ErrorBody),
        (status = 404, description = "Skill not found, or it has no approved version", body = ErrorBody),
        (status = 409, description = "A request is already pending (`deletion_request_pending`)", body = ErrorBody)
    )
)]
pub async fn v1_skill_deletion_request_create(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path(skill_id): Path<String>,
    ApiJson(body): ApiJson<SkillDeletionRequestCreate>,
) -> Result<(StatusCode, Json<SkillDeletionRequestResponse>), ApiError> {
    let reason = validate_mandatory_reason(Some(&body.reason))?;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin deletion request tx"))?;
    // Writing first takes the write lock, so the owner check and the insert see the same state.
    sqlx::query("UPDATE skills SET version = version WHERE id = ? AND deleted_at IS NULL")
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock skill for deletion request"))?;
    let owner: Option<(String, String)> =
        sqlx::query_as("SELECT owner_id, name FROM skills WHERE id = ? AND deleted_at IS NULL")
            .bind(&skill_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup skill for deletion request"))?;
    let Some((owner_id, skill_name)) = owner else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        return Err(not_owner(
            &mut tx,
            &skill_id,
            "Only the skill owner can ask for deletion",
        )
        .await);
    }
    if !has_approved_version(&mut *tx, &skill_id).await? {
        return Err(ApiError::not_found());
    }
    let pending: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM skill_deletion_requests WHERE skill_id = ? AND status = 'PENDING'",
    )
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("check pending deletion request"))?;
    if pending.is_some() {
        return Err(ApiError::conflict(
            "deletion_request_pending",
            "A deletion request for this skill is already waiting for a decision",
        ));
    }

    let request_id = generate_prefixed_id("sdr");
    sqlx::query(
        r#"INSERT INTO skill_deletion_requests (id, skill_id, requested_by, reason, created_at)
           VALUES (?, ?, ?, ?, ?)"#,
    )
    .bind(&request_id)
    .bind(&skill_id)
    .bind(&auth.user_id)
    .bind(&reason)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("insert deletion request"))?;
    record_deletion_request_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id: &skill_id,
            version_id: None,
            action: ReviewAction::DeleteRequested,
            scope: None,
            reason: Some(&reason),
            actor_id: Some(&auth.user_id),
        },
        &request_id,
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.delete_request",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "skillName": skill_name, "reason": reason })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit deletion request"))?;

    Ok((
        StatusCode::CREATED,
        Json(SkillDeletionRequestResponse {
            request: SkillDeletionRequestDto {
                id: request_id,
                status: ApiDeletionRequestStatus::Pending,
                reason,
                decision_reason: None,
                requested_at: now_iso,
            },
        }),
    ))
}

/// Withdraws a pending deletion request. Only the current owner may. The request, its history
/// entry (`DELETE_REQUEST_WITHDRAWN`) and the audit record (`skill.delete_withdraw`) are written
/// in one transaction.
#[utoipa::path(
    delete,
    path = "/v1/synapse-lab/skills/{id}/deletion-requests/{request_id}",
    tag = "synapse-lab-sharing",
    params(
        ("id" = String, Path, description = "Skill package ID"),
        ("request_id" = String, Path, description = "Deletion request ID")
    ),
    responses(
        (status = 204, description = "Request withdrawn"),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), or the caller is not the owner (`not_skill_owner`)", body = ErrorBody),
        (status = 404, description = "Skill or request not found", body = ErrorBody),
        (status = 409, description = "The request is already decided or withdrawn (`deletion_request_closed`)", body = ErrorBody)
    )
)]
pub async fn v1_skill_deletion_request_withdraw(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path(ids): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    let (skill_id, request_id) = ids;
    let now_unix = state.clock.now_unix();
    let now_iso = format_unix_utc(now_unix);
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin deletion withdraw tx"))?;
    sqlx::query("UPDATE skills SET version = version WHERE id = ? AND deleted_at IS NULL")
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock skill for deletion withdraw"))?;
    let owner: Option<(String, String)> =
        sqlx::query_as("SELECT owner_id, name FROM skills WHERE id = ? AND deleted_at IS NULL")
            .bind(&skill_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup skill for deletion withdraw"))?;
    let Some((owner_id, skill_name)) = owner else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        return Err(not_owner(
            &mut tx,
            &skill_id,
            "Only the skill owner can withdraw a deletion request",
        )
        .await);
    }
    let request: Option<(String,)> =
        sqlx::query_as("SELECT status FROM skill_deletion_requests WHERE id = ? AND skill_id = ?")
            .bind(&request_id)
            .bind(&skill_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|_| ApiError::internal("lookup deletion request"))?;
    match request {
        None => return Err(ApiError::not_found()),
        Some((status,)) if status != "PENDING" => return Err(closed_request()),
        Some(_) => {}
    }
    sqlx::query(
        r#"UPDATE skill_deletion_requests
           SET status = 'WITHDRAWN', closed_at = ?, version = version + 1
           WHERE id = ?"#,
    )
    .bind(&now_iso)
    .bind(&request_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("withdraw deletion request"))?;
    record_deletion_request_review_tx(
        &mut tx,
        now_unix,
        ReviewEntry {
            skill_id: &skill_id,
            version_id: None,
            action: ReviewAction::DeleteRequestWithdrawn,
            scope: None,
            reason: None,
            actor_id: Some(&auth.user_id),
        },
        &request_id,
    )
    .await?;
    record_audit_tx(
        &mut tx,
        now_unix,
        Some(&auth.user_id),
        "skill.delete_withdraw",
        "skill",
        Some(&skill_id),
        None,
        "SUCCESS",
        Some(&json!({ "requestId": request_id, "skillName": skill_name })),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit deletion withdraw"))?;
    Ok(StatusCode::NO_CONTENT)
}
