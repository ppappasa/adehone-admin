# ADR-0022: Remove skill share links

**Date**: 2026-12-10
**Status**: accepted
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §13, §14 Q9)

Removes the skill share links introduced with the first sharing API (`docs/content-sharing.md` §3). Amends [ADR-0011](0011-plaintext-delivery-and-skill-access-permission.md) decision 4, which listed `/v1/synapse-lab/skill-shares*` among the routes the skill access switch blocks, and [ADR-0018](0018-skill-deletion-by-request-and-approval.md), whose deletion revoked share links.

## Context

A skill owner could create a share link (`POST /skills/{id}/shares`) that pointed at a skill or a pinned version, and any approved user could resolve it (`GET /skill-shares/{id}`). Administrators listed and revoked links in the console menu `공유 링크`.

The skill registry (`docs/skill-registry-design.md`) changed how users find and install skills. Users browse and install from the `Synapse Lab 스킬` menu, which reads `GET /skills`, `GET /skills/{id}` and `GET .../content` directly, and the client has no screen for creating links (D-7). The links became a second path to the same content that the new menu never uses. Each link added rules of its own: approval checks for pinned versions, revocation on deletion, retention cleanup through a foreign key, a console menu and an admin API. No client uses the links yet, because the linked client has not been built.

The owner plans a different mechanism: when a user installs a skill selected in Synapse Lab, the admin server delivers an install link for it. That flow will be designed separately and is not a user-created share link.

## Decision

- Remove the app routes `POST /v1/synapse-lab/skills/{id}/shares`, `GET /v1/synapse-lab/skill-shares/{shareId}` and `DELETE /v1/synapse-lab/skill-shares/{shareId}`, and the admin routes `GET /admin/api/skill-shares`, `GET /admin/api/skill-shares/summary` and `DELETE /admin/api/skill-shares/{shareId}`. Requests to them get the unified `404 not_found`.
- Remove the `shares` field from the app and admin skill detail responses, and the console menu `공유 링크` and the share section of the skill detail.
- Drop the `skill_shares` table in a migration. The creation and revocation of every link stay in `audit_logs` (`skill_share.create`, `skill_share.revoke`, `skill_share.admin_revoke`), which are never deleted, and the console's audit log screen still lists them.
- The skill access switch now covers `/v1/synapse-lab/skills*` only.

## Alternatives Considered

### Alternative 1: Keep the links and hide them in the new menu
- **Pros**: No migration, no contract change.
- **Cons**: A second access path that nobody uses still needs tests, cleanup on deletion and retention, a console menu and an admin API.
- **Why not**: The cost stays while the benefit is gone.

### Alternative 2: Remove the API but keep the table
- **Pros**: Existing link rows remain for inspection.
- **Cons**: The foreign keys to skills and versions mean deletion and retention must keep removing link rows, so the cleanup code stays. The audit log already records every link.
- **Why not**: It keeps the code this decision removes, for data the audit log already holds.

### Alternative 3: Turn share links into the install link
- **Pros**: Reuses existing code.
- **Cons**: Share links are created by owners and can pin versions; the install link is issued by the server for a user's selection. Their rules differ.
- **Why not**: The install flow deserves its own design rather than inheriting these rules.

## Consequences

### Positive
- One path to skill content, guarded by the approval and visibility rules of the catalog.
- Less code in deletion, retention, the console and the contract.

### Negative
- Existing links stop working and their rows are deleted on upgrade.
- The contract changes incompatibly (routes and a response field removed). No released client depends on them.

### Risks
- A link handed out before the upgrade fails with `404`. Mitigation: no linked client exists yet; links were only usable through the API.
- The install link may need some of the removed behavior. Mitigation: it will be designed on its own and can borrow from this history (git and this ADR).
