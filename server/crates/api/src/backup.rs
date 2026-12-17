//! Backup and restore of everything an installation stores, **except the master key**.
//!
//! A backup directory holds a consistent SQLite snapshot (`VACUUM INTO`), the ciphertext blobs
//! that snapshot references, and a manifest with checksums. It deliberately never contains the
//! master key file: ciphertext and the key that opens it must live in different places
//! (docs/architecture.md §5, ADR-0005). Restore therefore refuses to run until the operator has
//! put the key file back, then proves the key opens the restored database before it reports
//! success. Restore never overwrites existing data.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use synapse_lab_domain::format_unix_utc;
use synapse_lab_storage::init_sqlite_pool;

use crate::keystore;

const FORMAT_VERSION: u32 = 1;
const MANIFEST_FILE: &str = "manifest.json";
const DB_FILE: &str = "synapse-lab-console.sqlite";
const BLOB_DIR: &str = "blobs";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format_version: u32,
    pub created_at: String,
    pub server_version: String,
    pub server_id: String,
    /// Key ids the matching key file must contain. The keys themselves are never recorded.
    pub master_key_ids: Vec<String>,
    pub database_sha256: String,
    pub database_bytes: u64,
    pub blob_bytes: u64,
    pub blobs: Vec<String>,
}

#[derive(Debug)]
pub struct BackupReport {
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// Ciphertext of deleted records that was already gone and therefore not backed up.
    pub skipped_deleted_blobs: usize,
}

#[derive(Debug)]
pub struct RestoreReport {
    pub manifest: Manifest,
    pub blob_count: usize,
}

/// A ciphertext reference found in the database snapshot.
struct BlobRef {
    sha256: String,
    /// Live records must have their ciphertext; deleted or abandoned ones may not.
    required: bool,
}

/// Extracts the filesystem path from a `sqlite://` or `sqlite:` URL (without query options).
pub fn sqlite_file_path(url: &str) -> anyhow::Result<PathBuf> {
    let rest = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))
        .with_context(|| format!("not a sqlite URL: {url}"))?;
    let path = rest.split('?').next().unwrap_or(rest);
    ensure!(
        !path.is_empty() && !path.starts_with(":memory:"),
        "the database URL must point to a file"
    );
    Ok(PathBuf::from(path))
}

fn is_blob_name(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn blob_rel(sha: &str) -> PathBuf {
    Path::new(&sha[0..2]).join(sha)
}

fn sha256_file(path: &Path) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let bytes = io::copy(&mut file, &mut hasher)?;
    Ok((hex::encode(hasher.finalize()), bytes))
}

fn io_ctx<T>(r: io::Result<T>, what: &str, path: &Path) -> anyhow::Result<T> {
    r.with_context(|| format!("{what} {}", path.display()))
}

/// Ciphertext the database points at. Live skills and artifacts must have theirs.
async fn referenced_blobs(db: &SqlitePool) -> anyhow::Result<Vec<BlobRef>> {
    let rows = sqlx::query_as::<_, (String, i64)>(
        // A version rejected by the secret scan has no ciphertext (its `blob_sha256` is empty).
        r#"SELECT v.blob_sha256, (s.deleted_at IS NULL) FROM skill_versions v
               JOIN skills s ON s.id = v.skill_id
               WHERE v.blob_sha256 <> ''
           UNION ALL
           SELECT blob_sha256, (deleted_at IS NULL) FROM artifacts
           UNION ALL
           SELECT temp_blob_sha256, 0 FROM skill_uploads WHERE temp_blob_sha256 IS NOT NULL"#,
    )
    .fetch_all(db)
    .await?;
    let mut merged: std::collections::BTreeMap<String, bool> = Default::default();
    for (sha, required) in rows {
        ensure!(
            is_blob_name(&sha),
            "database holds an invalid blob reference"
        );
        *merged.entry(sha).or_default() |= required != 0;
    }
    Ok(merged
        .into_iter()
        .map(|(sha256, required)| BlobRef { sha256, required })
        .collect())
}

