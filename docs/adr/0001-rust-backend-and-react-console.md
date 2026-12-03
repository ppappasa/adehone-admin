# ADR-0001: Use Rust (axum + SQLite WAL) backend and embedded React + Vite admin console

**Date**: 2026-12-01 (updated 2026-12-03 for finalized console UI design)
**Status**: accepted
**Deciders**: adehone-admin design (`docs/architecture.md` §4.1–§4.4, §4.6, D13, D14; `docs/design-console.md`)

## Context

`adehone-admin` is deployed on customer intranets as an on-premises server for a single organization. It requires low operational overhead (ideally a single binary without external runtimes), safe handling of cryptographic keys in memory, strict intranet CSP without external CDNs, and an internal-only desktop-browser admin web console that balances high-density governance workflows with instant status scannability.

## Decision

We build the backend in Rust (`axum` + `tokio` + `sqlx`) with SQLite (WAL mode) as the Phase 1 database behind a repository abstraction for future PostgreSQL support. We build the admin console with React 19 + TypeScript + Vite + Tailwind CSS 4 and embed the static build directly inside the Rust binary.

For the console look-and-feel (`docs/design-console.md`, D14), we adopt **Proposal 1 (`ui-design-anthropic` precision governance ledger)** paired with **Orca's inline status-icon detail**:
- **Desktop-browser-only 3-pane horizontal shell**: Never collapses to a mobile vertical stack. Adapts across desktop widths (`>= 1440px` with `232px` rail, `1200–1439px` with `220px` rail, and `1024–1199px` auto-collapsing the left rail to a `62px` icon-only rail unless manually toggled open). Settings and department forms hide the inspector and cap body width at `720px`.
- **Palette & semantic tokens (`console/src/styles/tokens.css`)**: Cool-slate canvas (`#ECEFF3` / dark `#121418`), left navigation rail (`#F3F5F8` / dark `#171A20`) housing a dark monolith server-status card (`#1A1F28`), rounded main sheet (`#FFFFFF` / dark `#1C2027`), and a single Signal Orange accent (`#E85D04` / dark `#F07B32`) restricted to the brand mark, selected-row `3px` left bar, pending count badge, and the single primary confirming action per flow. Both light and dark modes are supported using CSS custom properties only (zero hardcoded hex/rgb values in TSX).
- **Orca inline status-icon language**: `lucide-react` `14px` stroke icons (`Clock`, `CheckCircle2`, `Lock`, `Ban`, `OctagonAlert`, `Terminal`, `KeyRound`) appear inline immediately before entity identifiers and status labels.
- **Unified ledger + resizable inspector pattern**: Every primary governance screen (`승인 대기`, `사용자`, `스킬`, `공유 링크`, `감사 로그`) uses a unified 4-column telemetry ribbon (replacing shadowed KPI cards) above a full-bleed sticky-header ledger table paired with a right-hand detail inspector (`ResizableSplit`, width persisted in `localStorage`, supporting mouse drag, keyboard arrows, and double-click reset).
  - The split resize separator uses a subtle neutral slate highlight (`2px` `--border-strong`) with identical thickness and color on hover, active drag, and focus (never accent orange).
  - All ledger tables share uniform header (`38px`) and row (`44px`) heights, bottom borders (`--border-soft`) on every row including the final/empty row, and full-row click selection (nested action buttons stop propagation). Embedded share tables inside the skill inspector use the `card` variant, while the top-level `공유 링크` tab uses the full-bleed `ledger` variant.
- **Typography, copy, and console safety invariants**: Local Pretendard font stack with zero external CDN/font URLs (`script-src 'self'` verified via `check:csp`); `ui-monospace` reserved for IDs, digests, audit actions, and `--monolith-bg` plaintext skill script previews; active Korean verbs without decorative em-dashes, ALL-CAPS eyebrows, or trailing arrows; Korean IME protection (`ime.ts`); plain-text rendering of all untrusted data; no optimistic completion copy prior to server confirmation; mandatory reasons for destructive actions; and 5-minute password re-authentication for deletion and role changes. Canonical HTML reference: `docs/design/reference/adehone-admin-anthropic-desktop.html`.

