//! Persistent server secrets (`docs/adr/0005-persistent-server-keys.md`).
//!
//! The master key lives only in a key file outside the database and blob store. The lease signing
//! key and the login-ID HMAC secret are stored in the database, wrapped by that master key.
//! [`initialize`] is the only place that creates secrets; [`load`] never does.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use adehone_crypto::{
    generate_content_key, generate_lease_signing_key, generate_prefixed_id, ContentKey,
    MasterKeyRing, WrappedKey,
};
use adehone_domain::format_unix_utc;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use thiserror::Error;
use zeroize::Zeroizing;

const KEY_FILE_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum KeyStoreError {
    #[error("master key file {0} does not exist; restore it from backup")]
    KeyFileMissing(PathBuf),
    #[error("master key file {path} is accessible to other users (mode {mode:03o}); run `chmod 600` on it")]
    KeyFileInsecure { path: PathBuf, mode: u32 },
    #[error("master key file {0} must not be inside the blob directory")]
    KeyFileInBlobDir(PathBuf),
    // Deliberately carries no parser detail, which could echo key material into logs.
    #[error("{0} is not a valid master key file")]
    KeyFileInvalid(PathBuf),
    #[error("cannot access master key file {path}: {source}")]
    KeyFileIo {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("this database is not initialized; run `adehone-admin init`")]
    NotInitialized,
    #[error("this database is already initialized")]
    AlreadyInitialized,
    #[error("this database holds data protected by keys that were never saved and cannot be recovered; start with a new database and blob directory")]
    UnrecoverableData,
    #[error("the master key file does not match this database (key id '{0}')")]
    KeyMismatch(String),
    #[error("stored server key material is damaged")]
    CorruptKeyMaterial,
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// Every long-lived secret and identifier the running server needs.
pub struct ServerKeys {
    pub master_keys: MasterKeyRing,
    pub lease_signing_key: SigningKey,
    pub lease_kid: String,
    pub server_id: String,
    pub login_hmac_secret: Zeroizing<[u8; 32]>,
}

/// Public half of the lease key, shipped in the linked edition's install configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeasePublicKey {
    pub server_id: String,
    pub kid: String,
    pub public_key: String,
}

#[derive(Debug)]
pub struct InitReport {
    pub lease: LeasePublicKey,
    /// `false` when an existing key file was reused instead of creating one.
    pub created_key_file: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct KeyFile {
    version: u32,
    active_kid: String,
    keys: BTreeMap<String, Zeroizing<String>>,
}

fn check_aad(kid: &str) -> Vec<u8> {
    format!("adehone:v1:master-key-check:{kid}").into_bytes()
}

fn lease_key_aad(kid: &str) -> Vec<u8> {
    format!("adehone:v1:lease-key:{kid}").into_bytes()
}

fn login_hmac_aad(server_id: &str) -> Vec<u8> {
    format!("adehone:v1:login-hmac:{server_id}").into_bytes()
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> KeyStoreError + '_ {
    move |source| KeyStoreError::KeyFileIo {
        path: path.to_owned(),
        source,
    }
}

/// Refuses a key file that a blob store backup would also capture.
fn check_location(key_file: &Path, blob_dir: &Path) -> Result<(), KeyStoreError> {
    let Ok(blob_dir) = fs::canonicalize(blob_dir) else {
        return Ok(()); // A directory that does not exist cannot contain the key file.
    };
    let resolved = fs::canonicalize(key_file).or_else(|_| {
        let parent = key_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::canonicalize(parent).map(|p| p.join(key_file.file_name().unwrap_or_default()))
    });
    match resolved {
        Ok(path) if path.starts_with(&blob_dir) => {
            Err(KeyStoreError::KeyFileInBlobDir(key_file.to_owned()))
        }
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn check_permissions(path: &Path, file: &File) -> Result<(), KeyStoreError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = file
        .metadata()
        .map_err(io_error(path))?
        .permissions()
        .mode()
        & 0o777;
    if mode & 0o077 != 0 {
        return Err(KeyStoreError::KeyFileInsecure {
            path: path.to_owned(),
            mode,
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_permissions(_path: &Path, _file: &File) -> Result<(), KeyStoreError> {
    Ok(())
}

/// Parsed key file: the active key ID and every key it contains.
struct MasterKeyFile {
    active_kid: String,
    kids: Vec<String>,
    ring: MasterKeyRing,
}

fn read_key_file(path: &Path) -> Result<MasterKeyFile, KeyStoreError> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(KeyStoreError::KeyFileMissing(path.to_owned()))
        }
        Err(e) => return Err(io_error(path)(e)),
    };
    check_permissions(path, &file)?;
    let mut raw = Zeroizing::new(String::new());
    file.read_to_string(&mut raw).map_err(io_error(path))?;

    let invalid = || KeyStoreError::KeyFileInvalid(path.to_owned());
    let parsed: KeyFile = serde_json::from_str(&raw).map_err(|_| invalid())?;
    if parsed.version != KEY_FILE_VERSION {
        return Err(invalid());
    }
    let mut keys = BTreeMap::new();
    for (kid, encoded) in &parsed.keys {
        let bytes = Zeroizing::new(B64.decode(encoded.as_bytes()).map_err(|_| invalid())?);
        let mut key: ContentKey = Zeroizing::new([0u8; 32]);
        if kid.is_empty() || bytes.len() != key.len() {
            return Err(invalid());
        }
        key.copy_from_slice(&bytes);
        keys.insert(kid.clone(), key);
    }
    let active = keys.get(&parsed.active_kid).ok_or_else(invalid)?.clone();
    let mut ring = MasterKeyRing::new(parsed.active_kid.clone(), active);
    let kids = keys.keys().cloned().collect();
    for (kid, key) in keys {
        ring.add_historical_key(kid, key);
    }
    Ok(MasterKeyFile {
        active_kid: parsed.active_kid,
        kids,
        ring,
    })
}

/// Writes a new owner-only key file and never overwrites an existing one.
fn create_key_file(path: &Path) -> Result<(), KeyStoreError> {
    let kid = generate_prefixed_id("mk");
    let key = generate_content_key();
    let contents = KeyFile {
        version: KEY_FILE_VERSION,
        active_kid: kid.clone(),
        keys: BTreeMap::from([(kid, Zeroizing::new(B64.encode(key.as_ref())))]),
    };
    let json = Zeroizing::new(
        serde_json::to_vec_pretty(&contents)
            .map_err(|_| KeyStoreError::KeyFileInvalid(path.to_owned()))?,
    );

    // A missing key directory is created owner-only; an existing one keeps its permissions.
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(io_error(path))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))
                    .map_err(io_error(path))?;
            }
        }
    }

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(io_error(path))?;
    file.write_all(&json).map_err(io_error(path))?;
    file.sync_all().map_err(io_error(path))?;

    // The database is committed next, so the new directory entry must be durable first.
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)
            .and_then(|dir| dir.sync_all())
            .map_err(io_error(path))?;
    }
    Ok(())
}

