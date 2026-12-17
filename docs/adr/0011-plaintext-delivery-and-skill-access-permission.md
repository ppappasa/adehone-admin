# ADR-0011: Deliver content to approved users as plaintext over TLS, keep encryption at rest, and let administrators switch off a user's skill access

**Date**: 2026-12-07
**Status**: accepted. Decision 4 was corrected on 2026-12-09 about where the app reads `skillAccess`, and amended by [ADR-0022](0022-remove-skill-share-links.md), which removed the `/v1/synapse-lab/skill-shares*` routes it lists.
**Deciders**: Synapse Lab Console project owner and design (`docs/content-sharing.md` §3–§5)

Supersedes the key delivery part of [ADR-0004](0004-envelope-encryption-and-hpke-delivery.md). The envelope encryption at rest stays.

## Context

ADR-0004 sealed each content key to the requesting device (HPKE) so that only that PC could decrypt. The agents that run skills (Claude, Codex, Gemini) read plain files, so an approved user always ends up with the plaintext on their PC and can copy it. Delivery encryption does not stop that. It also asks the linked client to keep a device key pair in the OS store, decrypt with it and survive its loss, and the server could read everything anyway because it holds the master key. The users are a limited set of project participants and maintainers.

What the owner needs is the ability to stop one problematic user from getting skills without blocking the whole account.

## Decision

1. **At rest, unchanged.** Every skill version and artifact `revision` stays encrypted with its own AES-256-GCM content key, wrapped under the server master key. Only ciphertext is written to disk. The client supplies no key for this.
2. **Delivery in plaintext over TLS.** `GET .../content` for skill versions and artifacts returns the decrypted bytes after the existing status, approval and block checks. The server decrypts in memory and does not write plaintext to disk. Every delivery is recorded in `audit_logs` (`skill.download`, `artifact.download`). The `POST .../key` endpoints are removed.
3. **Device identity only.** `device.publicKey` is no longer used for cryptography. (Later removed by [ADR-0012](0012-device-identity-without-public-key.md).)
4. **Skill access permission.** Each user has a skill access flag, allowed by default. A `SYSTEM_ADMIN` or `USER_ADMIN` switches it off or on from the user's detail screen. Switching it off needs a reason. While it is off, every `/v1/synapse-lab/skills*` and `/v1/synapse-lab/skill-shares*` request of that user (search, detail, download, publish, share links) returns `403 skill_access_denied`. Login, artifacts and everything else keep working.
   - The flag is independent of the account status. Revoking, reinstating or resetting the password does not reset it.
   - Only an `ACTIVE` account that is not the administrator's own can be changed, and accounts protected from `USER_ADMIN` stay protected. A deputy approver cannot change it.
   - The flag and its audit record are written in one transaction. The app learns the value as `skillAccess` in `GET /me`. (Corrected 2026-12-09: the login `user` object was removed by [ADR-0013](0013-remove-offline-lease-and-device.md), and `session/status` returns only `status` and `nextCheckSeconds`.)

## Alternatives Considered

### Alternative 1: Keep HPKE key delivery
- **Pros**: A copied ciphertext file and an intercepted key response are useless to anyone but that PC.
- **Cons**: The client must store a device private key and decrypt, and the plaintext ends up on the PC regardless.
- **Why not**: It adds client work without limiting what an approved user can do with the skill.

### Alternative 2: Remove encryption at rest as well
- **Pros**: Simplest code.
- **Cons**: A leaked server disk or backup exposes every skill, and the rules, tests and ADR-0004 would change widely.
- **Why not**: The protection exists today and costs nothing at runtime. The master key is still needed for tokens and the lease key.

### Alternative 3: Rely on revoking the whole account
- **Pros**: Already exists.
- **Cons**: Locks the user out of login and artifacts too.
- **Why not**: Too coarse for a problem limited to skills.

### Alternative 4: Per-skill access lists or download quotas
- **Pros**: Finer control and automatic detection.
- **Cons**: Needs groups (D20) or usage policy that is not defined.
- **Why not**: A later extension. The per-user switch works on its own.

## Consequences

### Positive
- The client downloads and uses a skill without cryptography or key storage.
- A problem user loses access at the next request. No client or lease change is needed.
- Every delivery is auditable by user, target and time.

### Negative
- Plaintext crosses the network, so TLS in front of the server is mandatory, not optional.
- The switch stops new downloads only. Copies already on a PC stay.
- Offline PCs keep their local copies and cannot be told until they reconnect.
- The HPKE functions were left unused in the `crypto` crate until [ADR-0012](0012-device-identity-without-public-key.md) removed them.

### Risks
- A server reachable without TLS leaks skills in transit. Mitigation: the installer and documentation require a TLS-terminating proxy, and the server keeps listening on loopback only.
- Without a view of who downloads what, the switch has nothing to act on. Mitigation: downloads are audited now. A per-user download summary in the console is a candidate follow-up.
- A user whose skill access is off still reads artifacts, because the flag covers skills only. Mitigation: the scope is stated here. Extending the flag to artifacts is a separate decision.
