# ADR-0006: Ship one binary with the console embedded, and back up data without the master key

**Date**: 2026-12-02
**Status**: accepted
**Deciders**: Synapse Lab Console maintainer

## Context

Stage 5 delivers an installable server. Customers run it on-premises, often without a container platform. Stored content is ciphertext; the master key that opens it must not travel with it (ADR-0004, ADR-0005). The server had no way to serve its console, no backup or restore command, and no installer.

## Decision

1. **Console embedded at build time.** `build.rs` turns `console/dist` into an `include_bytes!` table served under `/console`. No runtime filesystem lookup, so no traversal surface; unknown extensionless paths fall back to `index.html` for the single-page app. Packaging refuses a binary without the console.
2. **Backup is a CLI command, never includes the master key.** `synapse-lab-console backup <dir>` writes a `VACUUM INTO` snapshot, the ciphertext files that snapshot references (each re-verified by SHA-256), and a checksummed manifest. It works against a running server. `verify-backup` checks a backup offline.
3. **Restore proves the key before it succeeds.** `restore <dir>` requires the key file to exist already, writes only into an absent database and an empty blob directory, then loads the keys against the restored database. Any failure removes what it created.
4. **Package = tar.gz with `install.sh`, a hardened systemd unit, an env file, and an nginx example**; a `Dockerfile` serves container hosts. The installer creates a service user, keeps the key directory owner-only and outside the data directory, and does not start the service until the first administrator exists. TLS is terminated by a front proxy.
5. **Passwords for `bootstrap-admin` can be read from stdin** (`-`) so they stay out of process lists and shell history.

## Alternatives Considered

### Alternative 1: Serve the console from a directory next to the binary
- **Pros**: Console can be updated without rebuilding.
- **Cons**: A second artifact to version, ship, and permission; a writable directory the server trusts.
- **Why not**: The architecture calls for a single binary; version skew between console and API is a support cost.

### Alternative 2: Copy the SQLite file and blob directory with `cp`/`rsync`
- **Pros**: No new code.
- **Cons**: A copy of a live WAL database can be inconsistent; nothing detects missing or damaged ciphertext; nothing proves the key still matches.
- **Why not**: Restore failures would surface only during an outage.

### Alternative 3: Include the master key in the backup, encrypted by a passphrase
- **Pros**: One artifact to restore.
- **Cons**: Moves the key's protection to a passphrase kept next to the data; defeats the separation ADR-0005 depends on.
- **Why not**: Operators keep key custody; the tool only checks that the key they bring back works.

### Alternative 4: TLS inside the server
- **Pros**: One fewer component.
- **Cons**: Certificate loading, renewal, and private-CA chains duplicate what customers already run in a proxy.
- **Why not**: Deferred; the server binds loopback by default.

## Consequences

- A release needs Node and Rust; `packaging/build-package.sh` builds both and checks CSP and embedding.
- Backups contain user and audit metadata, so the backup location needs its own access control.
- A backup taken while content changes can reference ciphertext deleted a moment later; the command fails with a clear error and can simply be retried.
- Restore only targets empty locations. Replacing a damaged installation means starting from an empty data directory (`install.sh --no-init`).
- Not covered yet: container image build verification, key rotation, background cleanup of expired and deleted ciphertext, and client IP capture behind a proxy.
