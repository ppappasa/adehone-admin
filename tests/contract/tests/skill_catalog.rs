//! Skill catalog metadata, statistics, file reading and status check
//! (`docs/skill-registry-design.md` 5.2, 5.3, 5.5, 5.9, 6; ADR-0020).

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use base64::Engine;
use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::Clock;
use synapse_lab_skill_package::sha256_hex;

const SCRIPT: &str = "#!/bin/sh\necho REVIEWED_SCRIPT\n";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    alice_id: String,
    bob: TestClient,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser { session, id } = alice;
    World {
        alice: server.client().with_bearer(session.access_token),
        alice_id: id,
        bob: server.client().with_bearer(bob.session.access_token),
        server,
        admin,
    }
}

#[track_caller]
fn expect(resp: TestResponse, status: StatusCode) -> TestResponse {
    assert_eq!(
        resp.status,
        status,
        "body: {}",
        String::from_utf8_lossy(&resp.body)
    );
    resp
}

#[track_caller]
fn refused(resp: TestResponse, status: StatusCode, code: &str) {
    assert_eq!(expect(resp, status).json::<ErrorBody>().code, code);
}

#[derive(Clone)]
struct Published {
    skill_id: String,
    version_id: String,
}

/// Publishes one version (a new skill when `skill_id` is `None`), one second after the last event.
async fn publish(w: &World, client: &TestClient, name: &str, skill_id: Option<&str>) -> Published {
    w.server.clock.advance(1);
    let reservation: SkillUploadReserveResponse = expect(
        client
            .post_json(
                "/v1/synapse-lab/skills/uploads",
                &SkillUploadReserveRequest {
                    skill_id: skill_id.map(str::to_owned),
                    name: name.into(),
                    ..Default::default()
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json();
    let archive =
        build_valid_bundle_archive(&reservation.skill_id, &reservation.version_id, name, SCRIPT);
    expect(
        client
            .put_bytes(
                &format!(
                    "/v1/synapse-lab/skills/uploads/{}/content",
                    reservation.upload_id
                ),
                archive.clone(),
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    expect(
        client
            .post_json(
                &format!(
                    "/v1/synapse-lab/skills/uploads/{}/finalize",
                    reservation.upload_id
                ),
                &SkillUploadFinalizeRequest {
                    archive_sha256: sha256_hex(&archive),
                    compressed_bytes: archive.len() as u64,
                    release_notes: Some("notes".into()),
                },
            )
            .await,
        StatusCode::OK,
    );
    Published {
        skill_id: reservation.skill_id,
        version_id: reservation.version_id,
    }
}

async fn publish_approved(
    w: &World,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> Published {
    let published = publish(w, client, name, skill_id).await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &published.skill_id, &published.version_id).await;
    published
}

async fn download(client: &TestClient, p: &Published) {
    expect(
        client
            .get(&format!(
                "/v1/synapse-lab/skills/{}/versions/{}/content",
                p.skill_id, p.version_id
            ))
            .await,
        StatusCode::OK,
    );
}

async fn list(client: &TestClient, query: &str) -> SkillListResponse {
    expect(
        client.get(&format!("/v1/synapse-lab/skills{query}")).await,
        StatusCode::OK,
    )
    .json()
}

async fn detail(client: &TestClient, skill_id: &str) -> SkillDetailResponse {
    expect(
        client
            .get(&format!("/v1/synapse-lab/skills/{skill_id}"))
            .await,
        StatusCode::OK,
    )
    .json()
}

/// TEST-SKL-001: the catalog and the detail carry owner, policy, version numbers, publisher and
/// update time; numbers are given on approval, in order, and pending versions have none.
#[tokio::test]
async fn test_skl_001_metadata_and_version_numbers() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.guard", None).await;
    let v2 = publish_approved(&w, &w.alice, "corp.guard", Some(&v1.skill_id)).await;
    let approved_at = w.server.clock.now_unix();
    let v3 = publish(&w, &w.alice, "corp.guard", Some(&v1.skill_id)).await;

    let items = list(&w.bob, "").await.items;
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.owner.id, w.alice_id);
    assert_eq!(item.owner.login_id, "alice.dev");
    assert_eq!(item.owner.name, "Alice Dev");
    assert_eq!(item.contribution_policy, ApiContributionPolicy::OwnerOnly);
    assert_eq!(
        item.latest_version_id.as_deref(),
        Some(v2.version_id.as_str())
    );
    assert_eq!(item.latest_version_number, Some(2));
    assert_eq!(
        item.updated_at,
        synapse_lab_domain::format_unix_utc(approved_at)
    );
    assert_eq!(item.stats.popularity_rank, Some(1));

    let owner_view = detail(&w.alice, &v1.skill_id).await;
    let number_of = |id: &str| {
        owner_view
            .versions
            .iter()
            .find(|v| v.id == id)
            .unwrap()
            .version_number
    };
    assert_eq!(number_of(&v1.version_id), Some(1));
    assert_eq!(number_of(&v2.version_id), Some(2));
    assert_eq!(number_of(&v3.version_id), None);
    let publisher = owner_view.versions[0].publisher.as_ref().unwrap();
    assert_eq!(publisher.login_id, "alice.dev");
    assert_eq!(owner_view.owner.login_id, "alice.dev");

    // Other users never see the pending version.
    let other_view = detail(&w.bob, &v1.skill_id).await;
    assert_eq!(other_view.versions.len(), 2);
}

/// TEST-SKL-002: downloads are counted per user in the same transaction as the audit record; the
/// owner's own downloads and file reading are not counted; the rank follows recent installers,
/// then all installers, then age.
#[tokio::test]
async fn test_skl_002_statistics_and_rank() {
    let w = world().await;
    let a = publish_approved(&w, &w.alice, "corp.alpha", None).await;
    let b = publish_approved(&w, &w.bob, "corp.beta", None).await;

    download(&w.bob, &a).await;
    download(&w.bob, &a).await;
    download(&w.alice, &a).await; // the owner: not counted
    download(&w.alice, &b).await;

    let stats = |items: &[SkillSummaryDto], id: &str| {
        items.iter().find(|s| s.id == id).unwrap().stats.clone()
    };
    let items = list(&w.bob, "").await.items;
    let sa = stats(&items, &a.skill_id);
    assert_eq!(
        (
            sa.download_count,
            sa.installer_count,
            sa.recent_installer_count
        ),
        (2, 1, 1)
    );
    // A tie on installers: the older skill ranks first.
    assert_eq!(sa.popularity_rank, Some(1));
    assert_eq!(stats(&items, &b.skill_id).popularity_rank, Some(2));
    let audited: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs WHERE action = 'skill.download'")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(audited, 4);

    // Reading files is not a download.
    let path = "skills/corp-review/SKILL.md";
    expect(
        w.bob
            .get(&format!(
                "/v1/synapse-lab/skills/{}/versions/{}/files/content?path={path}",
                a.skill_id, a.version_id
            ))
            .await,
        StatusCode::OK,
    );
    let items = list(&w.bob, "").await.items;
    assert_eq!(stats(&items, &a.skill_id).download_count, 2);

    // The counted days move 31 days into the past, so nobody is "recent" (moving the clock would
    // expire the sessions); a fresh download by Alice then moves beta ahead.
    sqlx::query("UPDATE skill_downloads SET day = date(day, '-31 days')")
        .execute(&w.server.db)
        .await
        .unwrap();
    download(&w.alice, &b).await;
    let items = list(&w.bob, "").await.items;
    let sa = stats(&items, &a.skill_id);
    assert_eq!((sa.installer_count, sa.recent_installer_count), (1, 0));
    assert_eq!(sa.popularity_rank, Some(2));
    let sb = stats(&items, &b.skill_id);
    assert_eq!((sb.download_count, sb.recent_installer_count), (2, 1));
    assert_eq!(sb.popularity_rank, Some(1));

    // The same figures appear on the detail.
    assert_eq!(
        detail(&w.bob, &b.skill_id).await.stats.popularity_rank,
        Some(1)
    );
}

/// TEST-SKL-003: `sort` orders the catalog; a cursor works only under the sort it came from.
#[tokio::test]
async fn test_skl_003_sort_and_cursor_binding() {
    let w = world().await;
    let alpha = publish_approved(&w, &w.alice, "corp.alpha", None).await;
    let mid = publish_approved(&w, &w.alice, "corp.mid", None).await;
    let zeta = publish_approved(&w, &w.alice, "corp.zeta", None).await;
    download(&w.bob, &mid).await;

    let ids = |r: SkillListResponse| r.items.into_iter().map(|s| s.id).collect::<Vec<_>>();
    let (a, m, z) = (
        alpha.skill_id.clone(),
        mid.skill_id.clone(),
        zeta.skill_id.clone(),
    );
    // Newest first, the default.
    assert_eq!(
        ids(list(&w.bob, "").await),
        [z.clone(), m.clone(), a.clone()]
    );
    assert_eq!(
        ids(list(&w.bob, "?sort=recent").await),
        [z.clone(), m.clone(), a.clone()]
    );
    // By name.
    assert_eq!(
        ids(list(&w.bob, "?sort=name").await),
        [a.clone(), m.clone(), z.clone()]
    );
    // By popularity: mid has the installer; the others tie and the older comes first.
    assert_eq!(ids(list(&w.bob, "?sort=popular").await), [m, a, z]);

    refused(
        w.bob.get("/v1/synapse-lab/skills?sort=bogus").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    );

    let encode = |text: &str| B64URL.encode(text);
    let legacy = encode("2026-12-09T00:00:00Z\nskl_x");
    let popular = encode("popular\n0000000001|t\nskl_x");
    let name = encode("name\nalpha\nskl_x");
    for (sort, cursor) in [
        ("popular", &legacy),
        ("name", &legacy),
        ("recent", &popular),
        ("name", &popular),
        ("popular", &name),
    ] {
        refused(
            w.bob
                .get(&format!(
                    "/v1/synapse-lab/skills?sort={sort}&cursor={cursor}"
                ))
                .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_error",
        );
    }
    // The cursor under its own sort is accepted, and an unreadable one is a 400.
    expect(
        w.bob
            .get(&format!("/v1/synapse-lab/skills?sort=name&cursor={name}"))
            .await,
        StatusCode::OK,
    );
    refused(
        w.bob.get("/v1/synapse-lab/skills?cursor=***").await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
}

/// TEST-SKL-004: files of an approved version are listed and read as text without a download;
/// every read is audit logged; unapproved, blocked and unknown targets are refused.
#[tokio::test]
async fn test_skl_004_file_listing_and_reading() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.guard", None).await;
    let base = format!(
        "/v1/synapse-lab/skills/{}/versions/{}",
        v1.skill_id, v1.version_id
    );

    let files: SkillFilesResponse =
        expect(w.bob.get(&format!("{base}/files")).await, StatusCode::OK).json();
    assert_eq!(files.version_id, v1.version_id);
    let paths: Vec<&str> = files.skills[0]
        .files
        .iter()
        .map(|f| f.path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "skills/corp-review/SKILL.md",
            "skills/corp-review/scripts/check.sh"
        ]
    );
    assert!(files.skills[0].files[1].executable);
    assert_eq!(files.skills[0].files[0].classification, "text");

    let read = expect(
        w.bob
            .get(&format!(
                "{base}/files/content?path=skills/corp-review/scripts/check.sh"
            ))
            .await,
        StatusCode::OK,
    );
    assert_eq!(String::from_utf8(read.body.to_vec()).unwrap(), SCRIPT);

    for path in [
        "skills/corp-review/missing.md",
        "skills/corp-review/../corp-review/SKILL.md",
        "SKILL.md",
    ] {
        expect(
            w.bob
                .get(&format!("{base}/files/content?path={path}"))
                .await,
            StatusCode::NOT_FOUND,
        );
    }
    let views: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs WHERE action = 'skill.file_view'")
            .fetch_one(&w.server.db)
            .await
            .unwrap();
    assert_eq!(views, 1);
    let downloads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_downloads")
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(downloads, 0);

    // A pending version: its publisher gets 403, everyone else 404.
    let v2 = publish(&w, &w.alice, "corp.guard", Some(&v1.skill_id)).await;
    let pending = format!(
        "/v1/synapse-lab/skills/{}/versions/{}",
        v2.skill_id, v2.version_id
    );
    refused(
        w.alice.get(&format!("{pending}/files")).await,
        StatusCode::FORBIDDEN,
        "version_not_approved",
    );
    expect(
        w.bob.get(&format!("{pending}/files")).await,
        StatusCode::NOT_FOUND,
    );

    // A blocked version.
    sqlx::query("UPDATE skill_versions SET status = 'BLOCKED' WHERE id = ?")
        .bind(&v1.version_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    refused(
        w.bob.get(&format!("{base}/files")).await,
        StatusCode::FORBIDDEN,
        "version_blocked",
    );

    // Skill access off: the same refusal as the other skill routes.
    sqlx::query("UPDATE users SET skill_access_revoked_at = '1' WHERE login_id = 'bob.dev'")
        .execute(&w.server.db)
        .await
        .unwrap();
    refused(
        w.bob.get(&format!("{base}/files")).await,
        StatusCode::FORBIDDEN,
        "skill_access_denied",
    );
}

/// TEST-SKL-005: the status check reports skill and version state, the newest approved version and
/// whether an update exists, hides unapproved skills, and bounds the request.
#[tokio::test]
async fn test_skl_005_installed_status_check() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.guard", None).await;
    let only_pending = publish(&w, &w.alice, "corp.draft", None).await;

    let ask = |items: Vec<(&str, &str)>| {
        let body = SkillStatusRequest {
            items: items
                .into_iter()
                .map(|(s, v)| SkillStatusQueryItem {
                    skill_id: s.into(),
                    version_id: v.into(),
                })
                .collect(),
        };
        let client = w.bob.clone();
        async move {
            expect(
                client
                    .post_json("/v1/synapse-lab/skills/status", &body)
                    .await,
                StatusCode::OK,
            )
            .json::<SkillStatusResponse>()
            .items
        }
    };

    let items = ask(vec![(&v1.skill_id, &v1.version_id)]).await;
    assert_eq!(items[0].skill_state, ApiSkillState::Active);
    assert_eq!(items[0].version_status, ApiSkillVersionState::Active);
    assert!(!items[0].update_available);
    assert_eq!(items[0].latest_version_number, Some(1));

    let v2 = publish_approved(&w, &w.alice, "corp.guard", Some(&v1.skill_id)).await;
    let items = ask(vec![
        (&v1.skill_id, &v1.version_id),
        (&v1.skill_id, &v2.version_id),
        (&only_pending.skill_id, &only_pending.version_id),
        ("skl_unknown", "ver_unknown"),
    ])
    .await;
    assert!(items[0].update_available);
    assert_eq!(
        items[0].latest_version_id.as_deref(),
        Some(v2.version_id.as_str())
    );
    assert_eq!(items[0].latest_version_number, Some(2));
    assert!(!items[1].update_available);
    // Never approved, or unknown: indistinguishable.
    for hidden in &items[2..] {
        assert_eq!(hidden.skill_state, ApiSkillState::NotFound);
        assert_eq!(hidden.version_status, ApiSkillVersionState::NotFound);
        assert!(hidden.latest_version_id.is_none());
    }

    sqlx::query("UPDATE skill_versions SET status = 'BLOCKED' WHERE id = ?")
        .bind(&v1.version_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    let items = ask(vec![(&v1.skill_id, &v1.version_id)]).await;
    assert_eq!(items[0].version_status, ApiSkillVersionState::Blocked);

    sqlx::query("UPDATE skills SET status = 'DELETED', deleted_at = 't' WHERE id = ?")
        .bind(&v1.skill_id)
        .execute(&w.server.db)
        .await
        .unwrap();
    let items = ask(vec![(&v1.skill_id, &v2.version_id)]).await;
    assert_eq!(items[0].skill_state, ApiSkillState::Deleted);
    assert!(items[0].latest_version_id.is_none());
    assert!(!items[0].update_available);

    let too_many = json!({"items": (0..201).map(|i| json!({"skillId": format!("s{i}"), "versionId": "v"})).collect::<Vec<_>>()});
    refused(
        w.bob
            .post_json("/v1/synapse-lab/skills/status", &too_many)
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation_error",
    );

    sqlx::query("UPDATE users SET skill_access_revoked_at = '1' WHERE login_id = 'bob.dev'")
        .execute(&w.server.db)
        .await
        .unwrap();
    refused(
        w.bob
            .post_json("/v1/synapse-lab/skills/status", &json!({"items": []}))
            .await,
        StatusCode::FORBIDDEN,
        "skill_access_denied",
    );
}

/// TEST-SKL-006: the newest approved version is the one with the highest number, not the latest
/// creation time. Versions made within the same second used to be told apart by their random IDs,
/// so the list, the status check and both approval queues could name the older one (found by the
/// simulator scenario R06).
#[tokio::test]
async fn test_skl_006_newest_version_follows_version_number() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.order", None).await;
    let v2 = publish_approved(&w, &w.alice, "corp.order", Some(&v1.skill_id)).await;
    // The older version now looks newer by creation time, as a same-second tie may.
    sqlx::query("UPDATE skill_versions SET created_at = '2099-01-01T00:00:00Z' WHERE id = ?")
        .bind(&v1.version_id)
        .execute(&w.server.db)
        .await
        .unwrap();

    let item = list(&w.bob, "?q=corp.order").await.items.remove(0);
    assert_eq!(
        item.latest_version_id.as_deref(),
        Some(v2.version_id.as_str())
    );
    assert_eq!(item.latest_version_number, Some(2));

    let status: SkillStatusResponse = expect(
        w.bob
            .post_json(
                "/v1/synapse-lab/skills/status",
                &SkillStatusRequest {
                    items: vec![SkillStatusQueryItem {
                        skill_id: v1.skill_id.clone(),
                        version_id: v1.version_id.clone(),
                    }],
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(
        status.items[0].latest_version_id.as_deref(),
        Some(v2.version_id.as_str())
    );
    assert!(status.items[0].update_available);

    // A pending version shows v2 as the newest approved one in the approval queue.
    let v3 = publish(&w, &w.alice, "corp.order", Some(&v1.skill_id)).await;
    let queue: AdminSkillReviewListResponse = expect(
        w.admin.get("/admin/api/approvals/skills").await,
        StatusCode::OK,
    )
    .json();
    let queued = queue
        .items
        .iter()
        .find(|i| i.version_id == v3.version_id)
        .unwrap();
    assert_eq!(
        queued.latest_version_id.as_deref(),
        Some(v2.version_id.as_str())
    );
    assert_eq!(queued.latest_version_number, Some(2));

    // So does the deletion queue.
    expect(
        w.admin
            .post_json(
                &format!(
                    "/admin/api/skills/{}/versions/{}/reject",
                    v3.skill_id, v3.version_id
                ),
                &AdminStateTransitionRequest {
                    version: queued.version,
                    reason: Some("no".into()),
                },
            )
            .await,
        StatusCode::OK,
    );
    expect(
        w.alice
            .post_json(
                &format!("/v1/synapse-lab/skills/{}/deletion-requests", v1.skill_id),
                &SkillDeletionRequestCreate {
                    reason: "cleanup".into(),
                },
            )
            .await,
        StatusCode::CREATED,
    );
    let deletions: AdminSkillDeletionRequestListResponse = expect(
        w.admin.get("/admin/api/approvals/skill-deletions").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(deletions.items[0].latest_version_number, Some(2));
}

/// TEST-SKL-007: share links are gone (ADR-0022). Their app and admin routes answer the unified
/// `404 not_found`, for every method, and neither skill detail carries a `shares` field.
#[tokio::test]
async fn test_skl_007_share_links_are_removed() {
    let w = world().await;
    let v1 = publish_approved(&w, &w.alice, "corp.linkless", None).await;

    let app = [
        w.alice
            .post_json(
                &format!("/v1/synapse-lab/skills/{}/shares", v1.skill_id),
                &json!({}),
            )
            .await,
        w.bob.get("/v1/synapse-lab/skill-shares/shr_any").await,
        w.alice.delete("/v1/synapse-lab/skill-shares/shr_any").await,
    ];
    let admin = [
        w.admin.get("/admin/api/skill-shares").await,
        w.admin.get("/admin/api/skill-shares/summary").await,
        w.admin
            .delete_json(
                "/admin/api/skill-shares/shr_any",
                &json!({ "version": 1, "reason": "gone" }),
            )
            .await,
    ];
    for resp in app.into_iter().chain(admin) {
        refused(resp, StatusCode::NOT_FOUND, "not_found");
    }

    let detail_json: serde_json::Value = expect(
        w.alice
            .get(&format!("/v1/synapse-lab/skills/{}", v1.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(detail_json.get("shares").is_none());
    let admin_json: serde_json::Value = expect(
        w.admin
            .get(&format!("/admin/api/skills/{}", v1.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(admin_json.get("shares").is_none());
    assert!(admin_json.get("versions").is_some());
}

/// TEST-SKL-008: the admin skill list and summary hold the skills that have had an approved
/// version when asked for `managed=true`; a skill still waiting for its first approval is decided
/// on the approval screen only (ADR-0039).
#[tokio::test]
async fn test_skl_008_managed_skill_list_and_summary() {
    let w = world().await;
    let alpha = publish_approved(&w, &w.alice, "corp.alpha", None).await;
    // Waiting for its first approval: not managed yet.
    let beta = publish(&w, &w.alice, "corp.beta", None).await;
    // Approved once, with a second version still waiting: managed.
    let gamma = publish_approved(&w, &w.bob, "corp.gamma", None).await;
    publish(&w, &w.bob, "corp.gamma", Some(&gamma.skill_id)).await;

    let names = |list: AdminSkillListResponse| -> Vec<String> {
        let mut names: Vec<String> = list.items.into_iter().map(|s| s.name).collect();
        names.sort_unstable();
        names
    };
    let all: AdminSkillListResponse =
        expect(w.admin.get("/admin/api/skills").await, StatusCode::OK).json();
    assert_eq!(all.total, 3);
    let managed: AdminSkillListResponse = expect(
        w.admin.get("/admin/api/skills?managed=true").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(managed.total, 2);
    assert_eq!(names(managed), ["corp.alpha", "corp.gamma"]);
    assert!(
        !all.items.iter().all(|s| s.id != beta.skill_id),
        "the list without `managed` still holds the pending skill"
    );

    let summary: AdminSkillCountsResponse = expect(
        w.admin.get("/admin/api/skills/summary").await,
        StatusCode::OK,
    )
    .json();
    // Two managed skills, both with an active version; their three versions, none blocked.
    assert_eq!(
        (
            summary.total,
            summary.approved,
            summary.versions,
            summary.blocked_versions
        ),
        (2, 2, 3, 0)
    );

    // Blocking the only approved version leaves the skill managed but not active.
    let detail: AdminSkillDetailResponse = w
        .admin
        .get(&format!("/admin/api/skills/{}", alpha.skill_id))
        .await
        .json();
    let version = detail
        .versions
        .iter()
        .find(|v| v.id == alpha.version_id)
        .unwrap()
        .version;
    expect(
        w.admin
            .post_json(
                &format!(
                    "/admin/api/skills/{}/versions/{}/block",
                    alpha.skill_id, alpha.version_id
                ),
                &AdminStateTransitionRequest {
                    version,
                    reason: Some("test".into()),
                },
            )
            .await,
        StatusCode::OK,
    );
    let after: AdminSkillCountsResponse = expect(
        w.admin.get("/admin/api/skills/summary").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(
        (after.total, after.approved, after.blocked_versions),
        (2, 1, 1)
    );
}
