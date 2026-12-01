use utoipa::OpenApi;

use crate::dto::*;
use crate::error::ErrorBody;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "adehone-admin API",
        version = "0.1.0",
        description = "Authoritative OpenAPI contract for adehone server-linked edition (/v1/adehone/*) and embedded admin console (/admin/api/*)."
    ),
    paths(
        crate::healthz,
        crate::readyz,
        crate::v1_signup_form,
        crate::v1_signups,
        crate::v1_signups_resubmit,
        crate::v1_auth_login,
        crate::v1_auth_password,
        crate::v1_session_status,
        crate::v1_auth_refresh,
        crate::v1_auth_logout,
        crate::v1_skill_upload_reserve,
        crate::v1_skill_upload_finalize,
        crate::v1_skill_version_key,
        crate::v1_artifact_create,
        crate::v1_artifact_update,
        crate::v1_artifact_key,
        crate::admin_auth_login,
        crate::admin_auth_logout,
        crate::admin_auth_me,
        crate::admin_auth_reauth,
        crate::admin_users_list,
        crate::admin_user_approve,
        crate::admin_user_reject,
        crate::admin_user_revoke,
        crate::admin_user_reinstate,
        crate::admin_users_bulk_approve,
        crate::admin_system_status
    ),
    components(schemas(
        ErrorBody,
        HealthResponse,
        ReadyzResponse,
        ApiUserStatus,
        ApiAdminRole,
        DepartmentDto,
        SignupFormFieldDto,
        PasswordPolicyDto,
        SignupFormResponse,
        SignupRequest,
        SignupResubmitRequest,
        SignupAcceptedResponse,
        DeviceRegistrationDto,
        LoginRequest,
        SessionDto,
        UserSummaryDto,
        SignedLeaseDto,
        AuthLoginResponse,
        PasswordChangeRequest,
        SessionStatusRequest,
        SessionStatusResponse,
        RefreshRequest,
        RefreshResponse,
        SkillUploadReserveRequest,
        SkillUploadReserveResponse,
        SkillUploadFinalizeRequest,
        HpkeKeyDeliveryResponse,
        ArtifactCreateRequest,
        ArtifactUpdateRequest,
        ArtifactMetadataDto,
        AdminLoginRequest,
        AdminMeResponse,
        AdminReauthRequest,
        AdminUserListItemDto,
        AdminUserListResponse,
        AdminStateTransitionRequest,
        BulkApproveItemDto,
        BulkApproveRequest,
        BulkApproveResultItemDto,
        BulkApproveResponse,
        AdminSystemStatusResponse
    )),
    tags(
        (name = "ops", description = "Operational health & readiness endpoints"),
        (name = "adehone-auth", description = "Linked-edition signup, login, session, and lease API"),
        (name = "adehone-sharing", description = "Linked-edition encrypted skill & artifact sharing API"),
        (name = "admin-auth", description = "Admin console cookie+CSRF authentication API"),
        (name = "admin-users", description = "Admin console user approval & governance API"),
        (name = "admin-system", description = "Admin console system status API")
    )
)]
pub struct ApiDoc;

/// Renders the deterministic pretty-printed OpenAPI JSON contract.
pub fn render_openapi_json() -> Result<String, serde_json::Error> {
    let doc = ApiDoc::openapi();
    let mut json = serde_json::to_string_pretty(&doc)?;
    json.push('\n');
    Ok(json)
}
