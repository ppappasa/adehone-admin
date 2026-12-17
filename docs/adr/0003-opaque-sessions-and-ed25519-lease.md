# ADR-0003: Use opaque DB-verified sessions, separate admin cookies, and Ed25519 offline leases

**Date**: 2026-12-01
**Status**: accepted. The offline lease (Decision 2) is superseded by [ADR-0013](0013-remove-offline-lease-and-device.md). Sessions and the separate admin cookies remain in effect. The fixed 30-minute admin idle timeout in Decision 3 became each account's own setting (default 30 minutes) by [ADR-0023](0023-configurable-admin-idle-timeout.md).
**Deciders**: Synapse Lab Console design (`docs/user-approval.md` §4, §6, §7, §9, D7)

## Context

Only admin-approved (`ACTIVE`) users may use the linked edition and access shared skills/artifacts. When an admin revokes a user, server API access must stop immediately, and running desktop clients should lock within ~1 minute while online. At the same time, transient server outages must not immediately halt all developers' work, and admin console sessions must remain strictly isolated from desktop app sessions.

## Decision

1. **Desktop app sessions (`/v1/synapse-lab/*`)**: Use opaque random access tokens (10-minute TTL) and rotating refresh tokens (60-second grace window for retry; post-grace reuse revokes the entire `family_id`). Store only token hashes in DB and check both session validity and `users.status == ACTIVE` on every API request. Retain revoked hashes for 30 days so `POST /v1/synapse-lab/session/status` can report `403 account_revoked`.
2. **Offline lease**: Issue short-lived Ed25519-signed lease documents (default 24h, configurable 0–168h) verified offline by the client against pre-deployed public keys. Leases authorize local app/cached-key use only and are never accepted as server API auth.
3. **Admin console sessions (`/admin/api/*`)**: Use completely separate cookie sessions (`HttpOnly`, `Secure`, `SameSite=Strict`, 30-minute idle timeout, `X-CSRF-Token`, and 5-minute password re-authentication for destructive actions). Reject app Bearer tokens on `/admin/api/*`.

## Alternatives Considered

### Alternative 1: Stateless JWT access tokens
- **Pros**: No DB lookup per API request.
- **Cons**: Revoked users retain API access until JWT expiry unless a server-side denylist is checked anyway.
- **Why not**: Immediate revocation on server APIs (`user-approval.md` §12 #2) is a hard security requirement.

### Alternative 2: Shared token format for app and admin console
- **Pros**: Single auth middleware.
- **Cons**: Compromised desktop app token could invoke admin APIs if the user also holds an admin role; browser token storage increases XSS impact.
- **Why not**: Strict separation enforces defense in depth (`user-approval.md` §12 #9).

## Consequences

### Positive
- Immediate API revocation upon admin action within a single DB transaction.
- Graceful tolerance of temporary server downtime via configurable Ed25519 lease TTL.
- Refresh token theft is detected and contained via rotation family revocation.

### Negative
- Every authenticated API request incurs a DB read (low cost on local SQLite WAL, requires read-mostly discipline on `session/status`).
- Offline PCs do not observe revocation until their lease expires (explicitly documented as D7 trade-off).

### Risks
- SQLite write contention from 1-minute `session/status` heartbeats — mitigated by throttling `devices.last_seen_at` writes (e.g., >= 5-minute interval).
- Clock rollback on client PC extending lease — mitigated by client check against last observed server timestamp.
