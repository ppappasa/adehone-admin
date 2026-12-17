# ADR-0039: The user and skill lists hold only what has been approved at least once

**Date**: 2026-12-15
**Status**: accepted. Refines [ADR-0016](0016-signup-submissions-in-decision-history.md) (where the decision flow is read) and the list rules of `docs/user-approval.md` §9 and `docs/skill-registry-design.md` §9.
**Deciders**: Synapse Lab Console project owner and design (issue #81)

## Context

The user list showed every account but deleted ones, so signups waiting for a decision or already rejected sat beside the accounts that are actually managed. The skill list showed every skill, including those only waiting for their first approval. On the test board 16 of 27 users were pending and 20 of 30 skills had no approved version. The same request appeared on the approval screen and in the list, the summary totals counted the waiting items, and what an administrator manages was hard to see. The owner decided that a list should hold what is managed, keep deleted items for the record, and leave anything that was never approved to the approval screen and the history.

## Decision

- **Rule: approved at least once, not the current status.** A user is listed when `users.approved_at` is set; a skill is listed when it has, or had, a version in `ACTIVE` or `BLOCKED`. The skill rule is the one that already tells `신규` from `변경` on the skill approval screen.
- **Listed**: active, revoked and deleted accounts that were approved (the deleted ones carry a `삭제됨` status and stay for the record); skills with an approved version, deleted ones included. A skill whose new version waits stays listed; that version is decided on the approval screen.
- **Not listed**: pending and rejected signups, resubmissions that wait, accounts deleted before approval, skills with no approved version (waiting or rejected throughout). Someone rejected and later approved appears from the approval on, and the rejection stays in the decision flow of the detail.
- **API.** `GET /admin/api/users` and `GET /admin/api/skills` take `managed=true`. Without it they answer as before, because the approval queue, the linked-client simulator and the contract tests read waiting accounts through the same endpoints. With `managed=true` and no `status`, deleted accounts that were approved are listed too. The console always sends it.
- **Summaries.** `GET /admin/api/users/summary` and `/skills/summary` count the managed items only: users `total` is the approved-at-least-once accounts that are not deleted; skills `total` is the not-deleted skills with an approved version, and `approved` now counts those with at least one `ACTIVE` version (not blocked throughout).
- **Console.** The user status filter is `전체`, `사용 승인`, `승인 철회`, `삭제됨`; `승인 대기` and `반려됨` are gone. Waiting counts stay in the approval screens and the rail badges.

## Alternatives Considered

### Alternative 1: Hide by current status (drop `PENDING` and `REJECTED`)
- **Pros**: No new concept.
- **Cons**: An account rejected and then approved reads as listed, but a never-approved one that was rejected would need its own rule; skills have no such status at all.
- **Why not**: "Approved at least once" is one rule for both lists.

### Alternative 2: Change the default of the list endpoints
- **Pros**: No new query parameter.
- **Cons**: The approval queue, the simulator and the tests find waiting accounts through the same endpoints; a new default breaks them.
- **Why not**: An explicit parameter keeps those callers working and lets the console opt in.

### Alternative 3: Keep waiting items in the list with a marker
- **Pros**: Nothing is hidden.
- **Cons**: Two places decide the same request; the totals stay inflated.
- **Why not**: The owner wants the list to show what is managed.

## Consequences

### Positive
- The lists and their totals describe what is managed; each waiting request has one home.
- Deleted items stay available for the record.

### Negative
- A waiting or rejected signup cannot be found in the user list, only on the approval screen and in the history.
- Skill summary `approved` changed meaning (at least one `ACTIVE` version).

### Risks
- An old account with no `approved_at` that is `ACTIVE` would drop out of the managed list. Mitigation: approval and the bootstrap administrator set `approved_at`; the contract test seeds both cases.
