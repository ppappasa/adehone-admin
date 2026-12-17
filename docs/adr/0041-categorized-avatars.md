# ADR-0041: Categorized avatars across People, Animals, Geometric, and Retro

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: Synapse Lab Console project owner (follow-up to issue #87)

## Context

ADR-0040 expanded the avatar list to 23 flat human faces (`face-01` to `face-23`) plus `initial`. After reviewing design alternatives, the owner chose to offer four distinct avatar categories in the picker—People (`인물`), Animals (`동물`), Geometric (`조형`), and Retro (`레트로`)—each keeping 23 presets, while keeping `initial` as the default avatar and placing `initial` first in every category's 8-column grid (24 choices per tab). For People, the owner selected the Neo-Flat layered portrait style.

## Decision

1. **Four categories with 23 presets each (`93` IDs total with `initial`).**
   - `face-01` to `face-23` remain the IDs for **People (`인물`)** and are redrawn in the Neo-Flat layered bust style, preserving every existing user row and `admin.avatar.update` audit entry.
   - `critter-01` to `critter-23` add **Animals (`동물`)** as flat minimalist vector portraits.
   - `geo-01` to `geo-23` add **Geometric (`조형`)** as Swiss/Bauhaus abstract emblems.
   - `pixel-01` to `pixel-23` add **Retro (`레트로`)** as crisp `12×12` pixel sprites inside a `16×16` SVG (`shapeRendering="crispEdges"`).
2. **All preset colors come from `--avatar-*` CSS tokens.** No literal hex/rgb colors or external images are used, maintaining strict CSP and token compliance.
3. **Categorized picker dialog (`AvatarPickerDialog`).** A 4-tab bar sits above the 8-column `radiogroup`, opens on the current avatar's category (`initial` opens on People), and renders `initial` in slot 1 plus that category's 23 presets (24 radios per tab).
4. **Server validation uses prefix + `01..=23` matching** (`is_valid_avatar_id`), requiring no DB migration since `users.avatar` is already `TEXT NOT NULL DEFAULT 'initial'`.

## Related

- Amends [ADR-0030](0030-account-page-avatar-activity.md) decision 3 and [ADR-0040](0040-more-avatars-and-initial-colours.md).
