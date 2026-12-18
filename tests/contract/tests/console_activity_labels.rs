//! The console names every audit action an account's own activity list can show (issue #109).
//!
//! The list (`GET /admin/api/auth/activity`) returns audit action codes as they are and the
//! console turns them into words, so a code the two sides spell differently silently reads as
//! "other action". Both sources are compared as text: the codes are no part of the contract.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn server_sources() -> Vec<String> {
    let mut pending = vec![repo_root().join("server/crates/api/src")];
    let mut sources = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                sources.push(std::fs::read_to_string(path).unwrap());
            }
        }
    }
    sources
}

fn is_action(text: &str) -> bool {
    text.contains('.')
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c == '.')
}

/// Actions written out in an audit call that names an actor; the server's own work has none and
/// never reaches an activity list.
fn actions_with_an_actor(source: &str) -> BTreeSet<String> {
    source
        .split("record_audit_tx(")
        .skip(1)
        .filter_map(|call| {
            let call = call.split(';').next()?;
            let mut quoted = call.split('"');
            let before = quoted.next()?;
            let action = quoted.next()?;
            (before.contains("Some(") && is_action(action)).then(|| action.to_owned())
        })
        .collect()
}

/// The action codes one language's `actions` table has words for.
fn labelled_actions(messages: &str) -> BTreeSet<String> {
    messages
        .lines()
        .filter_map(|line| {
            let (code, _) = line.trim().strip_prefix('"')?.split_once("\":")?;
            is_action(code).then(|| code.to_owned())
        })
        .collect()
}

/// TEST-UI-049
#[test]
fn test_ui_049_the_console_names_every_action_an_account_can_have_in_its_activity() {
    let sources = server_sources();
    let recorded: BTreeSet<String> = sources
        .iter()
        .flat_map(|source| actions_with_an_actor(source))
        .collect();
    assert!(
        recorded.len() > 50,
        "audit calls are no longer recognized: {recorded:?}"
    );

    let i18n = std::fs::read_to_string(repo_root().join("console/src/lib/i18n.ts")).unwrap();
    let (korean, english) = i18n
        .split_once("const EN_MESSAGES")
        .expect("both languages are in i18n.ts");
    for (language, messages) in [("ko", korean), ("en", english)] {
        let labelled = labelled_actions(messages);
        let unnamed: Vec<_> = recorded.difference(&labelled).collect();
        assert!(
            unnamed.is_empty(),
            "{language} has no words for {unnamed:?}"
        );

        let stale: Vec<_> = labelled
            .iter()
            .filter(|code| {
                let literal = format!("\"{code}\"");
                !sources.iter().any(|source| source.contains(&literal))
            })
            .collect();
        assert!(
            stale.is_empty(),
            "{language} names actions the server never records: {stale:?}"
        );
    }
}
