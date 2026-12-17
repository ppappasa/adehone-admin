# ADR-0021: Scan published bundles for secrets and reject them automatically

**Date**: 2026-12-09
**Status**: accepted
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §5.12, §5.13)

Adds an exception to the retention of rejected versions in [ADR-0008](0008-retention-and-decision-history-deletion.md): the ciphertext of an automatically rejected version is deleted at once.

> **Amended 2026-12-10 (S7, `docs/skill-registry-design.md` §5.13):** the administrator feature is built as Settings > `필터 규칙`. Each rule is `차단`·`경고`·`해제` (`REJECT`·`WARN`·`OFF`); a `WARN` match keeps the version pending with warnings for its publisher and the approver. Custom rules take text as typed (default, ignoring case) or a regular expression, and default to `WARN`. A scan of one bundle that exceeds 5 seconds refuses the finalization (`503 secret_scan_timeout`) rather than skipping the scan; the same upload can be finalized again. `scan_rule.enable` is not used: switching a rule off is an `action_change`.

## Context

A skill holds scripts and configuration, and an approved version is delivered in plaintext to every approved user. A key or token that the author left in by mistake spreads and cannot be recalled. Manual review misses such strings. The server already unpacks the bundle in memory at finalization, so it can check the files without writing plaintext anywhere.

## Decision

- At `finalize`, after the bundle is verified and before the version becomes `PENDING`, the server scans every text file against a rule table. Initial built-in rules cover strings with a clear format only: private key blocks, AWS access key IDs, GitHub tokens, Slack tokens, Google API keys and model API keys. Password assignments and internal addresses or IPs are not scanned at first because they produce many false positives.
- A finding makes the version `REJECTED` by the system, with no administrator involved. It never enters the approval queue or takes the pending slot. The fact is recorded in the decision history (`AUTO_REJECTED`, shown with the actor `시스템`), the audit log (`skill.version_auto_reject`) and a notification to the publisher, in one transaction.
- The matched value is never stored or logged. Only the path, line, rule ID and `rulesVersion` are kept. The ciphertext of the rejected version is deleted immediately; its history follows ADR-0008.
- Rules live in a table so that a later administrator feature adds only an API and a console page: custom rules, an action per rule (`reject`, `warn`, `off`), allow-lists as false-positive filters, and switching built-in rules on or off. Only `SYSTEM_ADMIN` changes rules, with a reason and recent re-authentication. Patterns use a linear-time regex engine with length and count limits. A rule change does not re-scan existing versions.

## Alternatives Considered

### Alternative 1: Warn the approving administrator only
- **Pros**: No false-positive rejections.
- **Cons**: A tired reviewer misses it, and the secret still ships once approved.
- **Why not**: The project owner chose automatic rejection.

### Alternative 2: Scan in the client
- **Pros**: The author sees the problem before uploading.
- **Cons**: Every client must implement and update the rules, and a modified client skips them.
- **Why not**: The server is the place that can enforce it. A client preview can be added later.

### Alternative 3: Broad rules from the start (password assignments, internal addresses)
- **Pros**: Catches more.
- **Cons**: Examples and templates (`changeme`, `10.0.0.1`) trigger rejections of normal skills.
- **Why not**: Automatic rejection needs low false positives; the administrator feature can add them with filters.

### Alternative 4: Keep the rejected ciphertext for the retention period
- **Pros**: Consistent with other rejected versions.
- **Cons**: Nobody reviews it and the secret stays on the server for 90 days.
- **Why not**: Deleting it removes the risk at no cost.

## Consequences

### Positive
- The most common leaks are stopped before any user can receive them.
- The decision is traceable (who, when, which rule) without keeping the secret.

### Negative
- A false positive blocks publication until the author changes the content.
- Binary files are not scanned, and strings without a recognizable format are missed.
- Rule changes are not retroactive.

### Risks
- An administrator-written pattern could stall the server. Mitigation: linear-time engine, limits and validation on save.
- Turning a rule off weakens protection. Mitigation: `SYSTEM_ADMIN` only, reason, re-authentication and an audit entry with the before and after values.
