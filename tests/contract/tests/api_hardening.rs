//! Response hardening that keeps personal data out of caches and error text (ADR-0026).

use http::{Method, StatusCode};
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestResponse, TestServer};

const PASSWORD: &str = "CorpRootKey!2026";

fn cache_control(resp: &TestResponse) -> Option<&str> {
    resp.headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
}

/// TEST-API-002: every `/admin/api/*` and `/v1/synapse-lab/*` response, errors included, carries
/// `Cache-Control: no-store`; console assets keep their own caching.
#[tokio::test]
async fn test_api_002_api_responses_are_never_cached() {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    let client = server.client();

    let login = client
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(login.status, StatusCode::OK);
    let cookie = login.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = login.json();
    let admin = server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token));

    let responses = [
        ("admin login", login),
        (
            "user detail",
            admin.get(&format!("/admin/api/users/{}", me.id)).await,
        ),
        (
            "contact reveal",
            admin
                .post_json(&format!("/admin/api/users/{}/contact", me.id), &json!({}))
                .await,
        ),
        ("user list", admin.get("/admin/api/users").await),
        (
            "signup settings",
            client.get("/v1/synapse-lab/signup-settings").await,
        ),
        ("unauthenticated me", client.get("/v1/synapse-lab/me").await),
        (
            "failed app login",
            client
                .post_json(
                    "/v1/synapse-lab/auth/login",
                    &LoginRequest {
                        login_id: "nobody".into(),
                        password: "wrong-password-1".into(),
                        device_id: None,
                    },
                )
                .await,
        ),
        (
            "unknown admin path",
            admin.get("/admin/api/nothing-here").await,
        ),
    ];
    for (what, resp) in &responses {
        assert_eq!(cache_control(resp), Some("no-store"), "{what}");
    }
    let console = client.get("/console/").await;
    assert_ne!(cache_control(&console), Some("no-store"));
}

/// TEST-API-003: a JSON body the server cannot read is answered with the unified
/// `{code, message}` body (`400 malformed_json`, `422 invalid_body`, `415 unsupported_media_type`)
/// that never repeats any part of the request.
#[tokio::test]
async fn test_api_003_body_errors_are_unified_and_never_echo_input() {
    let server = TestServer::spawn().await;
    let client = server.client();
    let secret_phone = "0109876543210";

    let cases = [
        (
            "broken JSON",
            Some(format!("{{\"phone\": \"{secret_phone}\"")),
            &[][..],
            StatusCode::BAD_REQUEST,
            "malformed_json",
        ),
        (
            "wrong type",
            Some(
                json!({
                    "loginId": "x.user", "password": secret_phone, "name": "N",
                    "email": "a@b.co", "phone": 109_876_543_210_u64, "purpose": "p",
                    "termsVersion": "t"
                })
                .to_string(),
            ),
            &[][..],
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_body",
        ),
        (
            "missing field",
            Some(json!({ "loginId": "x.user", "password": secret_phone }).to_string()),
            &[][..],
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_body",
        ),
        (
            "not JSON",
            None,
            &[("content-type", "text/plain")][..],
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_media_type",
        ),
    ];
    for (what, body, headers, status, code) in cases {
        let resp = client
            .request_with_headers(
                Method::POST,
                "/v1/synapse-lab/signups",
                body.as_deref(),
                headers,
            )
            .await;
        assert_eq!(resp.status, status, "{what}");
        let err: ErrorBody = resp.json();
        assert_eq!(err.code, code, "{what}");
        let raw = String::from_utf8_lossy(&resp.body);
        for needle in [secret_phone, "10987654321", "x.user", "a@b.co", "phone"] {
            assert!(!raw.contains(needle), "{what} echoes {needle:?}: {raw}");
        }
    }

    // The same extractor guards the admin API.
    let resp = client
        .request(Method::POST, "/admin/api/auth/login", Some("{"))
        .await;
    assert_eq!(resp.status, StatusCode::BAD_REQUEST);
    assert_eq!(resp.json::<ErrorBody>().code, "malformed_json");
}
