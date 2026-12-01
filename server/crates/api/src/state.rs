use std::sync::Arc;
use std::time::Instant;

use adehone_crypto::{
    generate_content_key, generate_lease_signing_key, generate_prefixed_id, hash_password,
    MasterKeyRing,
};
use adehone_domain::{
    format_unix_utc, normalize_and_validate_login_id, validate_name, validate_password, Clock,
    SystemClock,
};
use adehone_storage::LocalFsBlobStore;
use ed25519_dalek::{SigningKey, VerifyingKey};
use sqlx::SqlitePool;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

/// Shared server application state.
pub struct AppState {
    pub db: SqlitePool,
    pub blobs: LocalFsBlobStore,
    pub master_keys: MasterKeyRing,
    pub lease_signing_key: SigningKey,
    pub lease_kid: String,
    pub server_id: String,
    pub hmac_secret: Zeroizing<[u8; 32]>,
    pub dummy_password_hash: String,
    pub clock: Arc<dyn Clock>,
    pub archive_validation_permits: Arc<Semaphore>,
    pub started_at: Instant,
}

impl AppState {
    pub fn new(
        db: SqlitePool,
        blobs: LocalFsBlobStore,
        master_keys: MasterKeyRing,
        max_concurrent_archive_validations: usize,
    ) -> Arc<Self> {
        Self::with_clock(
            db,
            blobs,
            master_keys,
            generate_lease_signing_key(),
            "lk-1",
            "srv-default",
            Arc::new(SystemClock),
            max_concurrent_archive_validations,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_clock(
        db: SqlitePool,
        blobs: LocalFsBlobStore,
        master_keys: MasterKeyRing,
        lease_signing_key: SigningKey,
        lease_kid: impl Into<String>,
        server_id: impl Into<String>,
        clock: Arc<dyn Clock>,
        max_concurrent_archive_validations: usize,
    ) -> Arc<Self> {
        // Precompute a valid Argon2id hash once for constant-time non-existent account verification.
        let dummy_password_hash = hash_password("dummy-timing-mitigation-secret-value")
            .expect("dummy Argon2id hash must succeed");
        Arc::new(Self {
            db,
            blobs,
            master_keys,
            lease_signing_key,
            lease_kid: lease_kid.into(),
            server_id: server_id.into(),
            hmac_secret: generate_content_key(),
            dummy_password_hash,
            clock,
            archive_validation_permits: Arc::new(Semaphore::new(
                max_concurrent_archive_validations.max(1),
            )),
            started_at: Instant::now(),
        })
    }

    pub fn lease_verifying_key(&self) -> VerifyingKey {
        self.lease_signing_key.verifying_key()
    }
}

/// Ensures at least one default department exists and bootstraps an initial `SYSTEM_ADMIN`
/// exclusively through server CLI or test setup (never shipped as default credentials).
pub async fn bootstrap_system_admin(
    db: &SqlitePool,
    clock: &dyn Clock,
    login_id: &str,
    name: &str,
    password: &str,
    department_name: &str,
) -> anyhow::Result<String> {
    let normalized_login = normalize_and_validate_login_id(login_id)?;
    let valid_name = validate_name(name)?;
    validate_password(password, &normalized_login)?;
    let pw_hash = hash_password(password)?;
    let now_iso = format_unix_utc(clock.now_unix());

    let mut tx = db.begin().await?;

    let dept_id: String = if let Some((existing,)) =
        sqlx::query_as::<_, (String,)>("SELECT id FROM departments WHERE name = ?")
            .bind(department_name)
            .fetch_optional(&mut *tx)
            .await?
    {
        existing
    } else {
        let id = generate_prefixed_id("dep");
        sqlx::query("INSERT INTO departments (id, name, active, created_at) VALUES (?, ?, 1, ?)")
            .bind(&id)
            .bind(department_name)
            .bind(&now_iso)
            .execute(&mut *tx)
            .await?;
        id
    };

    let user_id = generate_prefixed_id("usr");
    sqlx::query(
        r#"INSERT INTO users
           (id, login_id, password_hash, name, department_id, purpose, status, version,
            must_change_password, failed_count, approved_at, created_at)
           VALUES (?, ?, ?, ?, ?, 'Initial system administrator bootstrap', 'ACTIVE', 1, 0, 0, ?, ?)"#,
    )
    .bind(&user_id)
    .bind(&normalized_login)
    .bind(&pw_hash)
    .bind(&valid_name)
    .bind(&dept_id)
    .bind(&now_iso)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO admin_roles (user_id, role, granted_by, granted_at) VALUES (?, 'SYSTEM_ADMIN', NULL, ?)",
    )
    .bind(&user_id)
    .bind(&now_iso)
    .execute(&mut *tx)
    .await?;

    let audit_id = generate_prefixed_id("aud");
    sqlx::query(
        r#"INSERT INTO audit_logs
           (id, created_at, actor_id, action, target_type, target_id, client_ip, result, metadata_json)
           VALUES (?, ?, NULL, 'system.bootstrap_admin', 'user', ?, 'cli', 'SUCCESS', NULL)"#,
    )
    .bind(&audit_id)
    .bind(&now_iso)
    .bind(&user_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(user_id)
}
