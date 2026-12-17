//! Per-user notification inbox (`docs/skill-registry-design.md` 5.10, ADR-0019).
//!
//! Nothing creates notifications through the API yet (events arrive in later stages), so the tests
//! write rows with the same `notify_tx` the events will use.

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::{NotificationListResponse, NotificationRefDto, SessionStatusResponse};
use synapse_lab_api::error::ErrorBody;
use synapse_lab_api::handlers::notifications::notify_tx;
use synapse_lab_contract_tests::skill_fixtures::{setup_admin_and_users, ActiveUser};
use synapse_lab_contract_tests::TestServer;
use synapse_lab_domain::Clock;

async fn notify(server: &TestServer, user: &ActiveUser, kind: &str, title: &str) -> String {
    server.clock.advance(1);
    let reference = NotificationRefDto {
        ref_type: "skill".to_owned(),
        skill_id: Some("skl_1".to_owned()),
        version_id: Some("ver_1".to_owned()),
        group_id: None,
        request_id: None,
    };
    let mut tx = server.db.begin().await.unwrap();
    let id = notify_tx(
        &mut tx,
        server.clock.now_unix(),
        &user.id,
        kind,
        title,
        "body text",
        Some(&reference),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn list(server: &TestServer, user: &ActiveUser, query: &str) -> NotificationListResponse {
    let resp = server
        .client()
        .with_bearer(user.session.access_token.clone())
        .get(&format!("/v1/synapse-lab/notifications{query}"))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json()
}

async fn unread(server: &TestServer, user: &ActiveUser) -> u32 {
    let resp = server
        .client()
        .with_bearer(user.session.access_token.clone())
        .post_json("/v1/synapse-lab/session/status", &json!({}))
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    resp.json::<SessionStatusResponse>().unread_notifications
}

async fn mark_read(server: &TestServer, user: &ActiveUser, body: Value) -> StatusCode {
    server
        .client()
        .with_bearer(user.session.access_token.clone())
        .post_json("/v1/synapse-lab/notifications/read", &body)
        .await
        .status
}

/// TEST-NTF-001: a user lists only their own notifications, newest first, with the unread filter
/// and paging; the content is plain text with a reference.
#[tokio::test]
async fn test_ntf_001_list_is_own_newest_first_and_paged() {
    let server = TestServer::spawn().await;
    let (_admin, alice, bob) = setup_admin_and_users(&server).await;

    let first = notify(&server, &alice, "skill.version_approved", "first").await;
    let second = notify(&server, &alice, "skill.version_rejected", "<b>second</b>").await;
    notify(&server, &bob, "skill.version_approved", "bob only").await;

    let page = list(&server, &alice, "").await;
    let ids: Vec<&str> = page.items.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, [second.as_str(), first.as_str()]);
    assert_eq!(page.items[0].title, "<b>second</b>");
    assert_eq!(page.items[0].kind, "skill.version_rejected");
    assert!(page.items[0].read_at.is_none());
    let reference = page.items[0].reference.as_ref().unwrap();
    assert_eq!(reference.ref_type, "skill");
    assert_eq!(reference.skill_id.as_deref(), Some("skl_1"));
    assert!(page.next_cursor.is_none());

    assert_eq!(
        mark_read(&server, &alice, json!({"ids": [second]})).await,
        StatusCode::NO_CONTENT
    );
    let only_unread = list(&server, &alice, "?unread=true").await;
    assert_eq!(only_unread.items.len(), 1);
    assert_eq!(only_unread.items[0].id, first);
    let all = list(&server, &alice, "?unread=false").await;
    assert_eq!(all.items.len(), 2);
    assert!(all.items[0].read_at.is_some());

    // 51 more rows make a second page of 50 + the rest.
    for i in 0..51 {
        notify(&server, &alice, "skill.version_approved", &format!("n{i}")).await;
    }
    let page1 = list(&server, &alice, "").await;
    assert_eq!(page1.items.len(), 50);
    let cursor = page1.next_cursor.expect("next page");
    let page2 = list(&server, &alice, &format!("?cursor={cursor}")).await;
    assert_eq!(page2.items.len(), 3);
    assert!(page2.next_cursor.is_none());

    let bad = server
        .client()
        .with_bearer(alice.session.access_token.clone())
        .get("/v1/synapse-lab/notifications?unread=maybe")
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json::<ErrorBody>().code, "validation_error");
}

/// TEST-NTF-002: marking read by ids or all touches only the caller's own rows; other users' and
/// unknown ids are ignored; bad bodies are refused.
#[tokio::test]
async fn test_ntf_002_mark_read_is_scoped_and_validated() {
    let server = TestServer::spawn().await;
    let (_admin, alice, bob) = setup_admin_and_users(&server).await;

    let a1 = notify(&server, &alice, "skill.version_approved", "a1").await;
    notify(&server, &alice, "skill.version_approved", "a2").await;
    let b1 = notify(&server, &bob, "skill.version_approved", "b1").await;

    // Bob cannot read Alice's notification; an unknown id is ignored.
    assert_eq!(
        mark_read(&server, &bob, json!({"ids": [a1, "ntf_unknown"]})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(unread(&server, &alice).await, 2);

    assert_eq!(
        mark_read(&server, &alice, json!({"all": true})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(unread(&server, &alice).await, 0);
    assert_eq!(unread(&server, &bob).await, 1);
    assert!(list(&server, &bob, "")
        .await
        .items
        .iter()
        .any(|n| n.id == b1 && n.read_at.is_none()));

    for body in [
        json!({}),
        json!({"ids": []}),
        json!({"all": false}),
        json!({"ids": ["ntf_x"], "all": true}),
        json!({"ids": (0..101).map(|i| format!("ntf_{i}")).collect::<Vec<_>>()}),
    ] {
        assert_eq!(
            mark_read(&server, &alice, body.clone()).await,
            StatusCode::BAD_REQUEST,
            "{body}"
        );
    }
}

/// TEST-NTF-003: `session/status` reports the unread count; the inbox needs a session but not skill
/// access (no `skill_access_denied`).
#[tokio::test]
async fn test_ntf_003_status_count_and_access_independence() {
    let server = TestServer::spawn().await;
    let (_admin, alice, _bob) = setup_admin_and_users(&server).await;

    assert_eq!(unread(&server, &alice).await, 0);
    notify(&server, &alice, "skill.version_approved", "one").await;
    notify(&server, &alice, "skill.version_approved", "two").await;
    assert_eq!(unread(&server, &alice).await, 2);

    sqlx::query("UPDATE users SET skill_access_revoked_at = '1' WHERE id = ?")
        .bind(&alice.id)
        .execute(&server.db)
        .await
        .unwrap();
    assert_eq!(list(&server, &alice, "").await.items.len(), 2);
    assert_eq!(
        mark_read(&server, &alice, json!({"all": true})).await,
        StatusCode::NO_CONTENT
    );
    // The skill routes stay closed for the same user.
    let skills = server
        .client()
        .with_bearer(alice.session.access_token.clone())
        .get("/v1/synapse-lab/skills")
        .await;
    assert_eq!(skills.status, StatusCode::FORBIDDEN);

    let anonymous = server.client().get("/v1/synapse-lab/notifications").await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
}
