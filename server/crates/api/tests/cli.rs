//! TEST-KEY-003: the shipped binary only serves with the keys created by `init`.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Runs the binary and fails if it keeps running (that is, if it started serving).
fn run(dir: &Path, args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_synapse-lab-console"))
        .args(args)
        .current_dir(dir)
        .env("SYNAPSE_LAB_DATABASE_URL", "sqlite://server.sqlite")
        .env("SYNAPSE_LAB_BLOB_DIR", "blobs")
        .env("SYNAPSE_LAB_MASTER_KEY_FILE", "master.key")
        .env("SYNAPSE_LAB_BIND", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn synapse-lab-console");
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().expect("poll child").is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("synapse-lab-console {args:?} did not exit");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.wait_with_output().expect("collect output")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn test_key_003_serving_requires_initialized_keys() {
    let dir = TempDir::new().unwrap();

    let before_init = run(dir.path(), &[]);
    assert!(!before_init.status.success());
    assert!(stderr(&before_init).contains("synapse-lab-console init"));
    assert!(!dir.path().join("master.key").exists());

    // A mistyped subcommand must not fall through to starting the server.
    let typo = run(dir.path(), &["int"]);
    assert!(!typo.status.success());
    assert!(stderr(&typo).contains("Usage:"));

    let init = run(dir.path(), &["init"]);
    assert!(init.status.success(), "{}", stderr(&init));
    let key = std::fs::read_to_string(dir.path().join("master.key")).unwrap();
    let key: serde_json::Value = serde_json::from_str(&key).unwrap();
    let secret = key["keys"][key["activeKid"].as_str().unwrap()]
        .as_str()
        .unwrap();
    let init_stdout = String::from_utf8_lossy(&init.stdout);
    assert!(!init_stdout.contains(secret) && !stderr(&init).contains(secret));

    let again = run(dir.path(), &["init"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("already initialized"));

    std::fs::remove_file(dir.path().join("master.key")).unwrap();
    let missing = run(dir.path(), &[]);
    assert!(!missing.status.success());
    assert!(stderr(&missing).contains("restore it from backup"));
    assert!(!dir.path().join("master.key").exists());
}
