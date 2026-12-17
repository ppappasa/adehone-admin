//! Secret scan at finalization and automatic rejection (`docs/skill-registry-design.md` 5.12,
//! ADR-0021).
//!
//! The "secrets" below are made up at run time from pieces, so no source file holds a string a
//! scanner would flag, and none is a real credential.

use http::StatusCode;
use serde_json::Value;
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, collect_blob_files, setup_admin_and_users,
    ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_domain::Clock;
use synapse_lab_skill_package::sha256_hex;

const DAY: i64 = 86_400;
const SCRIPT_PATH: &str = "skills/corp-review/scripts/check.sh";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
    bob: TestClient,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser { session: a, .. } = alice;
    let ActiveUser { session: b, .. } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        bob: server.client().with_bearer(b.access_token),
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

/// A script whose third line holds `secret`.
fn script_with(secret: &str) -> String {
    format!("#!/bin/sh\n# helper\nexport VALUE={secret}\necho done\n")
}

fn fake_secrets() -> Vec<(&'static str, &'static str, String)> {
    let alnum = |n: usize| {
        "aB3dE6gH9jK2mN5pQ8sT1vW4xY7zC0eF3hJ6"
            .chars()
            .cycle()
            .take(n)
            .collect::<String>()
    };
    vec![
        (
            "private_key_block",
            "개인 키 블록",
            format!("-----BEGIN {} PRIVATE KEY-----", "RSA"),
        ),
        (
            "aws_access_key_id",
            "AWS 액세스 키 ID",
            format!("AKIA{}", "IOSFODNN7EXAMPLE"),
        ),
        ("github_token", "GitHub 토큰", format!("ghp_{}", alnum(36))),
        (
            "slack_token",
            "Slack 토큰",
            format!("xoxb-{}", "123456789012-abcdefghij"),
        ),
        (
            "google_api_key",
            "Google API 키",
            format!("AIza{}", alnum(35)),
        ),
        (
            "anthropic_api_key",
            "Anthropic API 키",
            format!("sk-ant-{}", alnum(24)),
        ),
        (
            "model_api_key",
            "모델 API 키 (sk-)",
            format!("sk-{}", alnum(40)),
        ),
    ]
}

