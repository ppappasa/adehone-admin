//! Stage 6 retention settings, automatic cleanup, and manual history deletion for signups
//! (`docs/user-approval.md` §9, ADR-0008).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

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

async fn signup_form(server: &TestServer) -> SignupSettingsResponse {
    server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json()
}

async fn signup(server: &TestServer, login_id: &str) -> StatusCode {
    let form = signup_form(server).await;
    server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &SignupRequest {
                login_id: login_id.into(),
                password: USER_PASSWORD.into(),
                name: "Applicant Name".into(),
                department: Some("Engineering".into()),
                email: Some("applicant@example.com".into()),
                phone: Some("010-1234-5678".into()),
                purpose: "Private purpose of this application".into(),
                group_id: None,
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
            "/v1/synapse-lab/signups/resubmit",
            &json!({
                "loginId": login_id,
                "currentPassword": USER_PASSWORD,
                "name": "Applicant Name",
                "department": "Engineering",
                "email": "applicant@example.com",
                "phone": "010-1234-5678",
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

/// An update that keeps every notification period and sets both approval periods to `days`.
fn update_body(current: &AdminSettingsDto, enabled: bool, days: u32) -> Value {
    json!({
        "version": current.version,
        "signupEnabled": current.signup_enabled,
        "maxPendingSignups": current.max_pending_signups,
        "autoDeleteEnabled": enabled,
        "userApprovalRetentionDays": days,
        "skillApprovalRetentionDays": days,
        "readNotificationRetentionDays": current.read_notification_retention_days,
        "unreadNotificationRetentionDays": current.unread_notification_retention_days,
    })
}

/// Replaces the stored settings the way an earlier release left them.
async fn store_settings(server: &TestServer, version: i64, value: Value) {
    sqlx::query(
        r#"INSERT INTO policies (key, value_json, version, updated_at)
           VALUES ('server_settings', ?1, ?2, '2026-12-01T00:00:00Z')
           ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json,
                                          version = excluded.version"#,
    )
    .bind(value.to_string())
    .bind(version)
    .execute(&server.db)
    .await
    .unwrap();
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
/// Rows of an account: (users, status history, consents, signup submissions).
async fn footprint(server: &TestServer, id: &str) -> (i64, i64, i64, i64) {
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
        rows(
            server,
            "SELECT COUNT(*) FROM signup_applications WHERE user_id = ?",
            id,
        )
        .await,
    )
}

fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

/// TEST-RET-001: retention defaults to on and 90 days for both approval kinds and 30/90 days for
/// notifications, survives an upgrade of stored settings (a single legacy period feeds both
/// approval periods), and is validated per field and limited to system administrators.
#[tokio::test]
async fn test_ret_001_retention_settings_defaults_upgrade_and_validation() {
    let (server, admin) = installation().await;
    let fresh = settings(&admin).await;
    assert!(fresh.auto_delete_enabled);
    assert_eq!(fresh.user_approval_retention_days, 90);
    assert_eq!(fresh.skill_approval_retention_days, 90);
    assert_eq!(fresh.read_notification_retention_days, 30);
    assert_eq!(fresh.unread_notification_retention_days, 90);

    // Settings saved before the retention fields existed.
    store_settings(
        &server,
        7,
        json!({
            "version": 7, "signupEnabled": false,
            "maxPendingSignups": 42, "termsVersion": "v-old", "termsText": "Old terms"
        }),
    )
    .await;
    let upgraded = settings(&admin).await;
    assert_eq!(
        (
            upgraded.version,
            upgraded.signup_enabled,
            upgraded.max_pending_signups,
        ),
        (7, false, 42)
    );
    assert!(upgraded.auto_delete_enabled);
    assert_eq!(upgraded.user_approval_retention_days, 90);
    assert_eq!(upgraded.skill_approval_retention_days, 90);
    assert_eq!(upgraded.read_notification_retention_days, 30);
    assert_eq!(upgraded.unread_notification_retention_days, 90);

    // Settings from the release with a single period: it feeds both approval periods unchanged,
    // and the notification periods keep the values that used to be fixed.
    store_settings(
        &server,
        8,
        json!({
            "version": 8, "signupEnabled": true, "maxPendingSignups": 42,
            "autoDeleteEnabled": false, "retentionDays": 180
        }),
    )
    .await;
    let single = settings(&admin).await;
    assert!(!single.auto_delete_enabled);
    assert_eq!(single.user_approval_retention_days, 180);
    assert_eq!(single.skill_approval_retention_days, 180);
    assert_eq!(single.read_notification_retention_days, 30);
    assert_eq!(single.unread_notification_retention_days, 90);

    // A legacy period above the new limit is held to it, so the next update is not refused.
    store_settings(
        &server,
        9,
        json!({
            "version": 9, "signupEnabled": true, "maxPendingSignups": 42,
            "autoDeleteEnabled": true, "retentionDays": 3650
        }),
    )
    .await;
    let capped = settings(&admin).await;
    assert_eq!(capped.user_approval_retention_days, 365);
    assert_eq!(capped.skill_approval_retention_days, 365);
    store_settings(
        &server,
        7,
        json!({
            "version": 7, "signupEnabled": false, "maxPendingSignups": 42,
        }),
    )
    .await;

    // Every period is checked on its own, at both ends.
    for field in [
        "userApprovalRetentionDays",
        "skillApprovalRetentionDays",
        "readNotificationRetentionDays",
        "unreadNotificationRetentionDays",
    ] {
        for days in [0, 366, 3650] {
            let mut body = update_body(&upgraded, true, 90);
            body[field] = json!(days);
            assert_error(
                &admin.put_json(SETTINGS, &body).await,
                StatusCode::BAD_REQUEST,
                "validation_error",
            );
        }
        // A field that is missing is refused, not defaulted.
        let mut missing = update_body(&upgraded, true, 90);
        missing.as_object_mut().unwrap().remove(field);
        assert!(admin
            .put_json(SETTINGS, &missing)
            .await
            .status
            .is_client_error());
    }
    // The old single field is no longer accepted in place of the two approval periods.
    let mut legacy = update_body(&upgraded, true, 90);
    let object = legacy.as_object_mut().unwrap();
    object.remove("userApprovalRetentionDays");
    object.remove("skillApprovalRetentionDays");
    object.insert("retentionDays".into(), json!(90));
    assert!(admin
        .put_json(SETTINGS, &legacy)
        .await
        .status
        .is_client_error());
    // Omitting the fields must not silently turn deletion back on.
    let mut partial = update_body(&upgraded, false, 30);
    partial.as_object_mut().unwrap().remove("autoDeleteEnabled");
    assert!(admin
        .put_json(SETTINGS, &partial)
        .await
        .status
        .is_client_error());
    assert_eq!(settings(&admin).await.version, 7);

    // The periods are separate values.
    let mut distinct = update_body(&upgraded, false, 365);
    distinct["skillApprovalRetentionDays"] = json!(1);
    distinct["readNotificationRetentionDays"] = json!(7);
    distinct["unreadNotificationRetentionDays"] = json!(365);
    assert_eq!(
        admin.put_json(SETTINGS, &distinct).await.status,
        StatusCode::OK
    );
    let saved = settings(&admin).await;
    assert!(!saved.auto_delete_enabled);
    assert_eq!(saved.user_approval_retention_days, 365);
    assert_eq!(saved.skill_approval_retention_days, 1);
    assert_eq!(saved.read_notification_retention_days, 7);
    assert_eq!(saved.unread_notification_retention_days, 365);
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'settings.update' ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["autoDeleteEnabled"], false);
    assert_eq!(metadata["userApprovalRetentionDays"], 365);
    assert_eq!(metadata["skillApprovalRetentionDays"], 1);
    assert_eq!(metadata["readNotificationRetentionDays"], 7);
    assert_eq!(metadata["unreadNotificationRetentionDays"], 365);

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
    assert_eq!(footprint(&server, &rejected).await, (1, 2, 1, 1));

    set_retention(&admin, true, 90).await;
    let audit_before = rows(&server, "SELECT COUNT(*) FROM audit_logs WHERE id != ?", "").await;
    assert_eq!(server.run_retention().await.signups_deleted, 2);
    assert_eq!(footprint(&server, &rejected).await, (0, 0, 0, 0));
    assert_eq!(footprint(&server, &unprocessed).await, (0, 0, 0, 0));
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
    assert_eq!(footprint(&server, &resubmitted).await, (0, 0, 0, 0));
    assert_eq!(footprint(&server, &recent).await, (0, 0, 0, 0));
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
    assert_eq!(footprint(&server, &rejected).await, (1, 2, 1, 1));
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
    assert_eq!(footprint(&server, &rejected).await, (0, 0, 0, 0));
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
    assert_eq!(footprint(&server, &approved).await, (1, 0, 1, 0));
    let login = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: "real.user".into(),
                password: USER_PASSWORD.into(),
                device_id: None,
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

/// TEST-RET-008 (user side): signups follow the user approval period alone; the skill approval
/// period and the notification periods do not touch them, and the audit entry records the period
/// that applied.
#[tokio::test]
async fn test_ret_008_signups_follow_the_user_approval_period() {
    let (server, admin) = installation().await;
    applicant(&server, &admin, "old.rejected", &["reject"]).await;

    server.clock.advance(40 * DAY);
    let admin = sysadmin(&server).await;
    let current = settings(&admin).await;
    // A short skill period and short notification periods leave a 40 day old signup alone.
    let mut body = update_body(&current, true, 90);
    body["skillApprovalRetentionDays"] = json!(1);
    body["readNotificationRetentionDays"] = json!(1);
    body["unreadNotificationRetentionDays"] = json!(1);
    assert_eq!(admin.put_json(SETTINGS, &body).await.status, StatusCode::OK);
    assert_eq!(server.run_retention().await.signups_deleted, 0);

    // The user period decides.
    let current = settings(&admin).await;
    let mut body = update_body(&current, true, 30);
    body["skillApprovalRetentionDays"] = json!(365);
    body["readNotificationRetentionDays"] = json!(1);
    body["unreadNotificationRetentionDays"] = json!(1);
    assert_eq!(admin.put_json(SETTINGS, &body).await.status, StatusCode::OK);
    assert_eq!(server.run_retention().await.signups_deleted, 1);
    let (metadata,): (String,) = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = 'approval_history.auto_delete'",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    let metadata: Value = serde_json::from_str(&metadata).unwrap();
    assert_eq!(metadata["retentionDays"], 30);
}
