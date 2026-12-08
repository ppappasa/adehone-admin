//! Signup settings and the free-text department (ADR-0015, `docs/client-integration-auth.md` §5).

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestServer};
use http::StatusCode;
use serde_json::{json, Value};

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
        "purpose": "Internal tooling development work",
        "termsVersion": terms_version,
    })
}

async fn terms_version(server: &TestServer) -> String {
    let settings: SignupSettingsResponse = server
        .client()
        .get("/v1/adehone/signup-settings")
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

    let resp = server.client().get("/v1/adehone/signup-settings").await;
    assert_eq!(resp.status, StatusCode::OK);
    let raw: Value = resp.json();
    let mut keys: Vec<&str> = raw
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["signupEnabled", "termsText", "termsVersion"]);
    assert_eq!(raw["signupEnabled"], true);

    let settings: AdminSettingsDto = admin.get("/admin/api/settings").await.json();
    assert_eq!(raw["termsVersion"], settings.terms_version.as_str());
    assert_eq!(raw["termsText"], settings.terms_text.as_str());

    assert_eq!(
        server.client().get("/v1/adehone/signup-form").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        admin.get("/admin/api/departments").await.status,
        StatusCode::NOT_FOUND
    );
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
        async move { client.post_json("/v1/adehone/signups", &body).await }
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
                    "/v1/adehone/signups/resubmit",
                    &json!({
                        "loginId": "dept.text",
                        "currentPassword": USER_PASSWORD,
                        "name": "Applicant",
                        "department": department,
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
