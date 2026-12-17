# ADR-0031: Fold the console rail to a strip that floats open on hover

**Date**: 2026-12-14
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #63)

## Context

Issue #58 removed the button that folded the console rail by hand; the rail only folded to a `62px` icon rail on windows narrower than `1200px`, where no label could be read. Issue #63 asks for the opposite: a way to fold the rail out of the way and still reach it. The requested behaviour is the pattern of Jira's side panel: a button folds the rail to a narrow strip with one icon; the pointer resting on the strip floats the rail over the page at its usual width, and leaving it folds it back. The settings rail is excluded.

## Decision

1. **Reverse #58 for the console rail.** A `<<` button at the right end of the brand row folds the rail; the folded rail is a `--rail-strip-width` (`40px`) strip holding a `>>` button, which unfolds it. The choice is kept in `localStorage` (`console:rail-folded`), like the rail width.
2. **The folded rail has no icon rail.** The strip shows nothing else: no menu icons, no pending dots, no footer. They show only in the floating rail.
3. **Floating is an overlay.** The page column keeps the strip's width and the full rail is positioned over it (`--shadow-popover`), so nothing in the page moves. It grows and shrinks over the same `160ms` as the page column does when the rail folds; its content keeps the full width and the aside clips it, so nothing reflows. The pointer opens it after about `120ms` and the pointer leaving closes it after about `250ms`; keyboard focus inside opens it at once and `Escape` or leaving focus closes it. A menu chosen there keeps it open until the pointer leaves.
4. **Narrow windows (`<= 1199px`) are always folded** and have no fold or unfold button; the strip's button only floats the rail open. Pinning the rail open there would take the ledger's width, which is why the automatic fold existed.
5. **The settings rail ignores the fold.** It is full width without `<<`, `>>` or floating, and on a narrow window it stays the `62px` icon rail. Leaving the settings returns to the remembered fold, with any floating rail closed.

## Alternatives Considered

### Alternative 1: A `62px` icon rail as the folded shape
- **Pros**: Menus stay reachable by icon; pending dots stay visible.
- **Cons**: Not what was asked, and a wider strip costs the page more width.
- **Why not**: The owner wanted the narrow strip with one icon.

### Alternative 2: Let narrow windows pin the rail open too
- **Pros**: The administrator decides.
- **Cons**: At about `1100px` a pinned rail and an open inspector leave about `600px` for the ledger.
- **Why not**: The automatic fold exists to prevent that.

### Alternative 3: Fold the settings rail the same way
- **Pros**: One rule.
- **Cons**: The issue excludes it, and the settings menu is text that an icon strip cannot show.
- **Why not**: Out of scope by the issue's own words.

## Consequences

- Reverses the "no manual fold" rule of #58 (design-console §3, CLAUDE.md and `ui-admin-custom` updated).
- A folded rail hides the pending counts until it floats open. A dot on the strip was left out because the issue does not ask for it; it can be added later without a contract change.
- Console only: no API, contract or data change.
