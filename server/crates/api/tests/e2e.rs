//! TEST-PKG-003 / TEST-UI-001: the shipped single binary, driven the way an operator installs it:
//! `init`, `bootstrap-admin` (password on stdin), serve, embedded console, live backup, restore
//! onto a fresh location, serve again.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

const PASSWORD: &str = "CorpRootKey!2026";

struct Install {
    root: TempDir,
}

impl Install {
    fn new() -> Self {
        Self {
            root: TempDir::new().unwrap(),
        }
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.root.path().join(name)
    }

    fn command(&self, port: u16) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_synapse-lab-console"));
        cmd.env(
            "SYNAPSE_LAB_DATABASE_URL",
            format!("sqlite://{}", self.path("server.sqlite").display()),
        )
        .env("SYNAPSE_LAB_BLOB_DIR", self.path("blobs"))
        .env("SYNAPSE_LAB_MASTER_KEY_FILE", self.path("keys/master.key"))
        .env("SYNAPSE_LAB_BIND", format!("127.0.0.1:{port}"))
        .env("RUST_LOG", "warn");
        cmd
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut child = self
            .command(0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        if let Some(text) = stdin {
            input.write_all(text.as_bytes()).unwrap();
        }
        drop(input);
        child.wait_with_output().unwrap()
    }

