//! Email and phone number at signup: rules, encryption at rest, masked display and audited reveal
//! (issue #42, ADR-0026, `docs/client-integration-auth.md` §5).

use http::StatusCode;
use serde_json::{json, Value};
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;
use synapse_lab_contract_tests::{TestClient, TestResponse, TestServer};

const PASSWORD: &str = "CorpRootKey!2026";
const USER_PASSWORD: &str = "ApplicantStrongPass!99";
const EMAIL: &str = "jane.doe+dev@corp.example.com";
const PHONE: &str = "+82 10-1234-5678";

async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: login_id.into(),
                password: password.into(),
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

async fn installation() -> (TestServer, TestClient) {
    let server = TestServer::spawn().await;
    server
        .bootstrap_admin("sysadmin", "System Admin", PASSWORD, "Engineering")
        .await;
    let admin = console_login(&server, "sysadmin", PASSWORD).await;
    (server, admin)
}

async fn terms_version(server: &TestServer) -> String {
    let settings: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();
    settings.terms_version
}

fn signup_body(login_id: &str, terms_version: &str) -> Value {
    json!({
        "loginId": login_id,
        "password": USER_PASSWORD,
        "name": "Applicant",
        "email": format!("  {EMAIL} "),
        "phone": format!(" {PHONE} "),
        "purpose": "Internal tooling development work",
        "termsVersion": terms_version,
    })
}

async fn signup(server: &TestServer, login_id: &str) {
    let terms = terms_version(server).await;
    let resp = server
        .client()
        .post_json("/v1/synapse-lab/signups", &signup_body(login_id, &terms))
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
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

/// A pending account's detail, found through the approval queue because lists hold only managed
/// users (ADR-0039).
async fn detail_pending(admin: &TestClient, login_id: &str) -> AdminUserDetailResponse {
    let queue: AdminUserQueueListResponse = admin
        .get(&format!("/admin/api/approvals/user-queue?q={login_id}"))
        .await
        .json();
    let id = &queue
        .items
        .iter()
        .filter_map(|e| e.user.as_ref())
        .find(|u| u.login_id == login_id)
        .expect("queued")
        .id;
    admin.get(&format!("/admin/api/users/{id}")).await.json()
}

async fn reveal(admin: &TestClient, user_id: &str) -> TestResponse {
    admin
        .post_json(&format!("/admin/api/users/{user_id}/contact"), &json!({}))
        .await
}

async fn reveal_application(admin: &TestClient, user_id: &str, request_id: &str) -> TestResponse {
    admin
        .post_json(
            &format!(
                "/admin/api/approvals/history/user/{user_id}/applications/{request_id}/contact"
            ),
            &json!({}),
        )
        .await
}

fn contact(resp: &TestResponse) -> (Option<String>, Option<String>) {
    assert_eq!(resp.status, StatusCode::OK);
    let body: ContactRevealResponse = resp.json();
    (body.email, body.phone)
}

fn pair(email: &str, phone: &str) -> (Option<String>, Option<String>) {
    (Some(email.to_owned()), Some(phone.to_owned()))
}

fn text(resp: &TestResponse) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
}

fn invalid_field(resp: &TestResponse) -> String {
    assert_eq!(resp.status, StatusCode::BAD_REQUEST);
    let err: ErrorBody = resp.json();
    assert_eq!(err.code, "validation_error");
    err.details.unwrap()["field"].as_str().unwrap().to_owned()
}

async fn contact_views(server: &TestServer) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT actor_id, target_id, metadata_json FROM audit_logs \
         WHERE action = 'user.contact_view' ORDER BY rowid",
    )
    .fetch_all(&server.db)
    .await
    .unwrap()
}

