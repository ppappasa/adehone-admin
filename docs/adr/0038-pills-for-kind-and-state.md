# ADR-0038: Draw the kind of a request and the state of a row as colour-coded pills

**Date**: 2026-12-15
**Status**: accepted. Builds on [ADR-0037](0037-neutral-light-theme-and-button-tiers.md).
**Deciders**: Synapse Lab Console project owner and design (issue #81)

## Context

In the user and skill approval screens the kind of a request (`가입 신청`, `재신청`, `신규`, `새 버전`) was plain text, and only `폐기` was a chip. States and details used square chips in one orange tone (`스크립트 포함`, `소유자가 아닌 사용자의 버전`, `변경`) or coloured text with an icon. Nothing told a positive request from a risky one at a glance. The owner supplied reference images of round pills (green, orange, red, grey filled, grey outlined, white outlined) and asked that the colour follow the meaning.

## Decision

- **One pill shape** from `console/src/components/chips.ts`, coloured by `--pill-*` tokens (light and dark). Green is positive, orange needs a look, red is negative; grey filled, grey outlined and white outlined carry information only.
- **Kinds.** User approval: `신규` green, `재신청` orange, `폐기` red. Skill approval: `신규` green, `변경` orange, `폐기` red. This mirrors the file comparison chips (added green, changed orange, removed red).
- **Names.** `가입 신청` becomes `신규` and `새 버전` becomes `변경`, so both screens use `신규` and `폐기`. The server values (`NEW_SKILL`, `NEW_VERSION`, `kind=signup|resubmit|deletion`) and the decision history labels do not change; the history screen follows later.
- **States and details.** The status in the user and skill approval detail headers is a pill (pending orange, approved green, rejected, revoked, locked, blocked red, withdrawn grey). `소유자가 아닌 사용자의 버전` and binary files are grey outlined pills, because the real risk of an outdated base has its own warning.
- **Red text** is `#C8101F`, not the reference `#E71122`, which has 3.9:1 contrast on the pink fill; the others keep the reference values and pass 4.5:1.
- The shared chip classes change shape everywhere they are used (skill list, deletion lists), so a chip looks the same on every screen. Other status text (user list, history) is unchanged for now.

## Alternatives Considered

### Alternative 1: Colour only the new kinds, keep the square chips elsewhere
- **Pros**: Smaller change.
- **Cons**: Two chip shapes side by side.
- **Why not**: The owner asked for the pill design for all states and information.

### Alternative 2: Grey for `재신청` and `변경`
- **Pros**: A calmer list.
- **Cons**: Requests that need extra checking are the least visible.
- **Why not**: Orange keeps them noticeable and matches the file comparison.

## Consequences

### Positive
- The meaning of a request or state shows in its colour; one set of tokens drives light and dark.

### Negative
- Orange now marks several different things (`재신청`, `변경`, pending, scripts); the label says which.
- The history screen and the user list still use the old status style until they are changed.

### Risks
- The dark pill colours were derived from the old status colours, not from a reference. Mitigation: check the dark theme when the history screen is changed.
