//! HTTP API server crate for `adehone-admin`.

pub mod dto;
pub mod error;
pub mod openapi;

use std::sync::Arc;
use std::time::Instant;

use adehone_crypto::MasterKeyRing;
use adehone_storage::{ping_db, LocalFsBlobStore};
use axum::extract::{Path, State};
use axum::http::header::{HeaderName, HeaderValue};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use sqlx::SqlitePool;
use tokio::sync::Semaphore;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::dto::*;
use crate::error::ApiError;

pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Shared server application state.
pub struct AppState {
    pub db: SqlitePool,
    pub blobs: LocalFsBlobStore,
    pub master_keys: MasterKeyRing,
    pub archive_validation_permits: Arc<Semaphore>,
    pub started_at: Instant,
}

impl AppState {
    pub fn new(
        db: SqlitePool,
        blobs: LocalFsBlobStore,
        master_keys: MasterKeyRing,
        max_concurrent_archive_validations: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            db,
            blobs,
            master_keys,
            archive_validation_permits: Arc::new(Semaphore::new(
                max_concurrent_archive_validations.max(1),
            )),
            started_at: Instant::now(),
        })
    }
}

/// Builds the complete Stage 0 `axum` router with security headers and unified error fallback.
pub fn build_router(state: Arc<AppState>) -> Router {
    let csp = HeaderValue::from_static(
        "default-src 'self'; script-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
    );

    Router::new()
        // Operational endpoints
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        // Linked-edition API contract routes (/v1/adehone/*)
        .route("/v1/adehone/signup-form", get(v1_signup_form))
        .route("/v1/adehone/signups", post(v1_signups))
        .route("/v1/adehone/signups/resubmit", post(v1_signups_resubmit))
        .route("/v1/adehone/auth/login", post(v1_auth_login))
        .route("/v1/adehone/auth/password", post(v1_auth_password))
        .route("/v1/adehone/session/status", post(v1_session_status))
        .route("/v1/adehone/auth/refresh", post(v1_auth_refresh))
        .route("/v1/adehone/auth/logout", post(v1_auth_logout))
        .route("/v1/adehone/skills/uploads", post(v1_skill_upload_reserve))
        .route(
            "/v1/adehone/skills/uploads/:id/finalize",
            post(v1_skill_upload_finalize),
        )
        .route(
            "/v1/adehone/skills/:id/versions/:version_id/key",
            post(v1_skill_version_key),
        )
        .route("/v1/adehone/artifacts", post(v1_artifact_create))
        .route("/v1/adehone/artifacts/:id", put(v1_artifact_update))
        .route("/v1/adehone/artifacts/:id/key", post(v1_artifact_key))
        // Admin console API contract routes (/admin/api/*)
        .route("/admin/api/auth/login", post(admin_auth_login))
        .route("/admin/api/auth/logout", post(admin_auth_logout))
        .route("/admin/api/auth/me", get(admin_auth_me))
        .route("/admin/api/auth/reauth", post(admin_auth_reauth))
        .route("/admin/api/users", get(admin_users_list))
        .route("/admin/api/users/:id/approve", post(admin_user_approve))
        .route("/admin/api/users/:id/reject", post(admin_user_reject))
        .route("/admin/api/users/:id/revoke", post(admin_user_revoke))
        .route("/admin/api/users/:id/reinstate", post(admin_user_reinstate))
        .route(
            "/admin/api/users/bulk-approve",
            post(admin_users_bulk_approve),
        )
        .route("/admin/api/system/status", get(admin_system_status))
        .fallback(fallback_not_found)
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("content-security-policy"),
            csp,
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .with_state(state)
}

async fn fallback_not_found() -> ApiError {
    ApiError::not_found()
}

/// Process liveness probe.
#[utoipa::path(
    get,
    path = "/healthz",
    tag = "ops",
    responses(
        (status = 200, description = "Server process is alive", body = HealthResponse)
    )
)]
pub async fn healthz() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".into(),
        version: SERVER_VERSION.into(),
    })
}

