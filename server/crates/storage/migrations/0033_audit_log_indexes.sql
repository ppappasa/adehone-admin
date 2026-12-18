-- `audit_logs` is never deleted (ADR-0008), so looking up one target or one actor must not read
-- every row (issue #109). The first index serves the profile, device and group steps of a decision
-- flow, the second an account's own activity list.
CREATE INDEX IF NOT EXISTS idx_audit_logs_target
    ON audit_logs(target_type, target_id, created_at);
CREATE INDEX IF NOT EXISTS idx_audit_logs_actor
    ON audit_logs(actor_id, created_at, id);
