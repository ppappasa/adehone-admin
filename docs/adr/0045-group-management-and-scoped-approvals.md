# ADR-0045: Group Management, Single Group Leader, and Per-Group Independent Skill Approval

- Status: accepted
- Date: 2026-12-17
- Issue: `#96`
- Design: `docs/group-management-design.md`

## Context

Previously, `synapse-lab-console` had no organizational grouping: every signup went to global administrators (`SYSTEM_ADMIN`/`USER_ADMIN`/user deputies), every approved skill was shared organization-wide (`org`), and `/console` rejected sign-in from non-admin active users. Organizations need team-level grouping with delegated team leadership for both member signups and skill deployment, while preserving strict privacy boundaries, optimistic locking, and a compact console sidebar as more content types (artifacts, rules, design docs) arrive later.

## Decisions

1. **M:N Groups with One Leader per Group**:
   - Users may belong to multiple groups (`group_members`) and lead multiple groups.
   - Each active group has at most one leader (`groups.leader_id`, nullable on initial creation before users exist). Assigning a leader automatically enrolls them in `group_members`.
   - Active group leaders cannot be removed from members (`409 leader_cannot_be_removed`), revoked, or deleted (`409 group_leader_protected`) until a successor leader is assigned or the group is deleted.
   - Because group leaders hold skill-approval authority, `USER_ADMIN` is blocked from modifying active group leader accounts (`403 privilege_escalation_forbidden`).

2. **Open Console Login & Two-Menu Approval Inbox Ceiling**:
   - All `ACTIVE` users may sign into `/console` (aligned with ADR-0044); menu visibility and API access are strictly scoped by roles, deputy appointments, and `leaderGroups`.
   - Sidebar `결재함` is capped at two menus: **`계정·그룹 결재`** (signups, resubmissions, account deletions, group creation/deletion requests) and **`스킬 결재`** (future: unified `배포 결재` for artifacts, rules, and docs).
   - Direct group creation/deletion and initial leader assignment require `SYSTEM_ADMIN` or `USER_ADMIN`. Regular users submit `CREATE` requests (optionally requesting initial leadership); group leaders submit `DELETE` requests.

3. **Signup Single-Group Selection & Scoped Leader Authority**:
   - `/signup` and `/signup/resubmit` offer active groups (`id`, `name` only via `GET /v1/synapse-lab/signup-settings`) with an explicit unassigned (`미지정`) option.
   - Signups targeting a led group are routed to that group's leader (as well as global admins and user deputies); approval auto-enrolls the user into the group. Unassigned or leaderless-group signups are decided by global admins/user deputies.
   - Group leaders may decide pending signups for their led groups, manage group membership/leadership, and review/scope skills for their led groups, but CANNOT revoke, reinstate, block skill access, reset passwords, terminate sessions, or delete `ACTIVE` users. Leaders cannot view PII or history of other groups.

4. **Per-Group Independent Skill Approval & Version-Level Visibility Isolation**:
   - Skill uploads target either `org` (global approval) or 1+ groups the publisher belongs to (`skill_version_group_reviews`).
   - Approving group A immediately deploys that version to group A even while group B remains pending or rejected.
   - User-facing skill APIs filter at `(version_id, user_groups)` granularity so group B never sees a version approved only for group A.
   - Publishing a new version after partial approval auto-withdraws older pending group reviews (`WITHDRAWN`) to prevent deadlock.
   - Non-owner contributors on `open` skills cannot widen or alter deployment scope.
   - Bulk skill approval preserves each item's requested scope (`groupId` required for group-scoped items).
   - Deleting a group moves pending signups to unassigned and removes the group from `skill_group_scopes` without ever widening a `groups`-scoped skill to `org`.

## Consequences

- Migration `0028_groups.sql` adds `groups`, `group_members`, `group_requests`, `skill_group_scopes`, and `skill_version_group_reviews`, plus group reference columns on `users`, `signup_applications`, `skill_uploads`, `skill_versions`, and `skill_review_history`.
- Existing console roles, deputy sweeps (`TEST-DEL-002`), and organization-wide (`org`) skill flows remain backwards compatible.
