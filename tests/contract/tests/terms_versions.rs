//! Privacy terms by version: lifecycle, publication order, edit and delete rules, concurrent
//! changes, signup, permissions and audit (issue #65, ADR-0029).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const PASSWORD: &str = "CorpRootKey!2026";
const USER_PASSWORD: &str = "ApplicantStrongPass!99";
const TERMS: &str = "/admin/api/terms";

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
    assert_eq!(resp.status, StatusCode::OK);
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn installation() -> (TestServer, TestClient) {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    let admin = console_login(&server, "sysadmin", PASSWORD).await;
    (server, admin)
}

async fn list(admin: &TestClient) -> Vec<TermsVersionDto> {
    let resp = admin.get(TERMS).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json::<TermsListResponse>().items
}

async fn find(admin: &TestClient, version: &str) -> TermsVersionDto {
    list(admin)
        .await
        .into_iter()
        .find(|t| t.version == version)
        .unwrap_or_else(|| panic!("terms {version} listed"))
}

async fn add(admin: &TestClient, version: &str, text: &str) -> TermsVersionDto {
    let resp = admin
        .post_json(TERMS, &json!({ "version": version, "text": text }))
        .await;
    assert_eq!(resp.status, StatusCode::CREATED, "add {version}");
    resp.json()
}

async fn publish(admin: &TestClient, terms: &TermsVersionDto) -> TestResponse {
    admin
        .post_json(
            &format!("{TERMS}/{}/publish", terms.id),
            &json!({ "revision": terms.revision }),
        )
        .await
}

async fn publish_ok(admin: &TestClient, version: &str) -> TermsVersionDto {
    let terms = find(admin, version).await;
    let resp = publish(admin, &terms).await;
    assert_eq!(resp.status, StatusCode::OK, "publish {version}");
    resp.json()
}

async fn delete(admin: &TestClient, terms: &TermsVersionDto, reason: &str) -> TestResponse {
    admin
        .delete_json(
            &format!("{TERMS}/{}", terms.id),
            &json!({ "revision": terms.revision, "reason": reason }),
        )
        .await
}

fn refused(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(
        resp.status,
        status,
        "{}",
        String::from_utf8_lossy(&resp.body)
    );
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

async fn signup_settings(server: &TestServer) -> SignupSettingsResponse {
    server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json()
}

fn signup_body(login_id: &str, terms_version: &str) -> Value {
    json!({
        "loginId": login_id,
        "password": USER_PASSWORD,
        "name": "Applicant",
        "email": "applicant@example.com",
        "phone": "010-1234-5678",
        "purpose": "Internal tooling development work",
        "termsVersion": terms_version,
    })
}

async fn audit_rows(server: &TestServer, action: &str) -> Vec<(Option<String>, String)> {
    sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT target_id, metadata_json FROM audit_logs WHERE action = ? ORDER BY rowid",
    )
    .bind(action)
    .fetch_all(&server.db)
    .await
    .unwrap()
    .into_iter()
    .map(|(target, metadata)| (target, metadata.unwrap_or_default()))
    .collect()
}

/// TEST-TERMS-001: an installation starts with its terms as version 1, in force, and the signup
/// settings carry exactly them; the server settings no longer hold terms.
#[tokio::test]
async fn test_terms_001_installation_starts_with_terms_in_force() {
    let (server, admin) = installation().await;

    let items = list(&admin).await;
    assert_eq!(items.len(), 1);
    let first = &items[0];
    assert_eq!(first.status, ApiTermsStatus::Published);
    assert_eq!(first.seq, Some(1));
    assert!(first.published_at.is_some() && first.retired_at.is_none());

    let settings = signup_settings(&server).await;
    assert_eq!(settings.terms_version, first.version);
    assert_eq!(settings.terms_text, first.text);

    let raw: Value = admin.get("/admin/api/settings").await.json();
    let keys: Vec<&String> = raw.as_object().unwrap().keys().collect();
    assert!(!keys.iter().any(|k| k.starts_with("terms")), "{keys:?}");
}

