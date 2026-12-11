-- Account deletion requests (docs/user-approval.md 4, 6, 9; ADR-0027).
--
-- An ACTIVE account holder asks for their account to be deleted, and a system administrator
-- approves it (the account is deleted as by a direct deletion) or rejects it with a reason. An
-- account has at most one PENDING request (partial unique index). `version` is the optimistic
-- lock the administrator sends back. `closed_at` is set when the request leaves PENDING and is
-- what retention counts from for rejected and withdrawn requests (ADR-0008).
--
-- The decision history derives the DELETE_REQUESTED, DELETE_REQUEST_REJECTED and
-- DELETE_REQUEST_WITHDRAWN steps from these rows; an approval is the DELETED step that
-- `user_status_history` already records.

CREATE TABLE user_deletion_requests (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX idx_user_deletion_requests_one_pending
    ON user_deletion_requests(user_id) WHERE status = 'PENDING';
CREATE INDEX idx_user_deletion_requests_queue
    ON user_deletion_requests(status, created_at, id);
CREATE INDEX idx_user_deletion_requests_user
    ON user_deletion_requests(user_id, created_at, id);
