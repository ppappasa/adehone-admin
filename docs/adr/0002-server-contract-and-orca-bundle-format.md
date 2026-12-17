# ADR-0002: Define a server-authoritative OpenAPI contract while reusing Orca bundle format v1

**Date**: 2026-12-01
**Status**: accepted
**Deciders**: Synapse Lab Console design (`docs/architecture.md` §1, §4.4–§4.5, D16)

## Context

The current local `Synapse Lab` desktop app (`develop` `2f7e86d8e2`) contains leftover Orca cloud-sharing client code that assumes external unauthenticated share downloads, client-generated package IDs, and hardcoded external hosts. The future server-linked edition will be developed separately after `synapse-lab-console` establishes the backend.

## Decision

`synapse-lab-console` defines a new, server-authoritative HTTP API under `/v1/synapse-lab/*` and `/admin/api/*` documented via a single committed `contract/openapi.json` (generated from `utoipa` DTO definitions before handler/UI implementation). We do not maintain API compatibility with the legacy local client (`docs/skill-sharing-api.md` is reference-only). However, we reuse the Orca skill bundle archive format (`schemaVersion 1`, `dev.orca.skill-sharing/manifest.json`) verbatim and re-verify it in memory in Rust (`crates/skill-package`).

## Alternatives Considered

### Alternative 1: Preserve legacy Orca cloud API endpoints
- **Pros**: Could reuse existing client HTTP calls with fewer client changes.
- **Cons**: Legacy contract lacks authenticated share links, server-issued IDs, enterprise catalog search, user approval gating, and encrypted content/key separation.
- **Why not**: Extending an incompatible external contract adds permanent complexity and security loopholes.

### Alternative 2: Invent a new skill archive format
- **Pros**: Could rename `dev.orca.skill-sharing/` paths and embed org metadata in the manifest.
- **Cons**: Requires rewriting client-side packaging/extraction code and loses compatibility with upstream Orca bundle tooling.
- **Why not**: Reusing Orca `schemaVersion 1` lets the linked edition reuse proven packaging code while keeping org/admin metadata cleanly in server DB tables.

## Consequences

### Positive
- Server contract is clean, unified (`{code, message, details?}`), and independently verifiable via `tests/contract/` before the desktop client exists.
- Console TypeScript types are generated directly from `contract/openapi.json`, eliminating shape drift.
- Rust `skill-package` verifier can be tested deterministically against reference bundles produced by Orca code.

### Negative
- `utoipa` generates OpenAPI from Rust code, so disciplined workflow (DTO/schema PR diff -> regenerate `contract/openapi.json` -> regenerate TS types -> implement handlers/UI -> CI drift check) is required to preserve contract-first collaboration.
- Upstream Orca bundle format changes require coordinated `schemaVersion` and fixture updates.

### Risks
- Agents mistakenly implementing legacy endpoints from `docs/skill-sharing-api.md` — mitigated by explicit warnings in `CLAUDE.md` and `docs/skill-sharing-api.md`.
- Hash/sorting mismatch between JS and Rust — mitigated by cross-language reference fixtures in `contract/` (Stage 0 exit gate).
