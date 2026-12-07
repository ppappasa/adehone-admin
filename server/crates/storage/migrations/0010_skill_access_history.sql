-- Decision history of per-user skill access (ADR-0011, ADR-0014). Switching skill access off or
-- on appears in the decision history timeline next to the account's status steps.
--
-- Append-only. Rows are removed only together with the account's other decision history: by a
-- system administrator deleting it, or with a never-approved signup (ADR-0008). Audit logs keep
-- their own copy and are never deleted.

CREATE TABLE user_skill_access_history (
    id TEXT PRIMARY KEY NOT NULL,
    user_id TEXT NOT NULL REFERENCES users(id),
    action TEXT NOT NULL CHECK (action IN ('SKILL_ACCESS_REVOKED', 'SKILL_ACCESS_GRANTED')),
    reason TEXT,
    actor_id TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_user_skill_access_history_user ON user_skill_access_history(user_id);
CREATE INDEX idx_user_skill_access_history_created
    ON user_skill_access_history(created_at, id);

-- Changes made before this migration are recovered from the audit log, which has recorded every
-- switch with its reason since migration 0007. A switch older than a deletion of the account's
-- decision history stays deleted.
INSERT INTO user_skill_access_history (id, user_id, action, reason, actor_id, created_at)
SELECT 'usk_' || a.id,
       a.target_id,
       CASE a.action
         WHEN 'user.skill_access_revoke' THEN 'SKILL_ACCESS_REVOKED'
         ELSE 'SKILL_ACCESS_GRANTED'
       END,
       json_extract(a.metadata_json, '$.reason'),
       a.actor_id,
       a.created_at
FROM audit_logs a
JOIN users u ON u.id = a.target_id
WHERE a.action IN ('user.skill_access_revoke', 'user.skill_access_grant')
  AND a.target_type = 'user'
  AND a.result = 'SUCCESS'
  AND NOT EXISTS (
    SELECT 1 FROM audit_logs d
    WHERE d.action = 'approval_history.delete'
      AND d.target_type = 'user'
      AND d.target_id = a.target_id
      AND d.result = 'SUCCESS'
      AND d.created_at >= a.created_at
  )
ORDER BY a.created_at, a.rowid;
