# ADR-0025: Allow bulk approval of skill share requests

**Date**: 2026-12-11
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #55)

## Context

`docs/content-sharing.md` §3 ruled out bulk approval of skill share requests ("일괄 승인은 두지 않는다. 실행될 수 있는 코드이므로 한 건씩 확인한다"), and `docs/design-console.md` §8 listed the skill approval screen with "일괄 승인 없음". Signups already have a checkbox column and a header button (`선택 일괄 승인 (N)` at the time, now `선택 승인 (N)`) backed by `POST /admin/api/users/bulk-approve`. Approvers asked for the same on the skill approval queue (issue #55), so that requests they have already reviewed, or that come from people they trust, can be shared in one step.

## Decision

The skill approval queue gets the same bulk approval as signups. Every pending share request in the list can be ticked, and `POST /admin/api/skills/bulk-approve` approves the ticked versions.

- The request is `items: [{skillId, versionId, version}]`, at most 50 (one page of the queue). The answer holds one outcome per item in request order: `{skillId, versionId, ok, errorCode?}`.
- Each item is decided exactly like a single approval, in its own transaction: optimistic lock, `PENDING` check, active publisher (`409 owner_not_active`), sharing scope `org`, review history, notifications and audit record. One refused item does not hold back the others.
- The audit action is `skill.version_bulk_approve`, so a bulk decision can be told from a single one. The decision history records it as an approval like any other.
- Who may use it is unchanged: `SYSTEM_ADMIN`, `SKILL_ADMIN` and skill deputy approvers (ADR-0009).
- The console shows the button in the sheet header and the checkbox column first in the ledger, as on the signup screen. Refused items are named in one failure notice with the reason; success is shown only by the reloaded list (ADR-0010).

## Alternatives Considered

### Alternative 1: Keep one-by-one approval
- **Pros**: Forces each version's files and scripts to be opened before it is shared.
- **Cons**: Slow for approvers with many requests they have already checked; the review step was never enforced anyway, since approving does not require opening a file.
- **Why not**: The project owner chose bulk approval for every pending request (2026-12-11).

### Alternative 2: Bulk approval only for requests without scripts or scan warnings
- **Pros**: Keeps one-by-one review where executable code or a possible secret is involved.
- **Cons**: The two screens behave differently, and approvers must work out why some rows cannot be ticked.
- **Why not**: The project owner chose the same behavior as signups for every request.

### Alternative 3: Approve in the console by calling the single approval endpoint for each item
- **Pros**: No new server endpoint.
- **Cons**: Differs from the signup bulk approval, cannot be audited as a bulk decision, and leaves partial outcomes to the browser.
- **Why not**: A server endpoint with per-item outcomes matches `POST /admin/api/users/bulk-approve`.

## Consequences

### Positive
- Approvers clear a backlog of reviewed requests in one step, with the same controls as signups.
- Each approval still carries its own history, notifications and audit record.

### Negative
- A version can be shared without its files having been opened in the console.

### Risks
- An approver may tick a request with scripts or scan warnings by mistake. The ledger keeps the `스크립트 포함` and `경고 N건` badges next to the checkbox, and a shared version can still be blocked afterwards.
