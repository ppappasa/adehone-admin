# CLAUDE.md — adehone-admin

## Project Overview

`adehone-admin` is the on-premises admin server and embedded web console for the future **adehone server-linked edition** ("연계 버전"). It provides user signup/approval, session & offline lease management, encrypted skill & artifact sharing, audit logging, and admin governance.

- **Backend**: Rust (`axum`, `tokio`, `serde`, `utoipa`, `sqlx` + SQLite WAL)
- **Console**: React 19 + TypeScript + Vite + Tailwind CSS 4 + Radix UI (`shadcn`), embedded as static assets in the single Rust binary
- **Skill Package Format**: Orca bundle format (`schemaVersion 1`), verified in memory by Rust

## Authoritative Documentation

Read these before designing or implementing features:

- `docs/architecture.md` — System architecture, tech choices, Orca bundle spec (§4.5), console design rules (§4.6), data model, stages 0–5, open decisions D1–D19
- `docs/user-approval.md` — User lifecycle state machine, `/v1/adehone/*` auth/signup API, Ed25519 lease, `/admin/api/*` endpoints, RBAC, acceptance criteria (§12)
- `docs/content-sharing.md` — Skill & artifact sharing API, envelope encryption (AES-256-GCM + HPKE X25519), threat model
- `docs/adr/README.md` — Architectural Decision Records
- `TESTS.md` — Test asset map, cross-boundary contract evidence, and required `TEST-*` points

> **IMPORTANT**: `docs/skill-sharing-api.md` is a **historical reference analysis of the local edition only**. It is **NOT** an integration target. Do not implement its `/v1/skill-packages/*` or `/v1/desktop/auth/*` endpoints; only the bundle archive format (`docs/architecture.md` §4.5) is reused.

## Contract & Development Workflow

1. **Contract before implementation (`utoipa` + `be-api-ecc`)**: Update API DTOs / `utoipa` definitions first, regenerate `contract/openapi.json`, review the diff, regenerate `console/` TypeScript types, then implement Rust handlers and console UI.
2. **Standalone server verification**: Because the linked desktop client does not exist yet, every stage (0–5) must be verifiable using `tests/contract/` and the test client alone.
3. **Traceability**: Map requirements, security invariants, and bug fixes to `TEST-*` entries in `TESTS.md`. Record major architectural trade-offs in `docs/adr/`.

## Non-Negotiable Invariants

- **Auth & RBAC**: Unapproved users never receive tokens; every `/v1/adehone/*` request checks DB status; app Bearer tokens never work on `/admin/api/*`; no self-approval/revocation/deletion; last `SystemAdmin` is protected.
- **Atomic audit**: Every admin action and plaintext view is recorded in `audit_logs` within the same DB transaction.
- **No plaintext on disk**: Server validates skill archives in memory (bounded at 40 MiB compressed/uncompressed with concurrency limits) and persists ciphertext only. Zeroize secret keys/buffers after use.
- **Unified API errors**: All `/v1/adehone/*` and `/admin/api/*` errors return `{ "code", "message", "details?" }` with no internal details or secrets leaked.
- **Console rules**: Follow adehone achromatic token-only design (`docs/architecture.md` §4.6), `lucide-react` icons, Korean IME support, no CDN/external fonts, `script-src 'self'`, plain-text rendering of untrusted data, and no optimistic completion copy before server confirmation.

## Skills Map (`.claude/skills/`)

| Area | Skills to Load |
|---|---|
| Rust implementation & idioms | `be-rust-ecc`, `be-rust-custom` |
| Rust unit/integration/property tests | `test-rust-ecc` |
| Auth, sessions, RBAC, crypto, archive parsing | `be-security-custom` |
| Admin console React/TS/Tailwind/CSP UI | `ui-admin-custom` |
| Visual design direction, typography, UI copy | `ui-design-anthropic`, `ui-design-google` |
| OpenAPI boundary & client/server sync | `be-api-ecc` |
| Test registry, coverage & stage sign-off | `test-registry-ecc` |
| Architectural trade-offs & D1–D19 decisions | `doc-adr-ecc` |
| Scoping new capabilities / Phase 2 specs | `doc-capability-ecc` |

> Skill folders are named `{area}-{topic}-{source}`; see `.claude/skills/README.md`.
> For the admin console, `ui-admin-custom` and `docs/architecture.md` §4.6 (achromatic, tokens only, no external fonts) win over the bold-aesthetic guidance of `ui-design-anthropic` and `ui-design-google` (palette, fonts, imagery, motion); their writing guidance still applies.
> Do not edit the contents of the `*-ecc` skills (the 6 upstream ECC skills in `.claude/skills/ECC-NOTICE.md`) the `*-anthropic` skills (`.claude/skills/ANTHROPIC-NOTICE.md`), or the `*-google` skills (`.claude/skills/GOOGLE-NOTICE.md`); only their names were changed; put project-specific rules in the `*-custom` skills or this file.
