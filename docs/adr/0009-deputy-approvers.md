# ADR-0009: Let system administrators appoint deputy approvers with approval-only permission

**Date**: 2026-12-04
**Status**: accepted. [ADR-0018](0018-skill-deletion-by-request-and-approval.md) (proposed) keeps skill deletion requests out of what a deputy may decide.
**Deciders**: adehone-admin project owner and design (`docs/user-approval.md` §9)

## Context

Signups and skill share requests wait for an administrator. The owner wants work to continue while an administrator is unavoidably away for a long time, and first proposed switches that approve requests automatically. The server cannot be assumed to be reachable only from an internal network or VPN, so an automatic rule could not tell a project participant from a stranger. The existing `USER_ADMIN` and `SKILL_ADMIN` roles can stand in, but they also allow account revocation, password reset, skill blocking, ownership change, and deletion.

## Decision

A system administrator can appoint any `ACTIVE` user as a **deputy approver** for user signups, for skill share requests, or both. A deputy may only decide pending requests of that kind.

- The setting is `설정 > 대리 승인`. Appointing someone enables it; there is no separate switch. Several deputies per kind are allowed.
- An end date is optional. Without one the appointment lasts until released, which covers an unplanned absence. With one it stops counting at that time, with no scheduled job.
- Appointing and releasing need `SYSTEM_ADMIN` and recent password re-authentication, and are audited in the same transaction. Nobody appoints themselves.
- A deputy is not an administrator role. It is stored apart from `admin_roles`, so every console endpoint that requires a role refuses a deputy unless it explicitly admits that kind.
- A deputy sees what is needed to decide: pending requests, the pending signup or the pending skill version (including the audited plaintext view), the pending count, and the decision history of that kind. Skill requests may be approved by their own publisher, as for any approver (ADR-0007).
- An account holding an appointment is protected like an account holding a role: `USER_ADMIN` cannot change it. Otherwise resetting its password would hand over the appointment.
- Revoking or deleting the account releases its appointments. Reinstating it does not restore them.

## Alternatives Considered

### Alternative 1: Switches that approve signups and skill versions automatically
- **Pros**: Works when nobody at all can stand in.
- **Cons**: On a reachable server anyone could sign up and receive every shared skill; with both switches anyone could distribute executable code without review.
- **Why not**: The server cannot distinguish participants from strangers by itself.

### Alternative 2: Automatic approval for signups carrying a team signup code
- **Pros**: Keeps strangers out without a person deciding.
- **Cons**: Someone must prepare and distribute the code before leaving, and skill versions would still be published unreviewed.
- **Why not**: Distributing codes is impractical during an absence.

### Alternative 3: Give the stand-in the existing `USER_ADMIN` and `SKILL_ADMIN` roles
- **Pros**: No development.
- **Cons**: Grants far more than approval and has no end date.
- **Why not**: Standing in for approval should not hand over account and content control.

## Consequences

### Positive
- Every approval is still a recorded decision by a person.
- A standing appointment covers unplanned absence.

### Negative
- Someone must be willing to act; with no deputy and no administrator, requests wait.
- A third kind of console user, with its own permission checks to maintain.

### Risks
- A deputy who publishes skills can approve their own version; history shows the publisher and the approver.
- A forgotten appointment without an end date stays active; the settings screen lists every appointment with its end date.
- Deputies sign in to the console, so on a server reachable from outside their passwords matter as much as an administrator's for the approvals they can make.