## Alternatives Considered

### Alternative 1: Java (Spring Boot) backend
- **Pros**: Mature Spring Security (auth/session/CSRF/RBAC), SAML/LDAP ecosystem, strong Oracle/Tibero support, native UTF-16 string ordering.
- **Cons**: Requires JVM runtime or bundled JRE, higher memory footprint, GC makes deterministic secret key zeroization difficult.
- **Why not**: Rust satisfies all Phase 1 requirements as the first-choice candidate. Revisit Java before Stage 1 only if D13 triggers (customer JVM standard, Oracle/Tibero, SAML, or lack of Rust maintainers).

### Alternative 2: Next.js frontend
- **Pros**: Full-stack framework conventions and built-in routing/SSR.
- **Cons**: Requires a separate Node.js server for full features; `output: 'export'` breaks dynamic routes like `/users/{id}`, lacks header/redirect controls, and complicates strict CSP without experimental SRI.
- **Why not**: The admin console is an authenticated internal SPA with no SEO or SSR need; static React + Vite served by Rust avoids all static-export limitations.

### Alternative 3: Proposal 2 (Google Material / open gallery masthead) console look-and-feel
- **Pros**: Familiar single-line top masthead and spacious card/gallery feel with strict 3-size body scale.
- **Cons**: Feels less like a high-density internal security/governance console than a left-rail workbench, and gives less persistent visibility to server status (`kid`, DB engine) alongside deep ledger tables.
- **Why not**: Design comparison (`docs/design-console.md`) selected Proposal 1 (`ui-design-anthropic` governance ledger + Orca inline status icons) for stronger administrative density and immediate visual status parity across all screens.

### Alternative 4: Responsive mobile collapse (< 1024px stacked layout)
- **Pros**: Supports phone/tablet viewports.
- **Cons**: Compresses wide operational tables (IDs, digests, timestamps, action controls) into awkward stacked cards and invites layout drift on desktop split windows.
- **Why not**: Console usage is desktop-browser-only; collapsing only the left rail to a `62px` icon rail below `1200px` preserves the horizontal 3-pane ledger-and-inspector workflow.

## Consequences

### Positive
- Single-binary deployment with minimal memory footprint and no JVM/Node.js runtime dependency.
- Explicit key zeroization (`zeroize`) and compile-time safety across domain/crypto/archive crates.
- Rust directly enforces response headers, CSP (`script-src 'self'`), and SPA routing.
- Consistent, high-density desktop console UX across all governance tabs (`44px` uniform rows, `38px` headers, full-row selection, resizable inspector, Orca inline status icons, light/dark modes).

### Negative
- Authentication, session rotation, CSRF, and RBAC must be implemented and tested manually rather than inherited from Spring Security.
- SQLite single-writer semantics require careful write discipline (e.g., throttling `devices.last_seen_at` updates on 1-minute heartbeats).
- UTF-16 file path sorting for Orca skill bundles must be implemented explicitly in Rust.
- Maintaining bespoke accessible UI primitives and dual light/dark CSS token coverage requires disciplined verification (`check:csp`, zero hardcoded hex colors, consistent `ledger` vs `card` variants).

### Risks
- Security regressions in hand-built auth/RBAC/CSRF — mitigated via `.claude/skills/be-security-custom/SKILL.md`, comprehensive negative tests in `TESTS.md`, and `cargo audit`.
- Phase 1 to PostgreSQL migration friction — mitigated by keeping SQL portable inside `crates/storage`.
- Console CSP or XSS/IME regressions during UI iteration — mitigated by `console/scripts/check-csp.mjs`, Vitest DOM plain-text/IME/split-layout tests, and `.claude/skills/ui-admin-custom/SKILL.md`.
