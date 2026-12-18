//! Shared setup for the second-factor contract tests (issue #94, ADR-0049): an administrator and
//! two active users, a device-registration helper and small request wrappers.

use http::StatusCode;
use serde_json::json;
use synapse_lab_api::dto::*;
use synapse_lab_api::error::ErrorBody;

use crate::skill_fixtures::{setup_admin_and_users, ActiveUser};
use crate::{device_id, TestClient, TestResponse, TestServer};

pub const ADMIN_PASSWORD: &str = "CorpRootKey!2026";
pub const ALICE_PASSWORD: &str = "AliceSkillPass!26";
pub const BOB_PASSWORD: &str = "BobSkillPass!2026";
pub const DEVICE: &str = "/v1/synapse-lab/two-factor/device";
pub const RELEASE: &str = "/v1/synapse-lab/two-factor/device/release";
pub const CHALLENGES: &str = "/v1/synapse-lab/two-factor/challenges";
pub const SETTINGS: &str = "/admin/api/settings/two-factor";

pub struct World {
    pub server: TestServer,
    pub admin: TestClient,
    pub alice: TestClient,
    pub alice_id: String,
    pub bob: TestClient,
    pub bob_id: String,
}

pub async fn world() -> World {
    let server = TestServer::spawn().await;
    let (admin, alice, bob) = setup_admin_and_users(&server).await;
    let ActiveUser {
        session: a,
        id: alice_id,
    } = alice;
    let ActiveUser {
        session: b,
        id: bob_id,
    } = bob;
    World {
        alice: server.client().with_bearer(a.access_token),
        bob: server.client().with_bearer(b.access_token),
        alice_id,
        bob_id,
        server,
        admin,
    }
}

#[track_caller]
pub fn expect(resp: TestResponse, status: StatusCode) -> TestResponse {
    assert_eq!(
        resp.status,
        status,
        "body: {}",
        String::from_utf8_lossy(&resp.body)
    );
    resp
}

/// Asserts the status and the error `code`, and returns the whole error body.
#[track_caller]
pub fn refused(resp: TestResponse, status: StatusCode, code: &str) -> ErrorBody {
    let body = expect(resp, status).json::<ErrorBody>();
    assert_eq!(body.code, code, "{body:?}");
    body
}

pub async fn reauth(admin: &TestClient) {
    reauth_with(admin, ADMIN_PASSWORD).await;
}

/// Re-enters the password of the account the console client is signed in as.
pub async fn reauth_with(admin: &TestClient, password: &str) {
    expect(
        admin
            .post_json(
                "/admin/api/auth/reauth",
                &AdminReauthRequest {
                    password: password.into(),
                },
            )
            .await,
        StatusCode::NO_CONTENT,
    );
}

/// Signs in again with the user's password; the clock may have outlived the access token.
pub async fn relogin(server: &TestServer, login_id: &str, password: &str) -> TestClient {
    let auth: AuthLoginResponse = expect(
        server
            .client()
            .post_json(
                "/v1/synapse-lab/auth/login",
                &LoginRequest {
                    login_id: login_id.into(),
                    password: password.into(),
                    device_id: None,
                },
            )
            .await,
        StatusCode::OK,
    )
    .json();
    server.client().with_bearer(auth.session.access_token)
}

pub async fn register(client: &TestClient, seed: u8, password: &str) -> TestResponse {
    client
        .post_json(
            DEVICE,
            &TwoFactorDeviceRegisterRequest {
                device_id: device_id(seed),
                device_name: "ALICE-PC (Windows)".into(),
                current_password: password.into(),
            },
        )
        .await
}

pub async fn approve(
    client: &TestClient,
    challenge_id: &str,
    seed: u8,
    code: &str,
) -> TestResponse {
    client
        .post_json(
            &format!("{CHALLENGES}/{challenge_id}/approve"),
            &TwoFactorApproveRequest {
                device_id: device_id(seed),
                code: code.into(),
            },
        )
        .await
}

pub async fn deny(client: &TestClient, challenge_id: &str, seed: u8) -> TestResponse {
    client
        .post_json(
            &format!("{CHALLENGES}/{challenge_id}/deny"),
            &TwoFactorDenyRequest {
                device_id: device_id(seed),
            },
        )
        .await
}

pub async fn session_status(client: &TestClient) -> SessionStatusResponse {
    expect(
        client
            .post_json("/v1/synapse-lab/session/status", &json!({}))
            .await,
        StatusCode::OK,
    )
    .json()
}

/// A number that is not `code`, as four digits.
pub fn other_code(code: &str) -> String {
    let n: u32 = code.parse().expect("four digits");
    format!("{:04}", (n + 1) % 10_000)
}

/// Signs a user in to the console and returns the cookie-and-CSRF client.
pub async fn console_login(server: &TestServer, login_id: &str, password: &str) -> TestClient {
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
    let cookie = resp.extract_cookie_pair().expect("cookie");
    let me: AdminMeResponse = resp.json();
    server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token))
}

/// Gives an active user an administrator role (needs the acting admin's recent re-auth).
pub async fn grant_role(admin: &TestClient, user_id: &str, role: ApiAdminRole) {
    reauth(admin).await;
    let detail: AdminUserDetailResponse = expect(
        admin.get(&format!("/admin/api/users/{user_id}")).await,
        StatusCode::OK,
    )
    .json();
    expect(
        admin
            .put_json(
                &format!("/admin/api/users/{user_id}/roles"),
                &json!({ "version": detail.version, "roles": [role] }),
            )
            .await,
        StatusCode::OK,
    );
}
