# ADR-0018: Make skill deletion a request that an administrator approves

**Date**: 2026-12-09
**Status**: accepted. Share links, which a deletion used to revoke, were removed by [ADR-0022](0022-remove-skill-share-links.md).
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §4.6, §5.8)

Amends the owner's direct deletion of a skill. The administrator's direct deletion from the console stays.

## Context

An owner can delete a skill at once with `DELETE /skills/{id}`. Sharing a skill needs administrator approval ([ADR-0007](0007-skill-share-approval-and-scope.md)), but removing it does not, although other users may have installed it and a deletion cannot be undone. The owner wants the same approval flow for deletion.

## Decision

- The owner asks for deletion with `POST /skills/{id}/deletion-requests` (reason required). A system or skill administrator approves it, or rejects it with a reason. The owner can withdraw a pending request. A skill has at most one pending request.
- While a request is pending the skill stays in use, and reserving a new version fails with `409 skill_deletion_pending`.
- Approval deletes the skill exactly as the administrator's direct deletion does (a pending version becomes `WITHDRAWN`, share links are revoked, the name is freed). The state change, decision history (`DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED`, `DELETE_REQUEST_WITHDRAWN`, `DELETED`), audit log and notification are written in one transaction.
- An owner who is an administrator may approve their own request, as for versions in ADR-0007. A deputy approver ([ADR-0009](0009-deputy-approvers.md)) cannot decide deletion requests.
- The owner's `DELETE /skills/{id}` is removed. Rejected and withdrawn requests follow the retention rules of [ADR-0008](0008-retention-and-decision-history-deletion.md).

## Alternatives Considered

### Alternative 1: Keep direct deletion by the owner
- **Pros**: Simple and immediate.
- **Cons**: No review of an irreversible action that affects installed copies.
- **Why not**: It is the gap this decision closes.

### Alternative 2: Direct deletion with a grace period and undo
- **Pros**: Recoverable.
- **Cons**: Needs soft-delete retention rules and an undo path, and still lacks administrator oversight.
- **Why not**: More machinery than an approval step that the project already knows how to run.

### Alternative 3: Let deputy approvers decide deletion requests
- **Pros**: Work continues when administrators are away.
- **Cons**: Deletion is destructive, and deputies were limited to approvals on purpose.
- **Why not**: The risk does not match the deputy's permission level.

## Consequences

### Positive
- Deletion has the same review, history and audit trail as sharing.
- Installed users learn about a deletion through the status check (`skillState = DELETED`).

### Negative
- Removal is slower. With no administrator available, a request waits.
- Contract tests and the console for the owner's direct deletion change.

### Risks
- A request that nobody handles stays pending. Mitigation: it appears in the existing approval queue and count; a `SYSTEM_ADMIN` can still delete directly.