fn private_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn dir_is_empty(path: &Path) -> io::Result<bool> {
    match fs::read_dir(path) {
        Ok(mut entries) => Ok(entries.next().is_none()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

/// Canonicalizes the longest existing ancestor and appends the not-yet-created remainder.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut rest = Vec::new();
    let mut cur = path.to_owned();
    loop {
        if let Ok(real) = fs::canonicalize(&cur) {
            return Some(rest.iter().rev().fold(real, |acc, part| acc.join(part)));
        }
        rest.push(cur.file_name()?.to_owned());
        cur = cur.parent()?.to_owned();
    }
}

fn is_inside(child: &Path, parent: &Path) -> bool {
    match (resolve(child), resolve(parent)) {
        (Some(c), Some(p)) => c.starts_with(p),
        _ => false,
    }
}

/// Writes a backup of `db` and the referenced blobs under `blob_root` into `dest`.
///
/// `dest` must be missing or empty, and must not be inside the blob directory.
pub async fn create_backup(
    db: &SqlitePool,
    blob_root: &Path,
    dest: &Path,
    now_unix: i64,
) -> anyhow::Result<BackupReport> {
    ensure!(
        dir_is_empty(dest).unwrap_or(false),
        "backup target {} must be an empty or missing directory",
        dest.display()
    );
    ensure!(
        !is_inside(dest, blob_root),
        "backup target must not be inside the blob directory"
    );
    let existed = dest.exists();
    io_ctx(private_dir(dest), "cannot create", dest)?;
    let dest = fs::canonicalize(dest)?;
    // A half-written backup must not look like a usable one, and must not block the retry.
    match write_backup(db, blob_root, &dest, now_unix).await {
        Ok(report) => Ok(report),
        Err(e) => {
            if existed {
                if let Ok(entries) = fs::read_dir(&dest) {
                    for entry in entries.flatten() {
                        let _ = fs::remove_dir_all(entry.path())
                            .or_else(|_| fs::remove_file(entry.path()));
                    }
                }
            } else {
                let _ = fs::remove_dir_all(&dest);
            }
            Err(e)
        }
    }
}

async fn write_backup(
    db: &SqlitePool,
    blob_root: &Path,
    dest: &Path,
    now_unix: i64,
) -> anyhow::Result<BackupReport> {
    let dest = dest.to_owned();

    // Take the database snapshot first; the blobs it references are then copied and verified.
    let snapshot = dest.join(DB_FILE);
    let snapshot_str = snapshot
        .to_str()
        .context("backup path must be valid UTF-8")?;
    sqlx::query("VACUUM INTO ?")
        .bind(snapshot_str)
        .execute(db)
        .await
        .context("database snapshot failed")?;

    let snap_db = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&snapshot)
                .read_only(true)
                .immutable(true),
        )
        .await
        .context("cannot open the database snapshot")?;
    let refs = referenced_blobs(&snap_db).await?;
    let server_id: String =
        sqlx::query_scalar("SELECT server_id FROM server_identity WHERE id = 1")
            .fetch_optional(&snap_db)
            .await?
            .context("this database is not initialized; there is nothing to back up")?;
    let master_key_ids: Vec<String> =
        sqlx::query_scalar("SELECT kid FROM master_keys WHERE state != 'RETIRED' ORDER BY kid")
            .fetch_all(&snap_db)
            .await?;
    snap_db.close().await;

    let blob_root = blob_root.to_owned();
    let out = dest.clone();
    let (blobs, blob_bytes, skipped) =
        tokio::task::spawn_blocking(move || copy_blobs(&blob_root, &out.join(BLOB_DIR), &refs))
            .await??;

    let (database_sha256, database_bytes) =
        io_ctx(sha256_file(&snapshot), "cannot read", &snapshot)?;
    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        created_at: format_unix_utc(now_unix),
        server_version: crate::SERVER_VERSION.to_owned(),
        server_id,
        master_key_ids,
        database_sha256,
        database_bytes,
        blob_bytes,
        blobs,
    };
    let manifest_path = dest.join(MANIFEST_FILE);
    let mut file = io_ctx(
        fs::File::create(&manifest_path),
        "cannot write",
        &manifest_path,
    )?;
    file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    file.sync_all()?;

    Ok(BackupReport {
        dir: dest,
        manifest,
        skipped_deleted_blobs: skipped,
    })
}

fn copy_blobs(
    src_root: &Path,
    dst_root: &Path,
    refs: &[BlobRef],
) -> anyhow::Result<(Vec<String>, u64, usize)> {
    private_dir(dst_root)?;
    let (mut copied, mut total, mut skipped) = (Vec::new(), 0u64, 0usize);
    for blob in refs {
        let src = src_root.join(blob_rel(&blob.sha256));
        let (actual, bytes) = match sha256_file(&src) {
            Ok(v) => v,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !blob.required => {
                skipped += 1;
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                bail!(
                    "ciphertext {} is referenced by the database but missing from the blob directory",
                    blob.sha256
                )
            }
            Err(e) => return Err(e).with_context(|| format!("cannot read blob {}", blob.sha256)),
        };
        ensure!(
            actual == blob.sha256,
            "ciphertext {} is corrupt on disk",
            blob.sha256
        );
        let dst = dst_root.join(blob_rel(&blob.sha256));
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&src, &dst).with_context(|| format!("cannot copy blob {}", blob.sha256))?;
        // Re-verify what landed in the backup, not just what was read.
        ensure!(
            sha256_file(&dst)?.0 == blob.sha256,
            "ciphertext {} changed while it was copied; retry the backup",
            blob.sha256
        );
        copied.push(blob.sha256.clone());
        total += bytes;
    }
    Ok((copied, total, skipped))
}

