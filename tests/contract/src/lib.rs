//! Reusable Stage 0–5 HTTP test client standing in for the future Synapse Lab linked edition
//! and admin console during standalone server verification.

pub mod fake_smtp;
pub mod skill_fixtures;
pub mod two_factor_fixtures;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::SqlitePool;
use synapse_lab_api::retention::RetentionReport;
use synapse_lab_api::{bootstrap_system_admin, build_router, keystore, AppState};
use synapse_lab_domain::{Clock, ManualClock};
use synapse_lab_storage::{init_sqlite_pool, LocalFsBlobStore};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct TestServer {
    pub addr: SocketAddr,
    pub db: SqlitePool,
    pub blob_dir: PathBuf,
    pub key_file: PathBuf,
    pub clock: Arc<ManualClock>,
    pub server_id: String,
    state: Arc<AppState>,
    temp_dir: TempDir,
    handle: JoinHandle<()>,
}

/// Starts a server over `root` the way the binary does: open, load persisted keys, serve.
async fn start(
    root: &Path,
    clock: Arc<ManualClock>,
) -> (SocketAddr, SqlitePool, Arc<AppState>, JoinHandle<()>) {
    let db_url = format!("sqlite://{}", root.join("contract-test.sqlite").display());
    let db = init_sqlite_pool(&db_url).await.expect("init sqlite");
    let blob_dir = root.join("blobs");
    let blobs = LocalFsBlobStore::new(blob_dir.clone())
        .await
        .expect("init blobs");
    let key_file = root.join("master.key");
    let initialized: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM server_identity")
        .fetch_one(&db)
        .await
        .expect("read server identity");
    if initialized == 0 {
        keystore::initialize(&db, &key_file, &blob_dir, clock.now_unix())
            .await
            .expect("initialize keys");
    }
    let keys = keystore::load(&db, &key_file, &blob_dir)
        .await
        .expect("load keys");
    // Most tests sign in without a device, so the device requirement (ADR-0050) starts switched
    // off here; the tests of the requirement switch it on through the console API.
    sqlx::query(
        r#"INSERT OR IGNORE INTO policies (key, value_json, version, updated_at)
           VALUES ('two_factor_methods', '{"app":true,"device_required":false}', 1,
                   '2026-12-01T00:00:00Z')"#,
    )
    .execute(&db)
    .await
    .expect("switch the device requirement off for tests");
    let state = AppState::with_clock(db.clone(), blobs, keys, clock, 2);
    // The open entrances are limited per address (issue #97). Nearly every test calls them from
    // the one loopback address, so the limits start switched off here; the tests of the limits
    // switch them on (`state.entry_limiter.set_enabled(true)`).
    state.entry_limiter.set_enabled(false);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    let app = build_router(state.clone());
    let handle = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (addr, db, state, handle)
}

impl TestServer {
    pub async fn spawn() -> Self {
        Self::over(
            TempDir::new().expect("create tempdir"),
            Arc::new(ManualClock::new(1_796_000_000)),
        )
        .await
    }

    /// A fresh installation location restored from `backup_dir`, with the master key file
    /// brought back from its separate backup (`key_source`), as an operator would do it.
    pub async fn spawn_restored(backup_dir: &Path, key_source: &Path) -> Self {
        let temp_dir = TempDir::new().expect("create tempdir");
        let key_file = temp_dir.path().join("master.key");
        std::fs::copy(key_source, &key_file).expect("bring back master key file");
        synapse_lab_api::backup::restore_backup(
            backup_dir,
            &temp_dir.path().join("contract-test.sqlite"),
            &temp_dir.path().join("blobs"),
            &key_file,
        )
        .await
        .expect("restore backup");
        Self::over(temp_dir, Arc::new(ManualClock::new(1_796_000_000))).await
    }

    async fn over(temp_dir: TempDir, clock: Arc<ManualClock>) -> Self {
        let (addr, db, state, handle) = start(temp_dir.path(), clock.clone()).await;
        Self {
            addr,
            db,
            blob_dir: temp_dir.path().join("blobs"),
            key_file: temp_dir.path().join("master.key"),
            clock,
            server_id: state.server_id.clone(),
            state,
            temp_dir,
            handle,
        }
    }

    /// Sets the origin the signup link is built from, as `SYNAPSE_LAB_PUBLIC_URL` does at start.
    /// The server's shared state, for tests that change settings the binary reads at start.
    pub fn state(&self) -> &Arc<AppState> {
        &self.state
    }

