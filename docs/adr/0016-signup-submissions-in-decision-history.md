# ADR-0016: Keep every signup submission and show it in the decision history, and move the decision flow to the user and skill detail panels

**Date**: 2026-12-08
**Status**: accepted
**Deciders**: Synapse Lab Console project owner

Changes the decision history rules of `docs/user-approval.md` §9 and the restriction in [ADR-0009](0009-deputy-approvers.md) that a deputy cannot read a request that is no longer pending.

## Context

The decision history showed a target's whole flow in its detail panel, but not what the applicant had asked for. The detail deliberately left out the signup purpose because auditors read it. A rejected applicant can resubmit, and a resubmission overwrites the name, department and purpose on `users`, so the submission that an earlier rejection was about is lost. Administrators need to see what each decision was about, including earlier rejected submissions. They also want the flow where they manage the account: in the user and skill detail panels, not on the history screen.

## Decision

Keep each signup and resubmission as it was sent, in `signup_applications`, keyed by its `REQUESTED` or `RESUBMITTED` step. The history detail API returns the submission on that step and on the approval or rejection that followed it. Everyone who may read user decision history sees it, including auditors and user-approval deputies. The history screen shows the selected decision and its submission. The flow moves to the user and skill detail panels, where only the latest step shows until expanded. The flow stays on the history screen for viewers who cannot open those panels and for deleted targets.

## Alternatives Considered

### Alternative 1: Show the current values on `users`
- **Pros**: No schema change.
- **Cons**: After a resubmission, an earlier rejection would show the new submission.
- **Why not**: Administrators must be able to see what each earlier submission said.

### Alternative 2: Show submissions only to system and user administrators
- **Pros**: Keeps the earlier rule that auditors and deputies never see the purpose of a decided request.
- **Cons**: Auditors cannot judge a decision without what it decided.
- **Why not**: The project owner chose to show it to every history reader.

### Alternative 3: Remove the flow from the history screen for everyone
- **Pros**: One place for the flow.
- **Cons**: Auditors and deputies cannot open the user or skill panels, and deleted targets have no panel, so their flow would vanish.
- **Why not**: The flow must stay readable for them.

## Consequences

### Positive
- Each rejection and approval shows the submission it decided, even after a resubmission.
- The user and skill detail panels show the latest decision at a glance.

### Negative
- Auditors and user-approval deputies can read the purpose of decided signups through the history.
- Submissions recorded before migration 0012 are lost, except the latest one of each account still holding its personal data.

### Risks
- Submissions are personal data. They are removed when the account is deleted, when its decision history is deleted, and when a never-approved signup is purged (ADR-0008), and the contract tests check this (TEST-APR-003, TEST-RET-002, TEST-RET-003).
