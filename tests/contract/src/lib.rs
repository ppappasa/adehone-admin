//! Reusable Stage 0–5 HTTP test client standing in for the future adehone linked edition
//! and admin console during standalone server verification.

pub mod skill_fixtures;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use adehone_api::{bootstrap_system_admin, build_router, AppState};
use adehone_crypto::{generate_content_key, generate_lease_signing_key, MasterKeyRing};
use adehone_domain::ManualClock;
use adehone_storage::{init_sqlite_pool, LocalFsBlobStore};
use axum::body::Body;
use ed25519_dalek::VerifyingKey;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::de::DeserializeOwned;
use serde::Serialize;
use sqlx::SqlitePool;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct TestServer {
    pub addr: SocketAddr,
    pub db: SqlitePool,
    pub blob_dir: PathBuf,
    pub clock: Arc<ManualClock>,
    pub lease_verifying_key: VerifyingKey,
    _temp_dir: TempDir,
    _handle: JoinHandle<()>,
}

impl TestServer {
    pub async fn spawn() -> Self {
        let temp_dir = TempDir::new().expect("create tempdir");
        let db_path = temp_dir.path().join("contract-test.sqlite");
        let db_url = format!("sqlite://{}", db_path.display());
        let blob_dir = temp_dir.path().join("blobs");

        let db = init_sqlite_pool(&db_url).await.expect("init sqlite");
        let blobs = LocalFsBlobStore::new(blob_dir.clone())
            .await
            .expect("init blobs");
        let master_keys = MasterKeyRing::new("test-mk-1", generate_content_key());
        let lease_sk = generate_lease_signing_key();
        let lease_vk = lease_sk.verifying_key();
        let clock = Arc::new(ManualClock::new(1_796_000_000));
        let state = AppState::with_clock(
            db.clone(),
            blobs,
            master_keys,
            lease_sk,
            "lk-test-1",
            "srv-test-1",
            clock.clone(),
            2,
        );
        let app = build_router(state);

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral port");
        let addr = listener.local_addr().expect("local addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Self {
            addr,
            db,
            blob_dir,
            clock,
            lease_verifying_key: lease_vk,
            _temp_dir: temp_dir,
            _handle: handle,
        }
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
            department,
        )
        .await
        .expect("bootstrap system admin")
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
