-- A person who forgot a password or a login ID asks an administrator for help from the open
-- recovery pages (ADR-0044 decision 6, ADR-0053). The request is made without signing in, so the
-- row holds nothing the person typed: only the account the server matched, and which of the two
-- things was asked for. An account has at most one PENDING request, of either kind. `version` is
-- the optimistic lock the decider sends back. A request is APPROVED or REJECTED by an
-- administrator and WITHDRAWN when the account leaves the state it was asked in (revoked, deleted,
-- given an administrator role).
CREATE TABLE IF NOT EXISTS recovery_requests (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    kind TEXT NOT NULL CHECK (kind IN ('PASSWORD', 'LOGIN_ID')),
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_recovery_requests_one_pending
    ON recovery_requests(user_id) WHERE status = 'PENDING';
CREATE INDEX IF NOT EXISTS idx_recovery_requests_queue
    ON recovery_requests(status, created_at, id);
CREATE INDEX IF NOT EXISTS idx_recovery_requests_user
    ON recovery_requests(user_id, created_at, id);
