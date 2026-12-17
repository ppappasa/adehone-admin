# ADR-0040: Add twelve faces and give the initial avatar one of 30 colours by login ID

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #87)

## Context

ADR-0030 gave every console account an avatar from a fixed list: the first character of the login ID (`initial`) and eleven faces. Every initial avatar was the same colour, so a sidebar full of accounts looked alike, and the bold letter looked heavy. Issue #87 asks for a random background from about 30 colours, a lighter letter, about eleven more faces in the same style, and a preview before anything ships.

## Decision

1. **Twelve more faces, `face-12` to `face-23`**, drawn by the console in the existing style (inline SVG, only `--avatar-*` tokens): bob, buzz cut with beard, ponytail, beanie, afro, bald with beard, wavy hair, headband, pigtails, spiky hair, a beret and a bucket hat. The server's list grows from 12 to 24 IDs and nothing else about the API changes; `avatar` is still a short string checked against the list.
2. **The initial's background is one of 30 colours, `--avatar-initial-1` to `-30`**, hand-picked from different colour families (reds, oranges, golds, browns, pinks, purples, blues, teals, greens, greys) rather than shades of a few hues, each at least 3.4:1 against white (the first draft, an even spread of hues, gave too many similar greens, blues and purples and was replaced the same day). The letter is white (`--avatar-initial-fg`), drawn the same in light and dark mode.
3. **"Random" means a hash of the login ID, not a stored random number.** The colour is `FNV-1a(NFC(loginId.trim())) mod 30 + 1`. Accounts look randomly coloured next to each other, but one account has the same colour on every screen, device and visit. Nothing new is stored, no migration, no API field, and the account holder sees the same colour in the picker as in the sidebar.
4. **The letter's weight goes from 700 to 500.**
5. The picker shows the 24 choices in eight columns in a wider dialog (`max-w-lg`).

## Alternatives Considered

### Alternative 1: Store a random colour when the account is created
- **Pros**: Truly random; could be made changeable.
- **Cons**: A migration, a new response field on four endpoints, and a back-fill for existing accounts.
- **Why not**: The hash looks the same to a viewer and needs none of it.

### Alternative 2: A colour for each day
- **Pros**: No hash.
- **Cons**: An account's colour changes daily, and so does every account's together.
- **Why not**: The owner preferred random (issue #87).

### Alternative 3: A fresh `Math.random()` on each render
- **Pros**: Trivial.
- **Cons**: The colour flickers on every re-render and differs between the sidebar and the account page.
- **Why not**: Unusable.

## Consequences

### Positive
- Accounts are easy to tell apart in the sidebar and the activity list; more choices.
- No server data, migration or contract shape change beyond the list of IDs.

### Negative
- Two accounts can share a colour (about 1 in 30), and an account cannot choose its colour.
- Changing the palette or the hash later changes every account's colour at once.

### Risks
- A client reading `face-12` to `face-23` from an older console would draw the initial instead; the console and server ship together, so this only matters across a rolling deploy.

## Related
- Amends [ADR-0030](0030-account-page-avatar-activity.md) decision 3.
