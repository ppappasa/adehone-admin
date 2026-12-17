//! Contribution policy of a skill (`docs/skill-registry-design.md` 3, 5.7, ADR-0017).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;

use serde_json::json;

use crate::auth_extractors::{record_audit_tx, SkillAuth};
use crate::dto::*;
use crate::error::ApiError;
use crate::extract::ApiJson;
use crate::skill_review::has_approved_version;
use crate::state::AppState;

/// Changes who may contribute new versions of a skill. Only the current owner may. Versions of
/// others that are already waiting stay as they are; the audit record is `skill.policy_change`.
/// The response is the updated skill detail.
#[utoipa::path(
    patch,
    path = "/v1/synapse-lab/skills/{id}/policy",
    tag = "synapse-lab-sharing",
    params(("id" = String, Path, description = "Skill package ID")),
    request_body = SkillPolicyUpdateRequest,
    responses(
        (status = 200, description = "Updated skill", body = SkillDetailResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "Skill access is switched off (`skill_access_denied`), or the caller is not the owner (`not_skill_owner`)", body = ErrorBody),
        (status = 404, description = "Skill not found, or not visible to the caller", body = ErrorBody)
    )
)]
pub async fn v1_skill_policy_update(
    State(state): State<Arc<AppState>>,
    auth: SkillAuth,
    Path(skill_id): Path<String>,
    ApiJson(body): ApiJson<SkillPolicyUpdateRequest>,
) -> Result<Json<SkillDetailResponse>, ApiError> {
    let wanted = match body.contribution_policy {
        ApiContributionPolicy::OwnerOnly => "owner_only",
        ApiContributionPolicy::Open => "open",
    };
    let mut tx = state
        .db
        .begin()
        .await
        .map_err(|_| ApiError::internal("begin policy tx"))?;
    // Writing first takes the write lock, so the owner check and the change see the same state.
    sqlx::query("UPDATE skills SET version = version WHERE id = ? AND deleted_at IS NULL")
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("lock skill for policy"))?;
    let row = sqlx::query_as::<_, (String, String)>(
        "SELECT owner_id, contribution_policy FROM skills WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(&skill_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|_| ApiError::internal("lookup skill for policy"))?;
    let Some((owner_id, current)) = row else {
        return Err(ApiError::not_found());
    };
    if owner_id != auth.user_id {
        // A skill nobody approved does not exist for anyone but its owner.
        return Err(if has_approved_version(&mut *tx, &skill_id).await? {
            ApiError::forbidden(
                "not_skill_owner",
                "Only the skill owner can change the contribution policy",
            )
        } else {
            ApiError::not_found()
        });
    }

    if current != wanted {
        sqlx::query(
            "UPDATE skills SET contribution_policy = ?, version = version + 1 WHERE id = ?",
        )
        .bind(wanted)
        .bind(&skill_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal("update contribution policy"))?;
        record_audit_tx(
            &mut tx,
            state.clock.now_unix(),
            Some(&auth.user_id),
            "skill.policy_change",
            "skill",
            Some(&skill_id),
            None,
            "SUCCESS",
            Some(&json!({ "from": current, "to": wanted })),
        )
        .await?;
    }
    tx.commit()
        .await
        .map_err(|_| ApiError::internal("commit policy change"))?;

    super::skills::v1_skill_detail(State(state), auth, Path(skill_id)).await
}
