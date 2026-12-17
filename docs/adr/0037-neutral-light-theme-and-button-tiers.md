# ADR-0037: Make the light theme neutral grey with an ink-black key colour, and give buttons three tiers

**Date**: 2026-12-15
**Status**: accepted. Supersedes the orange key colour and the cool-slate light greys of [ADR-0001](0001-rust-backend-and-react-console.md) (dark theme unchanged).
**Deciders**: Synapse Lab Console project owner and design (issue #81)

## Context

The light theme used a signal-orange key colour (`#E85D04`) on cool blue-grey surfaces. Every primary action was an orange button, so nothing else on a screen could be called important, and the hover and pressed states of buttons differed from file to file because each button spelled out its own classes. The owner supplied reference images of a neutral grey rail (`#F3F3F3`, selected item `#E7E7E7` with a `#DCDCDC` edge, hover `#EBEBEC`), a black important button (`#171717`) and a white outline button, and asked for the light theme to follow them.

## Decision

- **Light theme only.** Greys are neutral (red, green and blue within one step of each other): canvas `#ECECEC`, rail `#F3F3F3`, subtle `#F8F8F8`, hover `#EBEBEC`, borders `#E1E1E1` / `#C9C9C9` / `#ECECEC` / `#F2F2F2`, text `#171717` / `#4A4A4A` / `#6E6E6E` / `#5C5C5C`. Status colours, the link blue, the dark code viewer, the avatar palette and the whole dark theme keep their values.
- **The key colour is ink black.** `--accent-primary` is `#171717` (hover `#3A3A3A`, pressed `#000000`); the brand mark and the focus ring follow it. The selected-row bar of every list is the exception: it is Hanwha orange (`--row-bar`, `#F37321`; dark keeps `#F07B32`), on the owner's request after the first review. The selected row face is `#F0F0F0`.
- **Three button tiers, one class each** in `console/src/styles/tokens.css`: `btn-outline` is the default (white face, `#E1E1E1` edge, grey hover `#F3F3F3`, pressed `#E7E7E7`); `btn-primary` is the important button, one per area; `btn-danger` is a risky action before confirmation (red edge, white face), and `btn-danger-solid` the final confirming step of a destructive flow. Classes carry colour and hover, pressed and focus states only; size stays on each button. Hover and pressed are skipped while a button is disabled or busy.
- **Rail navigation**: the selected item is `#E7E7E7` with a `#DCDCDC` edge and an ink icon; hover is the lighter `--surface-hover`. The pending count badge is a white pill with an edge, so it shows on both the rail and the selected item.
- The dark theme gets the new tokens with values that keep its present look.

**Amendment (2026-12-15, after the first review).** The black `btn-primary` was first used for the confirming action of every flow (approve, save, confirm, login). The owner then asked for all of them to be default outline buttons and kept black only for the sign-out button in 설정 > 계정. The class stays for that use and for a future important action.

**Amendment (2026-12-16, issue #78).** The owner asked for the console's sign-in button to be black as well, from a reference image of a black button with white text. The sign-in button of the console login screen now uses `btn-primary`; the sign-out button keeps it, and every other button stays a default outline button.

## Alternatives Considered

### Alternative 1: Change only the rail colours
- **Pros**: Smallest change.
- **Cons**: A neutral grey rail beside a blue-grey canvas and borders looks mismatched.
- **Why not**: The owner chose the neutral palette for the whole light theme.

### Alternative 2: Keep a grey filled secondary button
- **Pros**: Matches one of the reference images.
- **Cons**: A fourth tier blurs which button is the default.
- **Why not**: The owner decided the default button is the outline button and black marks the important one.

### Alternative 3: Keep per-button utility classes
- **Pros**: No refactor.
- **Cons**: Hover and pressed states drift between buttons, as they already had.
- **Why not**: Shared classes keep every button of one kind alike.

## Consequences

### Positive
- The black important button stands out because it is rare; hover and pressed look the same everywhere.
- Colours of all light-theme surfaces come from tokens that match the reference.

### Negative
- Borders and the outline button edge are lighter than before, so inputs stand out less on white.
- The dark theme still uses orange as its key colour, so the two themes differ until a later change.
- `docs/design/reference/*.html` still shows the old orange mock-up.

### Risks
- Light greys lower the contrast of faint text. Mitigation: `--text-muted` is `#6E6E6E` (about 5:1 on white); a test checks the token values.