/// Readiness probe verifying DB, blob store, and loaded master key.
#[utoipa::path(
    get,
    path = "/readyz",
    tag = "ops",
    responses(
        (status = 200, description = "All dependencies ready", body = ReadyzResponse),
        (status = 503, description = "Dependency unavailable", body = ErrorBody)
    )
)]
pub async fn readyz(State(state): State<Arc<AppState>>) -> Result<Json<ReadyzResponse>, ApiError> {
    ping_db(&state.db)
        .await
        .map_err(|_| ApiError::service_unavailable("database check failed"))?;
    state
        .blobs
        .check_writable()
        .await
        .map_err(|_| ApiError::service_unavailable("blob store check failed"))?;

    Ok(Json(ReadyzResponse {
        status: "ready".into(),
        db: "ok".into(),
        blob_store: "ok".into(),
        master_key_kid: state.master_keys.active_kid().to_owned(),
    }))
}

#[utoipa::path(
    get,
    path = "/v1/adehone/signup-form",
    tag = "adehone-auth",
    responses(
        (status = 200, description = "Signup form schema & departments", body = SignupFormResponse),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_signup_form() -> Result<Json<SignupFormResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 user signup-form"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/signups",
    tag = "adehone-auth",
    request_body = SignupRequest,
    responses(
        (status = 202, description = "Signup pending admin approval", body = SignupAcceptedResponse),
        (status = 409, description = "Login ID unavailable", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_signups(
    Json(_req): Json<SignupRequest>,
) -> Result<Json<SignupAcceptedResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 user signup"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/signups/resubmit",
    tag = "adehone-auth",
    request_body = SignupResubmitRequest,
    responses(
        (status = 202, description = "Signup resubmitted", body = SignupAcceptedResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_signups_resubmit(
    Json(_req): Json<SignupResubmitRequest>,
) -> Result<Json<SignupAcceptedResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 signup resubmit"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/auth/login",
    tag = "adehone-auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated session and lease", body = AuthLoginResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 403, description = "Account pending/rejected/revoked or password change required", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_auth_login(
    Json(_req): Json<LoginRequest>,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 auth login"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/auth/password",
    tag = "adehone-auth",
    request_body = PasswordChangeRequest,
    responses(
        (status = 200, description = "Password changed and fresh session issued", body = AuthLoginResponse),
        (status = 401, description = "Unauthorized", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_auth_password(
    Json(_req): Json<PasswordChangeRequest>,
) -> Result<Json<AuthLoginResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 password change"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/session/status",
    tag = "adehone-auth",
    request_body = SessionStatusRequest,
    responses(
        (status = 200, description = "Active status with renewed lease", body = SessionStatusResponse),
        (status = 401, description = "Session revoked", body = ErrorBody),
        (status = 403, description = "Account revoked", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_session_status(
    Json(_req): Json<SessionStatusRequest>,
) -> Result<Json<SessionStatusResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 session status"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/auth/refresh",
    tag = "adehone-auth",
    request_body = RefreshRequest,
    responses(
        (status = 200, description = "Rotated session tokens", body = RefreshResponse),
        (status = 401, description = "Invalid or reused refresh token", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_auth_refresh(
    Json(_req): Json<RefreshRequest>,
) -> Result<Json<RefreshResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 refresh"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/auth/logout",
    tag = "adehone-auth",
    request_body = RefreshRequest,
    responses(
        (status = 204, description = "Session terminated"),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn v1_auth_logout(Json(_req): Json<RefreshRequest>) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 logout"))
}

#[utoipa::path(
    post,
    path = "/v1/adehone/skills/uploads",
    tag = "adehone-sharing",
    request_body = SkillUploadReserveRequest,
    responses(
        (status = 201, description = "Upload reservation issued", body = SkillUploadReserveResponse),
        (status = 409, description = "Skill name taken or idempotency conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_reserve(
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
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_upload_finalize(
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
        (status = 403, description = "User revoked or version blocked", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 2", body = ErrorBody)
    )
)]
pub async fn v1_skill_version_key(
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
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_create(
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
        (status = 409, description = "Revision conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_update(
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
        (status = 501, description = "Scheduled for Stage 4", body = ErrorBody)
    )
)]
pub async fn v1_artifact_key(
    Path(_id): Path<String>,
) -> Result<Json<HpkeKeyDeliveryResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 4 artifact key delivery"))
}

#[utoipa::path(
    post,
    path = "/admin/api/auth/login",
    tag = "admin-auth",
    request_body = AdminLoginRequest,
    responses(
        (status = 200, description = "Admin cookie session established", body = AdminMeResponse),
        (status = 401, description = "Invalid credentials", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_auth_login(
    Json(_req): Json<AdminLoginRequest>,
) -> Result<Json<AdminMeResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin login"))
}

#[utoipa::path(
    post,
    path = "/admin/api/auth/logout",
    tag = "admin-auth",
    responses(
        (status = 204, description = "Admin cookie session cleared"),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_auth_logout() -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin logout"))
}

#[utoipa::path(
    get,
    path = "/admin/api/auth/me",
    tag = "admin-auth",
    responses(
        (status = 200, description = "Current admin profile and CSRF token", body = AdminMeResponse),
        (status = 401, description = "Not authenticated", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_auth_me() -> Result<Json<AdminMeResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin me"))
}

#[utoipa::path(
    post,
    path = "/admin/api/auth/reauth",
    tag = "admin-auth",
    request_body = AdminReauthRequest,
    responses(
        (status = 204, description = "Re-authentication verified for 5 minutes"),
        (status = 401, description = "Invalid password", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_auth_reauth(Json(_req): Json<AdminReauthRequest>) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin reauth"))
}

#[utoipa::path(
    get,
    path = "/admin/api/users",
    tag = "admin-users",
    responses(
        (status = 200, description = "Paginated users list", body = AdminUserListResponse),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_users_list() -> Result<Json<AdminUserListResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin users list"))
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/approve",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User approved"),
        (status = 409, description = "Version or transition conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_user_approve(
    Path(_id): Path<String>,
    Json(_req): Json<AdminStateTransitionRequest>,
) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin approve"))
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/reject",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User rejected"),
        (status = 409, description = "Version or transition conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_user_reject(
    Path(_id): Path<String>,
    Json(_req): Json<AdminStateTransitionRequest>,
) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin reject"))
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/revoke",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User revoked"),
        (status = 409, description = "Version, transition, or guard conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_user_revoke(
    Path(_id): Path<String>,
    Json(_req): Json<AdminStateTransitionRequest>,
) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin revoke"))
}

#[utoipa::path(
    post,
    path = "/admin/api/users/{id}/reinstate",
    tag = "admin-users",
    params(("id" = String, Path, description = "User ID")),
    request_body = AdminStateTransitionRequest,
    responses(
        (status = 200, description = "User reinstated"),
        (status = 409, description = "Version or transition conflict", body = ErrorBody),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_user_reinstate(
    Path(_id): Path<String>,
    Json(_req): Json<AdminStateTransitionRequest>,
) -> Result<(), ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin reinstate"))
}

#[utoipa::path(
    post,
    path = "/admin/api/users/bulk-approve",
    tag = "admin-users",
    request_body = BulkApproveRequest,
    responses(
        (status = 200, description = "Per-user approval outcomes", body = BulkApproveResponse),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_users_bulk_approve(
    Json(_req): Json<BulkApproveRequest>,
) -> Result<Json<BulkApproveResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin bulk approve"))
}

#[utoipa::path(
    get,
    path = "/admin/api/system/status",
    tag = "admin-system",
    responses(
        (status = 200, description = "System runtime status", body = AdminSystemStatusResponse),
        (status = 501, description = "Scheduled for Stage 1", body = ErrorBody)
    )
)]
pub async fn admin_system_status(
    State(_state): State<Arc<AppState>>,
) -> Result<Json<AdminSystemStatusResponse>, ApiError> {
    Err(ApiError::not_implemented("Stage 1 admin system status"))
}
