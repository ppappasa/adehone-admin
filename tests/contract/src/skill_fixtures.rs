//! Shared Orca bundle builder and approved-user setup for the skill contract tests.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::write::GzEncoder;
use flate2::Compression;
use http::StatusCode;
use synapse_lab_api::dto::*;
use synapse_lab_skill_package::{
    classify_bytes, compute_bundle_digest, compute_identity_sha256, compute_skill_digest,
    sha256_hex, BundleManifest, ManifestFile, ManifestSkill, PluginJson,
};

use crate::{TestClient, TestServer};

fn make_ustar_header(name: &str, size: usize, executable: bool) -> [u8; 512] {
    let mut header = [0u8; 512];
    let (prefix, short_name) = if name.len() > 100 {
        let idx = name.rfind('/').expect("slash for prefix split");
        (&name[..idx], &name[idx + 1..])
    } else {
        ("", name)
    };
    header[..short_name.len()].copy_from_slice(short_name.as_bytes());
    let mode = if executable { 0o755 } else { 0o644 };
    header[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    header[108..116].copy_from_slice(b"0000000\0");
    header[116..124].copy_from_slice(b"0000000\0");
    header[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    header[136..148].copy_from_slice(b"00000000000\0");
    header[148..156].fill(b' ');
    header[156] = b'0';
    header[257..263].copy_from_slice(b"ustar\0");
    header[263..265].copy_from_slice(b"00");
    if !prefix.is_empty() {
        header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
    header[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    header
}

pub fn build_valid_bundle_archive(
    package_id: &str,
    version_id: &str,
    bundle_name: &str,
    script_body: &str,
) -> Vec<u8> {
    let skill_name = "corp-review";
    let skill_md =
        format!("---\nname: {skill_name}\ndescription: Code review helper\n---\n# Review\n");
    let files_raw: Vec<(&str, bool, &[u8])> = vec![
        ("SKILL.md", false, skill_md.as_bytes()),
        ("scripts/check.sh", true, script_body.as_bytes()),
    ];

    let mut manifest_files = Vec::new();
    let mut digest_inputs = Vec::new();
    for &(path, executable, data) in &files_raw {
        let classification = classify_bytes(data);
        let sha = sha256_hex(data);
        let id_sha = compute_identity_sha256(data, executable, classification);
        manifest_files.push(ManifestFile {
            path: path.into(),
            size: data.len() as u64,
            executable,
            classification,
            sha256: sha,
            identity_sha256: id_sha.clone(),
        });
        digest_inputs.push((path, executable, classification, id_sha));
    }
    let digest_refs: Vec<(&str, bool, _, &str)> = digest_inputs
        .iter()
        .map(|(p, e, c, id)| (*p, *e, *c, id.as_str()))
        .collect();
    let skill_digest = compute_skill_digest(&digest_refs);
    let bundle_digest = compute_bundle_digest(&[("sk_review_01", skill_name, &skill_digest)]);

    let plugin = PluginJson {
        name: bundle_name.into(),
        version: version_id.into(),
        description: Some("Corporate code review bundle".into()),
    };
    let manifest = BundleManifest {
        schema_version: 1,
        package_id: package_id.into(),
        version_id: version_id.into(),
        bundle_name: bundle_name.into(),
        description: "Corporate code review bundle".into(),
        created_at: "2026-12-01T00:00:00Z".into(),
        skills: vec![ManifestSkill {
            id: "sk_review_01".into(),
            name: skill_name.into(),
            description: "Code review helper".into(),
            digest: skill_digest,
            files: manifest_files,
        }],
        bundle_digest,
    };

    let plugin_bytes = serde_json::to_vec(&plugin).unwrap();
    let manifest_bytes = serde_json::to_vec(&manifest).unwrap();

    let mut tar = Vec::new();
    let mut append = |path: &str, executable: bool, data: &[u8]| {
        tar.extend_from_slice(&make_ustar_header(path, data.len(), executable));
        tar.extend_from_slice(data);
        let rem = data.len() % 512;
        if rem != 0 {
            tar.resize(tar.len() + (512 - rem), 0);
        }
    };
    append("plugin.json", false, &plugin_bytes);
    append(
        "dev.orca.skill-sharing/manifest.json",
        false,
        &manifest_bytes,
    );
    for &(path, executable, data) in &files_raw {
        append(&format!("skills/{skill_name}/{path}"), executable, data);
    }
    tar.resize(tar.len() + 1024, 0);

    let mut enc = GzEncoder::new(Vec::new(), Compression::none());
    enc.write_all(&tar).unwrap();
    enc.finish().unwrap()
}

/// An approved user who has logged in: the app session and the user ID read back from `/me`.
pub struct ActiveUser {
    pub session: SessionDto,
    pub id: String,
}

pub async fn setup_admin_and_users(server: &TestServer) -> (TestClient, ActiveUser, ActiveUser) {
    server
        .bootstrap_admin(
            "sysadmin",
            "System Admin",
            "CorpRootKey!2026",
            "Engineering",
        )
        .await;
    let admin_login_resp = server
        .client()
        .post_json(
            "/admin/api/auth/login",
            &AdminLoginRequest {
                login_id: "sysadmin".into(),
                password: "CorpRootKey!2026".into(),
            },
        )
        .await;
    assert_eq!(admin_login_resp.status, StatusCode::OK);
    let cookie = admin_login_resp.extract_cookie_pair().unwrap();
    let me: AdminMeResponse = admin_login_resp.json();
    let admin = server
        .client()
        .with_admin_session(cookie, Some(me.csrf_token));

    let form: SignupSettingsResponse = server
        .client()
        .get("/v1/synapse-lab/signup-settings")
        .await
        .json();

    let create_active_user = |login_id: &'static str, name: &'static str, pw: &'static str| {
        let terms = form.terms_version.clone();
        let adm = admin.clone();
        async move {
            assert_eq!(
                server
                    .client()
                    .post_json(
                        "/v1/synapse-lab/signups",
                        &SignupRequest {
                            login_id: login_id.into(),
                            password: pw.into(),
                            name: name.into(),
                            department: Some("Engineering".into()),
                            email: Some("applicant@example.com".into()),
                            phone: Some("010-1234-5678".into()),
                            purpose: "Internal engineering skill sharing workflow".into(),
                            group_id: None,
                            terms_version: terms,
                        },
                    )
                    .await
                    .status,
                StatusCode::ACCEPTED
            );
            let list: AdminUserListResponse = adm
                .get(&format!("/admin/api/users?q={login_id}"))
                .await
                .json();
            let u = list
                .items
                .into_iter()
                .find(|x| x.login_id == login_id)
                .unwrap();
            assert_eq!(
                adm.post_json(
                    &format!("/admin/api/users/{}/approve", u.id),
                    &AdminStateTransitionRequest {
                        version: u.version,
                        reason: None,
                    }
                )
                .await
                .status,
                StatusCode::OK
            );
            let auth: AuthLoginResponse = server
                .client()
                .post_json(
                    "/v1/synapse-lab/auth/login",
                    &LoginRequest {
                        login_id: login_id.into(),
                        password: pw.into(),
                        device_id: None,
                    },
                )
                .await
                .json();
            let me: UserMeResponse = server
                .client()
                .with_bearer(auth.session.access_token.clone())
                .get("/v1/synapse-lab/me")
                .await
                .json();
            ActiveUser {
                session: auth.session,
                id: me.id,
            }
        }
    };

    let alice = create_active_user("alice.dev", "Alice Dev", "AliceSkillPass!26").await;
    let bob = create_active_user("bob.dev", "Bob Dev", "BobSkillPass!2026").await;
    (admin, alice, bob)
}

/// Approves a pending share request the way the console does: read the lock value, then decide.
pub async fn approve_version(admin: &TestClient, skill_id: &str, version_id: &str) {
    let detail: AdminSkillDetailResponse = admin
        .get(&format!("/admin/api/skills/{skill_id}"))
        .await
        .json();
    let version = detail
        .versions
        .iter()
        .find(|v| v.id == version_id)
        .expect("version to approve")
        .version;
    let resp = admin
        .post_json(
            &format!("/admin/api/skills/{skill_id}/versions/{version_id}/approve"),
            &AdminSkillApproveRequest {
                version,
                scope: None,
                group_id: None,
                target_group_ids: None,
            },
        )
        .await;
    assert_eq!(
        resp.status,
        StatusCode::OK,
        "approve: {}",
        String::from_utf8_lossy(&resp.body)
    );
}

pub fn collect_blob_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                out.extend(collect_blob_files(&p));
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
    out
}
