//! Signup settings and the free-text department (ADR-0015, `docs/client-integration-auth.md` §5).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestServer};

const PASSWORD: &str = "CorpRootKey!2026";
const USER_PASSWORD: &str = "ApplicantStrongPass!99";

async fn installation() -> (TestServer, TestClient) {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    let admin = server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token));
    (server, admin)
}

fn signup_body(login_id: &str, terms_version: &str, department: Value) -> Value {
    json!({
        "loginId": login_id,
        "password": USER_PASSWORD,
        "name": "Applicant",
        "department": department,
        "email": "applicant@example.com",
        "phone": "010-1234-5678",
        "purpose": "Internal tooling development work",
        "termsVersion": terms_version,
    })
}

async fn terms_version(server: &TestServer) -> String {
    let settings: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    settings.terms_version
}

async fn detail(admin: &TestClient, login_id: &str) -> AdminUserDetailResponse {
    let list: AdminUserListResponse = admin
        .get(&format!("/admin/api/users?q={login_id}"))
        .await
        .json();
    let id = &list
        .items
        .iter()
        .find(|u| u.login_id == login_id)
        .expect("user listed")
        .id;
    admin.get(&format!("/admin/api/users/{id}")).await.json()
}

/// TEST-AUTH-010: the signup settings carry only the values an administrator changes at run time,
/// and the removed signup form and department list are gone.
#[tokio::test]
async fn test_auth_010_signup_settings_carry_only_runtime_values() {
    let (server, admin) = installation().await;

    let resp = server.client().get("/v1/synapse-lab/signup-settings").await;
    assert_eq!(resp.status, StatusCode::OK);
    let raw: Value = resp.json();
    let mut keys: Vec<&str> = raw
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "groups",
            "links",
            "recoveryChannels",
            "signupEnabled",
            "termsText",
            "termsVersion"
        ]
    );
    assert_eq!(raw["signupEnabled"], true);
    // No public address is configured here, so there are no links to give.
    assert!(raw["links"].is_null());

    let terms: TermsListResponse = admin.get("/admin/api/terms").await.json();
    let in_force = terms
        .items
        .iter()
        .find(|t| t.status == ApiTermsStatus::Published)
        .expect("terms in force");
    assert_eq!(raw["termsVersion"], in_force.version.as_str());
    assert_eq!(raw["termsText"], in_force.text.as_str());

    assert_eq!(
        server
            .client()
            .get("/v1/synapse-lab/signup-form")
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        admin.get("/admin/api/departments").await.status,
        StatusCode::NOT_FOUND
    );
}

/// TEST-AUTH-032: the links are the installation's public address plus each page path and hold
/// nothing else; an address that could carry more is refused (ADR-0042, ADR-0044).
#[tokio::test]
async fn test_auth_032_links_are_the_public_origin_plus_the_page_paths() {
    let (server, admin) = installation().await;

    server
        .set_public_url("https://admin.corp.example/")
        .expect("a bare origin is accepted");
    let raw: Value = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    assert_eq!(
        raw["links"],
        serde_json::json!({
            "signup": "https://admin.corp.example/signup",
            "resubmit": "https://admin.corp.example/signup/resubmit",
            "recoveryPassword": "https://admin.corp.example/recovery/password",
            "recoveryLoginId": "https://admin.corp.example/recovery/login-id",
        })
    );
    // The old single link is gone.
    assert!(raw.get("signupUrl").is_none());

    // The links do not depend on signups being open: a rejected applicant can still resubmit.
    let mut current: Value = admin.get("/admin/api/settings").await.json();
    current["signupEnabled"] = json!(false);
    let paused = admin.put_json("/admin/api/settings", &current).await;
    assert_eq!(paused.status, StatusCode::OK);
    let raw: Value = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    assert_eq!(raw["signupEnabled"], false);
    assert_eq!(
        raw["links"]["resubmit"],
        "https://admin.corp.example/signup/resubmit"
    );
    // The address is set once.
    assert!(server.set_public_url("https://other.example").is_err());

    let second = TestServer::spawn().await;
    for bad in [
        "https://user:pw@admin.corp.example",
        "https://admin.corp.example/console",
        "https://admin.corp.example?token=1",
        "javascript:alert(1)",
    ] {
        assert!(second.set_public_url(bad).is_err(), "{bad}");
    }
    let raw: Value = second
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    assert!(raw["links"].is_null());
}

