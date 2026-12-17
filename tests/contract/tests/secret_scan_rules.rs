//! Secret scan rule management, the `WARN` action, allow-lists, the rule test and the scan time
//! budget (`docs/skill-registry-design.md` 5.13, S7, ADR-0021).
//!
//! The "secrets" below are made up at run time from pieces, so no source file holds a string a
//! scanner would flag, and none is a real credential.

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_contract_tests::skill_fixtures::{
    approve_version, build_valid_bundle_archive, setup_admin_and_users, ActiveUser,
};
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};
use synapse_lab_skill_package::sha256_hex;

const RULES: &str = "/admin/api/secret-scan/rules";
const TEST: &str = "/admin/api/secret-scan/test";
const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
const BOB_PASSWORD: &str = "BobSkillPass!2026";
const SCRIPT_PATH: &str = "skills/corp-review/scripts/check.sh";

struct World {
    server: TestServer,
    admin: TestClient,
    alice: TestClient,
}

async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, _bob) = setup_admin_and_users(&server).await;
    let ActiveUser { session: a, .. } = alice;
    World {
        alice: server.client().with_bearer(a.access_token),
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
    let body: Value = expect(resp, status).json();
    assert_eq!(body["code"], code, "{body}");
}

fn aws_key(tail: &str) -> String {
    format!("AKIA{tail}")
}

fn script_with(line: &str) -> String {
    format!("#!/bin/sh\n# helper\nexport VALUE={line}\necho done\n")
}

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = expect(
        server
            .client()
            .post_json(
                "/admin/api/auth/login",
                &AdminLoginRequest {
                    login_id: login_id.into(),
                    password: password.into(),
                },
            )
            .await,
        StatusCode::OK,
    );
    let cookie = resp.extract_cookie_pair().expect("cookie pair");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// Bob becomes a skill administrator only.
async fn skill_admin(w: &World) -> TestClient {
    sqlx::query(
        "INSERT INTO admin_roles (user_id, role, granted_at) \
         SELECT id, 'SKILL_ADMIN', '2026-12-01T00:00:00Z' FROM users WHERE login_id = 'bob.dev'",
    )
    .execute(&w.server.db)
    .await
    .unwrap();
    console_login(&w.server, "bob.dev", BOB_PASSWORD).await
}

async fn reauth(admin: &TestClient) {
    expect(
        admin
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: ADMIN_PASSWORD.into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
}

async fn rules(client: &TestClient) -> SecretScanRuleListResponse {
    expect(client.get(RULES).await, StatusCode::OK).json()
}

async fn rule(client: &TestClient, id: &str) -> SecretScanRuleDto {
    rules(client)
        .await
        .items
        .into_iter()
        .find(|r| r.id == id)
        .expect(id)
}

fn create_body(name: &str, pattern: &str) -> SecretScanRuleCreateRequest {
    SecretScanRuleCreateRequest {
        name: name.into(),
        pattern: pattern.into(),
        match_type: None,
        case_insensitive: None,
        description: None,
        action: None,
        allow: vec![],
        reason: "사내 규칙".into(),
    }
}

async fn create(admin: &TestClient, body: &SecretScanRuleCreateRequest) -> SecretScanRuleDto {
    expect(admin.post_json(RULES, body).await, StatusCode::CREATED).json()
}

fn update(version: i64) -> SecretScanRuleUpdateRequest {
    SecretScanRuleUpdateRequest {
        version,
        reason: "조정".into(),
        name: None,
        pattern: None,
        match_type: None,
        case_insensitive: None,
        description: None,
        action: None,
        allow: None,
    }
}

async fn patch(admin: &TestClient, id: &str, body: &SecretScanRuleUpdateRequest) -> TestResponse {
    admin.patch_json(&format!("{RULES}/{id}"), body).await
}

/// Changes a rule's action and allow-list, reading its current version first.
async fn set_rule(
    admin: &TestClient,
    id: &str,
    action: ApiSecretScanAction,
    allow: Vec<SecretScanAllowEntryDto>,
) {
    let current = rule(admin, id).await;
    let mut body = update(current.version);
    if current.action != action {
        body.action = Some(action);
    }
    if current.allow != allow {
        body.allow = Some(allow);
    }
    if body.action.is_some() || body.allow.is_some() {
        expect(patch(admin, id, &body).await, StatusCode::OK);
    }
}

async fn audits(w: &World, action: &str) -> Vec<Value> {
    let rows: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT metadata_json FROM audit_logs WHERE action = ? ORDER BY created_at, rowid",
    )
    .bind(action)
    .fetch_all(&w.server.db)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(m,)| serde_json::from_str(&m.unwrap_or_default()).unwrap_or(Value::Null))
        .collect()
}

