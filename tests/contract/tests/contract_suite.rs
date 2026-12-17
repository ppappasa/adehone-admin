use std::fs;
use std::path::PathBuf;

use http::StatusCode;
use serde_json::Value;
use synapse_lab_api::dto::{HealthResponse, ReadyzResponse};
use synapse_lab_api::error::ErrorBody;
use synapse_lab_api::openapi::render_openapi_json;
use synapse_lab_contract_tests::TestServer;

#[tokio::test]
async fn healthz_and_readyz_return_ok_with_security_headers() {
    let server = TestServer::spawn().await;
    let client = server.client();

    let health = client.get("/healthz").await;
    assert_eq!(health.status, StatusCode::OK);
    let csp = health
        .headers
        .get("content-security-policy")
        .expect("CSP header must be present")
        .to_str()
        .unwrap();
    assert!(csp.contains("script-src 'self'"));
    assert_eq!(
        health
            .headers
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );

    let health_body: HealthResponse = health.json();
    assert_eq!(health_body.status, "ok");

    let ready = client.get("/readyz").await;
    assert_eq!(ready.status, StatusCode::OK);
    let ready_body: ReadyzResponse = ready.json();
    assert_eq!(ready_body.status, "ready");
    assert_eq!(ready_body.db, "ok");
    assert_eq!(ready_body.blob_store, "ok");
    let (registered_kid,): (String,) =
        sqlx::query_as("SELECT kid FROM master_keys WHERE state = 'ACTIVE'")
            .fetch_one(&server.db)
            .await
            .unwrap();
    assert_eq!(ready_body.master_key_kid, registered_kid);
}

#[tokio::test]
async fn unified_error_body_is_enforced_across_not_found_and_staged_routes() {
    let server = TestServer::spawn().await;
    let client = server.client();

    // Unknown route -> 404 with unified {code, message} (no legacy `error` field)
    let missing = client.get("/v1/synapse-lab/non-existent").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let raw_missing: Value = missing.json();
    assert!(raw_missing.get("error").is_none());
    let parsed_missing: ErrorBody = missing.json();
    assert_eq!(parsed_missing.code, "not_found");

    // Unauthenticated /admin/api/auth/me -> 401 with unified {code, message}
    let unauth_admin = client.get("/admin/api/auth/me").await;
    assert_eq!(unauth_admin.status, StatusCode::UNAUTHORIZED);
    let parsed_admin: ErrorBody = unauth_admin.json();
    assert_eq!(parsed_admin.code, "unauthorized");

    // Public signup-settings -> 200 OK
    let signup_settings = client.get("/v1/synapse-lab/signup-settings").await;
    assert_eq!(signup_settings.status, StatusCode::OK);
}

#[test]
fn committed_openapi_contract_matches_utoipa_spec() {
    let contract_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/openapi.json");
    let committed = fs::read_to_string(&contract_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", contract_path.display()));
    let generated = render_openapi_json().expect("render OpenAPI JSON");
    assert_eq!(
        committed, generated,
        "contract/openapi.json is out of sync with utoipa definitions"
    );

    // Sanity check authoritative paths exist and legacy non-target paths do NOT exist
    let spec: Value = serde_json::from_str(&committed).expect("valid OpenAPI JSON");
    let paths = spec["paths"].as_object().expect("paths object");
    assert!(paths.contains_key("/healthz"));
    assert!(paths.contains_key("/readyz"));
    assert!(paths.contains_key("/v1/synapse-lab/auth/login"));
    assert!(paths.contains_key("/v1/synapse-lab/skills/uploads"));
    assert!(paths.contains_key("/admin/api/auth/login"));
    assert!(paths.contains_key("/admin/api/users/bulk-approve"));
    assert!(
        !paths.contains_key("/v1/skill-packages/uploads"),
        "legacy Orca endpoint must not be exposed"
    );
}
