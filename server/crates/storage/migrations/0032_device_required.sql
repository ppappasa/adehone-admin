-- A registered device is a condition of signing in with the linked client (issue #94, ADR-0050).
--
-- `device_registration_tokens` hold the one-time proof that the password was just checked: a
-- sign-in refused with `device_registration_required` or `device_mismatch` hands one to the
-- client, which spends it on registering this computer or on asking for a reset. Only the SHA-256
-- of the token is stored. Times are Unix seconds. Rows are swept after they expire.
CREATE TABLE IF NOT EXISTS device_registration_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_device_registration_tokens_expires
    ON device_registration_tokens(expires_at);

-- A person who cannot use the registered computer asks an administrator to remove the device.
-- An account has at most one PENDING request. `version` is the optimistic lock the decider sends
-- back. The device's name and date are copied so the decider sees what is registered. A request
-- is REJECTED or APPROVED by a decider and WITHDRAWN when the device disappears by another route
-- (a release or a direct reset).
CREATE TABLE IF NOT EXISTS device_reset_requests (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL,
    device_name TEXT NOT NULL,
    device_registered_at INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_device_reset_requests_one_pending
    ON device_reset_requests(user_id) WHERE status = 'PENDING';
CREATE INDEX IF NOT EXISTS idx_device_reset_requests_queue
    ON device_reset_requests(status, created_at, id);
CREATE INDEX IF NOT EXISTS idx_device_reset_requests_user
    ON device_reset_requests(user_id, created_at, id);
