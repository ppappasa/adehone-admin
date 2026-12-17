# ADR-0014: Record skill access switches as decision history in their own table

**Date**: 2026-12-07
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #14, `docs/user-approval.md` §9)

Extends [ADR-0011](0011-plaintext-delivery-and-skill-access-permission.md) (skill access permission) and [ADR-0008](0008-retention-and-decision-history-deletion.md) (decision history deletion).

## Context

Switching a user's skill access off or on (ADR-0011) was recorded only on the `users` row (the current state) and in `audit_logs`. The decision history screen, which shows each account's approval, rejection, revocation and deletion as a timeline, did not show it, so an administrator had to read the audit log to learn when and why a user lost skill access. Issue #14 asks for the switches to appear in that timeline and for the screen to move from the `결재함` menu group to `운영`.

## Decision

- A new append-only table `user_skill_access_history (id, user_id, action, reason, actor_id, created_at)` records every switch, with `action` `SKILL_ACCESS_REVOKED` or `SKILL_ACCESS_GRANTED`. The row, the flag on `users` and the audit entry are written in one transaction.
- The decision history list and timeline read it as user steps next to `user_status_history`. Both actions are administrator decisions, so they appear in the list and can be filtered. Within the same second, status steps sort before switches, because a switch needs an active account.
- Deleting an account's decision history (system administrator, ADR-0008) also deletes its switches. The current skill access flag is not changed. Automatic retention never reaches them: it deletes only never-approved signups, which cannot have a switch.
- Migration 0010 fills the table from `audit_logs` (successful `user.skill_access_revoke` and `user.skill_access_grant` on existing accounts), leaving out switches older than a deletion of that account's history.
- The `처리 이력` menu moves to the `운영` group, after `사용자` and `부서`.

## Alternatives Considered

### Alternative 1: Read the switches from `audit_logs`
- **Pros**: No new table or migration.
- **Cons**: Audit logs are never deleted, so a system administrator deleting an account's decision history would leave the switches on screen; the history query would parse JSON metadata.
- **Why not**: It breaks the deletion rule of ADR-0008.

### Alternative 2: Write the switches into `user_status_history`
- **Pros**: One user history table.
- **Cons**: The table records status transitions; a switch does not change the status, so `from_status`/`to_status` would need placeholder values and every reader would have to tell them apart.
- **Why not**: It blurs the account state machine that only `account` code changes.

## Consequences

### Positive
- The reason and administrator of each switch are visible in the account's timeline, in order with its approval and revocation.
- History deletion and retention rules apply to switches without special cases.

### Negative
- User history now comes from two tables, so the history queries union them and break ties across tables by source.

### Risks
- A switch and a status step recorded in the same second in the reverse order (revoke right after blocking skill access) show in the wrong order. Mitigation: the switch needs an active account, so this needs two administrators acting within one second; the audit log keeps exact order.
