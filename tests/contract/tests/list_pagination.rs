//! TEST-LIST-001: keyset pagination over `created_at` ordered lists visits every row exactly once,
//! even though server issued IDs are random and unrelated to creation order.
//! TEST-LIST-002: each admin list states its total across pages, and the user screen's summary
//! counts every account but deleted ones, independent of the list's filters.
//! TEST-LIST-003: the filters of the user, audit log and share link lists narrow both the rows
//! and the total, and refuse values they do not know.

use std::collections::HashSet;

use adehone_api::dto::*;
use adehone_api::error::ErrorBody;
use adehone_contract_tests::{TestClient, TestServer};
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
    mut page: impl FnMut(T) -> (Vec<String>, Option<String>),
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
        |r: AdminUserListResponse| {
            assert_eq!(r.total, SEEDED as u64, "every page states the total");
            (r.items.into_iter().map(|u| u.id).collect(), r.next_cursor)
        },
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

    let mut totals = HashSet::new();
    let served = walk(
        &admin,
        "/admin/api/audit-logs",
        |r: AuditLogListResponse| {
            totals.insert(r.total);
            (r.items.into_iter().map(|a| a.id).collect(), r.next_cursor)
        },
    )
    .await;
    assert_each_exactly_once(&served, &expected, "audit logs");
    // Signing in added a log of its own; reading the list adds none.
    assert_eq!(totals, HashSet::from([served.len() as u64]));

    let bad = admin.get("/admin/api/audit-logs?cursor=not-a-cursor").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_list_001_app_skill_catalog_serves_every_row_once() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/adehone/signup-settings")
        .await
        .json();
    let signup = server
        .client()
        .post_json(
            "/v1/adehone/signups",
            &SignupRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
                name: "Alice Kim".into(),
                department: Some("Engineering".into()),
                purpose: "Catalog pagination verification".into(),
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
    let login = server
        .client()
        .post_json(
            "/v1/adehone/auth/login",
            &LoginRequest {
                login_id: "alice.kim".into(),
                password: "AliceStrongPass!99".into(),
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

/// TEST-LIST-002: the default user list leaves deleted accounts out and counts what it lists; the
/// summary counts every account but deleted ones, active accounts locked or not, and locks only
/// on active accounts that are locked right now.
#[tokio::test]
async fn test_list_002_user_totals_and_summary() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    // (id, status, locked_until); the bootstrap administrator is one more ACTIVE account.
    let seeds = [
        ("usr_a1", "ACTIVE", None),
        ("usr_a2", "ACTIVE", Some("9999999999")),
        ("usr_a3", "ACTIVE", Some("1")),
        ("usr_r1", "REVOKED", None),
        ("usr_r2", "REVOKED", Some("9999999999")),
        ("usr_p1", "PENDING", None),
        ("usr_j1", "REJECTED", None),
        ("usr_d1", "DELETED", None),
        ("usr_d2", "DELETED", None),
    ];
    for (i, (id, status, locked_until)) in seeds.iter().enumerate() {
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, locked_until, created_at) \
             VALUES (?, ?, 'Seed', ?, ?, ?)",
        )
        .bind(id)
        .bind(format!("seed.{id}"))
        .bind(status)
        .bind(locked_until)
        .bind(format!("2026-11-{:02}T00:00:00Z", i + 1))
        .execute(&server.db)
        .await
        .unwrap();
    }

    let summary: AdminUserSummaryResponse = admin.get("/admin/api/users/summary").await.json();
    assert_eq!(
        (
            summary.total,
            summary.active,
            summary.revoked,
            summary.locked
        ),
        (8, 4, 2, 1)
    );

    let all: AdminUserListResponse = admin.get("/admin/api/users").await.json();
    assert_eq!((all.items.len(), all.total), (8, 8));
    assert!(all.items.iter().all(|u| u.status != ApiUserStatus::Deleted));
    let deleted: AdminUserListResponse = admin.get("/admin/api/users?status=DELETED").await.json();
    assert_eq!(deleted.total, 2);
    let revoked: AdminUserListResponse = admin.get("/admin/api/users?status=REVOKED").await.json();
    assert_eq!(revoked.total, 2);
    let found: AdminUserListResponse = admin.get("/admin/api/users?q=seed.usr_a").await.json();
    assert_eq!(found.total, 3);

    // The summary ignores the list's filters.
    let again: AdminUserSummaryResponse = admin.get("/admin/api/users/summary").await.json();
    assert_eq!(again.total, 8);
    assert_eq!(
        server.client().get("/admin/api/users/summary").await.status,
        StatusCode::UNAUTHORIZED
    );
}

async fn count(client: &TestClient, url: &str) -> u64 {
    let resp = client.get(url).await;
    assert_eq!(resp.status, StatusCode::OK, "{url}");
    let body: serde_json::Value = resp.json();
    let total = body["total"].as_u64().expect("total");
    assert_eq!(
        body["items"].as_array().map(|a| a.len() as u64),
        Some(total.min(50)),
        "{url}: rows and total disagree"
    );
    total
}

async fn assert_refused(client: &TestClient, url: &str) {
    let resp = client.get(url).await;
    assert_eq!(resp.status, StatusCode::BAD_REQUEST, "{url}");
    assert_eq!(resp.json::<ErrorBody>().code, "validation_error", "{url}");
}

