//! TEST-LIST-001: keyset pagination over `created_at` ordered lists visits every row exactly once,
//! even though server issued IDs are random and unrelated to creation order.

use std::collections::HashSet;

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestServer};
use adehone_crypto::generate_device_hpke_keypair;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use http::StatusCode;
use serde::de::DeserializeOwned;

const PASSWORD: &str = "CorpRootKey!2026";
const SEEDED: usize = 120;

async fn admin_login(server: &TestServer) -> TestClient {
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
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// IDs whose lexical order deliberately differs from insertion order.
fn shuffled_id(prefix: &str, i: usize) -> String {
    format!("{prefix}_{:03}", (i * 53) % SEEDED)
}

/// Several rows share one timestamp so the `id` tie-breaker is exercised too.
fn seeded_timestamp(i: usize) -> String {
    format!("2026-10-{:02}T00:00:00Z", 1 + i / 10)
}

/// Follows `nextCursor` until the end and returns the IDs in the order they were served.
async fn walk<T: DeserializeOwned>(
    client: &TestClient,
    base: &str,
    page: impl Fn(T) -> (Vec<String>, Option<String>),
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let separator = if base.contains('?') { '&' } else { '?' };
        let url = match &cursor {
            Some(c) => format!("{base}{separator}cursor={c}"),
            None => base.to_owned(),
        };
        let resp = client.get(&url).await;
        assert_eq!(resp.status, StatusCode::OK, "page request failed: {url}");
        let (ids, next) = page(resp.json());
        seen.extend(ids);
        match next {
            Some(next) => cursor = Some(next),
            None => return seen,
        }
    }
    panic!("pagination did not terminate: {base}");
}

fn assert_each_exactly_once(served: &[String], expected: &HashSet<String>, label: &str) {
    let unique: HashSet<&String> = served.iter().collect();
    assert_eq!(
        unique.len(),
        served.len(),
        "{label}: a row was served twice"
    );
    let missing = expected.iter().filter(|id| !unique.contains(id)).count();
    assert_eq!(missing, 0, "{label}: {missing} rows were never served");
}

#[tokio::test]
async fn test_list_001_admin_user_list_serves_every_row_once() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    let mut expected = HashSet::new();
    for i in 0..SEEDED {
        let id = shuffled_id("usr_seed", i);
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, created_at) VALUES (?, ?, 'Seed', 'PENDING', ?)",
        )
        .bind(&id)
        .bind(format!("seed.user{i:03}"))
        .bind(seeded_timestamp(i))
        .execute(&server.db)
        .await
        .unwrap();
        expected.insert(id);
    }

    let served = walk(
        &admin,
        "/admin/api/users?status=PENDING",
        |r: AdminUserListResponse| (r.items.into_iter().map(|u| u.id).collect(), r.next_cursor),
    )
    .await;
    assert_each_exactly_once(&served, &expected, "admin users");

    let bad = admin.get("/admin/api/users?cursor=not-a-cursor").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json::<ErrorBody>().code, "validation_error");
}

#[tokio::test]
async fn test_list_001_audit_log_serves_every_row_once() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    let mut expected = HashSet::new();
    for i in 0..SEEDED {
        let id = shuffled_id("aud_seed", i);
        sqlx::query(
            r#"INSERT INTO audit_logs (id, created_at, action, target_type, result)
               VALUES (?, ?, 'seed.event', 'seed', 'SUCCESS')"#,
        )
        .bind(&id)
        .bind(seeded_timestamp(i))
        .execute(&server.db)
        .await
        .unwrap();
        expected.insert(id);
    }

    let served = walk(
        &admin,
        "/admin/api/audit-logs",
        |r: AuditLogListResponse| (r.items.into_iter().map(|a| a.id).collect(), r.next_cursor),
    )
    .await;
    assert_each_exactly_once(&served, &expected, "audit logs");

    let bad = admin.get("/admin/api/audit-logs?cursor=not-a-cursor").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_list_001_app_skill_catalog_serves_every_row_once() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    let form: SignupFormResponse = server.client().get("/v1/adehone/signup-form").await.json();
    let signup = server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                name: "Alice Kim".into(),
                department_id: form.departments[0].id.clone(),
                purpose: "Catalog pagination verification".into(),
                extra: None,
                terms_version: form.terms_version.clone(),
            },
        )
        .await;
    assert_eq!(signup.status, StatusCode::ACCEPTED);
    let users: AdminUserListResponse = admin.get("/admin/api/users?q=alice.kim").await.json();
    let alice = &users.items[0];
    let approved = admin
        .post_json(
            &format!("/admin/api/users/{}/approve", alice.id),
            &AdminStateTransitionRequest {
                version: alice.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(approved.status, StatusCode::OK);
    let (_, public_key) = generate_device_hpke_keypair();
    let login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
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
    let session: AuthLoginResponse = login.json();
    let app = server.client().with_bearer(session.session.access_token);

    let mut expected = HashSet::new();
    for i in 0..SEEDED {
        let id = shuffled_id("pkg_seed", i);
        sqlx::query("INSERT INTO skills (id, owner_id, name, created_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(&alice.id)
            .bind(format!("seed.skill-{i:03}"))
            .bind(seeded_timestamp(i))
            .execute(&server.db)
            .await
            .unwrap();
        // The catalog lists skills with an approved version only.
        sqlx::query(
            r#"INSERT INTO skill_versions
               (id, skill_id, bundle_digest, archive_sha256, blob_sha256, compressed_bytes,
                manifest_json, wrapped_key_json, status, created_at)
               VALUES (?, ?, 'd', 'a', 'b', 1, '{}', '{}', 'ACTIVE', '2026-11-01T00:00:00Z')"#,
        )
        .bind(format!("ver_{id}"))
        .bind(&id)
        .execute(&server.db)
        .await
        .unwrap();
        expected.insert(id);
    }

    let served = walk(&app, "/v1/adehone/skills", |r: SkillListResponse| {
        (r.items.into_iter().map(|s| s.id).collect(), r.next_cursor)
    })
    .await;
    assert_each_exactly_once(&served, &expected, "app skill catalog");
}