fn wrap(ring: &MasterKeyRing, secret: &ContentKey, aad: &[u8]) -> Result<String, KeyStoreError> {
    let wrapped = ring
        .wrap_content_key(secret, aad)
        .map_err(|_| KeyStoreError::CorruptKeyMaterial)?;
    serde_json::to_string(&wrapped).map_err(|_| KeyStoreError::CorruptKeyMaterial)
}

fn unwrap(ring: &MasterKeyRing, json: &str, aad: &[u8]) -> Result<ContentKey, KeyStoreError> {
    let wrapped: WrappedKey =
        serde_json::from_str(json).map_err(|_| KeyStoreError::CorruptKeyMaterial)?;
    ring.unwrap_content_key(&wrapped, aad)
        .map_err(|_| KeyStoreError::CorruptKeyMaterial)
}

async fn is_initialized(db: &SqlitePool) -> Result<bool, KeyStoreError> {
    let row = sqlx::query_as::<_, (i64,)>("SELECT id FROM server_identity WHERE id = 1")
        .fetch_optional(db)
        .await?;
    Ok(row.is_some())
}

/// Creates the installation's secrets exactly once, writing the key file if it does not exist.
pub async fn initialize(
    db: &SqlitePool,
    key_file: &Path,
    blob_dir: &Path,
    now_unix: i64,
) -> Result<InitReport, KeyStoreError> {
    if is_initialized(db).await? {
        return Err(KeyStoreError::AlreadyInitialized);
    }
    // Rows like these can only come from builds that generated throwaway keys at every start.
    let (orphaned,): (i64,) = sqlx::query_as(
        r#"SELECT (SELECT COUNT(*) FROM skill_versions)
                + (SELECT COUNT(*) FROM artifacts)
                + (SELECT COUNT(*) FROM reserved_login_ids)
                + (SELECT COUNT(*) FROM skill_uploads WHERE temp_wrapped_key_json IS NOT NULL)"#,
    )
    .fetch_one(db)
    .await?;
    if orphaned > 0 {
        return Err(KeyStoreError::UnrecoverableData);
    }

    check_location(key_file, blob_dir)?;
    // An existing file is kept, so `init` can be retried after a failed database write.
    let created_key_file = !key_file.exists();
    if created_key_file {
        create_key_file(key_file)?;
    }
    let master = read_key_file(key_file)?;

    let server_id = generate_prefixed_id("srv");
    let lease_kid = generate_prefixed_id("lk");
    let signing_key = generate_lease_signing_key();
    let signing_seed: ContentKey = Zeroizing::new(signing_key.to_bytes());
    let public_key = B64.encode(signing_key.verifying_key().as_bytes());
    let login_hmac = generate_content_key();
    let now_iso = format_unix_utc(now_unix);

    let mut tx = db.begin().await?;
    // The single-row primary key makes a concurrent `init` fail here.
    sqlx::query(
        "INSERT INTO server_identity (id, server_id, wrapped_login_hmac_json, created_at) VALUES (1, ?, ?, ?)",
    )
    .bind(&server_id)
    .bind(wrap(&master.ring, &login_hmac, &login_hmac_aad(&server_id))?)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;
    for kid in &master.kids {
        // `wrap_content_key` always uses the active key, so build a one-key ring per `kid`.
        let state = if *kid == master.active_kid {
            "ACTIVE"
        } else {
            "DECRYPT_ONLY"
        };
        let single = master
            .ring
            .only(kid)
            .map_err(|_| KeyStoreError::CorruptKeyMaterial)?;
        let check = wrap(&single, &Zeroizing::new([0u8; 32]), &check_aad(kid))?;
        sqlx::query(
            "INSERT INTO master_keys (kid, state, created_at, check_json) VALUES (?, ?, ?, ?)",
        )
        .bind(kid)
        .bind(state)
        .bind(&now_iso)
        .bind(check)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        r#"INSERT INTO lease_keys (kid, public_key_b64, encrypted_private_key_json, state, created_at)
           VALUES (?, ?, ?, 'ACTIVE', ?)"#,
    )
    .bind(&lease_kid)
    .bind(&public_key)
    .bind(wrap(&master.ring, &signing_seed, &lease_key_aad(&lease_kid))?)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        r#"INSERT INTO audit_logs
           (id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json)
           VALUES (?, ?, NULL, 'system.init_keys', 'server', ?, 'cli', 'SUCCESS', NULL)"#,
    )
    .bind(generate_prefixed_id("aud"))
    .bind(&now_iso)
    .bind(&server_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(InitReport {
        lease: LeasePublicKey {
            server_id,
            kid: lease_kid,
            public_key,
        },
        created_key_file,
    })
}

