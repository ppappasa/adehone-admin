//! Reusable Stage 0–5 HTTP test client standing in for the future adehone linked edition
//! and admin console during standalone server verification.

use std::net::SocketAddr;

use adehone_api::{build_router, AppState};
use adehone_crypto::{generate_content_key, MasterKeyRing};
use adehone_storage::{init_sqlite_pool, LocalFsBlobStore};
use axum::body::Body;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use serde::de::DeserializeOwned;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

pub struct TestServer {
    pub addr: SocketAddr,
    _temp_dir: TempDir,
    _handle: JoinHandle<()>,
}

impl TestServer {
    pub async fn spawn() -> Self {
        let temp_dir = TempDir::new().expect("create tempdir");
        let db_path = temp_dir.path().join("contract-test.sqlite");
        let db_url = format!("sqlite://{}", db_path.display());

        let db = init_sqlite_pool(&db_url).await.expect("init sqlite");
        let blobs = LocalFsBlobStore::new(temp_dir.path().join("blobs"))
            .await
            .expect("init blobs");
        let master_keys = MasterKeyRing::new("test-mk-1", generate_content_key());
        let state = AppState::new(db, blobs, master_keys, 2);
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
            _temp_dir: temp_dir,
            _handle: handle,
        }
    }

    pub fn client(&self) -> TestClient {
        TestClient {
            base_url: format!("http://{}", self.addr),
            http: Client::builder(TokioExecutor::new()).build_http(),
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
}

pub struct TestClient {
    base_url: String,
    http: Client<hyper_util::client::legacy::connect::HttpConnector, Body>,
}

impl TestClient {
    pub async fn get(&self, path: &str) -> TestResponse {
        self.request(Method::GET, path, None).await
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        json_body: Option<&str>,
    ) -> TestResponse {
        let uri = format!("{}{}", self.base_url, path);
        let mut builder = Request::builder().method(method).uri(uri);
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
