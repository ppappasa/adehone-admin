# ADR-0027: Let account holders request deletion of their own account, decided by a system administrator

**Date**: 2026-12-11
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #60)

## Context

The user approval inbox only receives signups and resubmissions. An account holder who leaves a project has no way to ask for their account to be removed; an administrator has to notice and delete it directly from the user detail. Skills already have the same need solved by a request and approval ([ADR-0018](0018-skill-deletion-by-request-and-approval.md)). Deleting an account is irreversible and is a `SystemAdmin` action, and the owned skills and artifacts must be transferred or disposed of first.

## Decision

- An `ACTIVE` account holder asks with `POST /v1/synapse-lab/me/deletion-request` and a mandatory reason, reads the latest request with `GET` and withdraws a pending one with `DELETE /v1/synapse-lab/me/deletion-request/{id}`. An account has at most one pending request. The account stays fully usable while the request waits.
- The request appears in the user approval inbox under a new request kind filter (`가입 신청`, `재신청`, `폐기`). Only a `SystemAdmin` lists, counts (`pendingUserDeletions`) and decides it, because only a `SystemAdmin` deletes accounts. User administrators and deputy approvers ([ADR-0009](0009-deputy-approvers.md)) cannot. Nobody decides a request for their own account.
- Approval needs a recent password re-authentication, and the administrator chooses there whether the owned skills and artifacts are transferred to an `ACTIVE` user or disposed of. It then deletes the account exactly as a direct deletion does. Rejection needs a reason, which the holder reads in the request and in a `user.deletion_rejected` notification.
- A direct deletion closes a pending request as approved. The request, the deletion or rejection, the audit record (`user.delete_request`, `user.delete_withdraw`, `user.delete_approve`, `user.delete_reject`) and the notification are written in one transaction.
- The decision history derives the `DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED` and `DELETE_REQUEST_WITHDRAWN` steps of a user from `user_deletion_requests`; an approval is the existing `DELETED` step. Rejected and withdrawn requests follow the retention rules of [ADR-0008](0008-retention-and-decision-history-deletion.md), and a pending request blocks a manual history deletion.
- The signup list gains a `kind` filter (`signup`, `resubmit`) and a `resubmitted` flag so the inbox can show the request kind of every row.

## Alternatives Considered

### Alternative 1: The account holder chooses the transfer target or disposal when asking
- **Pros**: The holder knows best who should take over their skills.
- **Cons**: The holder cannot see who is `ACTIVE`, and the choice has to be checked again when the administrator decides.
- **Why not**: The administrator already makes this choice in a direct deletion; the holder can name a successor in the reason.

### Alternative 2: Block the account as soon as the request is made
- **Pros**: The account cannot be used after the holder said they are leaving.
- **Cons**: A request waiting for an absent administrator would lock the holder out, and a rejection would need an unblock step.
- **Why not**: Revocation already exists for an immediate block; the request mirrors the skill deletion request, which leaves the skill in use.

### Alternative 3: Let user administrators or user deputies decide
- **Pros**: Requests are handled sooner.
- **Cons**: Neither may delete accounts today; a deputy was limited to approvals on purpose.
- **Why not**: Deciding the request is deleting the account, so it stays with the role that deletes.

## Consequences

### Positive
- Leaving users can ask for removal through the client, and the request, decision and audit trail match the other approval flows.
- The inbox shows signups, resubmissions and deletions apart.

### Negative
- A user administrator sees a user approval badge without deletion requests, while a system administrator's badge includes them.
- The client and the simulator gain three endpoints and a screen.

### Risks
- A request that nobody handles stays pending. Mitigation: it is counted in the approval badge of every system administrator, and the account remains usable meanwhile.
