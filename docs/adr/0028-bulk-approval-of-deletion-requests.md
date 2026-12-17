# ADR-0028: Allow bulk approval of deletion requests after one password re-entry

**Date**: 2026-12-11
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #61)

Amends [ADR-0018](0018-skill-deletion-by-request-and-approval.md) and [ADR-0027](0027-user-account-deletion-request.md), which decided deletion requests one at a time, and extends the bulk approval of [ADR-0025](0025-skill-bulk-approval.md).

## Context

Issue #61 made the `전체` view of both approval screens list deletion requests among share requests and signups. Those rows had no checkbox: `선택 승인 (N)` covered only share requests and signups, because deleting a skill or an account cannot be undone, each approval asks for the password again, and an account deletion asks where the owned skills and artifacts go. The project owner asked for deletion requests to be ticked and approved together with the rest (2026-12-11).

## Decision

- Deletion rows get a checkbox like every other row, in the `전체` view and in the `폐기` view, and `선택 승인 (N)` counts them. The `폐기` view shows the button too.
- When the selection holds a deletion request, the console first opens a dialog that says the deletion cannot be undone and asks for the password (`POST /admin/api/auth/reauth`). Nothing is approved before the password is accepted. A selection without deletion requests is approved at once, as before.
- `POST /admin/api/skills/deletion-requests/bulk-approve` (system and skill administrators) and `POST /admin/api/users/deletion-requests/bulk-approve` (system administrators) take `items: [{skillId | userId, requestId, version}]`, at most 50. They require a recent re-authentication, checked once for the whole request (`403 reauth_required`), and answer with one outcome per item in request order: `{skillId | userId, requestId, ok, errorCode?}`.
- Each item is decided exactly like a single approval, in its own transaction: optimistic lock, `PENDING` check, deletion, history, notification and audit record. One refused item (`version_conflict`, `not_found`, `self_action_forbidden`, the last system administrator) does not hold back the others.
- An account approved in bulk has its owned skills and artifacts disposed of. A transfer to another user still needs the single approval. The dialog lists the selected accounts that own content and how much.
- The audit actions are `skill.delete_bulk_approve` and `user.delete_bulk_approve`, so a bulk decision can be told from a single one. Deputy approvers stay refused (ADR-0009).

## Alternatives Considered

### Alternative 1: Keep deletion requests out of bulk approval
- **Pros**: Every irreversible deletion gets its own look and its own password entry.
- **Cons**: The `전체` view mixes rows that can and cannot be ticked, with no visible reason.
- **Why not**: The project owner chose bulk approval for deletion requests too.

### Alternative 2: A disabled checkbox with an explanation
- **Pros**: Says why a deletion row cannot be ticked, without changing the server.
- **Cons**: Deletions are still decided one by one.
- **Why not**: Offered and not chosen.

### Alternative 3: Approve from the console by calling the single approval for each item
- **Pros**: No new server endpoint.
- **Cons**: Cannot be audited as a bulk decision, leaves partial outcomes to the browser, and differs from the other bulk approvals.
- **Why not**: Server endpoints with per-item outcomes match ADR-0025.

## Consequences

### Positive
- A backlog of deletion requests is cleared in one step, with one password entry.
- Each deletion keeps its own history, notification and audit record.

### Negative
- Several skills or accounts can be deleted with one confirmation, and an account's owned content cannot be transferred in bulk.

### Risks
- An administrator may tick a deletion by mistake. Mitigation: the dialog names the number of deletions, says they cannot be undone and lists accounts with owned content, and the password is asked every time a selection holds a deletion.
