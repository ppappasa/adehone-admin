# CLAUDE.md — adehone-admin

## Project Overview

`adehone-admin` is the on-premises admin server and embedded web console for the future **adehone server-linked edition** ("연계 버전"). It provides user signup/approval, session & offline lease management, encrypted skill & artifact sharing, audit logging, and admin governance.

- **Backend**: Rust (`axum`, `tokio`, `serde`, `utoipa`, `sqlx` + SQLite WAL)
- **Console**: React 19 + TypeScript + Vite + Tailwind CSS 4 (Proposal 1 finalized: `ui-design-anthropic` precision governance ledger + Orca inline status icons, desktop-browser-only 3-pane responsive layout; see `docs/design-console.md` and `docs/architecture.md` §4.6), embedded as static assets in the single Rust binary
- **Skill Package Format**: Orca bundle format (`schemaVersion 1`), verified in memory by Rust

## Authoritative Documentation

Read these before designing or implementing features:

- `docs/architecture.md` — System architecture, tech choices, Orca bundle spec (§4.5), console design rules (§4.6), data model, stages 0–6, open decisions D1–D22
- `docs/design-console.md` — Finalized Proposal 1 admin console design specification (desktop-only responsive 3-pane layout, light/dark CSS tokens, inline status icon language, copy & security checklist)
- `docs/user-approval.md` — User lifecycle state machine, `/v1/adehone/*` auth/signup API, Ed25519 lease, `/admin/api/*` endpoints, RBAC, acceptance criteria (§12)
- `docs/content-sharing.md` — Skill & artifact sharing API, envelope encryption at rest (AES-256-GCM), plaintext delivery over TLS, skill access permission, threat model
- `docs/adr/README.md` — Architectural Decision Records
- `TESTS.md` — Test asset map, cross-boundary contract evidence, and required `TEST-*` points

> **IMPORTANT**: `docs/skill-sharing-api.md` is a **historical reference analysis of the local edition only**. It is **NOT** an integration target. Do not implement its `/v1/skill-packages/*` or `/v1/desktop/auth/*` endpoints; only the bundle archive format (`docs/architecture.md` §4.5) is reused.

## Contract & Development Workflow

1. **Contract before implementation (`utoipa` + `be-api-ecc`)**: Update API DTOs / `utoipa` definitions first, regenerate `contract/openapi.json`, review the diff, regenerate `console/` TypeScript types, then implement Rust handlers and console UI.
2. **Standalone server verification**: Because the linked desktop client does not exist yet, every stage (0–6) must be verifiable using `tests/contract/` and the test client alone.
3. **Traceability**: Map requirements, security invariants, and bug fixes to `TEST-*` entries in `TESTS.md`. Record major architectural trade-offs in `docs/adr/`.

## Non-Negotiable Invariants

- **Auth & RBAC**: Unapproved users never receive tokens; every `/v1/adehone/*` request checks DB status; app Bearer tokens never work on `/admin/api/*`; no self-approval/revocation/deletion/role change of one's own **user account** (skill version approval by its own publisher is allowed, ADR-0007); `SystemAdmin` holds every other admin role's permissions; last `SystemAdmin` is protected.
- **Skill approval**: A skill version that has not been approved is never visible to other users and its content is never delivered (`docs/content-sharing.md` §3).
- **Skill access permission**: A user whose skill access is switched off gets `403 skill_access_denied` on every `/v1/adehone/skills*` and `/v1/adehone/skill-shares*` request, independent of account status; the flag survives revoke/reinstate/password reset and changes only with a reason and an audit record in one transaction (ADR-0011).
- **Deputy approvers**: A deputy appointment (ADR-0009) admits only the endpoints that decide pending requests of its kind; it is not an admin role, and every other `/admin/api/*` endpoint refuses it. Accounts holding one are protected from `UserAdmin` like admin accounts.
- **Retention & decision history deletion**: Only `SystemAdmin` deletes decision history by hand (reason + recent reauth); automatic deletion never removes approved users or approved/blocked versions; `audit_logs` is never deleted (ADR-0008, `docs/user-approval.md` §9).
- **Atomic audit**: Every admin action and plaintext view is recorded in `audit_logs` within the same DB transaction.
- **No plaintext on disk**: Server validates skill archives in memory (bounded at 40 MiB compressed/uncompressed with concurrency limits) and persists ciphertext only. Plaintext is decrypted in memory only to deliver it to an approved user over TLS (each delivery audited) or for an audited admin view (ADR-0011). Zeroize secret keys/buffers after use.
- **Unified API errors**: All `/v1/adehone/*` and `/admin/api/*` errors return `{ "code", "message", "details?" }` with no internal details or secrets leaked.
- **Console rules**: Visual design is finalized as **Proposal 1** (`ui-design-anthropic` precision governance ledger + Orca inline status icons; see `docs/design-console.md` and `docs/architecture.md` §4.6). Desktop browser only (3-pane horizontal layout; auto-collapse left rail to `62px` at `1024–1199px`, never collapse to mobile stack). Always: CSS tokens only, Korean IME support, no CDN/external fonts or styles, `script-src 'self'`, plain-text rendering of untrusted data, no optimistic completion copy before server confirmation, and reason-gated destructive actions.

## Skills Map (`.claude/skills/`)

| Area | Skills to Load |
|---|---|
| Rust implementation & idioms | `be-rust-ecc`, `be-rust-custom` |
| Rust unit/integration/property tests | `test-rust-ecc` |
| Auth, sessions, RBAC, crypto, archive parsing | `be-security-custom` |
| Admin console React/TS/Tailwind/CSP UI | `ui-admin-custom` |
| Visual design direction, typography, UI copy | `ui-design-anthropic` (selected for Proposal 1; `docs/design-console.md`) |
| OpenAPI boundary & client/server sync | `be-api-ecc` |
| Test registry, coverage & stage sign-off | `test-registry-ecc` |
| Architectural trade-offs & D1–D22 decisions | `doc-adr-ecc` |
| Scoping new capabilities / Phase 2 specs | `doc-capability-ecc` |

> Skill folders are named `{area}-{topic}-{source}`; see `.claude/skills/README.md`.
> For the admin console, Proposal 1 (`ui-design-anthropic` + Orca inline status icons; `docs/design-console.md`) is the finalized direction. `ui-admin-custom` and the security/function rules in `docs/architecture.md` §4.6 (no external fonts or styles, plain-text rendering, no premature completion copy) still win over any skill guidance.
> Do not edit the contents of the `*-ecc` skills (the 6 upstream ECC skills in `.claude/skills/ECC-NOTICE.md`) the `*-anthropic` skills (`.claude/skills/ANTHROPIC-NOTICE.md`), or the `*-google` skills (`.claude/skills/GOOGLE-NOTICE.md`); only their names were changed; put project-specific rules in the `*-custom` skills or this file.