/// Confirms that `ring` can open every non-retired key check recorded in the database.
pub async fn verify_master_keys(
    db: &SqlitePool,
    ring: &MasterKeyRing,
) -> Result<(), KeyStoreError> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT kid, state, check_json FROM master_keys WHERE state != 'RETIRED'",
    )
    .fetch_all(db)
    .await?;
    let mut active_registered = false;
    for (kid, state, check_json) in rows {
        unwrap(ring, &check_json, &check_aad(&kid))
            .map_err(|_| KeyStoreError::KeyMismatch(kid.clone()))?;
        active_registered |= state == "ACTIVE" && kid == ring.active_kid();
    }
    if !active_registered {
        return Err(KeyStoreError::KeyMismatch(ring.active_kid().to_owned()));
    }
    Ok(())
}

/// Loads the secrets of an initialized installation, failing closed on any inconsistency.
pub async fn load(
    db: &SqlitePool,
    key_file: &Path,
    blob_dir: &Path,
) -> Result<ServerKeys, KeyStoreError> {
    let identity = sqlx::query_as::<_, (String, String)>(
        "SELECT server_id, wrapped_login_hmac_json FROM server_identity WHERE id = 1",
    )
    .fetch_optional(db)
    .await?;
    let Some((server_id, wrapped_hmac)) = identity else {
        return Err(KeyStoreError::NotInitialized);
    };
    check_location(key_file, blob_dir)?;
    let master = read_key_file(key_file)?.ring;
    verify_master_keys(db, &master).await?;

    let (lease_kid, public_key, wrapped_seed) = sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT kid, public_key_b64, encrypted_private_key_json
           FROM lease_keys WHERE state = 'ACTIVE'"#,
    )
    .fetch_optional(db)
    .await?
    .ok_or(KeyStoreError::CorruptKeyMaterial)?;
    let seed = unwrap(&master, &wrapped_seed, &lease_key_aad(&lease_kid))?;
    let lease_signing_key = SigningKey::from_bytes(&seed);
    // The exported public key must be the one that verifies what this server signs.
    if B64.encode(lease_signing_key.verifying_key().as_bytes()) != public_key {
        return Err(KeyStoreError::CorruptKeyMaterial);
    }
    let login_hmac_secret = unwrap(&master, &wrapped_hmac, &login_hmac_aad(&server_id))?;

    Ok(ServerKeys {
        master_keys: master,
        lease_signing_key,
        lease_kid,
        server_id,
        login_hmac_secret,
    })
}

/// Reads the active lease public key. Needs no master key.
pub async fn lease_public_key(db: &SqlitePool) -> Result<LeasePublicKey, KeyStoreError> {
    sqlx::query_as::<_, (String, String, String)>(
        r#"SELECT i.server_id, k.kid, k.public_key_b64
           FROM server_identity i JOIN lease_keys k ON k.state = 'ACTIVE'
           WHERE i.id = 1"#,
    )
    .fetch_optional(db)
    .await?
    .map(|(server_id, kid, public_key)| LeasePublicKey {
        server_id,
        kid,
        public_key,
    })
    .ok_or(KeyStoreError::NotInitialized)
}

#[cfg(test)]
#[path = "keystore_tests.rs"]
mod tests;