/// TEST-AUTH-011: the department is optional free text. It is trimmed, a blank value means none,
/// more than 100 characters is refused, a resubmission replaces it, and an administrator can change
/// or clear it.
#[tokio::test]
async fn test_auth_011_department_is_optional_free_text() {
    let (server, admin) = installation().await;
    let terms = terms_version(&server).await;
    let signup = |body: Value| {
        let client = server.client();
        async move { client.post_json("/v1/synapse-lab/signups", &body).await }
    };

    // Written text is trimmed and kept as written.
    let resp = signup(signup_body("dept.text", &terms, json!("  Frontend Team  "))).await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
    assert_eq!(
        detail(&admin, "dept.text").await.department.as_deref(),
        Some("Frontend Team")
    );

    // Missing, null and blank all mean no department.
    let mut missing = signup_body("dept.missing", &terms, Value::Null);
    missing.as_object_mut().unwrap().remove("department");
    for (login_id, body) in [
        ("dept.missing", missing),
        ("dept.null", signup_body("dept.null", &terms, Value::Null)),
        (
            "dept.blank",
            signup_body("dept.blank", &terms, json!("   ")),
        ),
    ] {
        assert_eq!(
            signup(body).await.status,
            StatusCode::ACCEPTED,
            "{login_id}"
        );
        assert_eq!(
            detail(&admin, login_id).await.department,
            None,
            "{login_id}"
        );
    }

    // 100 characters are accepted (counted as characters, not bytes); 101 are refused.
    let hundred = "부".repeat(100);
    assert_eq!(
        signup(signup_body("dept.long", &terms, json!(hundred)))
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let too_long = signup(signup_body("dept.toolong", &terms, json!("부".repeat(101)))).await;
    assert_eq!(too_long.status, StatusCode::BAD_REQUEST);
    let err: ErrorBody = too_long.json();
    assert_eq!(err.code, "validation_error");
    assert_eq!(err.details.unwrap()["field"], "department");

    // A resubmission replaces the department, including clearing it.
    let user = detail(&admin, "dept.text").await;
    let rejected = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: Some("Write the team you work with".into()),
            },
        )
        .await;
    assert_eq!(rejected.status, StatusCode::OK);
    let resubmit = |department: Value| {
        let client = server.client();
        let terms = terms.clone();
        async move {
            client
                .post_json(
                    "/v1/synapse-lab/signups/resubmit",
                    &json!({
                        "loginId": "dept.text",
                        "currentPassword": USER_PASSWORD,
                        "name": "Applicant",
                        "department": department,
                        "email": "applicant@example.com",
                        "phone": "010-1234-5678",
                        "purpose": "Internal tooling development work",
                        "termsVersion": terms,
                    }),
                )
                .await
        }
    };
    assert_eq!(
        resubmit(json!("Backend Team")).await.status,
        StatusCode::ACCEPTED
    );
    let user = detail(&admin, "dept.text").await;
    assert_eq!(user.department.as_deref(), Some("Backend Team"));

    // An administrator changes the text, leaves it alone when the field is absent, and clears it.
    let update = |version: i64, body: Value| {
        let admin = admin.clone();
        let id = user.id.clone();
        async move {
            let mut body = body;
            body["version"] = json!(version);
            admin
                .patch_json(&format!("/admin/api/users/{id}"), &body)
                .await
        }
    };
    let resp = update(user.version, json!({ "department": " QA " })).await;
    assert_eq!(resp.status, StatusCode::OK);
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(after.department.as_deref(), Some("QA"));
    let resp = update(after.version, json!({ "name": "Renamed" })).await;
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(after.department.as_deref(), Some("QA"));
    let resp = update(after.version, json!({ "department": "" })).await;
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(after.department, None);
    let resp = update(after.version, json!({ "department": "부".repeat(101) })).await;
    assert_eq!(resp.status, StatusCode::BAD_REQUEST);
}

/// TEST-AUTH-013: the user detail shows which terms version the applicant agreed to, when, and the
/// text as it read then; a resubmission under newer terms replaces it, an applicant who did not
/// resubmit keeps the old text, and an account that never signed up has none.
#[tokio::test]
async fn test_auth_013_user_detail_carries_latest_terms_agreement() {
    let (server, admin) = installation().await;
    let first_terms = terms_version(&server).await;

    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("terms.user", &first_terms, Value::Null),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
    let user = detail(&admin, "terms.user").await;
    assert_eq!(user.terms_version.as_deref(), Some(first_terms.as_str()));
    let first_agreed_at = user.terms_agreed_at.clone().expect("agreement time");
    assert!(!first_agreed_at.is_empty());
    let first_text = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json::<SignupSettingsResponse>()
        .terms_text;
    assert_eq!(user.terms_text.as_deref(), Some(first_text.as_str()));
    // A second applicant who will not resubmit.
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups",
            &signup_body("terms.stays", &first_terms, Value::Null),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);

    // The bootstrap administrator never signed up, so there is no agreement to show.
    let sysadmin = detail(&admin, "sysadmin").await;
    assert_eq!(sysadmin.terms_version, None);
    assert_eq!(sysadmin.terms_agreed_at, None);
    assert_eq!(sysadmin.terms_text, None);

    // New terms, then a rejection and a resubmission that agrees to them.
    let created = admin
        .post_json(
            "/admin/api/terms",
            &json!({ "version": "2027-01-v2", "text": "New terms\nSecond line" }),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let created: TermsVersionDto = created.json();
    let published = admin
        .post_json(
            &format!("/admin/api/terms/{}/publish", created.id),
            &json!({ "revision": created.revision }),
        )
        .await;
    assert_eq!(published.status, StatusCode::OK);
    let rejected = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: Some("Agree to the new terms".into()),
            },
        )
        .await;
    assert_eq!(rejected.status, StatusCode::OK);
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups/resubmit",
            &json!({
                "loginId": "terms.user",
                "currentPassword": USER_PASSWORD,
                "name": "Applicant",
                "email": "applicant@example.com",
                "phone": "010-1234-5678",
                "purpose": "Internal tooling development work",
                "termsVersion": "2027-01-v2",
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);

    let user = detail(&admin, "terms.user").await;
    assert_eq!(user.terms_version.as_deref(), Some("2027-01-v2"));
    assert_eq!(user.terms_text.as_deref(), Some("New terms\nSecond line"));
    let agreed_at = user.terms_agreed_at.expect("agreement time");
    assert!(agreed_at >= first_agreed_at);

    let stays = detail(&admin, "terms.stays").await;
    assert_eq!(stays.terms_version.as_deref(), Some(first_terms.as_str()));
    assert_eq!(stays.terms_text.as_deref(), Some(first_text.as_str()));
}
