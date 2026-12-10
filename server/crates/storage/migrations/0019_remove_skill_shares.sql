-- Removes skill share links (docs/adr/0022-remove-skill-share-links.md).
--
-- The routes that created, resolved and revoked links are gone. The creation and revocation of
-- every link stay in `audit_logs` (`skill_share.create`, `skill_share.revoke`,
-- `skill_share.admin_revoke`), which are never deleted. Replayable responses of link creation are
-- removed with the table they described.
DELETE FROM idempotency_keys WHERE route LIKE 'POST /v1/adehone/skills/%/shares';
DROP TABLE skill_shares;
