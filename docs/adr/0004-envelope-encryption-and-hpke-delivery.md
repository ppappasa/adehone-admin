# ADR-0004: Use AES-256-GCM envelope encryption and X25519 HPKE device key delivery

**Date**: 2026-12-01
**Status**: accepted. The HPKE key delivery (last bullet of the Decision) is superseded by [ADR-0011](0011-plaintext-delivery-and-skill-access-permission.md). The envelope encryption at rest remains in effect.
**Deciders**: Synapse Lab Console design (`docs/content-sharing.md` §4)

## Context

Shared internal skills and artifacts must be protected against unauthorized extraction from server disks/backups, copied files on user PCs, and access by unapproved or revoked users. However, the server must still re-verify uploaded skill bundles in memory and allow admins to inspect skill scripts in the console to govern executable code risk.

## Decision

We use server-managed envelope encryption rather than end-to-end encryption (E2EE) or obfuscation:
- Each skill version and each artifact `revision` is encrypted with a fresh 256-bit content key using AES-256-GCM (96-bit random nonce, AAD bound to target ID and version/revision).
- Content keys are wrapped under a server master key (KEK stored outside DB/blob storage) with `kid` metadata to support rotation.
- Ciphertext blobs are stored on disk without ever writing plaintext temp files.
- Content keys are delivered exclusively to `ACTIVE` users on non-revoked devices using RFC 9180 HPKE Base mode (`DHKEM(X25519, HKDF-SHA256)` / `HKDF-SHA256` / `AES-256-GCM`) bound to `serverId`, `deviceId`, target ID, and version/revision.

## Alternatives Considered

### Alternative 1: End-to-End Encryption (E2EE)
- **Pros**: Server compromise cannot expose plaintext content.
- **Cons**: Prevents server-side archive integrity verification (`docs/architecture.md` §4.5) and admin script review in the console, and complicates multi-user org sharing key distribution.
- **Why not**: Governance and malicious-script inspection by admins are core product requirements.

### Alternative 2: Obfuscation or TLS-only transport protection
- **Pros**: Simpler implementation.
- **Cons**: Obfuscation is trivially reversible; plaintext at rest exposes skills/artifacts if storage or backups leak.
- **Why not**: Does not meet enterprise leakage-prevention goals.

## Consequences

### Positive
- Protects server storage/backups (when master key is separated), copied local ciphertext files, and revoked/blocked version access.
- Allows full server-side bundle re-verification and audited admin plaintext review.
- Per-version/per-revision keys and AAD prevent ciphertext swapping and stale-revision decryption bugs.

### Negative
- Requires careful key lifecycle management (master key backup/rotation, device key registration/revocation, memory zeroization).
- Approved users who run skills locally or transmit context to external LLM providers remain outside technical prevention (explicitly documented in `docs/content-sharing.md` §4).

### Risks
- Memory pressure from validating 40 MiB compressed/expanded bundles in RAM — mitigated by streaming decompression caps and validation concurrency semaphores.
- Master key loss makes all stored blobs unrecoverable — mitigated by mandatory separated backup & restore rehearsal in Stage 5.
