//! Stage 6 retention settings, automatic cleanup, and manual history deletion for signups
//! (`docs/user-approval.md` §9, ADR-0008).

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestResponse, TestServer};
use adehone_crypto::generate_device_hpke_keypair;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use http::StatusCode;
use serde_json::{json, Value};

const PASSWORD: &str = "CorpRootKey!2026";
const USER_PASSWORD: &str = "ApplicantStrongPass!99";
const DAY: i64 = 86_400;
const SETTINGS: &str = "/admin/api/settings";
const HISTORY: &str = "/admin/api/approvals/history";

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "admin login must succeed");
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// The server clock moves by months in these tests, so the console signs in again after jumps.
async fn sysadmin(server: &TestServer) -> TestClient {
    console_login(server, "sysadmin", PASSWORD).await
}

async fn installation() -> (TestServer, TestClient) {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    let admin = sysadmin(&server).await;
    (server, admin)
}

async fn signup_form(server: &TestServer) -> SignupFormResponse {
    server.client().get("/v1/adehone/signup-form").await.json()
}

async fn signup(server: &TestServer, login_id: &str) -> StatusCode {
    let form = signup_form(server).await;
    server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: login_id.into(),
                password: USER_PASSWORD.into(),
                name: "Applicant Name".into(),
                department_id: form.departments[0].id.clone(),
                purpose: "Private purpose of this application".into(),
                extra: None,
                terms_version: form.terms_version,
            },
        )
        .await
        .status
}

