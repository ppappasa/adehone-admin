# ADR-0029: Manage privacy terms as versions, number them when they are published, and freeze them once published

**Date**: 2026-12-14
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (issue #65)

The built-in terms of decision 9 are replaced by the default terms of [ADR-0048](0048-default-terms.md). Replaces the single terms version and text held in the server settings (`docs/user-approval.md` §3.1, ADR-0015). Builds on the terms copy kept with each agreement (migration 0013, ADR-0016).

## Context

The server settings hold one `termsVersion` and one `termsText`. Changing them overwrites the previous terms: an administrator cannot prepare the next terms in advance, see which terms were in force before, or go back after a mistake. The project owner asked for terms to be managed by version, with a list, a view, deletion of old versions, and no deletion of the version in force (issue #65).

Two things need care. The version name is typed by an administrator, so it cannot say in which order terms were published: `v5` may be published before `v3`. And an agreement refers to a version and keeps a copy of its text (migration 0013), so text that users agreed to must never change afterwards.

## Decision

1. Terms live in `terms_versions`: an administrator-typed `version` name (1 to 40 characters, unique ignoring case), the `text` (1 to 10,000 characters, shown as plain text), the author and times, a `revision`, and a publication order `seq`.
2. **Status goes one way**: unpublished (`UNPUBLISHED`) → in force (`PUBLISHED`) → retired (`RETIRED`). Exactly one version is in force at any time. Publishing a version retires the one in force in the same transaction. A retired version cannot be published again: the owner chose to write a new version rather than re-publish an old one, so that the order of publication stays the order of the numbers.
3. **`seq` is given when a version is published**, as the highest `seq` plus one, and is `null` before. Several versions may wait unpublished, in any order, and the numbers still follow publication. The version in force always holds the highest number and cannot be deleted, so a number is never given twice. The name carries no order.
4. **Only unpublished terms can be edited** (name and text). Once published, a version never changes, so the text a user agreed to stays what they agreed to. To change published terms, add new terms. There is no copy function.
5. **Deleting**: unpublished and retired versions can be deleted with a reason; the version in force cannot (`409 terms_published`). Agreements keep their own copy of the text (migration 0013), so deleting a version loses no agreement.
6. `PATCH` and publish take the `revision` the console showed, and `DELETE` too. A mismatch is `409 terms_changed`, so an administrator never publishes or deletes text that another administrator changed after it was read.
7. The linked-client contract does not change. `GET /v1/synapse-lab/signup-settings` returns the name and text of the version in force, and signup and resubmission compare `termsVersion` with it (`400 terms_version_mismatch`). Users who already agreed are not asked again when new terms are published.
8. `PUT /admin/api/settings` no longer carries `termsVersion` and `termsText`.
9. Migration 0025 turns the terms of the saved settings (or the built-in defaults) into version `seq` 1, in force.
10. API (system administrator only, CSRF, no re-authentication): `GET`/`POST /admin/api/terms`, `PATCH`/`DELETE /admin/api/terms/{id}`, `POST /admin/api/terms/{id}/publish`. Every change is audited in the same transaction (`terms.create`, `terms.update`, `terms.publish`, `terms.delete`) with names and a reason where there is one; the text is not written to the audit log.

## Alternatives Considered

### Alternative 1: Number versions when they are written
- **Pros**: A version has its number from the start and can be referred to by it.
- **Cons**: With several unpublished versions, publishing `#5` before `#3` makes the numbers disagree with publication order.
- **Why not**: The owner saw this and asked that numbers follow publication.

### Alternative 2: Allow re-publishing a retired version, or copying one
- **Pros**: Going back after a mistake takes one click.
- **Cons**: A version would be in force several times, so "the order of publication" and "the order of numbers" part again, and an agreement would not say when its text applied.
- **Why not**: The owner chose that terms are never re-published and that no copy function is added.

### Alternative 3: Keep one terms text in the settings and keep a history of overwritten values
- **Pros**: No new table.
- **Cons**: No list to prepare terms in advance and no delete; history would be a log, not versions.
- **Why not**: Does not meet the request.

### Alternative 4: Require a recent password re-entry for publishing and deleting
- **Pros**: Consistent with filter rules and history deletion.
- **Cons**: Publishing only changes what new signups see and is always followed by a version of the same kind; only unpublished or retired terms can be deleted.
- **Why not**: A confirmation and a deletion reason are enough here; it can be added later without a contract change other than the existing `403 reauth_required`.

## Consequences

### Positive
- Terms can be written ahead and published when the time comes; the list shows which were in force and when.
- Text users agreed to never changes; an agreement and the version it names always match.
- The linked client and the simulator need no change.

### Negative
- Putting retired terms back in force means writing them again as new terms.
- A deleted version name can be written again later, and then names a different text. Agreements are not confused, because each one keeps its text copy, but the same name can appear twice in the history of what users agreed to.

### Risks
- Two administrators work on the same terms: `revision` makes the later one fail with `terms_changed` and reload.
- Several terms wait unpublished and one is published by mistake: a confirmation names the version and the number it will get, and a published version can only be followed by newer terms.
