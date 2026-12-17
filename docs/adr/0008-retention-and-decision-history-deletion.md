# ADR-0008: Delete rejected and unprocessed requests after a configurable retention period, and let system administrators delete decision history

**Date**: 2026-12-03
**Status**: accepted. [ADR-0036](0036-separate-retention-periods.md) splits the single retention period into one for user approval and one for skill approval. [ADR-0021](0021-secret-scan-and-automatic-rejection.md) makes one exception: the ciphertext of an automatically rejected version is deleted at once, while its history keeps this retention. Deletion requests ([ADR-0018](0018-skill-deletion-by-request-and-approval.md)) follow these rules.
**Deciders**: Synapse Lab Console project owner and design (`docs/user-approval.md` §9)

## Context

The design says rejected and unprocessed signups are deleted after 90 days, but no cleanup job is implemented, the period cannot be changed in the console, and the effect on decision history (ADR-0007) was undecided (D21). Rejected or withdrawn skill versions would otherwise keep their ciphertext forever. Operators want to control automatic deletion and also to remove decision history by hand.

## Decision

- **Automatic deletion** is a server setting: enabled by default with a retention period of 90 days. It covers rejected signups, signups still unprocessed, and rejected or withdrawn skill versions, together with their data and decision history. Pending skill requests, approved users, approved or blocked versions, and their history are never deleted automatically.
- **Manual deletion** removes the whole decision history of one user or skill from its detail panel. Approved accounts and skills stay. For rejected signups and rejected or withdrawn skill versions the request data is deleted too. A target with a pending request must be decided first.
- Only `SYSTEM_ADMIN` may delete by hand, with a reason and recent password re-authentication.
- Decision history is otherwise append-only. `audit_logs` is never touched; every deletion, automatic or manual, writes an audit entry in the same transaction.

## Alternatives Considered

### Alternative 1: Fixed 90-day cleanup without a setting or manual deletion
- **Pros**: Simplest; one rule for every installation.
- **Cons**: Retention requirements differ per customer, and unwanted records cannot be removed early.
- **Why not**: Operators need to control retention.

### Alternative 2: Manual deletion removes history rows only
- **Pros**: Never removes anything except history.
- **Cons**: Rejected applicants' personal data stays while the record explaining it is gone.
- **Why not**: Deleting a rejected request has to remove its data.

### Alternative 3: Let user and skill administrators delete history in their own domain
- **Pros**: Less work for system administrators.
- **Cons**: The people who decide requests could erase the record of their decisions.
- **Why not**: Deletion is irreversible and matches the permission level of permanent user deletion.

## Consequences

### Positive
- Personal data and unused ciphertext do not accumulate.
- Retention is visible and adjustable in the console.

### Negative
- Decision history is no longer a complete record; after deletion only audit logs show that decisions were made.
- Server work that did not exist before: a scheduled cleanup job, a deletion API, and two settings.

### Risks
- Enabling deletion or shortening the period removes data on the next run and cannot be undone: the console warns before saving.
- With deletion enabled by default, the first run after an upgrade removes everything already older than 90 days.
- A system administrator can delete the history of their own decisions; the audit log keeps the decision and the deletion.
- Existing backups still contain deleted data until they are rotated.
