---
name: ui-admin-custom
description: Admin console UI engineering and design rules for adehone-admin (React 19, TypeScript, Vite, Tailwind CSS 4, Radix UI / shadcn, adehone achromatic design tokens, Korean IME handling, strict CSP, and cookie+CSRF API client). Use when creating, editing, or reviewing console screens, components, styles, forms, tables, or frontend tests.
metadata:
  origin: adehone-admin
---

# adehone-admin Console UI Guidelines

The admin console (`/console`) is an embedded static React SPA served directly by the Rust binary (`docs/architecture.md` §4.3, §4.6). It follows **adehone's design baseline** while adapting for internal web administration and strict air-gapped / intranet CSP rules.

## When to Activate

- Building or reviewing anything under `console/`
- Porting UI primitives or CSS tokens from the `adehone` reference repository
- Implementing forms, tables, approval dialogs, audit log views, or skill plaintext viewers
- Configuring Vite build output, fonts, or CSP headers for `/console`

## 1. Tech Stack & Packaging Rules

- **Stack**: React 19 + TypeScript (strict) + Vite + Tailwind CSS 4 + Radix UI (`shadcn` `new-york-v4`, `neutral`).
- **Icons**: `lucide-react` exclusively. Do not mix icon libraries.
- **Zero external network dependencies**:
  - Never load CDN scripts, external stylesheets, or Google Fonts.
  - Bundle **Pretendard** (fallback `Geist`, system sans) locally inside `console/` and include its license file.
- **Single-binary embedding**: Build to static assets (`console/dist/`) served by Rust with SPA fallback for `/console/*` routes.

## 2. Visual & UX Principles (`docs/architecture.md` §4.6)

- **Precedence**: when `ui-design-anthropic` or `ui-design-google` is also loaded, these project rules win over their guidance on palette, fonts (no external font loading), imagery, and motion. Their writing guidance (plain verbs, one name per action, actionable errors) still applies.
- **Quiet achromatic aesthetic**: Keep surfaces neutral. Reserve chromatic color strictly for semantic status (selected, warning, destructive/revoked/blocked).
- **Tokens only**: Use CSS custom properties ported from adehone `main.css`. Never hardcode arbitrary hex/rgb colors in components.
- **Light & dark mode**: Every screen and custom component must work cleanly in both modes.
- **Elevation discipline**: Stay within the 3 elevation levels defined in the styleguide.
- **Button hierarchy**:
  - Primary confirming action per flow: at most one `default` button.
  - Cancel / secondary dismissal: quiet `ghost`.
  - Irreversible / high-impact actions (revoke, delete, block version, revoke link, force logout): `destructive`.
- **No premature optimistic copy**: Never display "승인됨", "삭제됨", "철회됨", etc. before the server confirms the result. Show pending/loading state and render confirmed server state or explicit error.
- **Layout widths**:
  - Settings-style screens: `SettingsGroup` / `SettingsFormControls` pattern (max content width `720px`, row-based layout).
  - Data-heavy list screens (users, pending approvals, skills, share links, audit logs): wide layout with shadcn `table` and cursor `pagination`.
- **Exclude desktop-only rules**: Do not replicate Electron titlebars, shortcut badges, SSH latency indicators, or worktree sidebars.

## 3. Component Porting & Korean IME

- When porting primitives from `adehone` (`2f7e86d8e2`) into `console/src/components/ui/`:
  - Record source commit and preserve MIT notice.
  - Port `cn()` (`lib/class-names.ts`) alongside primitives.
  - Port Korean composition handling (`lib/text-input/ime/`) with `input` and `textarea` so Enter/Escape never prematurely submit or corrupt Hangul composition.
  - Strip Electron/app-store/i18n dependencies from overlays (`dialog`, `sheet`, `select`, `dropdown-menu`, `popover`, `tooltip`, `command`, `sonner`).
  - Omit unused desktop tokens (terminal, editor, chat, git status) when porting `main.css`.

## 4. Security & CSP Rules in the Console

- **Strict CSP**:
  - `script-src 'self'` — zero inline scripts in built HTML. Verify built `console/dist/index.html` in CI.
  - Check whether Radix dialogs / `sonner` inject runtime `<style>` tags and document/minimize `style-src` accordingly (verified against production build, not dev server).
- **Plaintext rendering (XSS defense)**:
  - Render all user-submitted fields (`name`, `purpose`, `extra`, `reason`, skill descriptions, script contents) strictly as **plain text**. Never use `dangerouslySetInnerHTML` for untrusted content.
  - Skill file/script inspection must use a safe plain-text/code viewer (no HTML execution).
- **Cookie + CSRF API client**:
  - Use generated TypeScript types from `contract/openapi.json` (never hand-duplicate API DTOs).
  - Send `credentials: "same-origin"` and attach `X-CSRF-Token` (obtained from `GET /admin/api/auth/me`) on all non-GET requests.
  - Send `version` on all mutating user/settings requests and handle `409` conflict cleanly by prompting refresh.
  - Prompt password re-authentication (`POST /admin/api/auth/reauth`) before `DELETE /users/{id}` and `PUT /users/{id}/roles`.
  - Enforce mandatory `reason` input before enabling submit on reject, revoke, delete, and version block dialogs.
  - Handle temporary password display (`password-reset`) as a **one-time reveal** with explicit copy button and no client-side persistence.

## 5. Verification Checklist

Before completing any console task:
- [ ] `npm run typecheck` and `npm run build` succeed with zero warnings/errors.
- [ ] Generated API types match `contract/openapi.json`.
- [ ] No hardcoded hex colors, no external URLs/CDNs, no `dangerouslySetInnerHTML`.
- [ ] Korean IME composition tested on search inputs and reason forms.
- [ ] `console/dist/index.html` has no inline `<script>` tags (`script-src 'self'` compatible).
- [ ] Light and dark modes and empty/loading/409/403 error states are handled.
