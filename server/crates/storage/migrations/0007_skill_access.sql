-- Per-user skill access permission (docs/adr/0011-plaintext-delivery-and-skill-access-permission.md).
-- NULL means allowed, which is what every existing account gets. A set value records when an
-- administrator switched skill access off and why; the audit log holds who.

ALTER TABLE users ADD COLUMN skill_access_revoked_at TEXT;
ALTER TABLE users ADD COLUMN skill_access_revoked_reason TEXT;
