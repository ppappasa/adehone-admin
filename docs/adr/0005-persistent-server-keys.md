# ADR-0005: Keep the master key in a separate key file and store other server secrets wrapped in the database

**Date**: 2026-12-01
**Status**: accepted. The lease signing key is gone ([ADR-0013](0013-remove-offline-lease-and-device.md)); the master key and the HMAC secret remain.
**Deciders**: Synapse Lab Console maintainer

## Context

The server generated its master key, lease signing key, and login-ID HMAC secret anew at every start. After a restart, stored skills could not be decrypted, shipped lease public keys stopped verifying, and deleted login IDs could be registered again. ADR-0004 already requires the master key to live outside the database and blob store; servers are on-premises and may have no key management service.

## Decision

The master key lives in an owner-only key file (`SYNAPSE_LAB_MASTER_KEY_FILE`, keys indexed by `kid`). The lease signing key and HMAC secret are stored in the database, wrapped by the master key, and `serverId` is random per installation. Only `synapse-lab-console init` creates these values. The server refuses to start, and `/readyz` fails, when the key file does not match the check values recorded in `master_keys`.

## Alternatives Considered

### Alternative 1: Master key in an environment variable
- **Pros**: Smallest implementation; no file handling.
- **Cons**: Leaks through process inspection, crash reports, and deployment scripts; awkward to hold several keys.
- **Why not**: Weaker protection for the one secret that guards all stored content.

### Alternative 2: KMS or HSM
- **Pros**: The key never reaches server disk; central rotation and access audit.
- **Cons**: Depends on infrastructure that differs by customer or does not exist.
- **Why not**: Too heavy for the first self-contained on-premises release. It can replace the key file later.

### Alternative 3: Generate missing keys automatically at startup
- **Pros**: No installation step.
- **Cons**: A wrong path or a lost file silently creates new keys and orphans existing data.
- **Why not**: This is the failure being fixed.

## Consequences

### Positive
- Restarts and restores keep stored skills, lease verification, and login ID reservations intact.
- One file to guard separately; the database backup carries the remaining secrets only in wrapped form.
- Misconfiguration is detected at startup instead of at the first decryption.

### Negative
- Installation needs an `init` step and an explicit key file path.
- Data written by earlier builds cannot be recovered; `init` rejects such databases.
- Key rotation has a storage format but no command yet.

### Risks
- Losing the key file makes all stored content unrecoverable. Back it up apart from the database and blobs, and rehearse restore in Stage 5.
- The key file is readable by the server account, so compromise of that account exposes the master key.
