# CLAUDE.md — synapse-lab-console

## Project Overview

`synapse-lab-console` is the on-premises admin server and embedded web console for the future **Synapse Lab server-linked edition** ("연계 버전"). It provides user signup/approval, session management, encrypted skill & artifact sharing, audit logging, and admin governance.

- **Backend**: Rust (`axum`, `tokio`, `serde`, `utoipa`, `sqlx` + SQLite WAL)
- **Console**: React 19 + TypeScript + Vite + Tailwind CSS 4, embedded as static assets in the single Rust binary. Design is finalized as Proposal 1 (`docs/design-console.md`).
- **Skill Package Format**: Orca bundle format (`schemaVersion 1`), verified in memory by Rust

## Authoritative Documentation

Read these before designing or implementing features:

- `docs/skill-registry-design.md` — Skill registry (`Synapse Lab 스킬`): server, console and **client** scope, API, flows, tests. Client development baseline.
- `docs/architecture.md` — Architecture, Orca bundle spec (§4.5), console rules (§4.6), data model, stages 0–6, D1–D22
- `docs/design-console.md` — Console design spec (layout, tokens, status icons, security checklist)
- `docs/user-approval.md` — User lifecycle, auth/signup API, `/admin/api/*`, RBAC, acceptance criteria (§12)
- `docs/content-sharing.md` — Artifact API, encryption at rest, plaintext delivery, skill share approval and skill access rules (its skill API section summarizes `skill-registry-design.md`)
- `docs/client-integration-auth.md` — Linked-client login and session rules and the signup API (signup itself is a server web form, ADR-0035), known server gaps (§10)
- `docs/adr/README.md` — Architectural Decision Records
- `TESTS.md` — Test asset map and required `TEST-*` points

> For skills, `skill-registry-design.md` is the baseline; the other documents were aligned with it on 2026-12-10. If they ever differ, fix the other document rather than following it.

> **IMPORTANT**: `docs/skill-sharing-api.md` analyzes the local edition only and is **not** an integration target. Do not implement its `/v1/skill-packages/*` or `/v1/desktop/auth/*` endpoints; only the bundle format (`docs/architecture.md` §4.5) is reused.

## Contract & Development Workflow

1. **Contract first (`utoipa` + `be-api-ecc`)**: Update DTOs / `utoipa` definitions, regenerate `contract/openapi.json` and review the diff, regenerate `console/` TypeScript types, then implement handlers and UI.
2. **Standalone server verification**: The linked desktop client does not exist yet, so every stage must be verifiable with `tests/contract/` and the test client alone.
3. **Traceability**: Map requirements, security invariants, and bug fixes to `TEST-*` entries in `TESTS.md`. Record major architectural trade-offs in `docs/adr/`.

## Non-Negotiable Invariants

- **Stored-data labels**: The `adehone:v1:` associated-data prefix and the applied files in `server/crates/storage/migrations/` keep the product's old name. Never rename or edit them: stored data would stop opening or the server would not start (ADR-0046).
- **Auth**: Unapproved users never receive tokens; every `/v1/synapse-lab/*` request checks DB status; app Bearer tokens never work on `/admin/api/*`.
- **Admin roles**: No self-approval/revocation/deletion/role change of one's own **user account** (approving one's own skill version or deletion request is allowed, ADR-0007, ADR-0018); `SystemAdmin` holds every other admin role's permissions; the last `SystemAdmin` is protected.
- **Skill approval**: An unapproved skill version is visible only to its publisher and its content is never delivered to users (ADR-0007, ADR-0017). The one exception is `409 skill_review_pending`, which only says that a pending version exists.
- **Secret scan**: A version matching a filter rule set to block is rejected by the system at finalization and never enters the approval queue; a rule set to warn leaves it pending with warnings for its publisher and the approver. The matched value is never stored or logged. Only `SystemAdmin` changes rules, with a reason and recent reauth (ADR-0021, design §5.13).
- **Skill deletion**: Owners request deletion and an administrator decides; there is no direct owner deletion (ADR-0018).
- **Skill access permission**: A user whose skill access is switched off gets `403 skill_access_denied` on every `/v1/synapse-lab/skills*` request, independent of account status; the flag survives revoke/reinstate/password reset and changes only with a reason and an audit record in one transaction (ADR-0011).
- **Deputy approvers**: A deputy (ADR-0009) decides only pending requests of its kind, never deletion requests; it is not an admin role, every other `/admin/api/*` endpoint refuses it, and accounts holding one are protected from `UserAdmin` like admin accounts.
- **Retention**: Only `SystemAdmin` deletes decision history by hand (reason + recent reauth); automatic deletion never removes approved users or approved/blocked versions; `audit_logs` is never deleted (ADR-0008, `docs/user-approval.md` §9).
- **Atomic audit**: Every admin action and plaintext view is recorded in `audit_logs` within the same DB transaction.
- **No plaintext on disk**: The server validates skill archives in memory (bounded at 40 MiB compressed/uncompressed, concurrency-limited) and persists ciphertext only. Plaintext is decrypted in memory solely to deliver it to an approved user over TLS or for an audited admin view, each audited (ADR-0011). Zeroize secret keys/buffers after use.
- **Unified API errors**: All `/v1/synapse-lab/*` and `/admin/api/*` errors return `{ "code", "message", "details?" }` with no internal details or secrets leaked, and never echo the request (unreadable bodies included, `ApiJson`). Every API response carries `Cache-Control: no-store`.
- **Contact details**: Email and phone are stored only sealed (`contact_sealed`, per-value key wrapped by the master key, row-bound AAD), never logged or audited as values, sent to administrators masked, and revealed in full only through the audited `.../contact` endpoints (`user.contact_view` in the same transaction); the account holder reads their own via `/me` (ADR-0026).
- **Console layout**: Desktop browser only. 3-pane horizontal layout; the console rail folds to a `40px` strip (by the `<<`/`>>` button, always below `1200px`) and floats over the page on hover or focus (ADR-0031), the settings rail ignores the fold, and the layout never collapses to a mobile stack.
- **Console safety**: CSS tokens only, Korean IME support, no CDN/external fonts or styles, `script-src 'self'`, plain-text rendering of untrusted data, no optimistic completion copy before server confirmation, reason-gated destructive actions.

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

> Skill folders are named `{area}-{topic}-{source}` (`.claude/skills/README.md`). `ui-admin-custom` and `docs/architecture.md` §4.6 win over any `ui-design-anthropic` guidance.
> Do not edit the `*-ecc`, `*-anthropic` or `*-google` skills (see the `*-NOTICE.md` files in `.claude/skills/`); put project rules in the `*-custom` skills or this file.
