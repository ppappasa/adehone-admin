-- Removes the offline lease and the device concept (docs/adr/0013-remove-offline-lease-and-device.md).
--
-- `app_sessions` references `devices` and migrations run inside a transaction (where foreign keys
-- cannot be switched off), so the sessions table is rebuilt without the reference before
-- `devices` is dropped. Existing sessions keep working; nothing else references `app_sessions`.

CREATE TABLE app_sessions_new (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    access_hash TEXT NOT NULL UNIQUE,
    refresh_hash TEXT NOT NULL UNIQUE,
    prev_refresh_hash TEXT,
    prev_refresh_grace_until TEXT,
    family_id TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    revoked_at TEXT,
    revoke_reason TEXT,
    grace_response_enc TEXT
);

INSERT INTO app_sessions_new
    (id, user_id, access_hash, refresh_hash, prev_refresh_hash, prev_refresh_grace_until,
     family_id, expires_at, revoked_at, revoke_reason, grace_response_enc)
SELECT id, user_id, access_hash, refresh_hash, prev_refresh_hash, prev_refresh_grace_until,
       family_id, expires_at, revoked_at, revoke_reason, grace_response_enc
FROM app_sessions;

DROP TABLE app_sessions;
ALTER TABLE app_sessions_new RENAME TO app_sessions;
CREATE INDEX idx_app_sessions_family ON app_sessions(family_id);
CREATE INDEX idx_app_sessions_user ON app_sessions(user_id);

CREATE TABLE password_change_tokens_new (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TEXT NOT NULL,
    used_at TEXT
);

INSERT INTO password_change_tokens_new (id, user_id, token_hash, expires_at, used_at)
SELECT id, user_id, token_hash, expires_at, used_at FROM password_change_tokens;

DROP TABLE password_change_tokens;
ALTER TABLE password_change_tokens_new RENAME TO password_change_tokens;

DROP TABLE devices;
DROP TABLE lease_keys;