async fn approve(admin: &TestClient, login_id: &str) {
    let user = detail(admin, login_id).await;
    let resp = admin
        .post_json(
            &format!("/admin/api/users/{}/approve", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: None,
            },
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
}

/// TEST-AUTH-021: an email address and a phone number that are given must be valid. Invalid ones
/// are refused before anything is stored and name their field, valid ones are kept trimmed as
/// written (they are optional since ADR-0043, see TEST-AUTH-033); the console sees them masked until a reveal, each submission keeps its own,
/// a resubmission replaces them, `/me` returns them in full, and the same email may be used twice.
#[tokio::test]
async fn test_auth_021_given_email_and_phone_are_checked_and_kept() {
    let (server, admin) = installation().await;
    let terms = terms_version(&server).await;
    let post = |body: Value| {
        let client = server.client();
        async move { client.post_json("/v1/synapse-lab/signups", &body).await }
    };

    for (field, bad) in [
        ("email", "jane.doe"),
        ("email", "jane@corp"),
        ("email", "jane doe@corp.com"),
        ("phone", "123456"),
        ("phone", "010.1234.5678"),
        ("phone", "1234567890123456"),
    ] {
        let mut body = signup_body("contact.invalid", &terms);
        body[field] = json!(bad);
        let resp = post(body).await;
        assert_eq!(invalid_field(&resp), field, "{bad}");
        assert!(
            !text(&resp).contains(bad),
            "the error must not echo {bad:?}"
        );
    }
    let list: AdminUserListResponse = admin.get("/admin/api/users?q=contact.").await.json();
    assert!(list.items.is_empty(), "refused signups store nothing");

    signup(&server, "contact.user").await;
    signup(&server, "contact.same").await; // Not unique: the same email again.
    let user = detail(&admin, "contact.user").await;
    assert_eq!(user.email_masked.as_deref(), Some("j***@corp.example.com"));
    assert_eq!(user.phone_masked.as_deref(), Some("+** **-****-5678"));
    assert_eq!(contact(&reveal(&admin, &user.id).await), pair(EMAIL, PHONE));

    // The resubmission replaces them.
    let rejected = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: Some("Use your company email".into()),
            },
        )
        .await;
    assert_eq!(rejected.status, StatusCode::OK);
    let resubmit = |email: Value, phone: Value| {
        let client = server.client();
        let terms = terms.clone();
        async move {
            let mut body = json!({
                "loginId": "contact.user",
                "currentPassword": USER_PASSWORD,
                "name": "Applicant",
                "email": email,
                "phone": phone,
                "purpose": "Internal tooling development work",
                "termsVersion": terms,
            });
            body.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            client
                .post_json("/v1/synapse-lab/signups/resubmit", &body)
                .await
        }
    };
    assert_eq!(
        invalid_field(&resubmit(json!("jane@corp.com"), json!("12-34")).await),
        "phone"
    );
    assert_eq!(
        resubmit(json!("jane@corp.com"), json!("010-9876-5432"))
            .await
            .status,
        StatusCode::ACCEPTED
    );
    let user = detail(&admin, "contact.user").await;
    assert_eq!(user.email_masked.as_deref(), Some("j***@corp.com"));
    assert_eq!(user.phone_masked.as_deref(), Some("***-****-5432"));

    // Each submission keeps what it carried (ADR-0016), masked until revealed.
    let flow: ApprovalHistoryDetailResponse = admin
        .get(&format!("/admin/api/approvals/history/user/{}", user.id))
        .await
        .json();
    let mut sent = Vec::new();
    for entry in flow.entries.iter().filter(|e| {
        matches!(
            e.action,
            ApiApprovalAction::Requested | ApiApprovalAction::Resubmitted
        )
    }) {
        let app = entry.application.as_ref().expect("submission kept");
        let revealed = contact(&reveal_application(&admin, &user.id, &app.request_id).await);
        sent.push((app.email_masked.clone(), revealed));
    }
    assert_eq!(
        sent,
        [
            (Some("j***@corp.example.com".to_owned()), pair(EMAIL, PHONE)),
            (
                Some("j***@corp.com".to_owned()),
                pair("jane@corp.com", "010-9876-5432")
            ),
        ]
    );

    // The approved user reads their own details in full.
    approve(&admin, "contact.user").await;
    let login: AuthLoginResponse = server
        .client()
        .post_json(
            "/v1/synapse-lab/auth/login",
            &LoginRequest {
                login_id: "contact.user".into(),
                password: USER_PASSWORD.into(),
                device_id: None,
            },
        )
        .await
        .json();
    let me: UserMeResponse = server
        .client()
        .with_bearer(login.session.access_token)
        .get("/v1/synapse-lab/me")
        .await
        .json();
    assert_eq!(me.email.as_deref(), Some("jane@corp.com"));
    assert_eq!(me.phone.as_deref(), Some("010-9876-5432"));
}

