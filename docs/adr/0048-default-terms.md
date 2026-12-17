# ADR-0048: Ship default terms as version `2026-12-17-v1`, replacing only the untouched built-in terms

**Date**: 2026-12-17
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #104)

Amends decisions 2, 5 and 9 of [ADR-0029](0029-terms-versions.md) for the one-time replacement of the built-in terms.

## Context

A server started with one sentence of terms (`2026-12-v1`). The owner asked for real default terms that forbid copying and redistributing the content and tell the user which personal information is collected and why (issue #104). Installations may already hold that sentence, agreements to it, or terms of their own.

## Decision

1. The default terms are version `2026-12-17-v1`, a plain usage notice the owner chose over three fuller drafts (short, clause-by-clause, legally reinforced): usage rules and a factual personal-information notice, leaving out ownership of rights, obligations after the account ends and liability under law. They are added by migration 0030.
2. They replace the built-in terms only while those are in force, were made by the server (no author) and have the built-in text. Terms an administrator wrote stay in force. A database that already uses the name `2026-12-17-v1` is left as it is.
3. Built-in terms nobody agreed to are removed, so a new installation starts with the default terms as `seq` 1. If someone agreed to them they are retired and the default terms take the next `seq`.
4. Users who already agreed are not asked again (ADR-0029 decision 7).
5. The console suggests `yyyy-mm-dd-vN` for new terms: today's date, `N` one above the highest used that day. The server does not require the form.

## Alternatives Considered

### Alternative 1: Add the default terms as unpublished and let the administrator publish them
- **Pros**: No version changes without a person deciding.
- **Cons**: A new installation would still take signups under one sentence.
- **Why not**: The owner asked for these to be the initial terms.

### Alternative 2: Change the built-in text in place
- **Pros**: No second version.
- **Cons**: Published terms never change, and applied migrations are never edited.
- **Why not**: It would break both rules.

## Consequences

### Positive
- Every new installation shows terms that protect the content and state what is collected.

### Negative
- On an upgrade that had not touched its terms, signups see the new terms without an administrator publishing them, and no audit record names it, as with migration 0025.
- The text names no organisation and describes this server's behaviour. An installation whose practice differs has to publish its own terms.

### Risks
- The text is not legal advice and states no ownership or liability, so it gives less to rely on in a dispute. A legal review is recommended but is the operator's choice, including the single consent box should be split into terms and personal information, required and optional.
- A change in what the server collects or keeps makes the text wrong. Terms are published versions, so the correction is new terms.