async fn resubmit(server: &TestServer, login_id: &str) {
    let form = signup_form(server).await;
    let resp = server
        .client()
        .post_json(
            "/v1/adehone/signups/resubmit",
            &json!({
                "loginId": login_id,
                "currentPassword": USER_PASSWORD,
                "name": "Applicant Name",
                "departmentId": form.departments[0].id,
                "purpose": "Private purpose of this application, revised",
                "termsVersion": form.terms_version,
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
}

async fn find_user(admin: &TestClient, login_id: &str) -> Option<AdminUserListItemDto> {
    let list: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    list.items.into_iter().find(|u| u.login_id == login_id)
}

async fn decide(admin: &TestClient, login_id: &str, verb: &str) {
    let user = find_user(admin, login_id).await.expect("user exists");
    let resp = admin
        .post_json(
            &format!("/admin/api/users/{}/{verb}", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: Some("Reason naming Applicant Name".into()),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "{verb} {login_id}");
}

async fn applicant(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
    verbs: &[&str],
) -> String {
    assert_eq!(signup(server, login_id).await, StatusCode::ACCEPTED);
    for verb in verbs {
        decide(admin, login_id, verb).await;
    }
    find_user(admin, login_id).await.expect("user exists").id
}

async fn reauth(admin: &TestClient) {
    let resp = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::NO_CONTENT);
}

async fn settings(admin: &TestClient) -> AdminSettingsDto {
    let resp = admin.get(SETTINGS).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

fn update_body(current: &AdminSettingsDto, enabled: bool, days: u32) -> Value {
    json!({
        "version": current.version,
        "leaseTtlHours": current.lease_ttl_hours,
        "signupEnabled": current.signup_enabled,
        "maxPendingSignups": current.max_pending_signups,
        "termsVersion": current.terms_version,
        "termsText": current.terms_text,
        "autoDeleteEnabled": enabled,
        "retentionDays": days,
    })
}

async fn set_retention(admin: &TestClient, enabled: bool, days: u32) {
    let current = settings(admin).await;
    let resp = admin
        .put_json(SETTINGS, &update_body(&current, enabled, days))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
}

async fn rows(server: &TestServer, sql: &str, id: &str) -> i64 {
    let (count,): (i64,) = sqlx::query_as(sql)
        .bind(id)
        .fetch_one(&server.db)
        .await
        .unwrap();
    count
}

/// Account row, status history, and consent rows left for a user.
async fn footprint(server: &TestServer, id: &str) -> (i64, i64, i64) {
    (
        rows(server, "SELECT COUNT(*) FROM users WHERE id = ?", id).await,
        rows(
            server,
            "SELECT COUNT(*) FROM user_status_history WHERE user_id = ?",
            id,
        )
        .await,
        rows(
            server,
            "SELECT COUNT(*) FROM user_consents WHERE user_id = ?",
            id,
        )
        .await,
    )
}

fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

/// TEST-RET-001: retention defaults to on and 90 days, survives an upgrade of stored settings,
/// and is validated and limited to system administrators.
#[tokio::test]
async fn test_ret_001_retention_settings_defaults_upgrade_and_validation() {
    let (server, admin) = installation().await;
    let fresh = settings(&admin).await;
    assert!(fresh.auto_delete_enabled);
    assert_eq!(fresh.retention_days, 90);

    // Settings saved before the retention fields existed.
    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at)
           VALUES ('server_settings', ?, 7, '2026-12-01T00:00:00Z')"#,
    )
    .bind(
        json!({
            "version": 7, "leaseTtlHours": 5, "signupEnabled": false,
            "maxPendingSignups": 42, "termsVersion": "v-old", "termsText": "Old terms"
        })
        .to_string(),
    )
    .execute(&server.db)
    .await
    .unwrap();
    let upgraded = settings(&admin).await;
    assert_eq!(
        (
            upgraded.version,
            upgraded.lease_ttl_hours,
            upgraded.signup_enabled,
            upgraded.max_pending_signups,
            upgraded.terms_version.as_str(),
        ),
        (7, 5, false, 42, "v-old")
    );
    assert!(upgraded.auto_delete_enabled);
    assert_eq!(upgraded.retention_days, 90);

    for days in [0, 3651] {
        assert_error(
            &admin
                .put_json(SETTINGS, &update_body(&upgraded, true, days))
                .await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    // Omitting the fields must not silently turn deletion back on.
    let mut partial = update_body(&upgraded, false, 30);
    partial.as_object_mut().unwrap().remove("autoDeleteEnabled");
    assert!(admin
        .put_json(SETTINGS, &partial)
        .await
        .status
        .is_client_error());
    assert_eq!(settings(&admin).await.version, 7);

    set_retention(&admin, false, 3650).await;
    let saved = settings(&admin).await;
    assert!(!saved.auto_delete_enabled);
    assert_eq!(saved.retention_days, 3650);
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'settings.update' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["autoDeleteEnabled"], false);
    assert_eq!(metadata["retentionDays"], 3650);

    let current = settings(&admin).await;
    let mut reopen = update_body(&current, true, 90);
    reopen["signupEnabled"] = json!(true);
    assert_eq!(
        admin.put_json(SETTINGS, &reopen).await.status,
        StatusCode::OK
    );
    applicant(&server, &admin, "user.admin", &["approve"]).await;
    reauth(&admin).await;
    let user = find_user(&admin, "user.admin").await.unwrap();
    assert!(admin
        .put_json(
            &format!("/admin/api/users/{}/roles", user.id),
            &json!({ "version": user.version, "roles": ["USER_ADMIN"] }),
        )
        .await
        .status
        .is_success());
    let user_admin = console_login(&server, "user.admin", USER_PASSWORD).await;
    assert_error(
        &user_admin
            .put_json(SETTINGS, &update_body(&saved, true, 1))
            .await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
}

/// TEST-RET-002: automatic cleanup removes only rejected and unprocessed signups whose period has
/// passed, keeps audit logs, and does nothing while disabled.
#[tokio::test]
async fn test_ret_002_automatic_cleanup_scope_age_and_audit() {
    let (server, admin) = installation().await;
    let rejected = applicant(&server, &admin, "old.rejected", &["reject"]).await;
    let unprocessed = applicant(&server, &admin, "old.pending", &[]).await;
    let resubmitted = applicant(&server, &admin, "back.again", &["reject"]).await;
    let approved = applicant(&server, &admin, "old.approved", &["approve"]).await;
    let revoked = applicant(&server, &admin, "old.revoked", &["approve", "revoke"]).await;

    server.clock.advance(60 * DAY);
    let admin = sysadmin(&server).await;
    resubmit(&server, "back.again").await;
    let recent = applicant(&server, &admin, "new.rejected", &["reject"]).await;

    // One second short of 90 days.
    server.clock.advance(30 * DAY - 1);
    assert_eq!(server.run_retention().await.signups_deleted, 0);

    server.clock.advance(1);
    let admin = sysadmin(&server).await;
    set_retention(&admin, false, 90).await;
    assert_eq!(server.run_retention().await.signups_deleted, 0);
    assert_eq!(footprint(&server, &rejected).await, (1, 2, 1));

    set_retention(&admin, true, 90).await;
    let audit_before = rows(&server, "SELECT COUNT(*) FROM audit_logs WHERE id != ?", "").await;
    assert_eq!(server.run_retention().await.signups_deleted, 2);
    assert_eq!(footprint(&server, &rejected).await, (0, 0, 0));
    assert_eq!(footprint(&server, &unprocessed).await, (0, 0, 0));
    for (id, label) in [
        (&resubmitted, "resubmitted"),
        (&approved, "approved"),
        (&revoked, "revoked"),
        (&recent, "recently rejected"),
    ] {
        assert_eq!(footprint(&server, id).await.0, 1, "{label} must stay");
    }

    // Existing audit entries stay; one system entry per deletion, without applicant details.
    assert_eq!(
        rows(&server, "SELECT COUNT(*) FROM audit_logs WHERE id != ?", "").await,
        audit_before + 2
    );
    let entries: Vec<(Option<String>, String)> = sqlx::query_as(
        "SELECT actor_id, metadata_json FROM audit_logs WHERE action = 'approval_history.auto_delete'",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(entries.len(), 2);
    for (actor, metadata) in &entries {
        assert!(actor.is_none(), "the system is the actor");
        for secret in [
            "Applicant Name",
            "old.rejected",
            "old.pending",
            "Private purpose",
        ] {
            assert!(!metadata.contains(secret), "{metadata}");
        }
    }

    // The login ID is free again, and a second pass finds nothing.
    assert_eq!(signup(&server, "old.rejected").await, StatusCode::ACCEPTED);
    assert_eq!(server.run_retention().await.signups_deleted, 0);

    // A shorter period applies on the next pass; the resubmission counts from its own date.
    set_retention(&admin, true, 30).await;
    assert_eq!(server.run_retention().await.signups_deleted, 2);
    assert_eq!(footprint(&server, &resubmitted).await, (0, 0, 0));
    assert_eq!(footprint(&server, &recent).await, (0, 0, 0));
    assert_eq!(footprint(&server, &approved).await.0, 1);
}

/// TEST-RET-003: manual history deletion is a reasoned, re-authenticated system administrator
/// action that never removes approved accounts and is atomic with its audit entry.
#[tokio::test]
async fn test_ret_003_manual_history_deletion_guards_and_effects() {
    let (server, admin) = installation().await;
    let rejected = applicant(&server, &admin, "spam.user", &["reject"]).await;
    let approved = applicant(&server, &admin, "real.user", &["approve"]).await;
    let pending = applicant(&server, &admin, "waiting.user", &["reject"]).await;
    resubmit(&server, "waiting.user").await;
    let url = |id: &str| format!("{HISTORY}/user/{id}");
    let version = |admin: TestClient, id: String| async move {
        let detail: ApprovalHistoryDetailResponse =
            admin.get(&format!("{HISTORY}/user/{id}")).await.json();
        detail.version
    };
    let body = |version: i64| json!({ "version": version, "reason": "Cleanup request" });
    let rejected_version = version(admin.clone(), rejected.clone()).await;

    // Signing in counts as a recent confirmation, which lapses after five minutes.
    server.clock.advance(5 * 60 + 1);
    assert_error(
        &admin
            .delete_json(&url(&rejected), &body(rejected_version))
            .await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&admin).await;

    for (login, role) in [("user.admin", "USER_ADMIN"), ("audit.reader", "AUDITOR")] {
        applicant(&server, &admin, login, &["approve"]).await;
        let user = find_user(&admin, login).await.unwrap();
        assert!(admin
            .put_json(
                &format!("/admin/api/users/{}/roles", user.id),
                &json!({ "version": user.version, "roles": [role] }),
            )
            .await
            .status
            .is_success());
        let other = console_login(&server, login, USER_PASSWORD).await;
        let resp = other
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: USER_PASSWORD.into(),
                },
            )
            .await;
        assert_eq!(resp.status, StatusCode::NO_CONTENT);
        assert_error(
            &other
                .delete_json(&url(&rejected), &body(rejected_version))
                .await,
            StatusCode::FORBIDDEN,
            "forbidden",
        );
    }
    assert_eq!(
        server
            .client()
            .delete_json(&url(&rejected), &body(rejected_version))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    assert_error(
        &admin
            .delete_json(
                &url(&rejected),
                &json!({ "version": rejected_version, "reason": "   " }),
            )
            .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_error(
        &admin
            .delete_json(&url(&rejected), &body(rejected_version + 1))
            .await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    let pending_version = version(admin.clone(), pending.clone()).await;
    assert_error(
        &admin
            .delete_json(&url(&pending), &body(pending_version))
            .await,
        StatusCode::CONFLICT,
        "pending_review_exists",
    );
    let (own_id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE login_id = 'sysadmin'")
        .fetch_one(&server.db)
        .await
        .unwrap();
    assert_error(
        &admin.delete_json(&url(&own_id), &body(1)).await,
        StatusCode::FORBIDDEN,
        "self_action_forbidden",
    );
    for missing in [url("usr_missing"), format!("{HISTORY}/skill/{rejected}")] {
        assert_error(
            &admin.delete_json(&missing, &body(1)).await,
            StatusCode::NOT_FOUND,
            "not_found",
        );
    }

    // If the audit entry cannot be written, nothing is deleted.
    sqlx::query(
        "CREATE TRIGGER block_audit BEFORE INSERT ON audit_logs BEGIN SELECT RAISE(ABORT, 'no'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    assert_eq!(
        admin
            .delete_json(&url(&rejected), &body(rejected_version))
            .await
            .status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(footprint(&server, &rejected).await, (1, 2, 1));
    sqlx::query("DROP TRIGGER block_audit")
        .execute(&server.db)
        .await
        .unwrap();

    // Rejected signup: application data goes with the history.
    assert_eq!(
        admin
            .delete_json(&url(&rejected), &body(rejected_version))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(footprint(&server, &rejected).await, (0, 0, 0));
    assert_eq!(signup(&server, "spam.user").await, StatusCode::ACCEPTED);

    // Approved account: only the history goes, and the user keeps working.
    let approved_version = version(admin.clone(), approved.clone()).await;
    assert_eq!(
        admin
            .delete_json(&url(&approved), &body(approved_version))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(footprint(&server, &approved).await, (1, 0, 1));
    let (_, public_key) = generate_device_hpke_keypair();
    let login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "real.user".into(),
                password: USER_PASSWORD.into(),
                device: DeviceRegistrationDto {
                    name: "MacBook".into(),
                    os: "macOS 15".into(),
                    app_version: "1.0.0".into(),
                    public_key: B64.encode(public_key),
                },
            },
        )
        .await;
    assert_eq!(login.status, StatusCode::OK);
    assert_error(
        &admin
            .delete_json(&url(&approved), &body(approved_version))
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let left: ApprovalHistoryListResponse =
        admin.get(&format!("{HISTORY}?q=real.user")).await.json();
    assert!(left.items.is_empty());

    let audits: Vec<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT actor_id, target_id, metadata_json FROM audit_logs WHERE action = 'approval_history.delete' ORDER BY rowid",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(audits.len(), 2);
    assert_eq!(audits[0].0.as_deref(), Some(own_id.as_str()));
    assert_eq!(audits[0].1, rejected);
    let first: Value = serde_json::from_str(&audits[0].2).unwrap();
    assert_eq!(first["scope"], "signup");
    assert_eq!(first["reason"], "Cleanup request");
    let second: Value = serde_json::from_str(&audits[1].2).unwrap();
    assert_eq!(second["scope"], "history");
}