/// Checks a backup directory without touching any installation: manifest, database checksum,
/// and that the blob files are exactly the listed, uncorrupted ones.
pub fn verify_backup(dir: &Path) -> anyhow::Result<Manifest> {
    let manifest_path = dir.join(MANIFEST_FILE);
    let raw = io_ctx(fs::read(&manifest_path), "cannot read", &manifest_path)?;
    let manifest: Manifest =
        serde_json::from_slice(&raw).context("manifest.json is not a valid backup manifest")?;
    ensure!(
        manifest.format_version == FORMAT_VERSION,
        "unsupported backup format version {}",
        manifest.format_version
    );

    let db_path = dir.join(DB_FILE);
    let (sha, bytes) = io_ctx(sha256_file(&db_path), "cannot read", &db_path)?;
    ensure!(
        sha == manifest.database_sha256 && bytes == manifest.database_bytes,
        "the database snapshot does not match its checksum"
    );

    let listed: BTreeSet<&str> = manifest.blobs.iter().map(String::as_str).collect();
    ensure!(
        listed.len() == manifest.blobs.len() && listed.iter().all(|s| is_blob_name(s)),
        "manifest lists invalid or duplicate blobs"
    );
    let mut found = BTreeSet::new();
    let blob_root = dir.join(BLOB_DIR);
    if blob_root.exists() {
        for shard in io_ctx(fs::read_dir(&blob_root), "cannot read", &blob_root)? {
            let shard = shard?.path();
            for entry in io_ctx(fs::read_dir(&shard), "cannot read", &shard)? {
                let path = entry?.path();
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| is_blob_name(n))
                    .with_context(|| format!("unexpected file in backup: {}", path.display()))?
                    .to_owned();
                ensure!(
                    shard.file_name().and_then(|s| s.to_str()) == Some(&name[0..2]),
                    "blob {name} is in the wrong directory"
                );
                ensure!(
                    io_ctx(sha256_file(&path), "cannot read", &path)?.0 == name,
                    "ciphertext {name} in the backup is corrupt"
                );
                found.insert(name);
            }
        }
    }
    let found_refs: BTreeSet<&str> = found.iter().map(String::as_str).collect();
    ensure!(
        found_refs == listed,
        "the backup's blob files do not match its manifest"
    );
    Ok(manifest)
}

/// Restores `backup_dir` into empty locations and proves the key file opens the result.
///
/// Fails without changing anything when the targets already hold data or the key file is
/// missing. When a check after copying fails, everything that was created is removed again.
pub async fn restore_backup(
    backup_dir: &Path,
    db_path: &Path,
    blob_root: &Path,
    key_file: &Path,
) -> anyhow::Result<RestoreReport> {
    let dir = backup_dir.to_owned();
    let manifest = tokio::task::spawn_blocking(move || verify_backup(&dir)).await??;

    ensure!(
        key_file.exists(),
        "master key file {} does not exist; put the key file from its separate backup there first",
        key_file.display()
    );
    for suffix in ["", "-wal", "-shm"] {
        let mut name = db_path.as_os_str().to_owned();
        name.push(suffix);
        ensure!(
            !Path::new(&name).exists(),
            "refusing to overwrite existing database {}",
            Path::new(&name).display()
        );
    }
    ensure!(
        dir_is_empty(blob_root)?,
        "refusing to restore into non-empty blob directory {}",
        blob_root.display()
    );

    let blob_dir_existed = blob_root.exists();
    let (src, db_dst, blob_dst) = (
        backup_dir.to_owned(),
        db_path.to_owned(),
        blob_root.to_owned(),
    );
    let files = manifest.blobs.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        if let Some(parent) = db_dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src.join(DB_FILE), &db_dst).context("cannot write the restored database")?;
        for sha in &files {
            let dst = blob_dst.join(blob_rel(sha));
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(src.join(BLOB_DIR).join(blob_rel(sha)), &dst)
                .with_context(|| format!("cannot restore blob {sha}"))?;
        }
        Ok(())
    })
    .await??;

    let outcome = check_restored(db_path, blob_root, key_file, &manifest).await;
    if let Err(e) = outcome {
        let _ = fs::remove_file(db_path);
        for suffix in ["-wal", "-shm"] {
            let mut name = db_path.as_os_str().to_owned();
            name.push(suffix);
            let _ = fs::remove_file(name);
        }
        let _ = if blob_dir_existed {
            fs::read_dir(blob_root).map(|entries| {
                for entry in entries.flatten() {
                    let _ = fs::remove_dir_all(entry.path());
                }
            })
        } else {
            fs::remove_dir_all(blob_root)
        };
        return Err(e.context("restore rolled back; nothing was left behind"));
    }
    Ok(RestoreReport {
        blob_count: manifest.blobs.len(),
        manifest,
    })
}

async fn check_restored(
    db_path: &Path,
    blob_root: &Path,
    key_file: &Path,
    manifest: &Manifest,
) -> anyhow::Result<()> {
    let url = format!("sqlite://{}", db_path.display());
    let db = init_sqlite_pool(&url)
        .await
        .context("restored database cannot be opened")?;
    let result = async {
        let keys = keystore::load(&db, key_file, blob_root)
            .await
            .context("the master key file does not open the restored data")?;
        ensure!(
            keys.server_id == manifest.server_id,
            "restored database belongs to a different server"
        );
        for blob in referenced_blobs(&db).await? {
            ensure!(
                !blob.required || blob_root.join(blob_rel(&blob.sha256)).exists(),
                "ciphertext {} is missing after restore",
                blob.sha256
            );
        }
        Ok(())
    }
    .await;
    db.close().await;
    result
}
