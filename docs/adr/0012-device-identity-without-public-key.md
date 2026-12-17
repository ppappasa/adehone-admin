# ADR-0012: Identify devices by user, name and OS, and remove `device.publicKey` and the HPKE code

**Date**: 2026-12-07
**Status**: superseded by [ADR-0013](0013-remove-offline-lease-and-device.md)
**Deciders**: Synapse Lab Console project owner and design (`docs/user-approval.md` §6)

Completes the follow-up left by [ADR-0011](0011-plaintext-delivery-and-skill-access-permission.md).

## Context

ADR-0011 stopped sealing content keys to a device, so `device.publicKey` had no cryptographic use. It stayed only to tell devices apart. Approval is per account, and blocking a user already blocks every device, so a device is a display and audit label, not a security boundary.

## Decision

The login sends `device: {name, os, appVersion}` only. The server reuses the user's unrevoked device with the same `name` and `os` and otherwise creates one. `name` and `os` are trimmed and must be 1 to 100 characters. The client stores no key and no ID. The HPKE functions and the `hpke` dependency are removed.

## Alternatives Considered

### Alternative 1: Replace `publicKey` with an installation ID
- **Pros**: Exact per-installation identity.
- **Cons**: The client must create and keep an ID in secure storage.
- **Why not**: Nothing relies on that precision.

### Alternative 2: Remove the device concept
- **Pros**: Simplest model.
- **Cons**: Touches sessions, lease `deviceId`, password-change tokens, audit records and the revoke API.
- **Why not**: Too large a change for the gain.

## Consequences

### Positive
- No client-side key or ID to create, store or lose; the lease format is unchanged.
- Less cryptographic code to maintain.

### Negative
- Two PCs with the same name and OS merge into one device; renaming a PC creates a new one.
- The legacy `devices.public_key_b64` column stays (migration 0008 only replaces the index); new rows store an empty string.

### Risks
- Device lists are not evidence of distinct machines. Do not use them for security decisions.