    pub fn set_public_url(&self, raw: &str) -> Result<(), synapse_lab_api::state::PublicUrlError> {
        self.state.set_public_url(raw)
    }

    /// Drops all in-memory state and starts again over the same files.
    /// Clients created before the restart must be recreated.
    pub async fn restart(&mut self) {
        self.handle.abort();
        self.db.close().await;
        let (addr, db, state, handle) = start(self.temp_dir.path(), self.clock.clone()).await;
        self.addr = addr;
        self.db = db;
        self.server_id = state.server_id.clone();
        self.state = state;
        self.handle = handle;
    }

    /// Runs one pass of the retention job the server otherwise runs on a timer.
    pub async fn run_retention(&self) -> RetentionReport {
        synapse_lab_api::retention::run_once(&self.state)
            .await
            .expect("retention pass")
    }

    /// Runs one pass of the hourly job that makes unused accounts inactive (ADR-0047), and
    /// returns how many it made inactive.
    pub async fn run_inactivity_sweep(&self) -> usize {
        synapse_lab_api::lifecycle::run_once(&self.state)
            .await
            .expect("inactivity pass")
    }

    /// One pass of the task that sends queued mail (ADR-0054); returns how many messages it
    /// handled. The task itself does not run in these tests unless a test starts it.
    pub async fn run_mail_outbox(&self) -> usize {
        synapse_lab_api::mail_outbox::process_due(&self.state)
            .await
            .expect("mail outbox pass")
    }

    /// One retention pass whose failure the caller wants to observe.
    pub async fn try_retention(&self) -> Result<RetentionReport, synapse_lab_api::error::ApiError> {
        synapse_lab_api::retention::run_once(&self.state).await
    }

    pub async fn bootstrap_admin(
        &self,
        login_id: &str,
        name: &str,
        password: &str,
        department: &str,
    ) -> String {
        bootstrap_system_admin(
            &self.db,
            self.clock.as_ref(),
            login_id,
            name,
            password,
            Some(department),
        )
        .await
        .expect("bootstrap system admin")
    }

    /// Makes a real second-factor challenge, as a web feature (recovery, own-details change) does.
    pub async fn issue_two_factor_challenge(
        &self,
        user_id: &str,
        purpose: synapse_lab_api::two_factor::Purpose,
        summary_fields: &[&str],
        action_digest: Option<&str>,
    ) -> Result<synapse_lab_api::two_factor::IssuedChallenge, synapse_lab_api::error::ApiError>
    {
        synapse_lab_api::two_factor::issue_challenge(
            &self.state,
            user_id,
            Some(user_id),
            purpose,
            summary_fields,
            action_digest,
        )
        .await
    }

    /// Makes a decoy challenge, as an open recovery page does for input without a usable account.
    pub async fn issue_two_factor_decoy(
        &self,
        purpose: synapse_lab_api::two_factor::Purpose,
    ) -> synapse_lab_api::two_factor::IssuedChallenge {
        synapse_lab_api::two_factor::issue_decoy(&self.state, purpose)
            .await
            .expect("decoy challenge")
    }

    /// The web page's confirm of a challenge.
    pub async fn confirm_two_factor(
        &self,
        challenge_id: &str,
        secret: &str,
        purpose: synapse_lab_api::two_factor::Purpose,
        action_digest: Option<&str>,
    ) -> Result<synapse_lab_api::two_factor::ConfirmOutcome, synapse_lab_api::error::ApiError> {
        synapse_lab_api::two_factor::confirm_challenge(
            &self.state,
            challenge_id,
            secret,
            purpose,
            action_digest,
        )
        .await
    }

    /// Sets how long one bundle's secret scan may take; `0` makes every finalization time out.
    pub fn set_secret_scan_budget_ms(&self, ms: u64) {
        self.state
            .secret_scan_budget_ms
            .store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn client(&self) -> TestClient {
        TestClient {
            base_url: format!("http://{}", self.addr),
            http: Client::builder(TokioExecutor::new()).build_http(),
            bearer: None,
            cookie: None,
            csrf: None,
        }
    }
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl TestResponse {
    pub fn json<T: DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "failed to deserialize JSON ({e}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    pub fn set_cookie_header(&self) -> Option<&str> {
        self.headers.get("set-cookie").and_then(|v| v.to_str().ok())
    }

    pub fn extract_cookie_pair(&self) -> Option<String> {
        let raw = self.set_cookie_header()?;
        raw.split(';').next().map(|s| s.trim().to_owned())
    }
}

#[derive(Clone)]
pub struct TestClient {
    base_url: String,
    http: Client<hyper_util::client::legacy::connect::HttpConnector, Body>,
    bearer: Option<String>,
    cookie: Option<String>,
    csrf: Option<String>,
}

impl TestClient {
    pub fn with_bearer(mut self, token: impl Into<String>) -> Self {
        self.bearer = Some(token.into());
        self
    }

