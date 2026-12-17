//! The console account page: the account's own details, its avatar and its activity (issue #62).

use std::collections::HashSet;

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const ACCOUNT_PATH: &str = "/admin/api/auth/account";
const AVATAR_PATH: &str = "/admin/api/auth/avatar";
const ACTIVITY_PATH: &str = "/admin/api/auth/activity";
const PASSWORD: &str = "CorpRootKey!2026";
const EMAIL: &str = "audrey.auditor@corp.example.com";
const PHONE: &str = "+82 10-9876-5432";

/// A system administrator `sysadmin` and an auditor `auditor` whose email and phone the
/// administrator filled in (`bootstrap-admin` leaves them empty).
async fn installation() -> TestServer {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    server
        .bootstrap_admin("auditor", "Auditor", PASSWORD, "Security")
        .await;
    sqlx::query(
        "UPDATE admin_roles SET role = 'AUDITOR' WHERE user_id = (SELECT id FROM users WHERE login_id = 'auditor')",
    )
    .execute(&server.db)
    .await
    .unwrap();
    let sysadmin = console(&server, "sysadmin").await;
    let list: AdminUserListResponse = sysadmin.get("/admin/api/users?q=auditor").await.json();
    let id = list
        .items
        .iter()
        .find(|u| u.login_id == "auditor")
        .expect("auditor listed")
        .id
        .clone();
    let detail: AdminUserDetailResponse =
        sysadmin.get(&format!("/admin/api/users/{id}")).await.json();
    let resp = sysadmin
        .patch_json(
            &format!("/admin/api/users/{id}"),
            &json!({ "version": detail.version, "email": EMAIL, "phone": PHONE }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    server
}

async fn console(server: &TestServer, login_id: &str) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK, "console login must succeed");
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

async fn account(client: &TestClient) -> AdminAccountResponse {
    let resp = client.get(ACCOUNT_PATH).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

async fn choose(client: &TestClient, avatar: &str) -> TestResponse {
    client
        .put_json(
            AVATAR_PATH,
            &AdminAvatarUpdateRequest {
                avatar: avatar.into(),
            },
        )
        .await
}

async fn activity(client: &TestClient, cursor: Option<&str>) -> AdminActivityListResponse {
    let path = match cursor {
        Some(c) => format!("{ACTIVITY_PATH}?cursor={c}"),
        None => ACTIVITY_PATH.to_owned(),
    };
    let resp = client.get(&path).await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

#[track_caller]
fn assert_error(resp: &TestResponse, status: StatusCode, code: &str) {
    assert_eq!(resp.status, status);
    assert_eq!(resp.json::<ErrorBody>().code, code);
}

fn cache_control(resp: &TestResponse) -> Option<&str> {
    resp.headers
        .get("cache-control")
        .and_then(|v| v.to_str().ok())
}

/// TEST-AUTH-024: the account page reads the signed-in account's own details in full. Email and
/// phone come back as typed, an account without them shows none, and nothing but a console session
/// reads them.
#[tokio::test]
async fn test_auth_024_account_page_shows_the_accounts_own_details() {
    let server = installation().await;

    let auditor = console(&server, "auditor").await;
    let own = account(&auditor).await;
    assert_eq!(own.login_id, "auditor");
    assert_eq!(own.name, "Auditor");
    assert_eq!(own.email.as_deref(), Some(EMAIL));
    assert_eq!(own.phone.as_deref(), Some(PHONE));
    assert_eq!(own.avatar, "initial");
    assert!(own.groups.is_empty());
    assert_eq!(
        cache_control(&auditor.get(ACCOUNT_PATH).await),
        Some("no-store")
    );

    // `bootstrap-admin` collects neither.
    let sysadmin = console(&server, "sysadmin").await;
    let bare = account(&sysadmin).await;
    assert_eq!(bare.email, None);
    assert_eq!(bare.phone, None);

    // Each account reads only its own.
    assert_ne!(bare.id, own.id);

    // No console session, and an app token: refused.
    assert_error(
        &server.client().get(ACCOUNT_PATH).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
    assert_eq!(
        server
            .client()
            .with_bearer("not-a-console-session")
            .get(ACCOUNT_PATH)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // Reading one's own details leaves no audit entry; the plaintext is never in the log.
    let (views,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE action LIKE '%contact%' OR metadata_json LIKE ?",
    )
    .bind(format!("%{EMAIL}%"))
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(views, 0);
}

/// TEST-AUTH-025: the account picks its own avatar from the fixed list. Only listed IDs are
/// accepted, the change needs the CSRF token, it is audited in the same transaction and it does
/// not touch `version`.
#[tokio::test]
async fn test_auth_025_account_picks_an_avatar_from_the_fixed_list() {
    let server = installation().await;
    let admin = console(&server, "sysadmin").await;
    let (version,): (i64,) =
        sqlx::query_as("SELECT version FROM users WHERE login_id = 'sysadmin'")
            .fetch_one(&server.db)
            .await
            .unwrap();

    // Not on the list: refused, nothing changes, nothing is audited.
    for bad in [
        "",
        "face-00",
        "face-24",
        "face-99",
        "FACE-01",
        "../face-01",
        "face-01 ",
        "critter-00",
        "critter-24",
        "geo-00",
        "geo-24",
        "pixel-00",
        "pixel-24",
        "face-+1",
        "initial2",
    ] {
        assert_error(
            &choose(&admin, bad).await,
            StatusCode::BAD_REQUEST,
            "validation_error",
        );
    }
    assert_eq!(account(&admin).await.avatar, "initial");
    let (audited,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM audit_logs WHERE action = 'admin.avatar.update'")
            .fetch_one(&server.db)
            .await
            .unwrap();
    assert_eq!(audited, 0);

    // A state change needs the CSRF token and a console session.
    let cookie = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await
        .extract_cookie_pair()
        .unwrap();
    let no_csrf = server.client().with_admin_session(cookie, None);
    assert_error(
        &choose(&no_csrf, "face-01").await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );
    assert_error(
        &choose(&server.client(), "face-01").await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );

    // Every listed avatar across all four categories works; the last one chosen stays.
    let mut listed = vec!["initial".to_owned()];
    for prefix in ["face", "critter", "geo", "pixel"] {
        listed.extend((1..=23).map(|n| format!("{prefix}-{n:02}")));
    }
    assert_eq!(listed.len(), 93);
    for id in &listed {
        server.clock.advance(1);
        let resp = choose(&admin, id).await;
        assert_eq!(resp.status, StatusCode::OK, "{id}");
        assert_eq!(resp.json::<AdminAvatarResponse>().avatar, *id);
        assert_eq!(cache_control(&resp), Some("no-store"));
    }
    server.clock.advance(1);
    assert_eq!(choose(&admin, "pixel-07").await.status, StatusCode::OK);
    assert_eq!(account(&admin).await.avatar, "pixel-07");

    // The sidebar reads it from `/auth/me` and from the sign-in response.
    let me: AdminMeResponse = admin.get("/admin/api/auth/me").await.json();
    assert_eq!(me.avatar, "pixel-07");
    let login: AdminMeResponse = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await
        .json();
    assert_eq!(login.avatar, "pixel-07");
    let other = console(&server, "auditor").await;
    let other_me: AdminMeResponse = other.get("/admin/api/auth/me").await.json();
    assert_eq!(other_me.avatar, "initial");

    // It survives a new sign-in, belongs to this account only, and leaves `version` alone.
    assert_eq!(
        account(&console(&server, "sysadmin").await).await.avatar,
        "pixel-07"
    );
    assert_eq!(
        account(&console(&server, "auditor").await).await.avatar,
        "initial"
    );
    let (after,): (i64,) = sqlx::query_as("SELECT version FROM users WHERE login_id = 'sysadmin'")
        .fetch_one(&server.db)
        .await
        .unwrap();
    assert_eq!(after, version);

    // One audit entry per change, with the old and new ID.
    let (changes, last): (i64, Option<String>) = sqlx::query_as(
        "SELECT COUNT(*), (SELECT metadata_json FROM audit_logs WHERE action = 'admin.avatar.update' \
         ORDER BY created_at DESC, id DESC LIMIT 1) \
         FROM audit_logs WHERE action = 'admin.avatar.update'",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(changes, (listed.len() + 1) as i64);
    let last: Value = serde_json::from_str(&last.unwrap()).unwrap();
    assert_eq!(last["to"], "pixel-07");
}

/// TEST-AUTH-026: the activity list holds only the signed-in account's own audit entries, newest
/// first, ten per page, for every admin role. It never carries audit metadata, and the next page
/// continues exactly where the last one ended.
#[tokio::test]
async fn test_auth_026_activity_lists_only_the_accounts_own_entries_ten_at_a_time() {
    let server = installation().await;
    let admin = console(&server, "sysadmin").await;
    let auditor = console(&server, "auditor").await;

    // The auditor acts once; the administrator acts 24 times, a minute apart.
    server.clock.advance(60);
    assert_eq!(choose(&auditor, "face-02").await.status, StatusCode::OK);
    for n in 0..24 {
        server.clock.advance(60);
        let avatar = format!("face-{:02}", n % 11 + 1);
        assert_eq!(choose(&admin, &avatar).await.status, StatusCode::OK);
    }

    // Page by page: 10, 10, then the rest; no entry twice, none missing, newest first.
    let mut seen: Vec<AdminActivityItemDto> = Vec::new();
    let mut sizes = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = activity(&admin, cursor.as_deref()).await;
        assert!(page.items.len() <= 10);
        sizes.push(page.items.len());
        seen.extend(page.items);
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    let (expected,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE actor_id = (SELECT id FROM users WHERE login_id = 'sysadmin')",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(seen.len() as i64, expected);
    assert!(expected > 24, "the sign-ins are in the list too");
    assert_eq!(&sizes[..2], &[10, 10]);
    let ids: HashSet<_> = seen.iter().map(|i| i.id.clone()).collect();
    assert_eq!(ids.len(), seen.len(), "no entry on two pages");
    assert!(
        seen.windows(2).all(|w| w[0].created_at >= w[1].created_at),
        "newest first"
    );
    assert_eq!(seen[0].action, "admin.avatar.update");
    assert_eq!(seen[0].target_type, "user");
    assert_eq!(seen[0].result, "SUCCESS");
    assert!(seen.iter().any(|i| i.action == "admin.login"));

    // Nothing of another account: the auditor sees its own two (its sign-in, its one avatar change).
    let own = activity(&auditor, None).await;
    assert!(own.next_cursor.is_none());
    assert_eq!(own.items.len(), 2, "its sign-in and its one change");
    assert!(own.items.iter().all(|i| !seen.iter().any(|s| s.id == i.id)));

    // A target that still exists is named in plain text.
    assert_eq!(seen[0].target_label.as_deref(), Some("sysadmin"));

    // The wire form has no metadata, whatever the audit entry holds.
    let raw: Value = admin.get(ACTIVITY_PATH).await.json();
    let first = raw["items"][0].as_object().unwrap();
    let mut keys: Vec<_> = first.keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "action",
            "createdAt",
            "details",
            "id",
            "result",
            "targetId",
            "targetLabel",
            "targetType"
        ]
    );
    assert!(raw["items"].as_array().unwrap().len() == 10);
    assert_eq!(
        cache_control(&admin.get(ACTIVITY_PATH).await),
        Some("no-store")
    );

    // A cursor that is no cursor, no session and an app token.
    assert_error(
        &admin.get(&format!("{ACTIVITY_PATH}?cursor=%21%21")).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_error(
        &server.client().get(ACTIVITY_PATH).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );
}

async fn edit(client: &TestClient, password: &str, changes: Value) -> TestResponse {
    let mut body = json!({ "currentPassword": password });
    body.as_object_mut()
        .unwrap()
        .extend(changes.as_object().unwrap().clone());
    client.patch_json(ACCOUNT_PATH, &body).await
}

async fn row(server: &TestServer, login_id: &str) -> (i64, String, Option<String>, i64) {
    sqlx::query_as(
        "SELECT version, name, contact_sealed, failed_count FROM users WHERE login_id = ?",
    )
    .bind(login_id)
    .fetch_one(&server.db)
    .await
    .unwrap()
}

/// TEST-AUTH-027: the account holder changes their own name, email or phone number with the
/// current password. Nothing changes on a refusal; a change keeps what was left out, seals the
/// contact again, bumps `version` and is audited by field, never by value.
#[tokio::test]
async fn test_auth_027_account_changes_its_own_details_with_the_current_password() {
    let server = installation().await;
    let admin = console(&server, "sysadmin").await;
    let (version, name, sealed, _) = row(&server, "sysadmin").await;
    assert_eq!(sealed, None, "bootstrap-admin collects no contact");

    // A wrong current password: `401 invalid_credentials`, not counted toward the app's login
    // lock. Four wrong answers stay below the console's own limit (TEST-AUTH-029).
    for _ in 0..4 {
        assert_error(
            &edit(&admin, "Wrong-Current-Pass-1", json!({ "name": "Changed" })).await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        );
    }
    assert_error(
        &admin
            .patch_json(ACCOUNT_PATH, &json!({ "name": "No Password" }))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_body",
    );

    // Values that break the signup rules, and no change at all.
    for bad in [
        json!({ "name": "" }),
        json!({ "name": "x".repeat(200) }),
        json!({ "email": "not-an-email" }),
        json!({ "email": "" }),
        json!({ "phone": "call me" }),
        json!({ "phone": "" }),
        json!({ "department": "d".repeat(101) }),
        json!({ "department": "Engineering" }),
        json!({}),
        json!({ "name": name }),
    ] {
        let resp = edit(&admin, PASSWORD, bad.clone()).await;
        assert_eq!(resp.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(resp.json::<ErrorBody>().code, "validation_error", "{bad}");
    }
    let (after, same_name, same_sealed, failed) = row(&server, "sysadmin").await;
    assert_eq!(
        (after, same_name, same_sealed, failed),
        (version, name, None, 0)
    );

    // A state change needs the CSRF token and a console session.
    let cookie = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await
        .extract_cookie_pair()
        .unwrap();
    let no_csrf = server.client().with_admin_session(cookie, None);
    assert_error(
        &edit(&no_csrf, PASSWORD, json!({ "name": "Nope" })).await,
        StatusCode::FORBIDDEN,
        "csrf_invalid",
    );
    assert_error(
        &edit(&server.client(), PASSWORD, json!({ "name": "Nope" })).await,
        StatusCode::UNAUTHORIZED,
        "unauthorized",
    );

    // All three at once, with the surrounding blanks the signup rules trim.
    let resp = edit(
        &admin,
        PASSWORD,
        json!({ "name": "  Sys Admin Renamed ", "email": " sys.admin@corp.example.com ", "phone": "+82 10-5555-1234" }),
    )
    .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(cache_control(&resp), Some("no-store"));
    let changed: AdminAccountResponse = resp.json();
    assert_eq!(changed.name, "Sys Admin Renamed");
    assert_eq!(changed.email.as_deref(), Some("sys.admin@corp.example.com"));
    assert_eq!(changed.phone.as_deref(), Some("+82 10-5555-1234"));
    assert_eq!(changed.login_id, "sysadmin");
    assert_eq!(account(&admin).await.email, changed.email);
    let (v1, stored_name, sealed, failed) = row(&server, "sysadmin").await;
    assert_eq!(
        (v1, stored_name.as_str(), failed),
        (version + 1, "Sys Admin Renamed", 0)
    );
    // The contact is sealed in the row, never plain.
    let sealed = sealed.expect("contact sealed");
    assert!(!sealed.contains("sys.admin") && !sealed.contains("5555"));

    // The department the account started with is shown, can be changed and can be cleared.
    assert_eq!(changed.department.as_deref(), Some("Engineering"));
    let resp = edit(
        &admin,
        PASSWORD,
        json!({ "department": "  Platform Team " }),
    )
    .await;
    assert_eq!(resp.status, StatusCode::OK);
    let moved: AdminAccountResponse = resp.json();
    assert_eq!(moved.department.as_deref(), Some("Platform Team"));
    assert_eq!(moved.email, changed.email, "what was left out stays");
    let resp = edit(&admin, PASSWORD, json!({ "department": "   " })).await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(resp.json::<AdminAccountResponse>().department, None);
    assert_eq!(account(&admin).await.department, None);
    // Clearing an already empty department is no change.
    assert_error(
        &edit(&admin, PASSWORD, json!({ "department": "" })).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    // Only the phone: the email stays, and the name too.
    let resp = edit(&admin, PASSWORD, json!({ "phone": "+82 10-7777-0000" })).await;
    assert_eq!(resp.status, StatusCode::OK);
    let again: AdminAccountResponse = resp.json();
    assert_eq!(again.email.as_deref(), Some("sys.admin@corp.example.com"));
    assert_eq!(again.phone.as_deref(), Some("+82 10-7777-0000"));
    assert_eq!(again.name, "Sys Admin Renamed");

    // Sending the values already held is no change; the password is untouched and still works.
    assert_error(
        &edit(
            &admin,
            PASSWORD,
            json!({ "email": "sys.admin@corp.example.com" }),
        )
        .await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let fresh = console(&server, "sysadmin").await;
    let me: AdminMeResponse = fresh.get("/admin/api/auth/me").await.json();
    assert_eq!(
        me.name, "Sys Admin Renamed",
        "the console shows the new name"
    );

    // Two audit entries, by field; neither carries a value.
    let entries: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT target_id, metadata_json FROM audit_logs WHERE action = 'admin.account.update' ORDER BY created_at, id",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(entries.len(), 4);
    let flags: Vec<Value> = entries
        .iter()
        .map(|(_, m)| serde_json::from_str(m.as_deref().unwrap()).unwrap())
        .collect();
    let flag = |name: bool, email: bool, phone: bool, department: bool| json!({ "nameChanged": name, "emailChanged": email, "phoneChanged": phone, "departmentChanged": department });
    assert!(flags.contains(&flag(true, true, true, false)));
    assert!(flags.contains(&flag(false, false, true, false)));
    assert_eq!(
        flags
            .iter()
            .filter(|f| **f == flag(false, false, false, true))
            .count(),
        2
    );
    let (leaks,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE '%corp.example%' OR metadata_json LIKE '%5555%' OR metadata_json LIKE '%Renamed%' OR metadata_json LIKE '%Platform%'",
    )
    .fetch_one(&server.db)
    .await
    .unwrap();
    assert_eq!(leaks, 0);

    // It is the account's own: the auditor's details did not move.
    let auditor = console(&server, "auditor").await;
    let own = account(&auditor).await;
    assert_eq!(own.name, "Auditor");
    assert_eq!(own.email.as_deref(), Some(EMAIL));
    // And appears in the account's own activity.
    let page = activity(&admin, None).await;
    assert!(page
        .items
        .iter()
        .any(|i| i.action == "admin.account.update"));
}

async fn put_audit(server: &TestServer, n: u32, action: &str, metadata: Option<Value>) {
    sqlx::query(
        "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json) \
         SELECT ?, ?, id, ?, 'user', NULL, NULL, 'SUCCESS', ? FROM users WHERE login_id = 'sysadmin'",
    )
    .bind(format!("aud_detail_{n:02}"))
    .bind(synapse_lab_domain::format_unix_utc(1_800_000_000 + i64::from(n)))
    .bind(action)
    .bind(metadata.map(|m| m.to_string()))
    .execute(&server.db)
    .await
    .unwrap();
}

fn detail_pairs(item: &AdminActivityItemDto) -> Vec<(&str, &str)> {
    item.details
        .iter()
        .map(|d| (d.key.as_str(), d.value.as_str()))
        .collect()
}

/// TEST-AUTH-028: an activity entry's details come from an allowlist per action. The names of the
/// fields that changed, the before and after of the avatar and idle timeout, the sessions a
/// password change ended and the reason the account typed are shown; nothing else in the audit
/// metadata, whatever it holds, reaches the response.
#[tokio::test]
async fn test_auth_028_activity_details_are_an_allowlist_of_the_audit_metadata() {
    let server = installation().await;
    let admin = console(&server, "sysadmin").await;

    // Real changes through the real handlers.
    server.clock.advance(60);
    assert_eq!(choose(&admin, "face-04").await.status, StatusCode::OK);
    server.clock.advance(60);
    let resp = admin
        .put_json(
            "/admin/api/auth/idle-timeout",
            &json!({ "idleMinutes": 60 }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    server.clock.advance(60);
    let resp = edit(
        &admin,
        PASSWORD,
        json!({ "name": "Renamed Admin", "department": "Platform" }),
    )
    .await;
    assert_eq!(resp.status, StatusCode::OK);

    // Entries as other handlers write them, with metadata the page must not echo.
    put_audit(
        &server,
        1,
        "user.revoke",
        Some(json!({
            "reason": "  Left the project  ", "from": "ACTIVE", "to": "REVOKED",
            "email": "leak@corp.example.com", "userId": "usr_other", "roles": ["SYSTEM_ADMIN"],
        })),
    )
    .await;
    put_audit(&server, 2, "user.update", Some(json!({
        "nameChanged": true, "departmentChanged": false, "emailChanged": true, "phoneChanged": false,
        "name": "Other Person", "email": "leak@corp.example.com",
    }))).await;
    put_audit(
        &server,
        3,
        "skill.version_auto_reject",
        Some(json!({
            "skillId": "skl_1", "publisherId": "usr_p", "ruleIds": ["r1"], "totalFindings": 3,
        })),
    )
    .await;
    put_audit(
        &server,
        4,
        "user.contact_view",
        Some(json!({ "source": "user", "requestId": "r" })),
    )
    .await;
    put_audit(
        &server,
        5,
        "skill.delete_approve",
        Some(json!({
            "reason": "x".repeat(900), "skillName": "private-skill", "requestId": "dr_1",
        })),
    )
    .await;
    put_audit(&server, 6, "user.revoke", Some(json!({ "reason": "   " }))).await;
    put_audit(
        &server,
        7,
        "admin.avatar.update",
        Some(json!({ "from": "initial" })),
    )
    .await;
    sqlx::query(
        "INSERT INTO audit_logs (id, created_at, actor_id, action, target_type, result, metadata_json) \
         SELECT 'aud_detail_08', ?, id, 'user.revoke', 'user', 'SUCCESS', 'not json {' FROM users WHERE login_id = 'sysadmin'",
    )
    .bind(synapse_lab_domain::format_unix_utc(1_800_000_008))
    .execute(&server.db)
    .await
    .unwrap();

    let mut all: Vec<AdminActivityItemDto> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = activity(&admin, cursor.as_deref()).await;
        all.extend(page.items);
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    let find = |action: &str| -> Vec<&AdminActivityItemDto> {
        all.iter().filter(|i| i.action == action).collect()
    };

    // Own changes: before and after, field names, ended sessions are not here but reasons are.
    assert_eq!(
        detail_pairs(
            find("admin.avatar.update")
                .iter()
                .find(|i| !i.details.is_empty())
                .unwrap()
        ),
        [("from", "initial"), ("to", "face-04")]
    );
    assert_eq!(
        detail_pairs(find("admin.idle_timeout.update")[0]),
        [("from", "30"), ("to", "60")]
    );
    assert_eq!(
        detail_pairs(find("admin.account.update")[0]),
        [("changed", "name,department")]
    );

    // Only the reason, trimmed, from an entry that also holds other accounts' data.
    let revokes = find("user.revoke");
    assert!(revokes
        .iter()
        .any(|i| detail_pairs(i) == [("reason", "Left the project")]));
    // A blank reason and unreadable metadata give no detail at all.
    assert_eq!(revokes.iter().filter(|i| i.details.is_empty()).count(), 2);
    // Field names for another account's edit, never its values.
    assert_eq!(
        detail_pairs(find("user.update")[0]),
        [("changed", "name,email")]
    );
    // Nothing for an action that has no allowlist, and a long reason is cut.
    assert!(find("skill.version_auto_reject")[0].details.is_empty());
    assert!(find("user.contact_view")[0].details.is_empty());
    let long = &find("skill.delete_approve")[0].details;
    assert_eq!(long.len(), 1);
    assert_eq!(long[0].value.chars().count(), 500);
    // An avatar entry missing one side shows nothing rather than half a change.
    assert!(find("admin.avatar.update")
        .iter()
        .any(|i| i.details.is_empty()));

    // Nothing the allowlist dropped appears anywhere in the response.
    let raw = admin.get(ACTIVITY_PATH).await.body;
    let raw = String::from_utf8(raw).unwrap();
    for leaked in [
        "leak@corp",
        "usr_other",
        "Other Person",
        "private-skill",
        "SYSTEM_ADMIN",
        "usr_p",
    ] {
        assert!(
            !raw.contains(leaked),
            "{leaked} must not reach the response"
        );
    }
    // A password change ends the account's other console session (the installation's own
    // sign-in) and records how many it ended.
    let resp = admin
        .post_json(
            "/admin/api/auth/password",
            &AdminPasswordChangeRequest {
                current_password: PASSWORD.into(),
                new_password: "Fresh-Harbor-Lantern-9".into(),
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    let mut changes: Vec<AdminActivityItemDto> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = activity(&admin, cursor.as_deref()).await;
        changes.extend(
            page.items
                .into_iter()
                .filter(|i| i.action == "admin.password_change"),
        );
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(changes.len(), 1);
    assert_eq!(
        detail_pairs(&changes[0]),
        [("endedConsoleSessions", "1"), ("endedAppSessions", "0")]
    );
}

const REAUTH_PATH: &str = "/admin/api/auth/reauth";
const PASSWORD_PATH: &str = "/admin/api/auth/password";
const WRONG: &str = "Wrong-Current-Pass-1";

async fn wrong_edit(client: &TestClient) -> TestResponse {
    edit(client, WRONG, json!({ "name": "Changed" })).await
}

async fn wrong_reauth(client: &TestClient) -> TestResponse {
    client
        .post_json(REAUTH_PATH, &json!({ "password": WRONG }))
        .await
}

async fn wrong_password_change(client: &TestClient) -> TestResponse {
    client
        .post_json(
            PASSWORD_PATH,
            &json!({ "currentPassword": WRONG, "newPassword": "Fresh-Harbor-Lantern-9" }),
        )
        .await
}

/// (console count, console lock, app count, app lock) of an account.
async fn counts(server: &TestServer, login_id: &str) -> (i64, Option<String>, i64, Option<String>) {
    sqlx::query_as(
        "SELECT reauth_failed_count, reauth_locked_until, failed_count, locked_until \
         FROM users WHERE login_id = ?",
    )
    .bind(login_id)
    .fetch_one(&server.db)
    .await
    .unwrap()
}

/// TEST-AUTH-029: the fifth wrong current password in a row locks the three console checks (own
/// details, own password, `reauth`) for 15 minutes. The three share one count apart from the
/// app's login lock; the lock refuses even the right password, ends no session and clears with a
/// right answer, a password change, an administrator's reset or the time running out.
#[tokio::test]
async fn test_auth_029_five_wrong_current_passwords_lock_the_console_checks() {
    let server = installation().await;
    let admin = console(&server, "sysadmin").await;
    let (version, name, _, _) = row(&server, "sysadmin").await;

    // Wrong answers across the three checks share one count, and each refusal says which wrong
    // answer in a row it was; the fifth is already refused.
    for (n, resp) in [
        wrong_edit(&admin).await,
        wrong_reauth(&admin).await,
        wrong_password_change(&admin).await,
        wrong_edit(&admin).await,
    ]
    .into_iter()
    .enumerate()
    {
        assert_error(&resp, StatusCode::UNAUTHORIZED, "invalid_credentials");
        assert_eq!(
            resp.json::<ErrorBody>().details,
            Some(json!({ "failedAttempts": n + 1, "maxAttempts": 5 }))
        );
    }
    assert_eq!(counts(&server, "sysadmin").await, (4, None, 0, None));
    let fifth = wrong_reauth(&admin).await;
    assert_error(&fifth, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    assert_eq!(
        fifth
            .headers
            .get("retry-after")
            .and_then(|v| v.to_str().ok()),
        Some("900")
    );
    assert_eq!(
        fifth.json::<ErrorBody>().details,
        Some(json!({ "retryAfterSeconds": 900, "failedAttempts": 5, "maxAttempts": 5 }))
    );
    let (count, lock, app_count, app_lock) = counts(&server, "sysadmin").await;
    assert_eq!(count, 5);
    assert!(lock.is_some());
    assert_eq!(
        (app_count, app_lock),
        (0, None),
        "the app's login lock is a different lock"
    );

    // Locked: the right password is refused too, on all three, and nothing changes.
    server.clock.advance(600);
    assert_error(
        &edit(&admin, PASSWORD, json!({ "name": "Changed" })).await,
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_attempts",
    );
    let resp = admin
        .post_json(REAUTH_PATH, &json!({ "password": PASSWORD }))
        .await;
    assert_error(&resp, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    assert_eq!(
        resp.json::<ErrorBody>().details,
        Some(json!({ "retryAfterSeconds": 300, "failedAttempts": 5, "maxAttempts": 5 })),
        "the time left, not the whole lock"
    );
    let resp = admin
        .post_json(
            PASSWORD_PATH,
            &json!({ "currentPassword": PASSWORD, "newPassword": "Fresh-Harbor-Lantern-9" }),
        )
        .await;
    assert_error(&resp, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    let (now_version, now_name, _, _) = row(&server, "sysadmin").await;
    assert_eq!((now_version, now_name), (version, name));

    // The account page learns of the lock without trying: the time left comes with the account.
    let held = account(&admin).await;
    assert_eq!(held.password_check_locked_seconds, Some(300));
    assert_eq!(
        account(&console(&server, "auditor").await)
            .await
            .password_check_locked_seconds,
        None,
        "another account is not locked"
    );
    // The lock ends no session and does not touch the console login or other accounts.
    assert_eq!(admin.get(ACCOUNT_PATH).await.status, StatusCode::OK);
    let again = console(&server, "sysadmin").await;
    assert_eq!(again.get(ACCOUNT_PATH).await.status, StatusCode::OK);
    let auditor = console(&server, "auditor").await;
    assert_eq!(
        edit(&auditor, PASSWORD, json!({ "name": "Audrey" }))
            .await
            .status,
        StatusCode::OK
    );

    // Every wrong answer is audited by number, never by value.
    let mut checks = 0;
    let mut cursor: Option<String> = None;
    loop {
        let page = activity(&admin, cursor.as_deref()).await;
        checks += page
            .items
            .iter()
            .filter(|i| i.action == "admin.password_check")
            .count();
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    assert_eq!(checks, 5);
    let logged: Vec<(Option<String>, String)> = sqlx::query_as(
        "SELECT metadata_json, result FROM audit_logs WHERE action = 'admin.password_check'",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(logged.len(), 5);
    for (metadata, result) in &logged {
        assert_eq!(result, "FAILURE");
        let metadata = metadata.as_deref().unwrap();
        assert!(!metadata.contains(WRONG) && !metadata.contains(PASSWORD));
    }

    // The time running out ends the lock; the first wrong answer after it counts as one again.
    server.clock.advance(301);
    assert_eq!(account(&admin).await.password_check_locked_seconds, None);
    assert_error(
        &wrong_edit(&admin).await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    assert_eq!(counts(&server, "sysadmin").await.0, 1);
    // A right answer clears the count, so four more wrong ones after it do not lock.
    assert_eq!(
        edit(&admin, PASSWORD, json!({ "name": "After Lock" }))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(counts(&server, "sysadmin").await, (0, None, 0, None));
    for _ in 0..4 {
        assert_error(
            &wrong_reauth(&admin).await,
            StatusCode::UNAUTHORIZED,
            "invalid_credentials",
        );
    }
    assert_eq!(counts(&server, "sysadmin").await.0, 4);

    // A password reset by an administrator clears the lock of the account it resets.
    assert_error(
        &wrong_edit(&auditor).await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    for _ in 0..3 {
        wrong_reauth(&auditor).await;
    }
    let locked = wrong_reauth(&auditor).await;
    assert_error(&locked, StatusCode::TOO_MANY_REQUESTS, "too_many_attempts");
    let (auditor_id,): (String,) =
        sqlx::query_as("SELECT id FROM users WHERE login_id = 'auditor'")
            .fetch_one(&server.db)
            .await
            .unwrap();
    server.clock.advance(60);
    assert_eq!(
        admin
            .post_json(REAUTH_PATH, &json!({ "password": PASSWORD }))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let reset = admin
        .post_json(
            &format!("/admin/api/users/{auditor_id}/password-reset"),
            &json!({}),
        )
        .await;
    assert_eq!(reset.status, StatusCode::OK);
    assert_eq!(counts(&server, "auditor").await, (0, None, 0, None));
}

/// The decision flow of `login_id` as an administrator reads it.
async fn flow(
    server: &TestServer,
    admin: &TestClient,
    login_id: &str,
) -> ApprovalHistoryDetailResponse {
    let (id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE login_id = ?")
        .bind(login_id)
        .fetch_one(&server.db)
        .await
        .unwrap();
    let resp = admin
        .get(&format!("/admin/api/approvals/history/user/{id}"))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

/// TEST-AUTH-031: changes to an account's name, email, phone number or department, made by the
/// holder or by an administrator, show in the account's flow by field name and actor, never by
/// value, and are not decision steps.
#[tokio::test]
async fn test_auth_031_profile_changes_show_in_the_users_flow_by_field_name() {
    let server = installation().await;
    let sysadmin = console(&server, "sysadmin").await;
    let auditor = console(&server, "auditor").await;

    // Setup: an administrator filled in the auditor's email and phone.
    let before = flow(&server, &sysadmin, "auditor").await;
    assert_eq!(before.profile_changes.len(), 1);
    let first = &before.profile_changes[0];
    assert_eq!(
        first.fields,
        vec![ApiProfileField::Email, ApiProfileField::Phone]
    );
    assert_eq!(first.actor_login_id.as_deref(), Some("sysadmin"));
    assert_eq!(first.actor_name.as_deref(), Some("System Admin"));
    assert_ne!(first.actor_id.as_deref(), None);

    // The holder changes the name and the department; refused attempts leave nothing.
    server.clock.advance(60);
    assert_error(
        &edit(&auditor, WRONG, json!({ "name": "Nope" })).await,
        StatusCode::UNAUTHORIZED,
        "invalid_credentials",
    );
    assert_error(
        &edit(&auditor, PASSWORD, json!({ "name": "Auditor" })).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    assert_eq!(
        edit(
            &auditor,
            PASSWORD,
            json!({ "name": "Audrey Changed", "department": "Compliance" })
        )
        .await
        .status,
        StatusCode::OK
    );

    let after = flow(&server, &sysadmin, "auditor").await;
    assert_eq!(after.profile_changes.len(), 2);
    let own = &after.profile_changes[1];
    assert_eq!(
        own.fields,
        vec![ApiProfileField::Name, ApiProfileField::Department]
    );
    assert_eq!(own.actor_login_id.as_deref(), Some("auditor"));
    assert_eq!(
        own.actor_id,
        Some(after.target_id.clone()),
        "the holder is the actor"
    );
    assert!(own.created_at > after.profile_changes[0].created_at);

    // Not a decision step: the entries are exactly what they were, and no value is in the list.
    assert_eq!(
        serde_json::to_value(&after.entries).unwrap(),
        serde_json::to_value(&before.entries).unwrap()
    );
    // The holder's current name appears as the actor, as it does on every step; what the name was
    // changed to is not recorded anywhere in the list.
    let shown = serde_json::to_string(&after.profile_changes).unwrap();
    for value in [EMAIL, PHONE, "Compliance", PASSWORD, WRONG] {
        assert!(!shown.contains(value), "{value} must not be in the list");
    }

    // An administrator's own edit through the API shows as theirs, and an account that was never
    // changed has none.
    let (id,): (String,) = sqlx::query_as("SELECT id FROM users WHERE login_id = 'auditor'")
        .fetch_one(&server.db)
        .await
        .unwrap();
    let detail: AdminUserDetailResponse =
        sysadmin.get(&format!("/admin/api/users/{id}")).await.json();
    server.clock.advance(60);
    assert_eq!(
        sysadmin
            .patch_json(
                &format!("/admin/api/users/{id}"),
                &json!({ "version": detail.version, "department": "Audit" }),
            )
            .await
            .status,
        StatusCode::OK
    );
    let last = flow(&server, &sysadmin, "auditor").await;
    assert_eq!(last.profile_changes.len(), 3);
    assert_eq!(
        last.profile_changes[2].fields,
        vec![ApiProfileField::Department]
    );
    assert_eq!(
        last.profile_changes[2].actor_login_id.as_deref(),
        Some("sysadmin")
    );
    let untouched = flow(&server, &sysadmin, "sysadmin").await;
    assert!(untouched.profile_changes.is_empty());
    let raw = sysadmin
        .get(&format!(
            "/admin/api/approvals/history/user/{}",
            untouched.target_id
        ))
        .await;
    assert!(
        !String::from_utf8_lossy(&raw.body).contains("profileChanges"),
        "no list is sent when there is nothing to show"
    );
}
