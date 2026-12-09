# ADR-0007: Require administrator approval before a published skill version is shared

**Date**: 2026-12-03
**Status**: accepted. Two rules are amended by proposals: the owner-only publishing of new versions by [ADR-0017](0017-contribution-policy-and-publisher-based-visibility.md), and the owner's direct deletion by [ADR-0018](0018-skill-deletion-by-request-and-approval.md). Approval per version remains.
**Deciders**: adehone-admin project owner and design (`docs/content-sharing.md` §3)

## Context

A published skill version becomes `ACTIVE` and available to every approved user as soon as it is finalized; administrators can only block it afterwards (`docs/architecture.md` D5, "게시 후 통제"). Skills are code that can run on developer PCs. User signup already goes through an approval queue, and skill sharing needs the same gate, including rejection and an administrator-chosen sharing scope that user groups will later narrow.

## Decision

We require administrator approval for every skill version before it is shared. This supersedes the D5 assumption.

- Finalizing an upload creates a `PENDING` version (a share request). `SYSTEM_ADMIN` or `SKILL_ADMIN` approves or rejects it (reason required). The publisher may withdraw it. States: `PENDING → ACTIVE | REJECTED | WITHDRAWN`, and `ACTIVE ↔ BLOCKED` as before.
- Until approved, a version's content and key are issued to nobody, and other users cannot see it.
- Approval is per version. The sharing scope belongs to the skill and is chosen at approval time. The default, shown as "없음", means **no scope restriction**: every approved user. It is stored as the existing `skills.visibility = 'org'`. Narrowing by user group is a later decision (D20).
- Administrators publish through the same process. The publisher may approve their own version; there is no exception rule. The ban on self-approval, revocation, deletion, and role change for **user accounts** is unchanged.
- `SYSTEM_ADMIN` holds every permission of the other admin roles. `AUDITOR` may read the decision history but cannot decide anything.
- Decisions are recorded in append-only history (`user_status_history`, new `skill_review_history`) in the same transaction as the state change and the audit log; rows are removed only as described in ADR-0008. The console groups the work under `결재함` (사용자 승인, 스킬 승인, 처리 이력).

## Alternatives Considered

### Alternative 1: Keep publish-then-govern (block afterwards)
- **Pros**: No waiting for publishers; no new states, screens, or migration.
- **Cons**: Unreviewed executable content reaches users first, and PCs that already received a key keep it until their next check.
- **Why not**: Review has to happen before distribution.

### Alternative 2: Default scope shares with the publisher only (deny by default)
- **Pros**: An approver cannot share widely by accident.
- **Cons**: Nothing can be shared without picking a scope, and groups do not exist yet.
- **Why not**: "없음" is defined as "no scope was designated", so approval alone shares the skill.

### Alternative 3: Forbid self-approval of skills, or auto-approve administrator publishes
- **Pros**: A ban gives separation of duties; auto-approval saves a step for administrators.
- **Cons**: A ban needs an exception for installations with a single approver; auto-approval leaves no decision record.
- **Why not**: One process for everyone avoids special cases. History records both publisher and approver, so self-approval stays visible.

### Alternative 4: Build the decision history from `audit_logs`
- **Pros**: No new table.
- **Cons**: Audit logs have a different audience and permission (`SYSTEM_ADMIN`, `AUDITOR`), and mix in views, key issuance, and session events.
- **Why not**: User and skill administrators need a decision history limited to their own domain.

## Consequences

### Positive
- No skill version is distributed without a recorded decision.
- Users and skills share one inbox and one history view.

### Negative
- Publishing is no longer immediate, and the linked edition has to show pending and rejected states.
- With the default scope, restricting a skill later requires an explicit group choice.
- Self-approval means one compromised or careless skill administrator can publish unreviewed code.

### Risks
- Existing contract tests assume `ACTIVE` right after finalize; update them with the contract change.
- `skill_versions.status` has a `CHECK` constraint and is referenced by `skill_shares`; the migration must be tested against existing data. Existing `ACTIVE` and `BLOCKED` versions keep their state and get no backfilled history.
- A pending-count request that slid the admin idle timeout would keep sessions alive forever; that endpoint must not extend the session.

## Follow-ups

- Group definition, group-based sharing scope, changing scope after approval, departments, and per-user permission assignment (D20).
- Retention of decision history and rejected data (D21) is decided in [ADR-0008](0008-retention-and-decision-history-deletion.md).