/// TEST-AUTH-033: email and phone are optional (ADR-0043) and the purpose stays required. Leaving
/// the contact out or blank is accepted and stored as none, the console shows a dash and a reveal
/// returns nothing, a value that is given is still checked, one given alone is kept alone, a
/// missing or blank purpose is refused, and a resubmission that leaves the contact out clears it
/// while each submission keeps its own.
#[tokio::test]
async fn test_auth_033_email_and_phone_are_optional_and_the_purpose_is_not() {
    let (server, admin) = installation().await;
    let terms = terms_version(&server).await;
    let post = |body: Value| {
        let client = server.client();
        async move { client.post_json("/v1/synapse-lab/signups", &body).await }
    };
    let bare = |login_id: &str| {
        json!({
            "loginId": login_id,
            "password": USER_PASSWORD,
            "name": "Applicant",
            "purpose": "Internal tooling development work",
            "termsVersion": terms,
        })
    };

    // Nothing, blanks, and `null` all mean no contact.
    assert_eq!(
        post(bare("optional.none")).await.status,
        StatusCode::ACCEPTED
    );
    let mut blank = bare("optional.blank");
    blank["email"] = json!("  ");
    blank["phone"] = json!("");
    assert_eq!(post(blank).await.status, StatusCode::ACCEPTED);
    let mut null = bare("optional.null");
    null["email"] = Value::Null;
    null["phone"] = Value::Null;
    assert_eq!(post(null).await.status, StatusCode::ACCEPTED);
    for login_id in ["optional.none", "optional.blank", "optional.null"] {
        let user = detail_pending(&admin, login_id).await;
        assert_eq!((user.email_masked, user.phone_masked), (None, None));
        assert_eq!(user.purpose, "Internal tooling development work");
        assert_eq!(contact(&reveal(&admin, &user.id).await), (None, None));
    }

    // The purpose is still required: missing is `422`, blank or short is `400` naming it.
    let mut missing = bare("optional.bad");
    missing.as_object_mut().unwrap().remove("purpose");
    let resp = post(missing).await;
    assert_eq!(resp.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(resp.json::<ErrorBody>().code, "invalid_body");
    for bad in ["   ", "too short"] {
        let mut body = bare("optional.bad");
        body["purpose"] = json!(bad);
        assert_eq!(invalid_field(&post(body).await), "purpose", "{bad:?}");
    }

    // A value that is given is still checked, and is not echoed.
    for (field, bad) in [("email", "jane.doe"), ("phone", "123456")] {
        let mut body = bare("optional.bad");
        body[field] = json!(bad);
        let resp = post(body).await;
        assert_eq!(invalid_field(&resp), field, "{bad}");
        assert!(!text(&resp).contains(bad));
    }

    // One alone is kept alone.
    let mut only_phone = bare("optional.phone");
    only_phone["phone"] = json!(PHONE);
    assert_eq!(post(only_phone).await.status, StatusCode::ACCEPTED);
    let id = detail_pending(&admin, "optional.phone").await.id;
    assert_eq!(
        contact(&reveal(&admin, &id).await),
        (None, Some(PHONE.to_owned()))
    );

    // A full signup, rejected, then resubmitted without a contact: it is cleared, and the first
    // submission keeps its values.
    signup(&server, "optional.full").await;
    let user = detail_pending(&admin, "optional.full").await;
    let rejected = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", user.id),
            &AdminStateTransitionRequest {
                version: user.version,
                reason: Some("Try again".into()),
            },
        )
        .await;
    assert_eq!(rejected.status, StatusCode::OK);
    let resp = server
        .client()
        .post_json(
            "/v1/synapse-lab/signups/resubmit",
            &json!({
                "loginId": "optional.full",
                "currentPassword": USER_PASSWORD,
                "name": "Applicant",
                "purpose": "Internal tooling development work",
                "termsVersion": terms,
            }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::ACCEPTED);
    let after = detail_pending(&admin, "optional.full").await;
    assert_eq!((after.email_masked, after.phone_masked), (None, None));
    let flow: ApprovalHistoryDetailResponse = admin
        .get(&format!("/admin/api/approvals/history/user/{}", user.id))
        .await
        .json();
    let apps: Vec<_> = flow
        .entries
        .iter()
        .filter(|e| {
            matches!(
                e.action,
                ApiApprovalAction::Requested | ApiApprovalAction::Resubmitted
            )
        })
        .filter_map(|e| e.application.as_ref())
        .collect();
    assert_eq!(apps.len(), 2);
    assert_eq!(
        apps[0].email_masked.as_deref(),
        Some("j***@corp.example.com")
    );
    assert_eq!(apps[1].email_masked, None);
}

/// TEST-AUTH-022: an administrator can change the email address and phone number under the signup
/// rules but not clear them, a change to one keeps the other, an account made by `bootstrap-admin`
/// has none until one is set, and deleting the account wipes them with the rest of its personal
/// data.
#[tokio::test]
async fn test_auth_022_admin_edits_contact_and_deletion_wipes_it() {
    let (server, admin) = installation().await;

    let bootstrap = detail(&admin, "sysadmin").await;
    assert_eq!(
        (bootstrap.email_masked, bootstrap.phone_masked),
        (None, None)
    );
    assert_eq!(contact(&reveal(&admin, &bootstrap.id).await), (None, None));

    signup(&server, "contact.edit").await;
    let user = detail(&admin, "contact.edit").await;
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

    let resp = update(user.version, json!({ "email": " new@corp.com " })).await;
    assert_eq!(resp.status, StatusCode::OK);
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(after.email_masked.as_deref(), Some("n***@corp.com"));
    assert_eq!(
        contact(&reveal(&admin, &user.id).await),
        pair("new@corp.com", PHONE)
    );
    let resp = update(after.version, json!({ "phone": "02-123-4567" })).await;
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(
        contact(&reveal(&admin, &user.id).await),
        pair("new@corp.com", "02-123-4567")
    );

    // Absent keeps them; blank or malformed values are refused.
    let resp = update(after.version, json!({ "name": "Renamed" })).await;
    let after: AdminUserDetailResponse = resp.json();
    assert_eq!(after.phone_masked.as_deref(), Some("**-***-4567"));
    for (field, bad) in [
        ("email", ""),
        ("email", "new@"),
        ("phone", " "),
        ("phone", "12"),
    ] {
        let resp = update(after.version, json!({ field: bad })).await;
        assert_eq!(invalid_field(&resp), field, "{bad:?}");
    }

    // An account without them can be given one.
    let resp = admin
        .patch_json(
            &format!("/admin/api/users/{}", bootstrap.id),
            &json!({ "version": bootstrap.version, "email": "root@corp.com" }),
        )
        .await;
    assert_eq!(resp.status, StatusCode::OK);
    assert_eq!(
        contact(&reveal(&admin, &bootstrap.id).await),
        (Some("root@corp.com".to_owned()), None)
    );

    // Deleting the account wipes them from the account and from every submission copy.
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    let deleted = admin
        .delete_json(
            &format!("/admin/api/users/{}", user.id),
            &json!({ "version": after.version, "reason": "Left", "assetDisposition": "dispose" }),
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let (sealed,): (Option<String>,) =
        sqlx::query_as("SELECT contact_sealed FROM users WHERE id = ?")
            .bind(&user.id)
            .fetch_one(&server.db)
            .await
            .unwrap();
    assert_eq!(sealed, None);
    let (copies,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM signup_applications WHERE user_id = ?")
            .bind(&user.id)
            .fetch_one(&server.db)
            .await
            .unwrap();
    assert_eq!(copies, 0);
    assert_eq!(reveal(&admin, &user.id).await.status, StatusCode::NOT_FOUND);
}

/// TEST-AUTH-023: contact details are encrypted at rest and bound to their row, shown masked, and
/// revealed in full only by the reveal endpoints, which record each view (without the values) in
/// the audit log and follow the read permissions of the user detail and the decision history.
#[tokio::test]
async fn test_auth_023_contact_is_encrypted_masked_and_reveal_is_audited() {
    let (server, admin) = installation().await;
    signup(&server, "contact.secret").await;
    signup(&server, "contact.other").await;
    let user = detail(&admin, "contact.secret").await;
    let other = detail(&admin, "contact.other").await;

    // Nothing in the database holds the plaintext.
    let stored: Vec<(Option<String>,)> = sqlx::query_as(
        "SELECT contact_sealed FROM users WHERE contact_sealed IS NOT NULL \
         UNION ALL SELECT contact_sealed FROM signup_applications",
    )
    .fetch_all(&server.db)
    .await
    .unwrap();
    assert_eq!(stored.len(), 4);
    for (sealed,) in &stored {
        let sealed = sealed.as_deref().expect("sealed");
        for needle in [EMAIL, "jane.doe", PHONE, "1234-5678", "5678"] {
            assert!(!sealed.contains(needle), "{needle:?} stored in clear");
        }
    }

    // Screens and lists carry no full value; the user list carries none at all.
    let raw = text(&admin.get(&format!("/admin/api/users/{}", user.id)).await);
    assert!(!raw.contains(EMAIL) && !raw.contains(PHONE));
    let list = text(&admin.get("/admin/api/users?q=contact.").await);
    assert!(!list.contains("corp.example.com") && !list.contains("5678"));
    let flow = admin
        .get(&format!("/admin/api/approvals/history/user/{}", user.id))
        .await;
    assert!(!text(&flow).contains(EMAIL) && !text(&flow).contains(PHONE));
    let request_id = flow.json::<ApprovalHistoryDetailResponse>().entries[0]
        .application
        .as_ref()
        .unwrap()
        .request_id
        .clone();

    // Each reveal is one audit entry naming the viewer and the account, never the values.
    // (`/auth/me` would issue a new CSRF token, so the viewer's ID comes from the user detail.)
    let me = detail(&admin, "sysadmin").await;
    contact(&reveal(&admin, &user.id).await);
    contact(&reveal_application(&admin, &user.id, &request_id).await);
    let views = contact_views(&server).await;
    assert_eq!(views.len(), 2);
    for (actor, target, _) in &views {
        assert_eq!((actor, target), (&me.id, &user.id));
    }
    assert_eq!(
        serde_json::from_str::<Value>(views[0].2.as_deref().unwrap()).unwrap(),
        json!({ "source": "account" })
    );
    assert_eq!(
        serde_json::from_str::<Value>(views[1].2.as_deref().unwrap()).unwrap(),
        json!({ "source": "application", "requestId": request_id })
    );
    let audit: Vec<(Option<String>,)> = sqlx::query_as("SELECT metadata_json FROM audit_logs")
        .fetch_all(&server.db)
        .await
        .unwrap();
    for (metadata,) in audit.iter().filter_map(|(m,)| m.as_ref()).map(|m| (m,)) {
        assert!(!metadata.contains("jane") && !metadata.contains("5678"));
    }

    // A submission is revealed only under its own account; unknown ones are 404 and not audited.
    assert_eq!(
        reveal_application(&admin, &other.id, &request_id)
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        reveal(&admin, "usr_unknown").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(contact_views(&server).await.len(), 2);

    // Permissions: an auditor reads submissions but not accounts; a skill administrator neither;
    // without a CSRF token nothing is revealed.
    let reauth = admin
        .post_json(
            "/admin/api/auth/reauth",
            &AdminReauthRequest {
                password: PASSWORD.into(),
            },
        )
        .await;
    assert_eq!(reauth.status, StatusCode::NO_CONTENT);
    for (login_id, role) in [
        ("contact.other", ApiAdminRole::Auditor),
        ("contact.secret", ApiAdminRole::SkillAdmin),
    ] {
        approve(&admin, login_id).await;
        let holder = detail(&admin, login_id).await;
        let granted = admin
            .put_json(
                &format!("/admin/api/users/{}/roles", holder.id),
                &json!({ "version": holder.version, "roles": [role] }),
            )
            .await;
        assert!(granted.status.is_success());
    }
    let auditor = console_login(&server, "contact.other", USER_PASSWORD).await;
    let skill_admin = console_login(&server, "contact.secret", USER_PASSWORD).await;
    assert_eq!(
        reveal(&auditor, &user.id).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        contact(&reveal_application(&auditor, &user.id, &request_id).await),
        pair(EMAIL, PHONE)
    );
    assert_eq!(
        reveal(&skill_admin, &user.id).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        reveal_application(&skill_admin, &user.id, &request_id)
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let login = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: PASSWORD.into(),
            },
        )
        .await;
    let no_csrf = server
        .client()
        .with_admin_session(login.extract_cookie_pair().unwrap(), None);
    assert_eq!(
        reveal(&no_csrf, &user.id).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(contact_views(&server).await.len(), 3);

    // A sealed value moved to another row does not open there.
    sqlx::query(
        "UPDATE users SET contact_sealed = (SELECT contact_sealed FROM users WHERE id = ?) \
         WHERE id = ?",
    )
    .bind(&user.id)
    .bind(&other.id)
    .execute(&server.db)
    .await
    .unwrap();
    let moved = reveal(&admin, &other.id).await;
    assert_eq!(moved.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!text(&moved).contains("jane"));

    assert_eq!(contact_views(&server).await.len(), 3);
}

/// TEST-AUTH-034: the console's sign-in tells an account that is not approved its state, but only
/// after the password matched, as the linked client's sign-in does (ADR-0044 decision 5).
#[tokio::test]
async fn test_auth_034_console_sign_in_tells_an_unapproved_account_its_state() {
    let (server, admin) = installation().await;
    let console_login = |login_id: &'static str, password: &'static str| {
        let client = server.client();
        async move {
            client
                .post_json(
                    "/admin/api/auth/login",
                    &json!({ "loginId": login_id, "password": password }),
                )
                .await
        }
    };
    let code_of = |resp: &synapse_lab_contract_tests::TestResponse| -> Value { resp.json() };

    // Pending: told so with the right password, and nothing with a wrong one or an unknown ID.
    signup(&server, "pending.user").await;
    let pending = console_login("pending.user", USER_PASSWORD).await;
    assert_eq!(pending.status, StatusCode::FORBIDDEN);
    assert_eq!(code_of(&pending)["code"], "account_pending");
    assert!(
        pending.extract_cookie_pair().is_none(),
        "no session is opened"
    );
    for (login_id, password) in [
        ("pending.user", "WrongPassword!2026"),
        ("nobody.here", USER_PASSWORD),
    ] {
        let denied = console_login(login_id, password).await;
        assert_eq!(denied.status, StatusCode::UNAUTHORIZED, "{login_id}");
        assert_eq!(code_of(&denied)["code"], "invalid_credentials");
    }

    // Rejected: the reason comes with it, so the screen can offer to resubmit.
    let user = detail_pending(&admin, "pending.user").await;
    let rejected = admin
        .post_json(
            &format!("/admin/api/users/{}/reject", user.id),
            &json!({ "version": user.version, "reason": "Describe the purpose of use" }),
        )
        .await;
    assert_eq!(rejected.status, StatusCode::OK);
    let resp = console_login("pending.user", USER_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    let body = code_of(&resp);
    assert_eq!(body["code"], "account_rejected");
    assert_eq!(body["details"]["reason"], "Describe the purpose of use");
    assert_eq!(
        code_of(&console_login("pending.user", "WrongPassword!2026").await)["code"],
        "invalid_credentials"
    );

    // Revoked: approved once, then revoked.
    signup(&server, "revoked.user").await;
    let user = detail_pending(&admin, "revoked.user").await;
    let approved = admin
        .post_json(
            &format!("/admin/api/users/{}/approve", user.id),
            &json!({ "version": user.version }),
        )
        .await;
    assert_eq!(approved.status, StatusCode::OK);
    let user = detail(&admin, "revoked.user").await;
    let revoked = admin
        .post_json(
            &format!("/admin/api/users/{}/revoke", user.id),
            &json!({ "version": user.version, "reason": "Left the project" }),
        )
        .await;
    assert_eq!(revoked.status, StatusCode::OK);
    let resp = console_login("revoked.user", USER_PASSWORD).await;
    assert_eq!(resp.status, StatusCode::FORBIDDEN);
    assert_eq!(code_of(&resp)["code"], "account_revoked");
}