async fn reserve(
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
) -> SkillUploadReserveResponse {
    expect(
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
    .json()
}

/// Uploads a bundle whose script is `script` and returns the finalize response.
async fn finalize(
    w: &World,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
    script: &str,
) -> (SkillUploadReserveResponse, TestResponse) {
    w.server.clock.advance(1);
    let reservation = reserve(client, name, skill_id).await;
    let archive =
        build_valid_bundle_archive(&reservation.skill_id, &reservation.version_id, name, script);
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
    let resp = client
        .post_json(
            &format!(
                "/v1/synapse-lab/skills/uploads/{}/finalize",
                reservation.upload_id
            ),
            &SkillUploadFinalizeRequest {
                archive_sha256: sha256_hex(&archive),
                compressed_bytes: archive.len() as u64,
                release_notes: None,
            },
        )
        .await;
    (reservation, resp)
}

async fn finalized(
    w: &World,
    client: &TestClient,
    name: &str,
    skill_id: Option<&str>,
    script: &str,
) -> (SkillUploadReserveResponse, SkillVersionDto) {
    let (reservation, resp) = finalize(w, client, name, skill_id, script).await;
    (reservation, expect(resp, StatusCode::OK).json())
}

/// TEST-SCN-001: each built-in rule rejects a bundle at finalization, naming rule, file and line;
/// look-alikes that are not secrets pass and become pending.
#[tokio::test]
async fn test_scn_001_built_in_rules_reject_and_lookalikes_pass() {
    let w = world().await;
    for (i, (rule_id, rule_name, secret)) in fake_secrets().into_iter().enumerate() {
        let name = format!("corp.scan{i}");
        let (_, resp) = finalize(&w, &w.alice, &name, None, &script_with(&secret)).await;
        let text = String::from_utf8_lossy(&resp.body).into_owned();
        assert!(
            !text.contains(&secret),
            "{rule_id}: the value must not come back"
        );
        let version: SkillVersionDto = expect(resp, StatusCode::OK).json();
        assert_eq!(version.status, ApiSkillVersionStatus::Rejected, "{rule_id}");
        let rejection = version.auto_rejection.as_ref().expect(rule_id);
        assert_eq!(rejection.code, "secret_detected");
        assert_eq!(rejection.rules_version, 1);
        assert_eq!(rejection.total_findings, 1, "{rule_id}");
        let finding = &rejection.findings[0];
        assert_eq!(
            (
                finding.rule_id.as_str(),
                finding.rule_name.as_str(),
                finding.path.as_str(),
                finding.line
            ),
            (rule_id, rule_name, SCRIPT_PATH, 3)
        );
        let reason = version.rejection_reason.as_deref().unwrap();
        assert!(reason.contains(rule_name) && reason.contains(":3") && !reason.contains(&secret));
    }

    // Not secrets: assignments and addresses are out of scope, and short or partial strings do
    // not match the formats.
    let lookalikes = [
        "password=changeme".to_owned(),
        "HOST=10.0.0.1".to_owned(),
        format!("AKIA{}", "SHORT"),
        format!("sk-{}", "short"),
        format!("ghp_{}", "tooshort"),
        "-----BEGIN CERTIFICATE-----".to_owned(),
    ];
    for (i, value) in lookalikes.iter().enumerate() {
        let (_, version) = finalized(
            &w,
            &w.alice,
            &format!("corp.ok{i}"),
            None,
            &script_with(value),
        )
        .await;
        assert_eq!(version.status, ApiSkillVersionStatus::Pending, "{value}");
        assert!(version.auto_rejection.is_none());
    }
}

fn database_bytes(w: &World) -> Vec<u8> {
    let dir = w.server.blob_dir.parent().unwrap();
    let mut bytes = Vec::new();
    for name in ["contract-test.sqlite", "contract-test.sqlite-wal"] {
        if let Ok(data) = std::fs::read(dir.join(name)) {
            bytes.extend(data);
        }
    }
    bytes
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

async fn count(w: &World, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&w.server.db)
        .await
        .unwrap()
}

/// TEST-SCN-002: a rejection stores no content and no value anywhere, records state, history,
/// audit and notification together, stays out of the queue, does not block a new upload, and is
/// cleaned up by retention.
#[tokio::test]
async fn test_scn_002_records_without_content_or_value() {
    let w = world().await;
    let secret = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    let blobs_before = collect_blob_files(&w.server.blob_dir).len();

    let (r, version) = finalized(&w, &w.alice, "corp.leaky", None, &script_with(&secret)).await;
    assert_eq!(version.status, ApiSkillVersionStatus::Rejected);
    // Neither the staged upload nor a final ciphertext is left.
    assert_eq!(collect_blob_files(&w.server.blob_dir).len(), blobs_before);
    let row: (String, String, Option<String>, Option<String>, String, Option<String>) = sqlx::query_as(
        "SELECT status, blob_sha256, reject_source, scan_findings_json, wrapped_key_json, closed_at \
         FROM skill_versions WHERE id = ?",
    )
    .bind(&r.version_id)
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(row.0, "REJECTED");
    assert_eq!(row.1, "");
    assert_eq!(row.2.as_deref(), Some("system"));
    assert!(row.3.as_deref().unwrap().contains("aws_access_key_id"));
    assert!(row.5.is_some(), "the retention period starts at rejection");

    // History: the request, then the system's rejection without an actor.
    let history: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT action, actor_id FROM skill_review_history WHERE version_id = ? ORDER BY rowid",
    )
    .bind(&r.version_id)
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].0, "REQUESTED");
    assert_eq!(history[1], ("AUTO_REJECTED".to_owned(), None));

    // Audit: the system acts, naming rules and counts only.
    let audit: (Option<String>, String) = sqlx::query_as(
        "SELECT actor_id, metadata_json FROM audit_logs WHERE action = 'skill.version_auto_reject'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audit.0, None);
    let meta: Value = serde_json::from_str(&audit.1).unwrap();
    assert_eq!(meta["ruleIds"][0], "aws_access_key_id");
    assert_eq!(meta["totalFindings"], 1);
    assert_eq!(meta["rulesVersion"], 1);

    // Notification for the publisher: where, never what.
    let notices = expect(
        w.alice.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items;
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, "skill.version_rejected");
    assert!(notices[0].body.contains("AWS 액세스 키 ID") && notices[0].body.contains(SCRIPT_PATH));
    assert_eq!(
        notices[0].reference.as_ref().unwrap().version_id.as_deref(),
        Some(r.version_id.as_str())
    );

    // The value is nowhere: not in the database file or its log, and not in any response.
    let database = database_bytes(&w);
    assert!(
        contains(&database, "corp.leaky"),
        "the search must be able to see the data"
    );
    assert!(!contains(&database, &secret));
    let mut responses = vec![
        w.alice
            .get(&format!("/v1/synapse-lab/skills/{}", r.skill_id))
            .await,
        w.alice.get("/v1/synapse-lab/notifications").await,
        w.admin
            .get(&format!("/admin/api/skills/{}", r.skill_id))
            .await,
        w.admin.get("/admin/api/audit-logs").await,
        w.admin.get("/admin/api/approvals/history").await,
    ];
    responses.push(w.alice.get("/v1/synapse-lab/skills?mine=true").await);
    for resp in responses {
        let text = String::from_utf8_lossy(&resp.body).into_owned();
        assert!(
            !text.contains(&secret),
            "a response holds the value: {text}"
        );
    }
    // The publisher sees the findings in "my skill"; the content is gone for everyone.
    let detail: SkillDetailResponse = expect(
        w.alice
            .get(&format!("/v1/synapse-lab/skills/{}", r.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(
        detail.versions[0].auto_rejection.as_ref().unwrap().findings[0].line,
        3
    );
    let admin_files = w
        .admin
        .get(&format!(
            "/admin/api/skills/{}/versions/{}/files?skill=corp-review&path=SKILL.md",
            r.skill_id, r.version_id
        ))
        .await;
    assert_eq!(admin_files.status, StatusCode::NOT_FOUND);

    // Not in the approval queue or its count, and no waiting version blocks the next upload.
    let queue: AdminSkillReviewListResponse = expect(
        w.admin.get("/admin/api/approvals/skills").await,
        StatusCode::OK,
    )
    .json();
    assert!(queue.items.is_empty());
    let summary: Value = expect(
        w.admin.get("/admin/api/approvals/summary").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(summary["pendingSkills"], 0);
    let (_, fixed) = finalized(
        &w,
        &w.alice,
        "corp.leaky",
        Some(&r.skill_id),
        &script_with("none"),
    )
    .await;
    assert_eq!(fixed.status, ApiSkillVersionStatus::Pending);

    // A backup skips the version that has no ciphertext and holds no value either.
    let dest = tempfile::tempdir().unwrap();
    let target = dest.path().join("backup");
    synapse_lab_api::backup::create_backup(
        &w.server.db,
        &w.server.blob_dir,
        &target,
        w.server.clock.now_unix(),
    )
    .await
    .expect("a backup with a version that was rejected by the scan");
    synapse_lab_api::backup::verify_backup(&target).expect("the backup verifies");
    for file in collect_blob_files(&target) {
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !contains(&bytes, &secret),
            "{} holds the value",
            file.display()
        );
    }

    // Retention removes the rejected version like any other rejected one, without ciphertext.
    w.server.clock.advance(91 * DAY);
    let report = w.server.run_retention().await;
    assert!(report.skill_versions_deleted >= 1);
    assert_eq!(
        count(
            &w,
            &format!(
                "SELECT COUNT(*) FROM skill_versions WHERE id = '{}'",
                r.version_id
            )
        )
        .await,
        0
    );
}

/// TEST-SCN-003: for a contribution the system rejects, only the publisher hears of it and the
/// administrator history shows the system as the actor; the rules come from the table.
#[tokio::test]
async fn test_scn_003_contribution_history_and_rule_table() {
    let w = world().await;
    let (a, _) = finalized(&w, &w.alice, "corp.guard", None, &script_with("clean")).await;
    w.server.clock.advance(1);
    approve_version(&w.admin, &a.skill_id, &a.version_id).await;
    sqlx::query("UPDATE skills SET contribution_policy = 'open' WHERE id = ?")
        .bind(&a.skill_id)
        .execute(&w.server.db)
        .await
        .unwrap();

    let secret = format!("xoxb-{}", "123456789012-abcdefghij");
    let (c, version) = finalized(
        &w,
        &w.bob,
        "corp.guard",
        Some(&a.skill_id),
        &script_with(&secret),
    )
    .await;
    assert_eq!(version.status, ApiSkillVersionStatus::Rejected);

    // The owner learns nothing and sees nothing; the contributor is told.
    let owner_detail: SkillDetailResponse = expect(
        w.alice
            .get(&format!("/v1/synapse-lab/skills/{}", a.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(owner_detail.versions.len(), 1);
    let owner_notices = expect(
        w.alice.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items;
    // Only the approval of Alice's own first version, nothing about Bob's rejected one.
    assert!(owner_notices
        .iter()
        .all(|n| n.kind == "skill.version_approved"
            && n.reference.as_ref().and_then(|r| r.version_id.as_deref())
                != Some(version.id.as_str())));
    let bob_notices = expect(
        w.bob.get("/v1/synapse-lab/notifications").await,
        StatusCode::OK,
    )
    .json::<NotificationListResponse>()
    .items;
    assert_eq!(bob_notices.len(), 1);

    // The console: source, findings, and a history entry from the system.
    let admin_view: AdminSkillDetailResponse = expect(
        w.admin
            .get(&format!("/admin/api/skills/{}", a.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    let rejected = admin_view
        .versions
        .iter()
        .find(|v| v.id == c.version_id)
        .unwrap();
    assert_eq!(rejected.reject_source, Some(ApiRejectSource::System));
    assert_eq!(
        rejected.auto_rejection.as_ref().unwrap().findings[0].rule_id,
        "slack_token"
    );
    let history: ApprovalHistoryListResponse = expect(
        w.admin
            .get("/admin/api/approvals/history?action=AUTO_REJECTED")
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(history.total, 1);
    let item = &history.items[0];
    assert_eq!(item.action, ApiApprovalAction::AutoRejected);
    assert!(item.actor_id.is_none() && item.actor_login_id.is_none());
    assert_eq!(item.publisher_login_id.as_deref(), Some("bob.dev"));
    assert_eq!(item.target_name.as_deref(), Some("corp.guard"));

    // The rule table drives the scan: a rule set to `off` is skipped, and the rule set version
    // that is applied is the one reported.
    sqlx::query("UPDATE secret_scan_rules SET action = 'off' WHERE id = 'slack_token'")
        .execute(&w.server.db)
        .await
        .unwrap();
    let (_, passed) = finalized(
        &w,
        &w.bob,
        "corp.guard",
        Some(&a.skill_id),
        &script_with(&secret),
    )
    .await;
    assert_eq!(passed.status, ApiSkillVersionStatus::Pending);
    sqlx::query("UPDATE policies SET version = 4 WHERE key = 'secret_scan_rules'")
        .execute(&w.server.db)
        .await
        .unwrap();
    expect(
        w.bob
            .post_json(
                &format!(
                    "/v1/synapse-lab/skills/{}/versions/{}/withdraw",
                    a.skill_id, passed.id
                ),
                &serde_json::json!({}),
            )
            .await,
        StatusCode::OK,
    );
    let key = format!("AKIA{}", "IOSFODNN7EXAMPLE");
    let (_, again) = finalized(
        &w,
        &w.bob,
        "corp.guard",
        Some(&a.skill_id),
        &script_with(&key),
    )
    .await;
    assert_eq!(again.auto_rejection.unwrap().rules_version, 4);
}
