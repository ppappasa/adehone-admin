# 인수인계: 그룹 구성·그룹 리더 결재·스킬 그룹 배포 개발 (#96)

> 작성: 2026-12-16, 브랜치 `ppappasa/feat-2` (`27d1427` 기반). 이 문서는 **새 세션에서 별도 설명 없이 바로 구현을 시작하기 위한 인수인계 자료**다. 설계 기준은 [group-management-design.md](group-management-design.md)이며, 둘이 다르면 설계 문서와 `CLAUDE.md`·ADR이 우선한다.

## 1. 한 줄 요약

[이슈 #96](https://github.com/ppappasa/synapse-lab-console/issues/96)에 따라 **그룹 구성, 단일 그룹 리더 지정 및 리더의 가입·스킬 결재 권한, 일반 사용자·리더의 콘솔 로그인과 그룹 생성·삭제 요청, 스킬 다중 그룹 독립 결재·배포**를 서버와 관리 콘솔에 구현한다. (아직 구현 전 단계이며, 설계 협의가 완료된 상태다.)

## 2. 먼저 읽을 것 (순서대로)

1. `CLAUDE.md` — 비타협 불변 규칙, 계약 우선(`utoipa`) 워크플로우, 스킬 안내
2. `docs/group-management-design.md` — **이번 작업의 기준 설계서.** 권한 매트릭스(2절), DB 스키마(3절), 워크플로우(4절), API 계약(5절), 시안 A 콘솔 UI(6절)
3. `docs/design-console.md` — 1안 데스크탑 3단 레이아웃, CSS 토큰, `InspectorPane`, `ActionConfirmModal`, `FilterMenu` 규격
4. `docs/user-approval.md`, `docs/content-sharing.md`, `docs/skill-registry-design.md` — 기존 사용자·스킬 승인 및 암호화/접근 통제 규칙
5. 관련 ADR: `docs/adr/0007`, `0009`, `0015`, `0017`, `0018`, `0025`, `0027`, `0044`
6. `TESTS.md` — 테스트 진입점 및 `TEST-*` 등록 형식

## 3. 확정된 설계 결정 요약

1. **콘솔 디자인 시안**: **시안 A (표준 원장 + 인라인 인스펙터)** 확정. 기존 `사용자`·`스킬` 화면과 동일한 3단 레이아웃·토큰 사용.
2. **사이드바 결재함 2메뉴 상한 원칙 (기준 2)**:
   - 추후 아티팩트·룰·설계문서 추가 시에도 사이드바 결재함이 늘어나지 않도록 결재함을 **2개 축**으로 고정한다:
     - **`계정·그룹 결재`** *(기존 `사용자 결재` 확장: 가입 신청 · 재신청 · 계정 폐기 · 그룹 생성 · 그룹 삭제 통합)*
     - **`스킬 결재`** *(공유 자료 축; 추후 아티팩트·룰·문서 추가 시 `배포 결재`로 확장)*
   - `운영` 메뉴 순서: `사용자` → **`그룹`** (`UsersRound` 아이콘) → `처리 이력`
3. **그룹 및 리더 규칙**:
   - 다중 소속(`users` ↔ `groups` M:N) 및 1명의 다중 그룹 리더 겸임 허용.
   - **그룹별 리더는 최대 1명 고정**.
   - 관리자가 사용자 등록 전 그룹을 먼저 생성할 수 있으므로 **초기 생성 시 리더 미지정(`leader_id = NULL`) 허용**. 이후 `ACTIVE` 사용자 중 관리자가 최초 리더 지정.
   - 일단 리더가 지정되면 **후임 리더를 지정하거나 그룹을 삭제하지 않고는 리더를 철회(`REVOKED`)·삭제(`DELETED`)·구성원 제외할 수 없다(`409 group_leader_protected`)**.
4. **콘솔 로그인 및 그룹 생성·삭제 요청**:
   - [ADR-0044](adr/0044-open-account-pages-and-recovery.md) 방향에 맞춰 **모든 `ACTIVE` 사용자가 `/console` 로그인 가능** (`admin_auth_login`과 `authenticate_admin`의 역할/대리자 필수 제한 해제, 메뉴만 권한별 노출).
   - 직접 생성/삭제/최초 리더 지정은 관리자(`SYSTEM_ADMIN`, `USER_ADMIN`)만 가능.
   - 일반 사용자는 콘솔 `운영 > 그룹`에서 **`그룹 생성 요청`** (요청 시 본인 리더 지정 희망 여부 선택 가능; 미지정 요청 시 리더 없이 생성 후 관리자 추후 지정).
   - 그룹 리더는 자기 그룹에 대해 **`그룹 삭제 요청`** 가능.
   - 두 요청 모두 `SYSTEM_ADMIN`/`USER_ADMIN`이 `결재함 > 계정·그룹 결재`에서 승인·반려.
5. **회원가입 그룹 선택 & 리더의 사용자 결재**:
   - `/signup`, `/signup/resubmit`에서 서버 그룹 목록을 받아 **단일 그룹 선택 또는 `미지정`** (재신청 시 변경 가능).
   - 선택한 그룹에 리더가 있으면 해당 그룹 리더가 `계정·그룹 결재`에서 승인·반려·일괄 승인. 미지정이거나 리더 없는 그룹은 글로벌 관리자가 결재. 승인 시 해당 그룹에 자동 편입.
   - **기승인(`ACTIVE`) 사용자에 대한 계정 철회·재승인, 스킬 사용 차단·허용, 비밀번호 초기화, 세션 종료, 계정 삭제는 그룹 리더에게 허용하지 않는다.** (리더는 `그룹` 화면에서 이미 `ACTIVE`인 사용자의 그룹 편입/제외만 가능.)
6. **스킬 그룹 배포 & 다중 그룹 독립 결재**:
   - 스킬 등록 시 `미지정(전체 org)` 또는 **본인이 속한 그룹 중 1개 이상** 지정.
   - 다중 그룹 지정 시 각 대상 그룹의 리더별로 독립 결재(`skill_version_group_reviews`). 예: A·B 지정 시 A 리더 승인만으로 **A 그룹은 즉시 배포**, B 리더가 보류·반려하면 B 그룹에는 미배포.
   - 승인 시 및 배포 후 범위 변경은 글로벌 관리자(`SYSTEM_ADMIN`, `SKILL_ADMIN`) 외에 **대상 그룹 리더(본인 리더 그룹 포함/제외 제어만)** 도 가능.

## 4. 구현 단계 및 순서 (계약 우선 원칙)

`CLAUDE.md` 절차에 따라 **DB 마이그레이션 → 도메인/OpenAPI 계약 → 백엔드 핸들러·계약 테스트 → 콘솔·가입 UI → 통합 검증** 순으로 진행한다.

| 단계 | 작업 내용 | 주요 대상 파일 |
|---|---|---|
| **G1** | DB 마이그레이션 (`0028_groups.sql`) 및 업그레이드 테스트 작성 | `server/crates/storage/migrations/0028_groups.sql`, `server/crates/storage/tests/upgrade_groups.rs` |
| **G2** | 도메인 규칙(`synapse-lab-domain`), `utoipa` DTO 갱신, `contract/openapi.json` & `console/src/generated/api.ts` 재생성 | `server/crates/domain/src/lib.rs`, `server/crates/api/src/dto.rs`, `openapi.rs`, `contract/openapi.json` |
| **G3** | 백엔드 구현: `AdminAuth` 확장(모든 `ACTIVE` 로그인 + `leader_group_ids`/`member_group_ids`), `groups` 핸들러, `approvals` 통합 큐·스코핑, `admin_skills`·`skills` 그룹별 결재/가시성/범위 변경, `user_auth` 가입 그룹 처리, `delegation` 리더 보호, 계약 테스트 | `server/crates/api/src/auth_extractors.rs`, `delegation.rs`, `handlers/{groups,admin,approvals,admin_skills,skills,user_auth,admin_user_deletions}.rs`, `tests/contract/tests/` |
| **G4** | 콘솔 & 가입 페이지 UI: `GroupsPanel`(시안 A), `App.tsx` 사이드바(`계정·그룹 결재`, `그룹`, 리더용 `스킬`) 및 통합 결재함, `SkillReviewPanel`·`SkillsPanel` 그룹별 결재/범위 편집, `SignupPage` 그룹 선택, `lib/i18n.ts` 한/영 문구, Vitest + CSP 검사 | `console/src/{App.tsx,components/GroupsPanel.tsx,components/SkillReviewPanel.tsx,components/SkillsPanel.tsx,signup/SignupPage.tsx,lib/i18n.ts}`, `console/src/*.test.tsx` |
| **G5** | 전체 검증, `TESTS.md` (`TEST-GRP-*`) 및 필요 시 `docs/adr/0045-*.md` 작성 | `TESTS.md`, `docs/adr/`, `tools/linked-client-sim/` |

> **참고**: 기존 테스트 중 `"사용자 결재"` 라벨을 단언하는 테스트(`console/src/App.test.tsx`, `ApprovalInbox.test.tsx`, `UserDeletion.test.tsx`)는 `계정·그룹 결재`로 갱신이 필요하다.

## 5. 반드시 지켜야 할 경계·보안 체크리스트 (설계 검증 완료 항목)

구현 시 아래 6가지 함정이 빠지지 않도록 주의한다([group-management-design.md](group-management-design.md) 2·3·4절 참조):

1. **다중 그룹 부분 승인 후 버전 교착 방지**: `v1`이 어느 1개 그룹이라도 승인되어 `ACTIVE`가 되면 새 버전 `v2` 예약을 허용(`409 skill_review_pending` 미차단)하고, `v2` 확정 시 이전 버전의 `PENDING` 그룹 리뷰는 자동 `WITHDRAWN` 처리한다.
2. **버전 × 그룹 단위 가시성 격리**: `skills.visibility = 'groups'`일 때 사용자 API(`/v1/synapse-lab/skills*`)는 `ACTIVE` 버전이라도 호출자 소속 그룹에 대해 `skill_version_group_reviews.status = 'APPROVED'`인 버전만 반환·전달해야 한다(A 승인·B 반려 시 B 사용자에게 `v2` 노출 금지).
3. **그룹 리더용 `스킬` 화면 스코핑**: 배포된 스킬의 범위 변경을 위해 리더에게 `콘텐츠 통제 > 스킬` 메뉴를 열되, 리더 그룹이 포함된 스킬만 조회되고 본인 그룹의 포함/제외만 조작할 수 있어야 한다(차단·소유자 변경·삭제 `403`).
4. **그룹 리더의 PII·이력 격리**: 글로벌 역할·대리자 없는 그룹 리더의 `계정·그룹 결재`, `GET /users/{id}`, `POST /users/{id}/contact`, `GET /approvals/history*`, `스킬 평문 열람`은 `leader_group_ids` 대상만으로 제한하고 타 그룹·미지정 대상 접근은 `403` 처리한다.
5. **`open` 기여 정책([ADR-0017](adr/0017-contribution-policy-and-publisher-based-visibility.md)) 범위 고정**: 비소유자 기여자가 새 버전을 올릴 때는 기존 스킬의 배포 범위를 변경할 수 없다.
6. **`USER_ADMIN`의 리더 계정 수정 차단**: `require_may_modify_tx`에서 그룹 리더 계정에 대한 `USER_ADMIN`의 비밀번호 초기화·정보변경·세션종료를 차단(`403 privilege_escalation_forbidden`)한다(리더가 가진 스킬 결재 권한으로의 권한 상승 방지). 또한 그룹 삭제 시 남은 허용 그룹이 0개가 된 스킬은 절대 `org`로 풀지 않고 빈 스코프(미배포) 상태로 보호한다.

## 6. 개발 명령 (저장소 루트에서)

| 목적 | 명령 |
|---|---|
| 서버 전체 테스트 | `cargo test --workspace` |
| 계약 테스트 | `cargo test -p synapse-lab-contract-tests` |
| 포맷·린트 | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings` |
| OpenAPI 스펙 재생성 | `cargo run -p synapse-lab-api --bin export-openapi -- contract/openapi.json` |
| OpenAPI 스펙 검증 | `cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` |
| 콘솔 타입 재생성 | `npm --prefix console run generate:api-types` |
| 콘솔 타입·단위 테스트 | `npm --prefix console run typecheck && npm --prefix console test` |
| 콘솔 빌드·CSP 검사 | `npm --prefix console run build && npm --prefix console run check:csp` |
| 내장 콘솔 포함 E2E | `npm --prefix console run build && SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo test -p synapse-lab-api --test e2e` |

## 7. 현재 작업 상태 & 새 창 첫 메시지

- 현재 브랜치 `ppappasa/feat-2`에 설계 문서 `docs/group-management-design.md`와 본 인수인계 문서 `docs/handoff-group-management.md`가 작성되어 있다(아직 커밋 전).
- 내일 새 창에서 아래 메시지로 바로 이어서 진행할 수 있다:

```text
docs/handoff-group-management.md와 docs/group-management-design.md를 읽고,
4장의 G1(DB 마이그레이션 0028_groups.sql 및 업그레이드 테스트)과 G2(도메인 규칙 및 OpenAPI 계약 갱신)부터 순서대로 구현해줘.
```
