-- Mail (SMTP) connection of this installation (issue #93, ADR-0051). One row, always present, so
-- `version` keeps counting across a delete and a re-creation (no ABA on the optimistic lock).
-- `host IS NULL` means "not set up". The password is sealed (api/src/sealed.rs); everything else
-- is not secret. `tested_at` is the last successful test send of the settings as they are now; any
-- change clears it, and only a tested connection counts as available.
CREATE TABLE IF NOT EXISTS mail_settings (
    id              INTEGER PRIMARY KEY CHECK (id = 1),
    host            TEXT,
    port            INTEGER,
    security        TEXT CHECK (security IS NULL OR security IN ('TLS', 'STARTTLS', 'NONE')),
    username        TEXT,
    password_sealed TEXT,
    from_address    TEXT,
    from_name       TEXT,
    ca_pem          TEXT,
    version         INTEGER NOT NULL,
    tested_at       TEXT,
    updated_by      TEXT,
    updated_at      TEXT
);

INSERT OR IGNORE INTO mail_settings (id, version) VALUES (1, 0);
