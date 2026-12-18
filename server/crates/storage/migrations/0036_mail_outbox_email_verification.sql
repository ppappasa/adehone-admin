-- Outgoing mail queue and the verified mark of an account's email address (issue #93, ADR-0054).
--
-- `mail_outbox`: every message the server sends goes through this table, so a request never waits
-- for the mail server and its answer cannot show whether a message was sent. `message_sealed`
-- holds the address and the one-time code together (the row id is the associated data, see
-- api/src/sealed.rs); it is set to NULL the moment the row is finished, so a finished row keeps
-- only facts: the kind, the account, the times, the attempts and one fixed failure code.
-- `recipient_mac` is a keyed hash of the lower-cased address, only to count sends per address.
-- Times are Unix seconds. `SENDING` is a lease: `next_attempt_at` is when another pass may take
-- the row again if the process stopped in the middle.
CREATE TABLE IF NOT EXISTS mail_outbox (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('EMAIL_VERIFICATION')),
    user_id TEXT REFERENCES users(id) ON DELETE SET NULL,
    recipient_mac TEXT NOT NULL,
    message_sealed TEXT,
    status TEXT NOT NULL DEFAULT 'QUEUED'
        CHECK (status IN ('QUEUED', 'SENDING', 'SENT', 'FAILED')),
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    finished_at INTEGER,
    failure TEXT
);

CREATE INDEX IF NOT EXISTS idx_mail_outbox_due ON mail_outbox(status, next_attempt_at);
CREATE INDEX IF NOT EXISTS idx_mail_outbox_user ON mail_outbox(user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_mail_outbox_recipient ON mail_outbox(recipient_mac, created_at);
CREATE INDEX IF NOT EXISTS idx_mail_outbox_created ON mail_outbox(created_at);

-- The code an account holder was sent to prove an address is theirs. One row per account: asking
-- again replaces it. The code is kept only as a keyed hash; `address_mac` ties it to the address it
-- was sent to, so a code never verifies an address changed since. Five wrong tries delete the row.
CREATE TABLE IF NOT EXISTS email_verifications (
    user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_mac TEXT NOT NULL,
    address_mac TEXT NOT NULL,
    outbox_id TEXT,
    wrong_count INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
);

-- The verified mark is a keyed hash of the account and the address that was proven. The address
-- counts as verified only while the hash of the address now on file equals it, so any change of
-- the address, from any screen, drops the mark without that code having to know about it.
ALTER TABLE users ADD COLUMN email_verified_mac TEXT;
ALTER TABLE users ADD COLUMN email_verified_at TEXT;
