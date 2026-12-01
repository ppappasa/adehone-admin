use axum::extract::Path;
use axum::Json;

use crate::auth_extractors::AppAuth;
use crate::dto::*;
use crate::error::ApiError;

/// Stage 4 artifact sharing stubs gated behind real `AppAuth` middleware.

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
