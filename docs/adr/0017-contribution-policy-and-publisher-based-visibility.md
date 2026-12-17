# ADR-0017: Let owners open a skill to contributed versions, and judge unapproved versions by their publisher

**Date**: 2026-12-09
**Status**: accepted
**Deciders**: Synapse Lab Console project owner and design (`docs/skill-registry-design.md` §3, §5.4)

Amends the "only the owner publishes a new version" rule that follows from [ADR-0007](0007-skill-share-approval-and-scope.md). Approval per version stays.

## Context

Today only the skill owner can publish a new version. Users now want to install a skill, improve it, and register the result under the same name. The invariant that an unapproved version is never visible to other users must still hold. The server judges access to unapproved versions, withdrawal, the rejection reason and the `ACTIVE` check by the **skill owner** (`require_distributable` and related code). That is wrong once a version's publisher can differ from the owner.

## Decision

- Each skill has `contribution_policy`: `owner_only` (default, today's behavior) or `open`. The owner chooses it when first registering the skill and can change it with `PATCH /skills/{id}/policy`. Switching from `open` to `owner_only` leaves another user's pending version in place.
- With `open`, any approved user may reserve a new version under the same name. The version is `PENDING` and needs administrator approval like any other. The owner does not approve it. One pending version per skill stays.
- Access to an unapproved version, withdrawal, the rejection reason and the `ACTIVE` check follow the **publisher** (`published_by`), not the owner. A contributor's pending version is invisible to the owner. The owner is told after approval (`skill.contribution_approved`). The only exception is `409 skill_review_pending`, which says that a pending version exists and nothing about its publisher, description or content.
- Contributing never changes ownership. The reservation may carry `baseVersionId`; the server stores it and the approval screen warns when it differs from the latest `ACTIVE` version.

## Alternatives Considered

### Alternative 1: Require the owner's approval of contributions
- **Pros**: The owner controls what bears the skill's name.
- **Cons**: An absent owner blocks every contribution, and the owner already opted in by choosing `open`.
- **Why not**: It adds a second approval without a decision the administrator cannot make.

### Alternative 2: Show pending contributions to the owner
- **Pros**: The owner knows early and can talk to the administrator.
- **Cons**: It creates an exception to the invariant, and the owner has nothing to decide while the version is pending.
- **Why not**: The invariant is not worth bending for information the owner cannot act on.

### Alternative 3: Model a contribution as a fork (a new skill with a `derivedFrom` link)
- **Pros**: The owner's skill is never touched.
- **Cons**: The client supplies the link and can omit it, so the server cannot enforce it. Users end up with near-duplicate skills.
- **Why not**: It does not make the policy enforceable and fragments the catalog.

### Alternative 4: Forbid or technically prevent modification
- **Pros**: Clear rule.
- **Cons**: A user who has the plaintext can edit and copy it; the server only controls the same-name registration path.
- **Why not**: It cannot be enforced beyond that path.

## Consequences

### Positive
- Improvements can flow back to the original skill under administrator review.
- The unapproved-version invariant is kept; code paths use one rule (the publisher).

### Negative
- The policy governs only the same-name path. A copy registered under another name is not detected (no similarity matching); review and the terms of use cover it.
- An owner who tries to publish while a contributor's version is pending gets `409` without being told who or what.

### Risks
- A contributor who edits an older version can overwrite a newer improvement. Mitigation: `baseVersionId` and the approval warning.
- Several existing checks must move from owner to publisher; contract tests cover each (`docs/skill-registry-design.md` §12.1).
