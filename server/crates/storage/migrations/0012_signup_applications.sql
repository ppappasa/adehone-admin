-- What the applicant submitted with each signup and resubmission (ADR-0016). `users` keeps only
-- the latest values, because a resubmission overwrites name, department and purpose, so the
-- decision history could not show what an earlier rejection was about.
--
-- One row per `REQUESTED` or `RESUBMITTED` step in `user_status_history`, sharing its ID. Rows are
-- removed with the account's decision history (a system administrator deleting it, or a
-- never-approved signup being purged, ADR-0008) and when the account is deleted, which wipes its
-- personal data (`docs/user-approval.md` §5).

CREATE TABLE signup_applications (
    history_id TEXT PRIMARY KEY NOT NULL REFERENCES user_status_history(id),
    user_id TEXT NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    department TEXT,
    purpose TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX idx_signup_applications_user ON signup_applications(user_id);

-- Earlier submissions were overwritten and cannot be recovered. The current values are exactly
-- the latest submission, so that one is kept for every account that still has them.
INSERT INTO signup_applications (history_id, user_id, name, department, purpose, created_at)
SELECT h.id, u.id, u.name, u.department, u.purpose, h.created_at
FROM users u
JOIN user_status_history h ON h.user_id = u.id
WHERE u.status <> 'DELETED'
  AND u.name IS NOT NULL
  AND u.purpose IS NOT NULL
  AND h.to_status = 'PENDING'
  AND h.rowid = (
    SELECT MAX(l.rowid) FROM user_status_history l
    WHERE l.user_id = u.id AND l.to_status = 'PENDING'
  );