/// TEST-LIST-003: the filters of the user, audit log and share link lists.
#[tokio::test]
async fn test_list_003_user_audit_and_share_filters() {
    let server = TestServer::spawn().await;
    let admin = admin_login(&server).await;
    // (id, login, created_at, skill access blocked)
    let people = [
        ("usr_f1", "filter.one", "2026-11-01T09:00:00Z", false),
        ("usr_f2", "filter.two", "2026-11-02T09:00:00Z", true),
        ("usr_f3", "filter.three", "2026-11-03T09:00:00Z", false),
        ("usr_f4", "other.four", "2026-11-03T23:00:00Z", true),
    ];
    for (id, login, at, blocked) in people {
        sqlx::query(
            "INSERT INTO users (id, login_id, name, status, created_at, skill_access_revoked_at) \
             VALUES (?, ?, 'Seed', 'ACTIVE', ?, ?)",
        )
        .bind(id)
        .bind(login)
        .bind(at)
        .bind(blocked.then_some("2026-11-05T00:00:00Z"))
        .execute(&server.db)
        .await
        .unwrap();
    }
    let users = "/admin/api/users";
    assert_eq!(
        count(&admin, &format!("{users}?skillAccess=blocked")).await,
        2
    );
    // The bootstrap administrator is allowed too.
    assert_eq!(
        count(&admin, &format!("{users}?skillAccess=allowed")).await,
        3
    );
    assert_eq!(
        count(
            &admin,
            &format!("{users}?from=2026-11-02T00:00:00Z&to=2026-11-03T23:59:59Z")
        )
        .await,
        3
    );
    assert_eq!(
        count(&admin, &format!("{users}?q=filter&skillAccess=blocked")).await,
        1
    );
    assert_refused(&admin, &format!("{users}?skillAccess=maybe")).await;
    assert_refused(&admin, &format!("{users}?from=2026-11-02")).await;

    // Audit logs: one entry that is not a success, searched by actor login and by target.
    for (id, actor, result, target, at) in [
        (
            "aud_f1",
            "usr_f1",
            "SUCCESS",
            "usr_f2",
            "2026-11-10T00:00:00Z",
        ),
        (
            "aud_f2",
            "usr_f1",
            "REVOKED",
            "fam_x",
            "2026-11-11T00:00:00Z",
        ),
        (
            "aud_f3",
            "usr_f3",
            "SUCCESS",
            "pkg_target",
            "2026-11-12T00:00:00Z",
        ),
    ] {
        sqlx::query(
            "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, target_id, result) \
             VALUES (?, ?, ?, 'seed.event', 'seed', ?, ?)",
        )
        .bind(id)
        .bind(at)
        .bind(actor)
        .bind(target)
        .bind(result)
        .execute(&server.db)
        .await
        .unwrap();
    }
    let audit = "/admin/api/audit-logs";
    assert_eq!(count(&admin, &format!("{audit}?outcome=other")).await, 1);
    let all = count(&admin, audit).await;
    assert_eq!(
        count(&admin, &format!("{audit}?outcome=success")).await,
        all - 1
    );
    assert_eq!(count(&admin, &format!("{audit}?q=FILTER.ONE")).await, 2);
    assert_eq!(count(&admin, &format!("{audit}?q=pkg_targ")).await, 1);
    assert_eq!(
        count(
            &admin,
            &format!("{audit}?from=2026-11-11T00:00:00Z&to=2026-11-12T23:59:59Z")
        )
        .await,
        2
    );
    assert_refused(&admin, &format!("{audit}?outcome=denied")).await;

    // Share links in each state, on two skills made by two people.
    for (id, owner, name) in [
        ("pkg_f1", "usr_f1", "alpha.tool"),
        ("pkg_f2", "usr_f3", "beta.tool"),
    ] {
        sqlx::query("INSERT INTO skills (id, owner_id, name, created_at) VALUES (?, ?, ?, ?)")
            .bind(id)
            .bind(owner)
            .bind(name)
            .bind("2026-11-01T00:00:00Z")
            .execute(&server.db)
            .await
            .unwrap();
    }
    for (id, skill, by, expires, revoked, at) in [
        (
            "shr_f1",
            "pkg_f1",
            "usr_f1",
            None,
            None,
            "2026-11-20T00:00:00Z",
        ),
        (
            "shr_f2",
            "pkg_f1",
            "usr_f1",
            Some("1"),
            None,
            "2026-11-21T00:00:00Z",
        ),
        (
            "shr_f3",
            "pkg_f2",
            "usr_f3",
            None,
            Some("2026-11-23T00:00:00Z"),
            "2026-11-22T00:00:00Z",
        ),
        (
            "shr_f4",
            "pkg_f2",
            "usr_f3",
            Some("9999999999"),
            None,
            "2026-11-23T00:00:00Z",
        ),
    ] {
        sqlx::query(
            "INSERT INTO skill_shares (id, skill_id, created_by, expires_at, revoked_at, created_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(skill)
        .bind(by)
        .bind(expires)
        .bind(revoked)
        .bind(at)
        .execute(&server.db)
        .await
        .unwrap();
    }
    let shares = "/admin/api/skill-shares";
    assert_eq!(count(&admin, shares).await, 4);
    assert_eq!(count(&admin, &format!("{shares}?state=active")).await, 2);
    assert_eq!(count(&admin, &format!("{shares}?state=expired")).await, 1);
    assert_eq!(count(&admin, &format!("{shares}?state=revoked")).await, 1);
    assert_eq!(count(&admin, &format!("{shares}?q=BETA")).await, 2);
    assert_eq!(count(&admin, &format!("{shares}?q=filter.one")).await, 2);
    assert_eq!(
        count(
            &admin,
            &format!("{shares}?state=active&from=2026-11-21T00:00:00Z")
        )
        .await,
        1
    );
    assert_refused(&admin, &format!("{shares}?state=gone")).await;

    // The summaries ignore every filter.
    let counts: AdminSkillShareCountsResponse =
        admin.get("/admin/api/skill-shares/summary").await.json();
    assert_eq!(
        (counts.total, counts.active, counts.expired, counts.revoked),
        (4, 2, 1, 1)
    );
}
