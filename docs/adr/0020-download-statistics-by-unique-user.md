# ADR-0020: Count downloads per unique user and rank skills by recent installers

**Date**: 2026-12-09
**Status**: accepted
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §6)

## Context

The skill catalog should show how often a skill was downloaded and how it ranks. Every delivery is already in `audit_logs`, but that table is append-only, mixed with other events and slow to aggregate on each list request. Counts must not be inflated by one person downloading repeatedly or by the owner testing their own skill.

## Decision

- Each successful `GET .../content` writes the audit entry `skill.download` and increments `skill_downloads (skill_id, version_id, user_id, UTC day)` in the same transaction.
- The list and detail return `downloadCount` (all deliveries), `installerCount` (unique users, all time), `recentInstallerCount` (unique users in the last 30 UTC days) and `popularityRank`.
- `popularityRank` is computed on read among skills with an approved version: `recentInstallerCount` descending, then `installerCount` descending, then `createdAt` ascending, then `id`. `sort=popular` follows it.
- Downloads by the skill's owner, administrators' console views and the file preview API are not counted. Per-user detail is only in the audit log.

## Alternatives Considered

### Alternative 1: Count `audit_logs` rows on every request
- **Pros**: No new table.
- **Cons**: Slow, and the audit table is not shaped for it.
- **Why not**: The list is a hot path.

### Alternative 2: Rank by total downloads
- **Pros**: Simple.
- **Cons**: One user's repeated downloads move a skill up.
- **Why not**: Unique users resist inflation better.

### Alternative 3: Count the owner's own downloads
- **Pros**: Fewer rules.
- **Cons**: Test installs inflate the number.
- **Why not**: The owner's installs say nothing about adoption.

### Alternative 4: Store a precomputed ranking snapshot
- **Pros**: Cheap reads.
- **Cons**: Stale values and a scheduled job.
- **Why not**: The catalog is small; computing on read is enough.

## Consequences

### Positive
- Cheap, consistent counts that match the audit log.
- Rank is stable against repeats and self-installs.

### Negative
- A reinstall on a new machine by the same user is not a new installer.
- A small table grows by user, skill and day.

### Risks
- Counts and audit entries could drift. Mitigation: both are written in one transaction and a test compares the totals.