struct Upload {
    reservation: SkillUploadReserveResponse,
    finalize: SkillUploadFinalizeRequest,
}

impl Upload {
    fn path(&self) -> String {
        format!(
            "/v1/synapse-lab/skills/uploads/{}/finalize",
            self.reservation.upload_id
        )
    }
}

/// Reserves and uploads a bundle whose script is `script`, ready to finalize.
async fn upload(w: &World, name: &str, script: &str) -> Upload {
    w.server.clock.advance(1);
    let reservation: SkillUploadReserveResponse = expect(
        w.alice
            .post_json(
                "/v1/synapse-lab/skills/uploads",
                &SkillUploadReserveRequest {
                    name: name.into(),
                    ..Default::default()
                },
            )
            .await,
        StatusCode::CREATED,
    )
    .json();
    let archive =
        build_valid_bundle_archive(&reservation.skill_id, &reservation.version_id, name, script);
    expect(
        w.alice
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
    Upload {
        finalize: SkillUploadFinalizeRequest {
            archive_sha256: sha256_hex(&archive),
            compressed_bytes: archive.len() as u64,
            release_notes: None,
        },
        reservation,
    }
}

async fn finalized(w: &World, name: &str, script: &str) -> SkillVersionDto {
    let up = upload(w, name, script).await;
    expect(
        w.alice.post_json(&up.path(), &up.finalize).await,
        StatusCode::OK,
    )
    .json()
}

/// TEST-SCR-001: the rule list and its changes. `SYSTEM_ADMIN` changes rules with a reason and
/// recent re-authentication, `SKILL_ADMIN` only reads; built-in rules keep their definition;
/// patterns are validated; every change grows the rule set version and is audited with the
/// values before and after; at most 100 rules exist.
#[tokio::test]
async fn test_scr_001_rule_management_and_permissions() {
    let w = world().await;
    let list = rules(&w.admin).await;
    assert_eq!((list.rules_version, list.max_rules), (1, 100));
    assert_eq!(list.items.len(), 7);
    assert!(list
        .items
        .iter()
        .all(|r| r.kind == ApiSecretScanRuleKind::Builtin
            && r.match_type == ApiSecretScanMatchType::Regex
            && !r.case_insensitive
            && r.action == ApiSecretScanAction::Reject
            && r.allow.is_empty()));

    // A custom rule gets the defaults: text as typed, any case, warn.
    let custom = create(&w.admin, &create_body("사내 도메인", "intra.corp.example")).await;
    assert!(custom.id.starts_with("custom_"));
    assert_eq!(
        (
            custom.kind,
            custom.match_type,
            custom.case_insensitive,
            custom.action
        ),
        (
            ApiSecretScanRuleKind::Custom,
            ApiSecretScanMatchType::Text,
            true,
            ApiSecretScanAction::Warn
        )
    );
    assert_eq!(custom.updated_by_login_id.as_deref(), Some("sysadmin"));
    let list = rules(&w.admin).await;
    assert_eq!(list.rules_version, 2);
    assert_eq!(
        list.items.last().unwrap().id,
        custom.id,
        "custom rules come last"
    );
    let created = audits(&w, "scan_rule.create").await;
    assert_eq!(created.len(), 1);
    assert_eq!(created[0]["reason"], "사내 규칙");
    assert_eq!(created[0]["rulesVersion"], 2);
    assert_eq!(created[0]["after"]["pattern"], "intra.corp.example");
    assert_eq!(created[0]["before"], Value::Null);

    // Patterns the linear-time engine refuses, or that match empty text.
    for pattern in ["(?=x)", "(a)\\1", "x*"] {
        let mut body = create_body("bad", pattern);
        body.match_type = Some(ApiSecretScanMatchType::Regex);
        refused(
            w.admin.post_json(RULES, &body).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_pattern",
        );
    }
    let mut no_reason = create_body("x", "y");
    no_reason.reason = " ".into();
    refused(
        w.admin.post_json(RULES, &no_reason).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );

    // Built-in rules: definition fixed, action and allow-list adjustable.
    let aws = rule(&w.admin, "aws_access_key_id").await;
    let mut rename = update(aws.version);
    rename.name = Some("바꾼 이름".into());
    refused(
        patch(&w.admin, &aws.id, &rename).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "builtin_rule_readonly",
    );
    refused(
        w.admin
            .delete_json(
                &format!("{RULES}/{}", aws.id),
                &SecretScanRuleDeleteRequest {
                    version: aws.version,
                    reason: "삭제".into(),
                },
            )
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "builtin_rule_readonly",
    );
    refused(
        patch(&w.admin, &aws.id, &update(aws.version)).await,
        StatusCode::BAD_REQUEST,
        "validation_error",
    );
    let mut off = update(aws.version);
    off.action = Some(ApiSecretScanAction::Off);
    let changed: SecretScanRuleDto =
        expect(patch(&w.admin, &aws.id, &off).await, StatusCode::OK).json();
    assert_eq!(
        (changed.action, changed.version),
        (ApiSecretScanAction::Off, aws.version + 1)
    );
    refused(
        patch(&w.admin, &aws.id, &off).await,
        StatusCode::CONFLICT,
        "version_conflict",
    );
    let action_changes = audits(&w, "scan_rule.action_change").await;
    assert_eq!(action_changes.len(), 1);
    assert_eq!(action_changes[0]["before"]["action"], "REJECT");
    assert_eq!(action_changes[0]["after"]["action"], "OFF");
    assert_eq!(rules(&w.admin).await.rules_version, 3);

    // One request changing the definition and the allow-list leaves one entry per kind.
    let mut both = update(custom.version);
    both.pattern = Some("intra.corp.test".into());
    both.allow = Some(vec![SecretScanAllowEntryDto {
        kind: ApiSecretScanAllowKind::Path,
        value: "skills/*/docs/**".into(),
    }]);
    let custom: SecretScanRuleDto =
        expect(patch(&w.admin, &custom.id, &both).await, StatusCode::OK).json();
    let updates = audits(&w, "scan_rule.update").await;
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0]["before"]["pattern"], "intra.corp.example");
    assert_eq!(updates[0]["after"]["pattern"], "intra.corp.test");
    assert_eq!(audits(&w, "scan_rule.allowlist_change").await.len(), 1);
    assert_eq!(audits(&w, "scan_rule.enable").await.len(), 0);

    // SKILL_ADMIN reads and tries, but does not change.
    let bob = skill_admin(&w).await;
    assert_eq!(rules(&bob).await.items.len(), 8);
    expect(
        bob.post_json(TEST, &json!({ "pattern": "a+", "sample": "aa" }))
            .await,
        StatusCode::OK,
    );
    refused(
        bob.post_json(RULES, &create_body("x", "y")).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );
    refused(
        patch(&bob, &custom.id, &update(custom.version)).await,
        StatusCode::FORBIDDEN,
        "forbidden",
    );

    // A change needs a recent re-authentication.
    w.server.clock.advance(301);
    refused(
        w.admin.post_json(RULES, &create_body("x", "y")).await,
        StatusCode::FORBIDDEN,
        "reauth_required",
    );
    reauth(&w.admin).await;

    // Deleting a custom rule.
    expect(
        w.admin
            .delete_json(
                &format!("{RULES}/{}", custom.id),
                &SecretScanRuleDeleteRequest {
                    version: custom.version,
                    reason: "정리".into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
    let deleted = audits(&w, "scan_rule.delete").await;
    assert_eq!(deleted[0]["before"]["id"], custom.id);
    let list = rules(&w.admin).await;
    assert_eq!((list.items.len(), list.rules_version), (7, 5));

    // At most 100 rules, built-in rules included.
    for i in 0..93 {
        sqlx::query(
            "INSERT INTO secret_scan_rules (id, name, kind, pattern, match_type, action, \
             created_at, updated_at) VALUES (?, 'n', 'custom', 'p', 'text', 'off', 't', 't')",
        )
        .bind(format!("custom_fill{i}"))
        .execute(&w.server.db)
        .await
        .unwrap();
    }
    refused(
        w.admin.post_json(RULES, &create_body("101", "y")).await,
        StatusCode::CONFLICT,
        "rule_limit_reached",
    );
}

/// TEST-SCR-002: at finalization, `REJECT` rejects, `WARN` leaves the version pending with
/// warnings for its publisher and the approver, `OFF` ignores, allow-lists drop findings, and text
/// rules are literal. Rule changes apply to later finalizations only.
#[tokio::test]
async fn test_scr_002_actions_allow_lists_and_warnings() {
    let w = world().await;

    // WARN: pending, with the warnings for the publisher and the approver.
    let warn = create(&w.admin, &create_body("비밀번호 대입", "password=")).await;
    let version = finalized(&w, "corp.warn", &script_with("PASSWORD=changeme")).await;
    assert_eq!(version.status, ApiSkillVersionStatus::Pending);
    assert!(version.auto_rejection.is_none());
    let warnings = version.scan_warnings.as_ref().expect("warnings");
    assert_eq!((warnings.rules_version, warnings.total_findings), (2, 1));
    let finding = &warnings.findings[0];
    assert_eq!(
        (
            finding.rule_id.as_str(),
            finding.rule_name.as_str(),
            finding.path.as_str(),
            finding.line
        ),
        (warn.id.as_str(), "비밀번호 대입", SCRIPT_PATH, 3)
    );
    let detail: SkillDetailResponse = expect(
        w.alice
            .get(&format!("/v1/synapse-lab/skills/{}", version.skill_id))
            .await,
        StatusCode::OK,
    )
    .json();
    assert!(detail.versions[0].scan_warnings.is_some());
    let queue: AdminSkillReviewListResponse = expect(
        w.admin.get("/admin/api/approvals/skills").await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(queue.items[0].scan_warning_count, 1);
    let admin_detail: AdminSkillDetailResponse = w
        .admin
        .get(&format!("/admin/api/skills/{}", version.skill_id))
        .await
        .json();
    assert_eq!(
        admin_detail.versions[0]
            .scan_warnings
            .as_ref()
            .unwrap()
            .findings[0]
            .rule_id,
        warn.id
    );
    assert!(admin_detail.versions[0].auto_rejection.is_none());

    // Approved: the publisher no longer sees the warnings; the administrator still does.
    approve_version(&w.admin, &version.skill_id, &version.id).await;
    let detail: SkillDetailResponse = w
        .alice
        .get(&format!("/v1/synapse-lab/skills/{}", version.skill_id))
        .await
        .json();
    assert!(detail.versions[0].scan_warnings.is_none());
    let admin_detail: AdminSkillDetailResponse = w
        .admin
        .get(&format!("/admin/api/skills/{}", version.skill_id))
        .await
        .json();
    assert!(admin_detail.versions[0].scan_warnings.is_some());

    // REJECT and WARN together: rejected, with the rejecting findings only.
    let both = finalized(
        &w,
        "corp.both",
        &format!(
            "#!/bin/sh\npassword=x\nexport K={}\n",
            aws_key("IOSFODNN7EXAMPLE")
        ),
    )
    .await;
    assert_eq!(both.status, ApiSkillVersionStatus::Rejected);
    let rejection = both.auto_rejection.as_ref().unwrap();
    assert_eq!(rejection.total_findings, 1);
    assert_eq!(rejection.findings[0].rule_id, "aws_access_key_id");
    assert!(both.scan_warnings.is_none());

    // The WARN rule made REJECT now rejects; the earlier pending-then-approved version stays.
    set_rule(&w.admin, &warn.id, ApiSecretScanAction::Reject, vec![]).await;
    let rejected = finalized(&w, "corp.strict", &script_with("password=1")).await;
    assert_eq!(rejected.status, ApiSkillVersionStatus::Rejected);
    assert_eq!(rejected.auto_rejection.as_ref().unwrap().rules_version, 3);
    assert!(rejected
        .rejection_reason
        .as_deref()
        .unwrap()
        .contains("비밀번호 대입"));
    let (status,): (String,) = sqlx::query_as("SELECT status FROM skill_versions WHERE id = ?")
        .bind(&version.id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(status, "ACTIVE", "existing versions are not re-scanned");
    set_rule(&w.admin, &warn.id, ApiSecretScanAction::Off, vec![]).await;

    // OFF: a built-in rule switched off lets its format through.
    let key = aws_key("IOSFODNN7EXAMPLE");
    set_rule(
        &w.admin,
        "aws_access_key_id",
        ApiSecretScanAction::Off,
        vec![],
    )
    .await;
    let off = finalized(&w, "corp.off", &script_with(&key)).await;
    assert_eq!(off.status, ApiSkillVersionStatus::Pending);
    assert!(off.scan_warnings.is_none());

    // Allow-lists: an exact value, then a path glob.
    let other = aws_key("ABCDEFGHIJKLMNOP");
    let value = vec![SecretScanAllowEntryDto {
        kind: ApiSecretScanAllowKind::Value,
        value: key.clone(),
    }];
    set_rule(
        &w.admin,
        "aws_access_key_id",
        ApiSecretScanAction::Reject,
        value,
    )
    .await;
    let allowed = finalized(&w, "corp.allow", &script_with(&key)).await;
    assert_eq!(allowed.status, ApiSkillVersionStatus::Pending);
    let caught = finalized(&w, "corp.caught", &script_with(&other)).await;
    assert_eq!(caught.status, ApiSkillVersionStatus::Rejected);
    let path = vec![SecretScanAllowEntryDto {
        kind: ApiSecretScanAllowKind::Path,
        value: "skills/*/scripts/**".into(),
    }];
    set_rule(
        &w.admin,
        "aws_access_key_id",
        ApiSecretScanAction::Reject,
        path,
    )
    .await;
    let by_path = finalized(&w, "corp.bypath", &script_with(&other)).await;
    assert_eq!(by_path.status, ApiSkillVersionStatus::Pending);

    // Text rules are literal: `.` is a dot.
    let mut literal = create_body("점 포함", "a.b(");
    literal.action = Some(ApiSecretScanAction::Reject);
    create(&w.admin, &literal).await;
    let not_dot = finalized(&w, "corp.literal", &script_with("axb(")).await;
    assert_eq!(not_dot.status, ApiSkillVersionStatus::Pending);
    let dot = finalized(&w, "corp.dot", &script_with("A.B(")).await;
    assert_eq!(dot.status, ApiSkillVersionStatus::Rejected);
}

/// TEST-SCR-003: the rule test returns positions only and records nothing; a scan over its time
/// budget refuses the finalization with `503 secret_scan_timeout`, creates no version, is audited,
/// and the same upload finalizes once the scan fits.
#[tokio::test]
async fn test_scr_003_rule_test_and_scan_time_budget() {
    let w = world().await;
    let marker = "sample-marker-7Qz";
    let sample = format!("한글 {marker} KEY-123\nKEY-000 and KEY-999");
    let resp = expect(
        w.admin
            .post_json(
                TEST,
                &SecretScanTestRequest {
                    pattern: "KEY-[0-9]+".into(),
                    match_type: None,
                    case_insensitive: None,
                    allow: vec![SecretScanAllowEntryDto {
                        kind: ApiSecretScanAllowKind::Value,
                        value: "KEY-000".into(),
                    }],
                    sample: sample.clone(),
                    path: None,
                },
            )
            .await,
        StatusCode::OK,
    );
    let text = String::from_utf8_lossy(&resp.body).into_owned();
    assert!(
        !text.contains("KEY-") && !text.contains(marker),
        "positions only: {text}"
    );
    let result: SecretScanTestResponse = resp.json();
    let got: Vec<_> = result
        .matches
        .iter()
        .map(|m| (m.line, m.start, m.end, m.allowed))
        .collect();
    assert_eq!(
        got,
        [(1, 21, 28, false), (2, 0, 7, true), (2, 12, 19, false)]
    );
    assert!(!result.truncated);

    // Path allow-lists, case setting and limits.
    let resp: SecretScanTestResponse = expect(
        w.admin
            .post_json(
                TEST,
                &json!({
                    "pattern": "secret=", "matchType": "TEXT", "caseInsensitive": true,
                    "allow": [{ "kind": "PATH", "value": "**/docs/**" }],
                    "sample": "SECRET=1", "path": "skills/a/docs/x.md"
                }),
            )
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(resp.matches.len(), 1);
    assert!(resp.matches[0].allowed);
    let many: SecretScanTestResponse = expect(
        w.admin
            .post_json(TEST, &json!({ "pattern": "a", "sample": "a".repeat(300) }))
            .await,
        StatusCode::OK,
    )
    .json();
    assert_eq!((many.matches.len(), many.truncated), (200, true));
    refused(
        w.admin
            .post_json(
                TEST,
                &json!({ "pattern": "a", "sample": "a".repeat(64 * 1024 + 1) }),
            )
            .await,
        StatusCode::PAYLOAD_TOO_LARGE,
        "payload_too_large",
    );
    refused(
        w.admin
            .post_json(TEST, &json!({ "pattern": "(?<=a)b", "sample": "ab" }))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_pattern",
    );
    let (audited,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM audit_logs WHERE metadata_json LIKE ? OR action LIKE 'scan_rule.%'",
    )
    .bind(format!("%{marker}%"))
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(audited, 0, "trying a rule records nothing");

    // Time budget.
    let up = upload(&w, "corp.slow", &script_with("hello")).await;
    w.server.set_secret_scan_budget_ms(0);
    refused(
        w.alice.post_json(&up.path(), &up.finalize).await,
        StatusCode::SERVICE_UNAVAILABLE,
        "secret_scan_timeout",
    );
    let (versions,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM skill_versions WHERE id = ?")
        .bind(&up.reservation.version_id)
        .fetch_one(&w.server.db)
        .await
        .unwrap();
    assert_eq!(versions, 0, "no version is created");
    let (result, actor): (String, Option<String>) = sqlx::query_as(
        "SELECT result, actor_id FROM audit_logs WHERE action = 'skill.secret_scan_timeout'",
    )
    .fetch_one(&w.server.db)
    .await
    .unwrap();
    assert_eq!(result, "FAILURE");
    assert!(actor.is_some());
    w.server.set_secret_scan_budget_ms(5_000);
    let version: SkillVersionDto = expect(
        w.alice.post_json(&up.path(), &up.finalize).await,
        StatusCode::OK,
    )
    .json();
    assert_eq!(version.status, ApiSkillVersionStatus::Pending);
}
