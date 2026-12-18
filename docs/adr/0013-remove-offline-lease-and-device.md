# ADR-0013: Remove the offline lease, the device concept and the login `user` object

**Date**: 2026-12-07
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (`docs/user-approval.md` §6, §7)

Amended by [ADR-0049](0049-app-number-matching-second-factor.md): a device record returns for second-factor approvals only. Sessions, the login body and any lease stay without devices.

Further amended by [ADR-0050](0050-device-required-for-app-sign-in.md) (accepted): the login and refresh requests carry the device's ID again and a registered device becomes a condition of signing in. The lease and the per-request device checks stay removed.

Supersedes the offline lease of [ADR-0003](0003-opaque-sessions-and-ed25519-lease.md) and all of [ADR-0012](0012-device-identity-without-public-key.md).

## Context

The login response carried `user`, `deviceId` and `lease`. The linked edition is not required to stop working when the server is unreachable, so the lease had no purpose. `deviceId` existed to bind the lease and to label sessions, and approval is per account, so it protected nothing. `user` had no consumer: the client already knows the login ID, and `skillAccess` is only needed when a skill API refuses a request.

## Decision

- The login and password responses are `{session}`. The login request is `{loginId, password}`.
- `session/status` takes no body and returns `{status, nextCheckSeconds}`. `skillAccess` stays on `GET /me`.
- Removed: the lease and its signing key, the `show-lease-public-key` command, `lease_ttl_hours`, the `devices` table, `device_id` on sessions, the device revoke API and the console device count.
- Migration 0009 rebuilds `app_sessions` and `password_change_tokens` without device columns and drops `devices` and `lease_keys`.
- A server outage never logs a client out. A revocation reaches a PC the next time it talks to the server.
- User data returned at login is designed again when user groups arrive.

## Alternatives Considered

### Alternative 1: Keep the lease, drop only the device
- **Pros**: Offline limit stays.
- **Cons**: The lease binds a device, so a replacement binding is needed.
- **Why not**: Nobody wants to block offline use.

### Alternative 2: Keep the fields and ignore them
- **Pros**: No migration.
- **Cons**: Dead fields mislead client developers and keep a key to protect and back up.
- **Why not**: Unused things should not stay.

## Consequences

### Positive
- A smaller login contract and no signing key to install, back up or rotate.
- No device data to keep, merge or retain.

### Negative
- An offline PC is never locked by the server, and a revocation does not reach it until it reconnects.
- Admins can no longer see or revoke a single device. Revoking sessions still works.
- Existing sessions survive the upgrade, but clients built against the old response must be updated.

### Risks
- If an offline limit is wanted later, it needs a new design.