    pub fn with_admin_session(mut self, cookie_pair: String, csrf: Option<String>) -> Self {
        self.cookie = Some(cookie_pair);
        self.csrf = csrf;
        self
    }

    pub async fn get(&self, path: &str) -> TestResponse {
        self.request_with_headers(Method::GET, path, None, &[])
            .await
    }

    pub async fn post_json<T: Serialize>(&self, path: &str, payload: &T) -> TestResponse {
        let body = serde_json::to_string(payload).expect("serialize JSON");
        self.request_with_headers(Method::POST, path, Some(&body), &[])
            .await
    }

    pub async fn post_json_with_headers<T: Serialize>(
        &self,
        path: &str,
        payload: &T,
        extra: &[(&str, &str)],
    ) -> TestResponse {
        let body = serde_json::to_string(payload).expect("serialize JSON");
        self.request_with_headers(Method::POST, path, Some(&body), extra)
            .await
    }

    pub async fn patch_json<T: Serialize>(&self, path: &str, payload: &T) -> TestResponse {
        let body = serde_json::to_string(payload).expect("serialize JSON");
        self.request_with_headers(Method::PATCH, path, Some(&body), &[])
            .await
    }

    pub async fn put_json<T: Serialize>(&self, path: &str, payload: &T) -> TestResponse {
        let body = serde_json::to_string(payload).expect("serialize JSON");
        self.request_with_headers(Method::PUT, path, Some(&body), &[])
            .await
    }

    pub async fn delete_json<T: Serialize>(&self, path: &str, payload: &T) -> TestResponse {
        let body = serde_json::to_string(payload).expect("serialize JSON");
        self.request_with_headers(Method::DELETE, path, Some(&body), &[])
            .await
    }

    pub async fn delete(&self, path: &str) -> TestResponse {
        self.request_with_headers(Method::DELETE, path, None, &[])
            .await
    }

    pub async fn put_bytes(&self, path: &str, payload: Vec<u8>) -> TestResponse {
        let uri = format!("{}{}", self.base_url, path);
        let mut builder = Request::builder()
            .method(Method::PUT)
            .uri(uri)
            .header("content-type", "application/octet-stream");
        if let Some(ref b) = self.bearer {
            builder = builder.header("authorization", format!("Bearer {b}"));
        }
        let req = builder.body(Body::from(payload)).expect("build put_bytes");
        let resp = self.http.request(req).await.expect("HTTP request failed");
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes()
            .to_vec();
        TestResponse {
            status,
            headers,
            body: bytes,
        }
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        json_body: Option<&str>,
    ) -> TestResponse {
        self.request_with_headers(method, path, json_body, &[])
            .await
    }

    pub async fn request_with_headers(
        &self,
        method: Method,
        path: &str,
        json_body: Option<&str>,
        extra: &[(&str, &str)],
    ) -> TestResponse {
        let uri = format!("{}{}", self.base_url, path);
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(ref b) = self.bearer {
            builder = builder.header("authorization", format!("Bearer {b}"));
        }
        if let Some(ref c) = self.cookie {
            builder = builder.header("cookie", c.as_str());
        }
        if let Some(ref csrf) = self.csrf {
            builder = builder.header("x-csrf-token", csrf.as_str());
        }
        for &(k, v) in extra {
            builder = builder.header(k, v);
        }

        let body = if let Some(payload) = json_body {
            builder = builder.header("content-type", "application/json");
            Body::from(payload.to_owned())
        } else {
            Body::empty()
        };

        let req = builder.body(body).expect("build request");
        let resp = self.http.request(req).await.expect("HTTP request failed");
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes()
            .to_vec();

        TestResponse {
            status,
            headers,
            body: bytes,
        }
    }
}

/// A well-formed client-made `deviceId`: 32 distinct bytes from `seed`, URL-safe base64 (43 chars).
pub fn device_id(seed: u8) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    URL_SAFE_NO_PAD.encode((0u8..32).map(|i| seed.wrapping_add(i)).collect::<Vec<_>>())
}
