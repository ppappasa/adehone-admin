-- Per-user notification inbox (docs/skill-registry-design.md 7, 8; ADR-0019).
--
-- Rows are written in the same transaction as the state change they report. `ref_json` points
-- at the skill or version the notification is about. Deleting a user removes their notifications.
-- Retention (read: 30 days, unread: 90 days) is added with the other events in S4.

CREATE TABLE notifications (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    ref_json TEXT,
    created_at TEXT NOT NULL,
    read_at TEXT
);

CREATE INDEX idx_notifications_user_created ON notifications(user_id, created_at DESC, id DESC);
CREATE INDEX idx_notifications_user_unread ON notifications(user_id) WHERE read_at IS NULL;
