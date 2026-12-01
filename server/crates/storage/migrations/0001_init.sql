-- Initial schema for adehone-admin (SQLite WAL, ANSI-portable where practical for future PostgreSQL).
-- Matches docs/architecture.md §5 and docs/user-approval.md §10.

CREATE TABLE IF NOT EXISTS departments (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY NOT NULL,
    login_id TEXT NOT NULL UNIQUE,
    password_hash TEXT,
    name TEXT,
    department_id TEXT REFERENCES departments(id),
    purpose TEXT,
    extra_json TEXT,
    status TEXT NOT NULL CHECK (status IN ('PENDING', 'ACTIVE', 'REJECTED', 'REVOKED', 'DELETED')),
    version INTEGER NOT NULL DEFAULT 1,
    must_change_password INTEGER NOT NULL DEFAULT 0,
    temp_password_expires_at TEXT,
    failed_count INTEGER NOT NULL DEFAULT 0,
    locked_until TEXT,
    approved_by TEXT,
    approved_at TEXT,
    last_login_at TEXT,
    created_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS user_status_history (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    from_status TEXT,
    to_status TEXT NOT NULL,
    reason TEXT,
    actor_id TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS user_consents (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    terms_version TEXT NOT NULL,
    agreed_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS admin_roles (
    user_id TEXT NOT NULL REFERENCES users(id),
    role TEXT NOT NULL CHECK (role IN ('SYSTEM_ADMIN', 'USER_ADMIN', 'SKILL_ADMIN', 'AUDITOR')),
    granted_by TEXT,
    granted_at TEXT NOT NULL,
    PRIMARY KEY (user_id, role)
);

CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    os TEXT NOT NULL,
    app_version TEXT NOT NULL,
    public_key_b64 TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    revoked_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_devices_user_pubkey ON devices(user_id, public_key_b64);

CREATE TABLE IF NOT EXISTS app_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    device_id TEXT NOT NULL REFERENCES devices(id),
    access_hash TEXT NOT NULL UNIQUE,
    refresh_hash TEXT NOT NULL UNIQUE,
    prev_refresh_hash TEXT,
    prev_refresh_grace_until TEXT,
    family_id TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    revoked_at TEXT,
    revoke_reason TEXT
);

CREATE INDEX IF NOT EXISTS idx_app_sessions_family ON app_sessions(family_id);
CREATE INDEX IF NOT EXISTS idx_app_sessions_user ON app_sessions(user_id);

CREATE TABLE IF NOT EXISTS password_change_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    token_hash TEXT NOT NULL UNIQUE,
    pending_device_json TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    used_at TEXT
);

CREATE TABLE IF NOT EXISTS admin_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    token_hash TEXT NOT NULL UNIQUE,
    csrf_hash TEXT NOT NULL,
    reauth_at TEXT,
    expires_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS lease_keys (
    kid TEXT PRIMARY KEY NOT NULL,
    public_key_b64 TEXT NOT NULL,
    encrypted_private_key_json TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('ACTIVE', 'VERIFY_ONLY', 'RETIRED')),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS reserved_login_ids (
    login_id_hmac TEXT PRIMARY KEY NOT NULL,
    deleted_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skills (
    id TEXT PRIMARY KEY NOT NULL,
    owner_id TEXT NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    visibility TEXT NOT NULL DEFAULT 'org',
    status TEXT NOT NULL DEFAULT 'ACTIVE',
    created_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_skills_active_name
    ON skills(name) WHERE deleted_at IS NULL;

CREATE TABLE IF NOT EXISTS skill_versions (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    bundle_digest TEXT NOT NULL,
    archive_sha256 TEXT NOT NULL,
    blob_sha256 TEXT NOT NULL,
    compressed_bytes INTEGER NOT NULL,
    manifest_json TEXT NOT NULL,
    wrapped_key_json TEXT NOT NULL,
    release_notes TEXT,
    status TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'BLOCKED')),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skill_uploads (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    skill_id TEXT NOT NULL,
    version_id TEXT NOT NULL,
    name TEXT NOT NULL,
    temp_blob_sha256 TEXT,
    temp_wrapped_key_json TEXT,
    status TEXT NOT NULL CHECK (status IN ('RESERVED', 'UPLOADED', 'FINALIZED', 'EXPIRED')),
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS skill_shares (
    id TEXT PRIMARY KEY NOT NULL,
    skill_id TEXT NOT NULL REFERENCES skills(id),
    pinned_version_id TEXT REFERENCES skill_versions(id),
    created_by TEXT NOT NULL REFERENCES users(id),
    expires_at TEXT,
    revoked_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY NOT NULL,
    owner_id TEXT NOT NULL REFERENCES users(id),
    title TEXT,
    file_name TEXT NOT NULL,
    content_type TEXT NOT NULL CHECK (content_type IN ('text/html', 'text/markdown')),
    revision INTEGER NOT NULL DEFAULT 1,
    blob_sha256 TEXT NOT NULL,
    wrapped_key_json TEXT NOT NULL,
    expires_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE TABLE IF NOT EXISTS master_keys (
    kid TEXT PRIMARY KEY NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('ACTIVE', 'DECRYPT_ONLY', 'RETIRED')),
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS idempotency_keys (
    scope_key TEXT NOT NULL,
    route TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    request_hash TEXT NOT NULL,
    response_status INTEGER NOT NULL,
    response_body_json TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    PRIMARY KEY (scope_key, route, idempotency_key)
);

CREATE TABLE IF NOT EXISTS policies (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY NOT NULL,
    created_at TEXT NOT NULL,
    actor_id TEXT,
    action TEXT NOT NULL,
    target_type TEXT NOT NULL,
    target_id TEXT,
    client_ip TEXT,
    result TEXT NOT NULL,
    metadata_json TEXT
);

CREATE INDEX IF NOT EXISTS idx_audit_logs_created_at ON audit_logs(created_at, id);
