# ADR-0046: Rename the product to Synapse Lab and keep the old prefix only in stored-data labels

**Date**: 2026-12-17
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #100)

## Context

The product formerly called `adehone` is now **Synapse Lab**, and `adehone-admin` is **Synapse Lab Console**. The old name was in screens and documents, and also in crate and binary names, environment variables, install paths, the database file name and the client API path. No linked client has been built, and there is no installation whose data must be kept.

## Decision

1. Display names are `Synapse Lab` and `Synapse Lab Console`.
2. Every identifier takes the new name with no compatibility alias: crates `synapse-lab-*`, binary and service `synapse-lab-console`, service user `synapse-lab`, variables `SYNAPSE_LAB_*`, database `synapse-lab-console.sqlite`, cookie `synapse_lab_console_session`, client API `/v1/synapse-lab/*`.
3. Two places keep the old name, because changing them breaks data already written:
   - The `adehone:v1:` prefix of the associated data that binds ciphertext and keyed hashes to their row (skill, artifact, contact details, master key check, login ID HMAC, and the two short-lived upload and refresh values).
   - The applied files in `server/crates/storage/migrations/`, whose checksums `sqlx` verifies at start.

`adehone1234` also stays on the list of refused passwords, next to `synapselab1234`.

## Alternatives Considered

### Alternative 1: Change display names only
- **Pros**: no build, install or API change.
- **Cons**: two names live on in every command, path and endpoint.
- **Why not**: the cost of renaming only grows once a client or an installation exists.

### Alternative 2: Keep `/v1/adehone/*`
- **Pros**: the API contract does not move.
- **Cons**: the linked client would be written against the old name from its first line.
- **Why not**: there is no consumer yet besides the test client and the simulator.

### Alternative 3: Rename the stored-data labels too
- **Pros**: no old name anywhere.
- **Cons**: needs re-encryption of every sealed value and a new label version, or existing data stops opening.
- **Why not**: the labels are internal and never shown.

## Consequences

### Positive
- One name across screens, commands, paths and the API contract.

### Negative
- A development database made earlier must be renamed to `synapse-lab-console.sqlite` (with the variables updated) or created again. Signed-in console sessions end once, and backups made earlier do not restore.

### Risks
- A later search-and-replace could change the `adehone:v1:` labels. `TEST-CRYPTO-002` pins their exact bytes.