    fn serve(&self) -> Server {
        let port = free_port();
        let child = self
            .command(port)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Server { child, port };
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if http(port, "GET", "/readyz", &[], None).is_some_and(|r| r.status == 200) {
                return server;
            }
            assert!(Instant::now() < deadline, "server did not become ready");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Minimal HTTP/1.1 client; `None` while the server is not accepting connections yet.
fn http(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Option<Response> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(body) = body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).ok()?;
    if let Some(body) = body {
        stream.write_all(body.as_bytes()).ok()?;
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.lines();
    let status = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Some(Response {
        status,
        headers,
        body: raw[split + 4..].to_vec(),
    })
}

fn get(server: &Server, path: &str) -> Response {
    http(server.port, "GET", path, &[], None).expect("response")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn admin_login(server: &Server) -> Response {
    http(
        server.port,
        "POST",
        "/admin/api/auth/login",
        &[],
        Some(&format!(
            r#"{{"loginId":"sysadmin","password":"{PASSWORD}"}}"#
        )),
    )
    .expect("login response")
}

fn console_must_be_embedded() -> bool {
    synapse_lab_api::console_assets::is_embedded()
}

#[test]
fn test_pkg_003_install_serve_backup_restore_with_the_shipped_binary() {
    let a = Install::new();

    // Operator sequence from docs/architecture.md "설치 순서".
    let init = a.run(&["init"], None);
    assert!(init.status.success(), "{}", stderr(&init));
    // The password never appears on a command line: it is read from stdin.
    let admin = a.run(
        &["bootstrap-admin", "sysadmin", "System Admin", "-"],
        Some(&format!("{PASSWORD}\n")),
    );
    assert!(admin.status.success(), "{}", stderr(&admin));
    let version = a.run(&["version"], None);
    assert!(String::from_utf8_lossy(&version.stdout).starts_with("synapse-lab-console "));

    let server = a.serve();
    let health = get(&server, "/healthz");
    assert_eq!(health.status, 200);
    assert!(health.text().contains("\"ok\""));

    // The embedded console, under the production CSP.
    if console_must_be_embedded() {
        let moved = get(&server, "/console");
        assert_eq!(moved.status, 308);
        assert_eq!(moved.header("location"), Some("/console/"));

        let index = get(&server, "/console/");
        assert_eq!(index.status, 200);
        assert!(index
            .header("content-type")
            .unwrap()
            .starts_with("text/html"));
        assert_eq!(index.header("cache-control"), Some("no-cache"));
        let csp = index.header("content-security-policy").unwrap();
        assert!(csp.contains("script-src 'self'") && csp.contains("frame-ancestors 'none'"));
        assert!(!csp.contains("unsafe-inline") && !csp.contains("unsafe-eval"));
        let html = index.text();
        assert!(html.contains("<div id=\"root\">"));

        let script = html
            .split('"')
            .find(|s| s.starts_with("/console/assets/") && s.ends_with(".js"))
            .expect("script reference in index.html");
        let js = get(&server, script);
        assert_eq!(js.status, 200);
        assert!(js
            .header("content-type")
            .unwrap()
            .starts_with("text/javascript"));
        assert!(js.header("cache-control").unwrap().contains("immutable"));

        // Client-side routes fall back to the app; missing files and traversal do not.
        assert_eq!(get(&server, "/console/users/42").text(), html);
        assert_eq!(get(&server, "/console/assets/missing.js").status, 404);
        assert_eq!(get(&server, "/console/..%2f..%2fCargo.toml").status, 404);
        // Extensionless traversal can only ever yield the app shell, never another file.
        let escaped = get(&server, "/console/%2e%2e/%2e%2e/etc/passwd");
        assert!(escaped.status == 404 || escaped.text() == html);

        // The signup page (issue #78): open without a session, its own page, no cookie, the same
        // CSP, and its script and style come from the same bundle.
        let signup = get(&server, "/signup");
        assert_eq!(signup.status, 200);
        assert!(signup
            .header("content-type")
            .unwrap()
            .starts_with("text/html"));
        assert_eq!(signup.header("cache-control"), Some("no-cache"));
        assert_eq!(signup.header("referrer-policy"), Some("no-referrer"));
        assert!(signup.header("set-cookie").is_none());
        let signup_csp = signup.header("content-security-policy").unwrap();
        assert!(
            signup_csp.contains("script-src 'self'")
                && signup_csp.contains("frame-ancestors 'none'")
        );
        let signup_html = signup.text();
        assert!(signup_html.contains("<div id=\"root\">"));
        assert_ne!(
            signup_html, html,
            "the signup page is not the console shell"
        );
        let signup_script = signup_html
            .split('"')
            .find(|s| s.starts_with("/console/assets/signup-") && s.ends_with(".js"))
            .expect("script reference in signup.html");
        assert_eq!(get(&server, signup_script).status, 200);
        // The resubmission form is the same page at its own path (ADR-0044); the page picks the
        // form from the path. Other paths below it, and the reserved recovery paths, do not exist.
        let resubmit = get(&server, "/signup/resubmit");
        assert_eq!(resubmit.status, 200);
        assert_eq!(resubmit.text(), signup_html);
        assert_eq!(resubmit.header("referrer-policy"), Some("no-referrer"));
        assert!(resubmit.header("set-cookie").is_none());
        assert_eq!(get(&server, "/signup/extra").status, 404);
        assert_eq!(get(&server, "/signup/resubmit/extra").status, 404);
        // The recovery pages are the same bundle; they have no form yet and point to an administrator.
        for path in ["/recovery/password", "/recovery/login-id"] {
            let page = get(&server, path);
            assert_eq!(page.status, 200, "{path}");
            assert_eq!(page.text(), signup_html);
            assert_eq!(page.header("referrer-policy"), Some("no-referrer"));
            assert!(page.header("set-cookie").is_none());
        }
        assert_eq!(get(&server, "/recovery").status, 404);
        assert_eq!(get(&server, "/recovery/other").status, 404);
    } else {
        assert!(
            std::env::var_os("SYNAPSE_LAB_REQUIRE_CONSOLE").is_none(),
            "console/dist was not embedded; run `npm --prefix console run build` first"
        );
        assert_eq!(get(&server, "/console/").status, 404);
        assert_eq!(get(&server, "/signup").status, 404);
        assert_eq!(get(&server, "/signup/resubmit").status, 404);
        assert_eq!(get(&server, "/recovery/password").status, 404);
    }

    assert_eq!(admin_login(&server).status, 200);

    // Hot backup while the server runs; the key file is not part of it.
    let backup = a.path("backups/one");
    let made = a.run(&["backup", backup.to_str().unwrap()], None);
    assert!(made.status.success(), "{}", stderr(&made));
    assert!(String::from_utf8_lossy(&made.stdout).contains("NOT part of this backup"));
    assert!(!backup.join("master.key").exists());
    let verified = a.run(&["verify-backup", backup.to_str().unwrap()], None);
    assert!(verified.status.success(), "{}", stderr(&verified));
    drop(server);

    // Disaster: a new machine with only the backup and the separately stored key.
    let b = Install::new();
    let blocked = b.run(&["restore", backup.to_str().unwrap()], None);
    assert!(!blocked.status.success());
    assert!(stderr(&blocked).contains("master key file"));
    assert!(!b.path("server.sqlite").exists());

    std::fs::create_dir_all(b.path("keys")).unwrap();
    std::fs::copy(a.path("keys/master.key"), b.path("keys/master.key")).unwrap();
    let restored = b.run(&["restore", backup.to_str().unwrap()], None);
    assert!(restored.status.success(), "{}", stderr(&restored));

    // Restore never overwrites an installation that has data.
    let again = b.run(&["restore", backup.to_str().unwrap()], None);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("refusing to overwrite"));

    let server_b = b.serve();
    let login = admin_login(&server_b);
    assert_eq!(login.status, 200, "restored admin can sign in");
    assert!(login.header("set-cookie").is_some());
}

#[test]
fn test_pkg_004_backup_refuses_uninitialized_database_and_bad_targets() {
    let a = Install::new();
    let target = a.path("backups/x");
    let out = a.run(&["backup", target.to_str().unwrap()], None);
    assert!(!out.status.success());
    assert!(
        !Path::new(&target).exists(),
        "failed backup leaves no directory"
    );

    assert!(!a.run(&["backup"], None).status.success());
    assert!(!a.run(&["restore", "a", "b"], None).status.success());
}

/// TEST-RET-004: the shipped server runs the retention job by itself as soon as it starts.
#[test]
fn test_ret_004_shipped_binary_cleans_up_expired_signups_at_start() {
    let install = Install::new();
    assert!(install.run(&["init"], None).status.success());
    let admin = install.run(
        &["bootstrap-admin", "sysadmin", "System Admin", "-"],
        Some(&format!("{PASSWORD}\n")),
    );
    assert!(admin.status.success(), "{}", stderr(&admin));

    let runtime = tokio::runtime::Runtime::new().unwrap();
    let url = format!("sqlite://{}", install.path("server.sqlite").display());
    let db = runtime.block_on(async {
        let db = synapse_lab_storage::init_sqlite_pool(&url).await.unwrap();
        for (id, created_at) in [
            ("usr_expired", "2020-01-01T00:00:00Z"),
            ("usr_current", "2999-01-01T00:00:00Z"),
        ] {
            sqlx::query(
                "INSERT INTO users (id, login_id, status, created_at) VALUES (?, ?, 'PENDING', ?)",
            )
            .bind(id)
            .bind(id)
            .bind(created_at)
            .execute(&db)
            .await
            .unwrap();
        }
        db
    });
    let remaining = |db: &sqlx::SqlitePool| -> Vec<String> {
        runtime.block_on(async {
            sqlx::query_as::<_, (String,)>("SELECT id FROM users WHERE status = 'PENDING'")
                .fetch_all(db)
                .await
                .unwrap()
                .into_iter()
                .map(|(id,)| id)
                .collect()
        })
    };

    let _server = install.serve();
    let deadline = Instant::now() + Duration::from_secs(20);
    while remaining(&db) != ["usr_current"] {
        assert!(
            Instant::now() < deadline,
            "the expired signup was not cleaned up: {:?}",
            remaining(&db)
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
