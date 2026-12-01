-- Persistent server secrets (docs/adr/0005-persistent-server-keys.md):
-- - `master_keys.check_json` proves a loaded key file belongs to this database
-- - `server_identity` is a single row; its presence means the installation is initialized

ALTER TABLE master_keys ADD COLUMN check_json TEXT NOT NULL DEFAULT '';

CREATE TABLE IF NOT EXISTS server_identity (
    id INTEGER PRIMARY KEY NOT NULL CHECK (id = 1),
    server_id TEXT NOT NULL,
    wrapped_login_hmac_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);
