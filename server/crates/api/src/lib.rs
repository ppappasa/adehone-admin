//! HTTP API server crate for `synapse-lab-console`.

pub mod auth_extractors;
pub mod backup;
pub mod client_ip;
pub mod console_assets;
mod contact;
mod delegation;
pub mod dto;
pub mod entry_limit;
pub mod error;
mod extract;
pub mod handlers;
mod idempotency;
pub mod keystore;
pub mod lifecycle;
mod mail;
pub mod mail_outbox;
pub mod openapi;
mod pagination;
mod password_check;
pub mod retention;
mod sealed;
mod secret_scan;
mod skill_catalog;
mod skill_review;
pub mod state;
pub mod two_factor;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{HeaderName, HeaderValue};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use synapse_lab_skill_package::limits::MAX_COMPRESSED_BYTES;
use synapse_lab_storage::ping_db;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::dto::{HealthResponse, ReadyzResponse};
use crate::error::ApiError;
use crate::handlers::{
    admin, admin_skill_deletions, admin_skills, admin_terms, admin_user_deletions, approvals,
    artifacts, delegates, device_reset, email_verification, groups, mail_settings, notifications,
    reactivation, recovery, recovery_request, secret_scan_rules, skill_contribution,
    skill_deletion, skill_files, skills, two_factor as two_factor_routes, user_auth, user_deletion,
};
pub use crate::state::{bootstrap_system_admin, AppState};

pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// JSON escaping can make a 10 MiB document noticeably larger on the wire; the content size
/// itself is enforced by the handler with a unified error.
const ARTIFACT_REQUEST_LIMIT_BYTES: usize = 2 * synapse_lab_domain::MAX_ARTIFACT_BYTES + 64 * 1024;

