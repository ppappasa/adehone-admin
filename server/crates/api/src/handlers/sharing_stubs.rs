use axum::extract::Path;
use axum::Json;

use crate::auth_extractors::AppAuth;
use crate::dto::*;
use crate::error::ApiError;

/// Stage 2–4 sharing stubs gated behind real `AppAuth` middleware so Stage 1
/// revocation tests verify immediate denial on skill/artifact endpoints.

#[utoipa::path(
    post,
    path = "/v1/adehone/skills/uploads",
    tag = "adehone-sharing",
    request_body = SkillUploadReserveRequest,
    responses(
        (status = 201, description = "Upload reservation issued", body = SkillUploadReserveResponse),
        (status = 401, description = "Session revoked or unauthorized", body = ErrorBody),
        (status = 409, description = "Skill name taken or idempotency conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_reserve(
    _auth: AppAuth,
    Json(_req): Json<SkillUploadReserveRequest>,
) -> Result<Json<SkillUploadReserveResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 2 skill upload reserve"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/skills/uploads/{id}/finalize",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Upload reservation ID")),
    request_body = SkillUploadFinalizeRequest,
    responses(
        (status = 200, description = "Skill version finalized"),
        (status = 400, description = "Archive verification failed", body = ErrorBody),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_finalize(
    _auth: AppAuth,
    Path(_id): Path<String>,
    Json(_req): Json<SkillUploadFinalizeRequest>,
) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 2 skill upload finalize"))
}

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
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 403, description = "User revoked or version blocked", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_key(
    _auth: AppAuth,
    Path((_id, _version_id)): Path<(String, String)>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 2 skill key delivery"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/artifacts",
    tag = "adehone-sharing",
    request_body = ArtifactCreateRequest,
    responses(
        (status = 201, description = "Artifact created", body = ArtifactMetadataDto),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_create(
    _auth: AppAuth,
    Json(_req): Json<ArtifactCreateRequest>,
) -> Result<Json<ArtifactMetadataDto>, ApiError> {
    Err(ApiError::not_implemented("Stage 4 artifact create"))
}

#[utoipa::path(
    put,
    path = "/v1/adehone/artifacts/{id}",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Artifact ID")),
    request_body = ArtifactUpdateRequest,
    responses(
        (status = 200, description = "Artifact updated with new revision", body = ArtifactMetadataDto),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 409, description = "Revision conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_update(
    _auth: AppAuth,
    Path(_id): Path<String>,
    Json(_req): Json<ArtifactUpdateRequest>,
) -> Result<Json<ArtifactMetadataDto>, ApiError> {
    Err(ApiError::not_implemented("Stage 4 artifact update"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/artifacts/{id}/key",
    tag = "adehone-sharing",
    params(("id" = String, Path, description = "Artifact ID")),
    responses(
        (status = 200, description = "Device-bound HPKE sealed artifact key", body = HpkeKeyDeliveryResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_key(
    _auth: AppAuth,
    Path(_id): Path<String>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 4 artifact key delivery"))
}