/// TEST-TERMS-002: terms move one way, `seq` follows publication and not the written order or the
/// name, only one version is in force, and the list is ordered for the console.
#[tokio::test]
async fn test_terms_002_publication_order_and_one_way_status() {
    let (server, admin) = installation().await;
    let first = list(&admin).await.remove(0);

    let v3 = add(&admin, "2027-v3", "Third").await;
    add(&admin, "2027-v4", "Fourth").await;
    add(&admin, "2027-v5", "Fifth").await;
    assert_eq!(v3.status, ApiTermsStatus::Unpublished);
    assert_eq!(v3.seq, None);
    assert_eq!(v3.revision, 1);
    assert_eq!(v3.created_by_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(v3.created_by_name.as_deref(), Some("System Admin"));

    // v5 first, then v3: the numbers follow publication, not the names.
    let v5 = publish_ok(&admin, "2027-v5").await;
    assert_eq!((v5.seq, v5.status), (Some(2), ApiTermsStatus::Published));
    assert_eq!(signup_settings(&server).await.terms_version, "2027-v5");
    let retired_first = find(&admin, &first.version).await;
    assert_eq!(retired_first.status, ApiTermsStatus::Retired);
    assert!(retired_first.retired_at.is_some());

    let v3 = publish_ok(&admin, "2027-v3").await;
    assert_eq!(v3.seq, Some(3));
    assert_eq!(signup_settings(&server).await.terms_version, "2027-v3");
    assert_eq!(
        find(&admin, "2027-v5").await.status,
        ApiTermsStatus::Retired
    );

    // Exactly one version is in force; the list is in force, unpublished (newest first), retired
    // (highest seq first).
    let items = list(&admin).await;
    assert_eq!(
        items
            .iter()
            .filter(|t| t.status == ApiTermsStatus::Published)
            .count(),
        1
    );
    let order: Vec<&str> = items.iter().map(|t| t.version.as_str()).collect();
    assert_eq!(
        order,
        ["2027-v3", "2027-v4", "2027-v5", first.version.as_str()]
    );

    // Retired and published terms cannot be published again or edited.
    let retired = find(&admin, "2027-v5").await;
    refused(
        &publish(&admin, &retired).await,
        StatusCode::CONFLICT,
        "terms_not_publishable",
    );
    refused(
        &publish(&admin, &v3).await,
        StatusCode::CONFLICT,
        "terms_not_publishable",
    );
    for terms in [&retired, &find(&admin, "2027-v3").await] {
        refused(
            &admin
                .patch_json(
                    &format!("{TERMS}/{}", terms.id),
                    &json!({ "version": "renamed", "text": "changed", "revision": terms.revision }),
                )
                .await,
            StatusCode::CONFLICT,
            "terms_not_editable",
        );
    }
    // Nothing changed.
    assert_eq!(find(&admin, "2027-v5").await.text, "Fifth");
}

/// TEST-TERMS-003: unpublished terms are edited and validated; names are unique ignoring case;
/// a stale `revision` refuses an edit, a publish and a delete and changes nothing.
#[tokio::test]
async fn test_terms_003_edit_validation_and_concurrent_changes() {
    let (_server, admin) = installation().await;
    let draft = add(&admin, "  2027-v2  ", "  Draft text\nsecond line  ").await;
    assert_eq!(draft.version, "2027-v2");
    assert_eq!(draft.text, "Draft text\nsecond line");

    // Editing keeps the author and grows the revision.
    let edited = admin
        .patch_json(
            &format!("{TERMS}/{}", draft.id),
            &json!({ "version": "2027-v2b", "text": "Better text", "revision": draft.revision }),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK);
    let edited: TermsVersionDto = edited.json();
    assert_eq!(
        (edited.version.as_str(), edited.text.as_str()),
        ("2027-v2b", "Better text")
    );
    assert_eq!(edited.revision, draft.revision + 1);
    assert_eq!(edited.created_by_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(edited.status, ApiTermsStatus::Unpublished);

    // A second administrator's view is stale after the edit.
    let stale = |version: &str, text: &str| json!({ "version": version, "text": text, "revision": draft.revision });
    refused(
        &admin
            .patch_json(&format!("{TERMS}/{}", draft.id), &stale("x", "y"))
            .await,
        StatusCode::CONFLICT,
        "terms_changed",
    );
    refused(
        &publish(&admin, &draft).await,
        StatusCode::CONFLICT,
        "terms_changed",
    );
    refused(
        &delete(&admin, &draft, "stale").await,
        StatusCode::CONFLICT,
        "terms_changed",
    );
    let after = find(&admin, "2027-v2b").await;
    assert_eq!(after.status, ApiTermsStatus::Unpublished);
    assert_eq!(after.text, "Better text");

    // Names are unique ignoring case, for a new version and for a renamed one.
    let existing = list(&admin).await[0].version.clone();
    refused(
        &admin
            .post_json(
                TERMS,
                &json!({ "version": existing.to_uppercase(), "text": "t" }),
            )
            .await,
        StatusCode::CONFLICT,
        "terms_version_exists",
    );
    refused(
        &admin
            .patch_json(
                &format!("{TERMS}/{}", after.id),
                &json!({ "version": existing, "text": "t", "revision": after.revision }),
            )
            .await,
        StatusCode::CONFLICT,
        "terms_version_exists",
    );
    // Keeping its own name is not a clash.
    assert_eq!(
        admin
            .patch_json(
                &format!("{TERMS}/{}", after.id),
                &json!({ "version": "2027-V2B", "text": "t", "revision": after.revision }),
            )
            .await
            .status,
        StatusCode::OK
    );

    // Validation: blank, too long, line breaks in the name, control characters in the text.
    let long_name = "v".repeat(41);
    let long_text = "t".repeat(10_001);
    for body in [
        json!({ "version": "  ", "text": "t" }),
        json!({ "version": long_name, "text": "t" }),
        json!({ "version": "two\nlines", "text": "t" }),
        json!({ "version": "ok-name", "text": "   " }),
        json!({ "version": "ok-name", "text": long_text }),
        json!({ "version": "ok-name", "text": "bell\u{7}" }),
    ] {
        refused(
            &admin.post_json(TERMS, &body).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    let limit = add(&admin, &"v".repeat(40), &"t".repeat(10_000)).await;
    assert_eq!(limit.version.chars().count(), 40);

    // Unknown terms.
    refused(
        &admin
            .patch_json(
                &format!("{TERMS}/terms_unknown"),
                &json!({ "version": "a", "text": "b", "revision": 1 }),
            )
            .await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
}

/// TEST-TERMS-004: the terms in force cannot be deleted; unpublished and retired terms can, with a
/// reason; agreements keep their text; numbers are never given twice.
#[tokio::test]
async fn test_terms_004_deletion_rules_and_stable_numbers() {
    let (server, admin) = installation().await;
    let first = list(&admin).await.remove(0);
    let first_text = first.text.clone();

    // Someone agrees to the first terms.
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("agreed.user", &first.version),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);

    add(&admin, "next", "Next terms").await;
    publish_ok(&admin, "next").await;

    // The terms in force are protected, whatever the reason or revision.
    let in_force = find(&admin, "next").await;
    refused(
        &delete(&admin, &in_force, "no").await,
        StatusCode::CONFLICT,
        "terms_published",
    );
    assert_eq!(in_force.seq, Some(2));

    // A reason is required.
    let retired = find(&admin, &first.version).await;
    for reason in ["", "   "] {
        refused(
            &delete(&admin, &retired, reason).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    refused(
        &delete(&admin, &retired, &"r".repeat(501)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(list(&admin).await.len(), 2);

    // Retired terms are deleted; the agreement keeps its version and text.
    assert_eq!(
        delete(&admin, &retired, "Old terms").await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(list(&admin).await.len(), 1);
    let (version, text): (String, String) = sqlx::query_as(
        "SELECT terms_version, terms_text FROM user_consents ORDER BY rowid LIMIT 1",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!((version, text), (first.version.clone(), first_text));

    // Unpublished terms are deleted, and deleting twice is 404.
    let spare = add(&admin, "spare", "Spare").await;
    assert_eq!(
        delete(&admin, &spare, "Not needed").await.status,
        StatusCode::NO_CONTENT
    );
    refused(
        &delete(&admin, &spare, "Again").await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    // The next publication gets the next number; the deleted one is not given again.
    add(&admin, "after", "After").await;
    let after = publish_ok(&admin, "after").await;
    assert_eq!(after.seq, Some(3));

    // The first terms' name can be written again, as new terms with a new number later.
    let again = add(&admin, &first.version, "Written again").await;
    assert_eq!(again.seq, None);
    assert_eq!(publish_ok(&admin, &first.version).await.seq, Some(4));
}

/// TEST-TERMS-005: signups show and check the terms in force; publishing makes the previous
/// version a mismatch, an agreement keeps the text it agreed to, and nobody is asked again.
#[tokio::test]
async fn test_terms_005_signup_follows_the_terms_in_force() {
    let (server, admin) = installation().await;
    let first = list(&admin).await.remove(0);

    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("early.user", &first.version),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);

    // Written but unpublished terms change nothing for signups.
    add(&admin, "2027-v2", "New terms").await;
    assert_eq!(signup_settings(&server).await.terms_version, first.version);

    publish_ok(&admin, "2027-v2").await;
    let settings = signup_settings(&server).await;
    assert_eq!(
        (
            settings.terms_version.as_str(),
            settings.terms_text.as_str()
        ),
        ("2027-v2", "New terms")
    );

    // The previous version no longer matches; the current one does.
    let stale = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("late.user", &first.version),
        )
        .await;
    refused(&stale, StatusCode::BAD_REQUEST, "terms_version_mismatch");
    let fresh = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("late.user", "2027-v2"),
        )
        .await;
    assert_eq!(fresh.status, StatusCode::ACCEPTED);

    // Each agreement keeps its own text.
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT u.login_id, c.terms_version, c.terms_text FROM user_consents c \
         JOIN users u ON u.id = c.user_id ORDER BY u.login_id",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].0.as_str(), rows[0].1.as_str(), rows[0].2.as_str()),
        ("early.user", first.version.as_str(), first.text.as_str())
    );
    assert_eq!(
        (rows[1].0.as_str(), rows[1].1.as_str(), rows[1].2.as_str()),
        ("late.user", "2027-v2", "New terms")
    );
}

/// A console account holding `role`, made through signup, approval and a role grant.
async fn console_account(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
    role: ApiAdminRole,
) -> TestClient {
    let terms = signup_settings(server).await.terms_version;
    let resp = server
        .client()
        .post_json("/v1/synapse-lab/signups", &signup_body(login_id, &terms))
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
    let found: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    let user = found
        .items
        .iter()
        .find(|u| u.login_id == login_id)
        .expect("signed up");
    let approved = admin
        .post_json(
            &format!("/admin/api/users/{}/approve", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(approved.status, StatusCode::OK);
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    let detail: AdminUserDetailResponse = admin
        .get(&format!("/admin/api/users/{}", user.id))
        .await
        .json();
    let granted = admin
        .put_json(
            &format!("/admin/api/users/{}/roles", user.id),
            &json!({ "version": detail.version, "roles": [role] }),
        )
        .await;
    assert!(granted.status.is_success(), "grant {login_id}");
    console_login(server, login_id, USER_PASSWORD).await
}

/// TEST-TERMS-006: only the system administrator manages terms, and every change is audited in the
/// same transaction without the text.
#[tokio::test]
async fn test_terms_006_permissions_and_atomic_audit() {
    let (server, admin) = installation().await;
    let probe = add(&admin, "probe", "Probe text").await;

    // Another console account, whatever its role, is refused.
    for (login_id, role) in [
        ("user.admin", ApiAdminRole::UserAdmin),
        ("skill.admin", ApiAdminRole::SkillAdmin),
        ("the.auditor", ApiAdminRole::Auditor),
    ] {
        let other = console_account(&server, &admin, login_id, role).await;
        assert_eq!(other.get(TERMS).await.status, StatusCode::FORBIDDEN);
        assert_eq!(
            other
                .post_json(TERMS, &json!({ "version": "x", "text": "y" }))
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            other
                .patch_json(
                    &format!("{TERMS}/{}", probe.id),
                    &json!({ "version": "x", "text": "y", "revision": probe.revision }),
                )
                .await
                .status,
            StatusCode::FORBIDDEN
        );
        assert_eq!(publish(&other, &probe).await.status, StatusCode::FORBIDDEN);
        assert_eq!(
            delete(&other, &probe, "no").await.status,
            StatusCode::FORBIDDEN
        );
    }
    // Nobody signed in at all.
    assert_eq!(
        server.client().get(TERMS).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(list(&admin).await.len(), 2);
    assert_eq!(
        find(&admin, "probe").await.status,
        ApiTermsStatus::Unpublished
    );

    // Each change leaves one audit record, naming versions and never the text.
    let edited: TermsVersionDto = admin
        .patch_json(
            &format!("{TERMS}/{}", probe.id),
            &json!({ "version": "probe2", "text": "Changed secret-looking text", "revision": probe.revision }),
        )
        .await
        .json();
    assert_eq!(publish(&admin, &edited).await.status, StatusCode::OK);
    let spare = add(&admin, "spare", "Spare text").await;
    assert_eq!(
        delete(&admin, &spare, "Not needed").await.status,
        StatusCode::NO_CONTENT
    );
    for (action, count) in [
        ("terms.create", 2),
        ("terms.update", 1),
        ("terms.publish", 1),
        ("terms.delete", 1),
    ] {
        let rows = audit_rows(&server, action).await;
        assert_eq!(rows.len(), count, "{action}");
        for (_, metadata) in &rows {
            assert!(!metadata.contains("\"text\""), "{action}: {metadata}");
            assert!(!metadata.contains("Spare text") && !metadata.contains("secret-looking"));
        }
    }
    let update = &audit_rows(&server, "terms.update").await[0];
    assert_eq!(update.0.as_deref(), Some(probe.id.as_str()));
    assert!(update.1.contains("probe2") && update.1.contains("\"textChanged\":true"));
    let delete_row = &audit_rows(&server, "terms.delete").await[0];
    assert!(delete_row.1.contains("Not needed") && delete_row.1.contains("spare"));
    assert!(audit_rows(&server, "terms.publish").await[0]
        .1
        .contains("\"seq\":2"));

    // A failing audit insert changes nothing.
    sqlx::query(
        "CREATE TRIGGER deny_terms_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action LIKE 'terms.%' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let before = list(&admin).await.len();
    let added = admin
        .post_json(TERMS, &json!({ "version": "denied", "text": "Denied" }))
        .await;
    assert_eq!(added.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(list(&admin).await.len(), before);
    sqlx::query("DROP TRIGGER deny_terms_audit")
        .execute(&server.db)
        .await
        .unwrap();
}

/// TEST-TERMS-007: publishing is atomic: a failing audit leaves the old terms in force.
#[tokio::test]
async fn test_terms_007_failed_publish_leaves_the_terms_in_force() {
    let (server, admin) = installation().await;
    let first = list(&admin).await.remove(0);
    let next = add(&admin, "next", "Next").await;

    sqlx::query(
        "CREATE TRIGGER deny_terms_publish_audit BEFORE INSERT ON audit_logs \
         WHEN NEW.action = 'terms.publish' BEGIN SELECT RAISE(ABORT, 'denied'); END",
    )
    .execute(&server.db)
    .await
    .unwrap();
    assert_eq!(
        publish(&admin, &next).await.status,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    let items = list(&admin).await;
    let in_force: Vec<&str> = items
        .iter()
        .filter(|t| t.status == ApiTermsStatus::Published)
        .map(|t| t.version.as_str())
        .collect();
    assert_eq!(in_force, [first.version.as_str()]);
    assert_eq!(find(&admin, "next").await.seq, None);
    assert_eq!(signup_settings(&server).await.terms_version, first.version);

    sqlx::query("DROP TRIGGER deny_terms_publish_audit")
        .execute(&server.db)
        .await
        .unwrap();
    let fresh = find(&admin, "next").await;
    assert_eq!(publish(&admin, &fresh).await.status, StatusCode::OK);
}