/// Builds the complete `axum` router with security headers and unified error fallback.
pub fn build_router(state: Arc<AppState>) -> Router {
    let csp = HeaderValue::from_static(
        "default-src 'self'; script-src 'self'; object-src 'none'; base-uri 'self'; frame-ancestors 'none'",
    );

    Router::new()
        // Operational endpoints
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        // Linked-edition Auth & Approval API (/v1/synapse-lab/*)
        .route(
            "/v1/synapse-lab/signup-settings",
            get(user_auth::v1_signup_settings),
        )
        .route("/v1/synapse-lab/signups", post(user_auth::v1_signups))
        .route(
            "/v1/synapse-lab/signups/resubmit",
            post(user_auth::v1_signups_resubmit),
        )
        .route("/v1/synapse-lab/auth/login", post(user_auth::v1_auth_login))
        .route(
            "/v1/synapse-lab/auth/password",
            post(user_auth::v1_auth_password),
        )
        .route(
            "/v1/synapse-lab/session/status",
            post(user_auth::v1_session_status),
        )
        .route("/v1/synapse-lab/me", get(user_auth::v1_me))
        // Account deletion requests (ADR-0027)
        .route(
            "/v1/synapse-lab/me/deletion-request",
            get(user_deletion::v1_me_deletion_request_get)
                .post(user_deletion::v1_me_deletion_request_create),
        )
        .route(
            "/v1/synapse-lab/me/deletion-request/:request_id",
            delete(user_deletion::v1_me_deletion_request_withdraw),
        )
        // Forgotten password / login ID by number matching (ADR-0049 decision 7, issue #83)
        .route(
            "/v1/synapse-lab/recovery/password",
            post(recovery::v1_recovery_password),
        )
        .route(
            "/v1/synapse-lab/recovery/password/confirm",
            post(recovery::v1_recovery_password_confirm),
        )
        .route(
            "/v1/synapse-lab/recovery/login-id",
            post(recovery::v1_recovery_login_id),
        )
        .route(
            "/v1/synapse-lab/recovery/login-id/confirm",
            post(recovery::v1_recovery_login_id_confirm),
        )
        // The administrator route, always open: the fallback of every other step (ADR-0044
        // decision 6, ADR-0053)
        .route(
            "/v1/synapse-lab/recovery/password/admin-request",
            post(recovery::v1_recovery_password_admin_request),
        )
        .route(
            "/v1/synapse-lab/recovery/login-id/admin-request",
            post(recovery::v1_recovery_login_id_admin_request),
        )
        .route(
            "/admin/api/users/recovery-requests",
            get(recovery_request::admin_recovery_requests_list),
        )
        .route(
            "/admin/api/users/recovery-requests/:request_id/approve",
            post(recovery_request::admin_recovery_request_approve),
        )
        .route(
            "/admin/api/users/recovery-requests/:request_id/reject",
            post(recovery_request::admin_recovery_request_reject),
        )
        // App number-matching second factor (ADR-0049)
        .route(
            "/v1/synapse-lab/two-factor/device",
            get(two_factor_routes::v1_two_factor_device_get)
                .post(two_factor_routes::v1_two_factor_device_register),
        )
        .route(
            "/v1/synapse-lab/two-factor/device/release",
            post(two_factor_routes::v1_two_factor_device_release),
        )
        .route(
            "/v1/synapse-lab/two-factor/device/reset-request/withdraw",
            post(two_factor_routes::v1_two_factor_reset_request_withdraw),
        )
        .route(
            "/v1/synapse-lab/two-factor/challenges",
            get(two_factor_routes::v1_two_factor_challenges_list),
        )
        .route(
            "/v1/synapse-lab/two-factor/challenges/:id/approve",
            post(two_factor_routes::v1_two_factor_challenge_approve),
        )
        .route(
            "/v1/synapse-lab/two-factor/challenges/:id/deny",
            post(two_factor_routes::v1_two_factor_challenge_deny),
        )
        .route(
            "/v1/synapse-lab/notifications",
            get(notifications::v1_notifications_list),
        )
        .route(
            "/v1/synapse-lab/notifications/read",
            post(notifications::v1_notifications_read),
        )
        .route(
            "/v1/synapse-lab/auth/refresh",
            post(user_auth::v1_auth_refresh),
        )
        .route(
            "/v1/synapse-lab/auth/logout",
            post(user_auth::v1_auth_logout),
        )
        // Linked-edition Skill Sharing API (Stage 2)
        .route("/v1/synapse-lab/skills", get(skills::v1_skills_list))
        .route("/v1/synapse-lab/skills/:id", get(skills::v1_skill_detail))
        .route(
            "/v1/synapse-lab/skills/uploads",
            post(skills::v1_skill_upload_reserve),
        )
        .route(
            "/v1/synapse-lab/skills/uploads/:id/content",
            put(skills::v1_skill_upload_content)
                .layer(DefaultBodyLimit::max(MAX_COMPRESSED_BYTES + 1024)),
        )
        .route(
            "/v1/synapse-lab/skills/uploads/:id/finalize",
            post(skills::v1_skill_upload_finalize),
        )
        .route(
            "/v1/synapse-lab/skills/:id/versions/:version_id/content",
            get(skills::v1_skill_version_content),
        )
        .route(
            "/v1/synapse-lab/skills/:id/deletion-requests",
            post(skill_deletion::v1_skill_deletion_request_create),
        )
        .route(
            "/v1/synapse-lab/skills/:id/deletion-requests/:request_id",
            delete(skill_deletion::v1_skill_deletion_request_withdraw),
        )
        .route(
            "/v1/synapse-lab/skills/:id/policy",
            patch(skill_contribution::v1_skill_policy_update),
        )
        .route(
            "/v1/synapse-lab/skills/:id/versions/:version_id/files",
            get(skill_files::v1_skill_version_files),
        )
        .route(
            "/v1/synapse-lab/skills/:id/versions/:version_id/files/content",
            get(skill_files::v1_skill_version_file_content),
        )
        .route(
            "/v1/synapse-lab/skills/status",
            post(skill_files::v1_skills_status),
        )
        .route(
            "/v1/synapse-lab/skills/:id/versions/:version_id/withdraw",
            post(skills::v1_skill_version_withdraw),
        )
        // Linked-edition Artifact Sharing API (Stage 4)
        .route(
            "/v1/synapse-lab/artifacts",
            get(artifacts::v1_artifacts_list)
                .post(artifacts::v1_artifact_create)
                .layer(DefaultBodyLimit::max(ARTIFACT_REQUEST_LIMIT_BYTES)),
        )
        .route(
            "/v1/synapse-lab/artifacts/:id",
            put(artifacts::v1_artifact_update)
                .layer(DefaultBodyLimit::max(ARTIFACT_REQUEST_LIMIT_BYTES))
                .delete(artifacts::v1_artifact_delete),
        )
        .route(
            "/v1/synapse-lab/artifacts/:id/content",
            get(artifacts::v1_artifact_content),
        )
        // Admin Console Auth & Governance API (/admin/api/*)
        .route("/admin/api/auth/login", post(admin::admin_auth_login))
        .route("/admin/api/auth/logout", post(admin::admin_auth_logout))
        .route("/admin/api/auth/me", get(admin::admin_auth_me))
        .route("/admin/api/auth/reauth", post(admin::admin_auth_reauth))
        .route("/admin/api/auth/session", get(admin::admin_auth_session))
        .route(
            "/admin/api/auth/session/extend",
            post(admin::admin_auth_session_extend),
        )
        .route(
            "/admin/api/auth/idle-timeout",
            put(admin::admin_auth_idle_timeout_update),
        )
        .route(
            "/admin/api/auth/password",
            get(admin::admin_auth_password_status).post(admin::admin_auth_password_change),
        )
        .route(
            "/admin/api/auth/account",
            get(admin::admin_auth_account).patch(admin::admin_auth_account_update),
        )
        .route(
            "/admin/api/auth/account/email-verification",
            post(email_verification::admin_email_verification_request),
        )
        .route(
            "/admin/api/auth/account/email-verification/confirm",
            post(email_verification::admin_email_verification_confirm),
        )
        .route(
            "/admin/api/auth/avatar",
            put(admin::admin_auth_avatar_update),
        )
        .route("/admin/api/auth/activity", get(admin::admin_auth_activity))
        .route("/admin/api/users", get(admin::admin_users_list))
        .route("/admin/api/users/summary", get(admin::admin_users_summary))
        .route(
            "/admin/api/users/bulk-approve",
            post(admin::admin_users_bulk_approve),
        )
        .route(
            "/admin/api/users/:id/contact",
            post(admin::admin_user_contact_reveal),
        )
        .route(
            "/admin/api/users/:id",
            get(admin::admin_user_detail)
                .patch(admin::admin_user_update)
                .delete(admin::admin_user_delete),
        )
        .route(
            "/admin/api/users/:id/approve",
            post(admin::admin_user_approve),
        )
        .route(
            "/admin/api/users/:id/reject",
            post(admin::admin_user_reject),
        )
        .route(
            "/admin/api/users/:id/revoke",
            post(admin::admin_user_revoke),
        )
        .route(
            "/admin/api/users/:id/reinstate",
            post(admin::admin_user_reinstate),
        )
        .route(
            "/admin/api/users/:id/password-reset",
            post(admin::admin_user_password_reset),
        )
        .route(
            "/admin/api/users/:id/unlock",
            post(admin::admin_user_unlock),
        )
        .route(
            "/admin/api/users/:id/skill-access",
            post(admin::admin_user_skill_access),
        )
        .route(
            "/admin/api/users/:id/sessions",
            delete(admin::admin_user_revoke_all_sessions),
        )
        .route(
            "/admin/api/users/:id/sessions/:session_id",
            delete(admin::admin_user_revoke_session),
        )
        .route(
            "/admin/api/users/:id/roles",
            put(admin::admin_user_update_roles),
        )
        .route(
            "/admin/api/settings",
            get(admin::admin_settings_get).put(admin::admin_settings_update),
        )
        // Privacy terms by version ("약관 관리", ADR-0029)
        .route(
            "/admin/api/terms",
            get(admin_terms::admin_terms_list).post(admin_terms::admin_terms_create),
        )
        .route(
            "/admin/api/terms/:id",
            patch(admin_terms::admin_terms_update).delete(admin_terms::admin_terms_delete),
        )
        .route(
            "/admin/api/terms/:id/publish",
            post(admin_terms::admin_terms_publish),
        )
        // Secret scan rules ("필터 규칙", docs/skill-registry-design.md 5.13)
        .route(
            "/admin/api/secret-scan/rules",
            get(secret_scan_rules::admin_secret_scan_rules_list)
                .post(secret_scan_rules::admin_secret_scan_rule_create),
        )
        .route(
            "/admin/api/secret-scan/rules/:id",
            patch(secret_scan_rules::admin_secret_scan_rule_update)
                .delete(secret_scan_rules::admin_secret_scan_rule_delete),
        )
        .route(
            "/admin/api/secret-scan/test",
            post(secret_scan_rules::admin_secret_scan_test),
        )
        // Admin Console Skill Governance API (Stage 3)
        .route(
            "/v1/synapse-lab/reactivation-requests",
            post(reactivation::v1_reactivation_request_create),
        )
        .route(
            "/admin/api/users/reactivation-requests",
            get(reactivation::admin_reactivation_requests_list),
        )
        .route(
            "/admin/api/users/reactivation-requests/:request_id/approve",
            post(reactivation::admin_reactivation_request_approve),
        )
        .route(
            "/admin/api/users/reactivation-requests/:request_id/reject",
            post(reactivation::admin_reactivation_request_reject),
        )
        .route(
            "/v1/synapse-lab/auth/device",
            post(two_factor_routes::v1_auth_device_register),
        )
        .route(
            "/v1/synapse-lab/auth/device/reset-request",
            post(two_factor_routes::v1_auth_device_reset_request),
        )
        .route(
            "/admin/api/users/device-reset-requests",
            get(device_reset::admin_device_reset_requests_list),
        )
        .route(
            "/admin/api/users/device-reset-requests/:request_id/approve",
            post(device_reset::admin_device_reset_request_approve),
        )
        .route(
            "/admin/api/users/device-reset-requests/:request_id/reject",
            post(device_reset::admin_device_reset_request_reject),
        )
        .route(
            "/admin/api/settings/two-factor",
            get(two_factor_routes::admin_two_factor_settings_get)
                .put(two_factor_routes::admin_two_factor_settings_update),
        )
        .route(
            "/admin/api/settings/mail",
            get(mail_settings::admin_mail_settings_get)
                .put(mail_settings::admin_mail_settings_update)
                .delete(mail_settings::admin_mail_settings_delete),
        )
        .route(
            "/admin/api/settings/mail/test",
            post(mail_settings::admin_mail_settings_test),
        )
        .route(
            "/admin/api/users/:id/two-factor/reset",
            post(two_factor_routes::admin_user_two_factor_reset),
        )
        .route(
            "/admin/api/settings/inactivity",
            get(admin::admin_inactivity_settings_get).put(admin::admin_inactivity_settings_update),
        )
        .route(
            "/admin/api/skills/:id/disable",
            post(admin_skills::admin_skill_disable),
        )
        .route(
            "/admin/api/skills/:id/enable",
            post(admin_skills::admin_skill_enable),
        )
        .route(
            "/admin/api/groups/:id/disable",
            post(groups::admin_group_disable),
        )
        .route(
            "/admin/api/groups/:id/enable",
            post(groups::admin_group_enable),
        )
        .route("/admin/api/skills", get(admin_skills::admin_skills_list))
        .route(
            "/admin/api/skills/summary",
            get(admin_skills::admin_skills_summary),
        )
        .route(
            "/admin/api/skills/:id",
            get(admin_skills::admin_skill_detail).delete(admin_skills::admin_skill_delete),
        )
        .route(
            "/admin/api/skills/:id/owner",
            patch(admin_skills::admin_skill_owner_update),
        )
        .route(
            "/admin/api/skills/:id/scope",
            patch(admin_skills::admin_skill_scope_update),
        )
        .route(
            "/admin/api/skills/:id/versions/:version_id/files",
            get(admin_skills::admin_skill_version_file),
        )
        .route(
            "/admin/api/skills/:id/versions/:version_id/block",
            post(admin_skills::admin_skill_version_block),
        )
        .route(
            "/admin/api/skills/:id/versions/:version_id/unblock",
            post(admin_skills::admin_skill_version_unblock),
        )
        .route(
            "/admin/api/skills/bulk-approve",
            post(admin_skills::admin_skills_bulk_approve),
        )
        .route(
            "/admin/api/skills/:id/versions/:version_id/approve",
            post(admin_skills::admin_skill_version_approve),
        )
        .route(
            "/admin/api/skills/:id/versions/:version_id/reject",
            post(admin_skills::admin_skill_version_reject),
        )
        // Group management & group create/delete requests (#96)
        .route(
            "/admin/api/groups",
            get(groups::admin_groups_list).post(groups::admin_groups_create),
        )
        .route(
            "/admin/api/groups/summary",
            get(groups::admin_groups_summary),
        )
        .route(
            "/admin/api/groups/requests",
            get(groups::admin_group_requests_list).post(groups::admin_group_create_request),
        )
        .route(
            "/admin/api/groups/requests/:request_id",
            delete(groups::admin_group_request_withdraw),
        )
        .route(
            "/admin/api/groups/requests/:request_id/approve",
            post(groups::admin_group_request_approve),
        )
        .route(
            "/admin/api/groups/requests/:request_id/reject",
            post(groups::admin_group_request_reject),
        )
        .route(
            "/admin/api/groups/:id",
            get(groups::admin_group_detail)
                .patch(groups::admin_group_update)
                .delete(groups::admin_group_delete),
        )
        .route(
            "/admin/api/groups/:id/leader",
            put(groups::admin_group_leader_update),
        )
        .route(
            "/admin/api/groups/:id/member-candidates",
            get(groups::admin_group_member_candidates),
        )
        .route(
            "/admin/api/groups/:id/members",
            post(groups::admin_group_member_add),
        )
        .route(
            "/admin/api/groups/:id/members/:user_id",
            delete(groups::admin_group_member_remove),
        )
        .route(
            "/admin/api/groups/:id/deletion-requests",
            post(groups::admin_group_delete_request),
        )
        // Deputy approvers (ADR-0009)
        .route(
            "/admin/api/delegates",
            get(delegates::admin_delegates_list).post(delegates::admin_delegates_create),
        )
        .route(
            "/admin/api/delegates/:delegate_id",
            delete(delegates::admin_delegates_delete),
        )
        // Admin Console Approval Inbox API (Stage 6)
        .route(
            "/admin/api/approvals/summary",
            get(approvals::admin_approvals_summary),
        )
        .route(
            "/admin/api/approvals/skills",
            get(approvals::admin_approvals_skills),
        )
        .route(
            "/admin/api/approvals/skill-queue",
            get(approvals::admin_approvals_skill_queue),
        )
        .route(
            "/admin/api/approvals/user-queue",
            get(approvals::admin_approvals_user_queue),
        )
        .route(
            "/admin/api/approvals/skill-deletions",
            get(admin_skill_deletions::admin_skill_deletions_list),
        )
        .route(
            "/admin/api/approvals/user-deletions",
            get(admin_user_deletions::admin_user_deletions_list),
        )
        .route(
            "/admin/api/users/deletion-requests/bulk-approve",
            post(admin_user_deletions::admin_user_deletions_bulk_approve),
        )
        .route(
            "/admin/api/skills/deletion-requests/bulk-approve",
            post(admin_skill_deletions::admin_skill_deletions_bulk_approve),
        )
        .route(
            "/admin/api/users/:id/deletion-requests/:request_id/approve",
            post(admin_user_deletions::admin_user_deletion_approve),
        )
        .route(
            "/admin/api/users/:id/deletion-requests/:request_id/reject",
            post(admin_user_deletions::admin_user_deletion_reject),
        )
        .route(
            "/admin/api/skills/:id/deletion-requests/:request_id/approve",
            post(admin_skill_deletions::admin_skill_deletion_approve),
        )
        .route(
            "/admin/api/skills/:id/deletion-requests/:request_id/reject",
            post(admin_skill_deletions::admin_skill_deletion_reject),
        )
        .route(
            "/admin/api/approvals/history",
            get(approvals::admin_approvals_history),
        )
        .route(
            "/admin/api/approvals/history/user/:user_id/applications/:request_id/contact",
            post(approvals::admin_application_contact_reveal),
        )
        .route(
            "/admin/api/approvals/history/:target_type/:target_id",
            get(approvals::admin_approvals_history_detail)
                .delete(approvals::admin_approvals_history_delete),
        )
        .route("/admin/api/audit-logs", get(admin::admin_audit_logs_list))
        .route("/admin/api/system/status", get(admin::admin_system_status))
        // Embedded admin console (static assets baked into the binary)
        // Open account pages for the linked client's links (ADR-0035, ADR-0044): exact paths only
        .route("/signup", get(console_assets::signup_page))
        .route("/signup/resubmit", get(console_assets::signup_page))
        .route("/recovery/password", get(console_assets::signup_page))
        .route("/recovery/login-id", get(console_assets::signup_page))
        .route("/console", get(console_assets::console_root))
        .route("/console/", get(console_assets::console_asset))
        .route("/console/*path", get(console_assets::console_asset))
        .fallback(fallback_not_found)
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("content-security-policy"),
            csp,
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(axum::middleware::from_fn(no_store_for_api))
        .with_state(state)
}

/// API responses carry personal data (names, contact details) and tokens, so no browser or proxy
/// may keep a copy (ADR-0026). Console assets keep their own caching rules.
async fn no_store_for_api(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = req.uri().path();
    let api = path.starts_with("/admin/api/") || path.starts_with("/v1/");
    let mut res = next.run(req).await;
    if api {
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        );
    }
    res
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

    keystore::verify_master_keys(&state.db, &state.master_keys)
        .await
        .map_err(|_| ApiError::service_unavailable("master key check failed"))?;

    Ok(Json(ReadyzResponse {
        status: "ready".into(),
        db: "ok".into(),
        blob_store: "ok".into(),
        master_key_kid: state.master_keys.active_kid().to_owned(),
    }))
}
