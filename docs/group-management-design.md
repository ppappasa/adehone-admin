# 그룹 구성 및 그룹 기반 결재·스킬 배포 설계

- **대상 이슈**: [ppappasa/synapse-lab-console#96](https://github.com/ppappasa/synapse-lab-console/issues/96)
- **관련 문서**: [architecture.md](architecture.md) (D20), [user-approval.md](user-approval.md), [content-sharing.md](content-sharing.md), [design-console.md](design-console.md), [ADR-0007](adr/0007-skill-share-approval-and-scope.md), [ADR-0009](adr/0009-deputy-approvers.md), [ADR-0044](adr/0044-open-account-pages-and-recovery.md)
- **콘솔 디자인 시안**: **시안 A (표준 원장 + 인라인 인스펙터)** 확정

---

## 1. 목표와 핵심 정책

관리자가 조직 내 그룹을 생성·관리하고, 일반 사용자와 그룹 리더, 관리자가 각자의 권한 범위 안에서 그룹 구성, 계정 결재, 스킬 결재 및 그룹 단위 스킬 배포를 수행한다.

1. **다중 소속과 단일 리더**:
   - 한 사용자는 **여러 그룹에 소속**될 수 있고, **여러 그룹의 리더를 겸임**할 수 있다.
   - 각 그룹의 리더는 **최대 1명 고정**이다.
   - 관리자는 등록된 사용자가 아직 없는 초기 상태에서도 **리더 미지정(`leaderId = null`) 상태로 그룹을 먼저 생성**할 수 있으며, 이후 사용자가 등록·승인되면 관리자가 최초 리더를 지정한다.
   - 일단 리더가 지정된 이후에는 **유일한 리더를 후임 지정 없이 철회(`REVOKED`)·삭제(`DELETED`)하거나 구성원에서 제외할 수 없다.**
2. **일반 사용자·리더의 관리 콘솔 로그인 허용**:
   - [ADR-0044](adr/0044-open-account-pages-and-recovery.md) 방향에 따라 **모든 `ACTIVE` 사용자**가 `/console`에 로그인할 수 있다.
   - 보유한 역할·대리 지정·그룹 리더 여부에 따라 노출되는 사이드바 메뉴와 허용되는 API가 달라진다.
3. **그룹 생성·삭제 요청 흐름**:
   - 그룹의 **직접 생성 및 직접 삭제, 최초 리더 지정**은 글로벌 관리자(`SYSTEM_ADMIN`, `USER_ADMIN`)만 수행한다.
   - **일반 사용자**(및 그룹 리더)는 콘솔 `운영 > 그룹` 화면에서 **`그룹 생성 요청`** 을 보낼 수 있다(요청 시 본인을 초대 리더로 지정 희망할지 선택 가능).
   - **그룹 리더**는 자신이 리더인 그룹에 대해 **`그룹 삭제 요청`** 을 보낼 수 있다.
   - 생성·삭제 요청은 글로벌 관리자가 `결재함 > 계정·그룹 결재`에서 승인·반려한다.
4. **회원가입 시 그룹 선택 및 계정·그룹 결재 라우팅**:
   - 회원가입(`/signup`) 및 재신청(`/signup/resubmit`) 화면에서 서버의 그룹 목록을 받아 **단일 그룹 선택 또는 `미지정`** 을 고른다.
   - 선택한 그룹에 **리더가 지정되어 있으면 해당 그룹 리더**가 `결재함 > 계정·그룹 결재`에서 승인·반려·일괄 승인을 처리한다(글로벌 관리자 및 사용자 승인 대리자도 결재 가능).
   - `미지정`이거나 **리더가 아직 없는 그룹**을 선택한 신청자는 글로벌 관리자(및 사용자 승인 대리자)가 결재한다.
   - 승인 시 선택한 유효 그룹이 있으면 같은 트랜잭션에서 해당 그룹 구성원으로 자동 편입된다.
   - 기승인(`ACTIVE`) 구성원의 계정 철회·재승인, 스킬 사용 차단·허용, 비밀번호 초기화, 세션 종료, 계정 삭제는 그룹 리더에게 부여하지 않고 기존 관리자 역할만 유지한다.
5. **사이드바 결재함 2메뉴 상한 원칙**:
   - 앞으로 아티팩트·룰 파일·설계문서 등 공유 자료가 추가되어도 사이드바 결재함 메뉴가 비대해지지 않도록, 결재함은 **"주체·조직 축(`계정·그룹 결재`)"** 과 **"공유·배포 자료 축(`스킬 결재`, 추후 `배포 결재`로 확장)"** **2개 메뉴로 상한을 고정**한다.
6. **스킬 그룹 단위 배포와 그룹 리더별 독립 결재**:
   - 사용자가 스킬을 등록할 때 배포 대상을 **전체(`org`, 미지정)** 또는 **본인이 속한 그룹 중 1개 이상**으로 선택한다.
   - 단, `contribution_policy = 'open'`([ADR-0017](adr/0017-contribution-policy-and-publisher-based-visibility.md)) 스킬에 **소유자가 아닌 기여자**가 새 버전을 올릴 때는 소유자 동의 없는 범위 확장을 막기 위해 **기존 스킬의 배포 범위를 그대로 유지**한다(타 그룹 지정 불가).
   - 특정 그룹들을 지정한 스킬 버전은 **대상 그룹의 리더별로 독립 결재**한다.
     - 예: A·B 그룹 지정 시 A 그룹 리더가 승인하면 B 그룹 리더의 보류·반려와 무관하게 **A 그룹에는 즉시 배포**되고, B 그룹에는 B 리더가 승인하기 전까지 배포되지 않는다.
     - 대상 그룹 중 리더가 없는 그룹은 글로벌 관리자(`SYSTEM_ADMIN`, `SKILL_ADMIN`, 스킬 대리자)가 결재한다.
   - 전체(`org`) 대상 스킬은 글로벌 관리자(및 스킬 승인 대리자)가 결재한다.
   - 승인 시점 또는 배포 후, 글로벌 관리자(`SYSTEM_ADMIN`, `SKILL_ADMIN`)는 모든 스킬의 배포 범위를 변경할 수 있고, **대상 그룹 리더**는 자신이 리더인 그룹의 배포 포함/제외를 제어할 수 있다.

---

## 2. 역할 및 권한 매트릭스

기존 `AdminRole`(`SYSTEM_ADMIN`, `USER_ADMIN`, `SKILL_ADMIN`, `AUDITOR`) 및 `DelegateKind`(`user`, `skill`)에 더해, DB 상태로부터 동적으로 산출되는 **`leaderGroupIds` (본인이 리더인 활성 그룹 ID 집합)** 와 **`memberGroupIds` (본인이 속한 활성 그룹 ID 집합)** 를 `AdminAuth` 컨텍스트에 포함한다.

| 기능 | `SYSTEM_ADMIN` | `USER_ADMIN` | `SKILL_ADMIN` | `AUDITOR` | 그룹 리더 | 일반 `ACTIVE` 사용자 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| `/console` 로그인 및 `설정 > 계정·표시·로그인 세션` | O | O | O | O | O | O |
| 그룹 직접 생성 / 직접 삭제 / 최초 리더 지정 | O | O | | | | |
| 그룹 정보 편집 (이름·설명) | O | O | | | O *(리더 그룹)* | |
| 그룹 리더 변경 (기존 리더 → 후임 교체) | O | O | | | O *(리더 그룹)* | |
| 그룹 구성원 추가·삭제 (`ACTIVE` 사용자) | O | O | | | O *(리더 그룹)* | |
| 그룹 목록 조회 범위 | 전체 | 전체 | 전체 *(배포 설정용)* | 전체 | 전체 요약 / 본인 그룹 상세 | 본인 소속 그룹 + 본인 요청 |
| 그룹 생성 요청 / 본인 대기 요청 취소 | O | O | O | O | O | O |
| 그룹 삭제 요청 / 본인 대기 요청 취소 | - | - | - | - | O *(리더 그룹)* | |
| 그룹 생성·삭제 요청 결재 (승인·반려) | O | O | | | | |
| `계정·그룹 결재`: 가입·재신청 결재 | O | O | | | O *(리더 그룹 신청자)* | |
| `계정·그룹 결재`: 계정 폐기 신청 결재 | O | | | | | |
| 기승인 사용자 운영 (`철회·재승인·차단·초기화·세션종료`) | O | O | | | **불가** | |
| `스킬 결재`: 전체(`org`) 또는 리더 없는 그룹 스킬 | O | | O | | | |
| `스킬 결재`: 특정 그룹 지정 스킬 버전 결재·평문 열람 | O | | O | | O *(리더 그룹 대상건)* | |
| `스킬`(콘텐츠 통제): 목록·상세 및 배포 범위 변경 | O | | O | | O *(리더 그룹 스킬 조회·본인 그룹 제외/포함만)* | |
| `처리 이력` 조회 범위 | 전체 | 사용자·그룹 | 스킬 | 전체 | 본인 리더 그룹(가입·스킬만) | |

### 핵심 보안 불변 조건
1. **자기 계정 결재 금지 유지**: 그룹 리더도 본인의 계정 상태 변경이나 자기 계정에 대한 작업을 할 수 없다. (스킬 버전은 [ADR-0007](adr/0007-skill-share-approval-and-scope.md)에 따라 게시자 본인 승인 허용 정책 유지.)
2. **권한 상승 방지 및 리더 계정 보호**:
   - 그룹 리더 지정은 대상 사용자가 `ACTIVE`여야 한다.
   - **리더 계정의 `USER_ADMIN` 수정 차단**: 그룹 리더는 `USER_ADMIN`이 갖지 않는 **스킬 결재 권한**을 보유하므로, [delegation.rs](../server/crates/api/src/delegation.rs)의 대리자 보호 원칙과 동일하게 `require_may_modify_tx`에서 그룹 리더를 겸하는 계정에 대한 `USER_ADMIN`의 비밀번호 초기화·정보변경·세션종료를 차단(`403 privilege_escalation_forbidden`)하고 `SYSTEM_ADMIN`만 수행 가능하게 한다.
   - **유일한 리더 보호**: `leader_id`로 1개 이상의 활성 그룹을 맡고 있는 계정은 후임 리더를 먼저 지정하거나 해당 그룹을 삭제하지 않으면 **승인 철회(`REVOKED`) 및 영구 삭제(`DELETED`)가 `409 group_leader_protected`로 차단**된다(계정 폐기 일괄 승인에서도 건별 `group_leader_protected`로 보호).
3. **그룹 리더의 PII·이력 격리**:
   - 글로벌 역할·대리자 없이 그룹 리더 권한만 가진 계정은 `계정·그룹 결재`·`사용자 상세`·`연락처 열람`·`처리 이력`·`스킬 상세/평문 열람` 모두 **`leader_group_ids`에 속한 대상만으로 서버에서 엄격히 필터링**되며, 타 그룹 또는 미지정 대상 ID에 직접 접근 시 `403`을 반환한다.
4. **대리 승인자([ADR-0009](adr/0009-deputy-approvers.md))와의 분리**:
   - 대리 승인자는 글로벌 `user`·`skill` 승인만 대리하며, 그룹 생성·삭제 요청 결재 및 그룹 관리 권한은 갖지 않는다.

---

## 3. 데이터 모델 (`0028_groups.sql`)

### 3.1 신규 테이블

```sql
-- 1. 그룹
CREATE TABLE IF NOT EXISTS groups (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    leader_id TEXT REFERENCES users(id),        -- 초기 생성·리더 미지정 요청 승인 시 NULL 허용
    version INTEGER NOT NULL DEFAULT 1,
    created_by TEXT REFERENCES users(id),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_groups_active_name
    ON groups(LOWER(name)) WHERE deleted_at IS NULL;

-- 2. 그룹 구성원 (M:N; 리더로 지정된 사용자는 자동으로 행을 가짐)
CREATE TABLE IF NOT EXISTS group_members (
    group_id TEXT NOT NULL REFERENCES groups(id),
    user_id TEXT NOT NULL REFERENCES users(id),
    added_by TEXT REFERENCES users(id),
    added_at TEXT NOT NULL,
    PRIMARY KEY (group_id, user_id)
);

CREATE INDEX IF NOT EXISTS idx_group_members_user ON group_members(user_id);

-- 3. 그룹 생성·삭제 요청
CREATE TABLE IF NOT EXISTS group_requests (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('CREATE', 'DELETE')),
    group_id TEXT REFERENCES groups(id),        -- CREATE 완료 시 생성된 그룹 ID, DELETE 시 대상 그룹 ID
    requested_name TEXT,                        -- CREATE 요청 시 그룹명
    requested_description TEXT,                 -- CREATE 요청 시 설명
    request_leader INTEGER NOT NULL DEFAULT 0,  -- CREATE 요청 시 요청자 본인의 리더 지정 희망 여부
    reason TEXT NOT NULL,
    requester_id TEXT NOT NULL REFERENCES users(id),
    status TEXT NOT NULL CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    closed_at TEXT,
    version INTEGER NOT NULL DEFAULT 1
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_group_requests_pending_delete
    ON group_requests(group_id) WHERE kind = 'DELETE' AND status = 'PENDING';

-- 4. 스킬 그룹 배포 범위 (skills.visibility = 'groups'일 때 활성 배포 그룹)
CREATE TABLE IF NOT EXISTS skill_group_scopes (
    skill_id TEXT NOT NULL REFERENCES skills(id),
    group_id TEXT NOT NULL REFERENCES groups(id),
    granted_by TEXT REFERENCES users(id),
    granted_at TEXT NOT NULL,
    PRIMARY KEY (skill_id, group_id)
);

-- 5. 스킬 버전의 그룹별 독립 결재 상태
CREATE TABLE IF NOT EXISTS skill_version_group_reviews (
    version_id TEXT NOT NULL REFERENCES skill_versions(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES groups(id),
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'WITHDRAWN')),
    decided_by TEXT REFERENCES users(id),
    decision_reason TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (version_id, group_id)
);
```

### 3.2 기존 테이블 확장
- `users`: `requested_group_id TEXT REFERENCES groups(id)` 추가 (가입·재신청 시 선택한 그룹; `NULL`이면 미지정).
- `signup_applications`: `requested_group_id TEXT`, `requested_group_name TEXT` 추가 (신청 당시 스냅샷 보존, [ADR-0016](adr/0016-signup-submissions-in-decision-history.md)).
- `skill_uploads`: `target_scope TEXT NOT NULL DEFAULT 'org'`, `target_group_ids_json TEXT` 추가 (업로드 예약 시 지정한 배포 범위 보관).
- `skill_versions`: `target_scope TEXT NOT NULL DEFAULT 'org'` 추가 (`'org'` = 전체 배포 / `'groups'` = `skill_version_group_reviews` 기반 그룹별 결재).
- `skill_review_history`: `group_id TEXT`, `group_name TEXT` 추가 (그룹별 승인·반려 이력 및 리더 스코프 필터링).
- `skills.visibility`: `'org'`(전체 배포) 또는 `'groups'`(`skill_group_scopes`에 등록된 그룹만 접근 가능).

### 3.3 연쇄 보호 규칙
1. **그룹 삭제 시 (`DELETE /admin/api/groups/{id}` 또는 `DELETE` 요청 승인)**:
   - 해당 그룹을 선택해 대기 중이던 가입 신청(`users.requested_group_id = :id AND status = 'PENDING'`)은 `requested_group_id = NULL`(**미지정**)로 전환한다.
   - `group_members`에서 해당 그룹의 구성원 행을 삭제한다.
   - `skill_version_group_reviews`에서 해당 그룹의 `PENDING` 결재 행을 정리하고, 남은 대상 그룹이 없으면 버전을 정리/종결한다.
   - `skill_group_scopes`에서 해당 그룹을 제거한다. 이때 `skills.visibility = 'groups'`인 스킬의 남은 허용 그룹이 **0개**가 되어도 **`visibility`를 절대 `'org'`로 되돌리지 않는다**(0개 그룹 = 소유자·관리자만 확인 가능, 재설정 전까지 사용자에게 미배포).
   - 대기 중이던 `group_requests` (`kind = 'DELETE'`)는 `APPROVED`로 닫는다.
2. **그룹 리더 자동 멤버십**:
   - `groups.leader_id`가 `U`로 설정되면 같은 트랜잭션에서 `INSERT OR IGNORE INTO group_members (group_id, user_id, ...)`로 `U`를 구성원에 자동 추가한다.
   - `user_id == group.leader_id`인 구성원은 `DELETE /admin/api/groups/{id}/members/{userId}`로 제거할 수 없으며(`409 leader_cannot_be_removed`), 먼저 다른 구성원(또는 `ACTIVE` 사용자)으로 리더를 교체해야 한다.

### 3.4 상태 (활성화·비활성화·폐기)

[ADR-0047](adr/0047-active-inactive-discarded-states.md). 마이그레이션 `0029`가 `groups.disabled_at`을 더한다.

- **비활성화**: `SYSTEM_ADMIN`/`USER_ADMIN`이 사유와 함께 끄고 켠다(`POST /admin/api/groups/{id}/disable`·`/enable`, 감사 `group.disable`·`group.enable`). 구성원과 리더 지정은 유지하되 효력이 없다. 그룹 배포 스킬은 이 그룹을 통해 보이지 않고, 리더는 리더 권한이 없으며(대기 중인 결재는 리더 미지정처럼 관리자가 처리), 가입 화면에서 고를 수 없다.
- **폐기**: 기존의 그룹 삭제다(`groups.deleted_at`). 목록에서 상태 `폐기`로 고르면 전체 조회 권한자가 기록을 읽을 수 있다.
- `GET /admin/api/groups?status=active|disabled|deleted|all`(생략하면 폐기 제외).

---

## 4. 핵심 워크플로우 상세

### 4.1 회원가입 및 계정 결재 라우팅
1. `/signup` 및 `/signup/resubmit` 페이지 로드 시 `GET /v1/synapse-lab/signup-settings`가 `groups: [{ id, name }]` (삭제되지 않은 그룹, 이름순)를 반환한다.
2. 사용자가 `소속 희망 그룹` 드롭다운에서 **그룹 1개 또는 `미지정`** 을 선택하고 제출한다.
3. 서버는 `groupId`가 주어지면 `deleted_at IS NULL`인 유효 그룹인지 확인(`400 invalid_group`)한 뒤 `users.requested_group_id`와 `signup_applications`에 저장한다.
4. `계정·그룹 결재` 목록 조회(`GET /admin/api/approvals/user-queue`, `GET /admin/api/users?status=PENDING`):
   - **글로벌 관리자(`SYSTEM_ADMIN`, `USER_ADMIN`, 사용자 대리자)**: 모든 `PENDING` 가입·재신청을 조회·결재한다(`SYSTEM_ADMIN`·`USER_ADMIN`은 그룹 생성·삭제 요청도 함께 조회·결재).
   - **그룹 리더(글로벌 역할 없음)**: `users.requested_group_id IN (admin.leader_group_ids)` 인 `PENDING` 가입·재신청만 조회·결재한다.
5. **승인 시**: `users.status = 'ACTIVE'` 전환과 같은 트랜잭션에서, `requested_group_id`가 유효(미삭제)한 그룹이면 `group_members`에 자동 편입시킨다.

### 4.2 그룹 생성·삭제 요청 & 결재
- **그룹 생성 요청 (`POST /admin/api/groups/requests`)**:
  - 모든 `ACTIVE` 콘솔 로그인 사용자가 호출 가능.
  - 입력: `{ name, description?, requestLeader: boolean, reason }`.
  - 동일 이름의 활성 그룹 또는 대기 중인 생성 요청과 중복되면 `409 group_name_taken` / `409 group_request_exists`.
- **그룹 삭제 요청 (`POST /admin/api/groups/{id}/deletion-requests`)**:
  - 해당 그룹의 리더(`leader_id == admin.user_id`)만 호출 가능. 그룹당 `PENDING` 삭제 요청은 최대 1건.
- **요청 취소 (`DELETE /admin/api/groups/requests/{requestId}`)**:
  - 요청자 본인(또는 삭제 요청의 경우 현재 그룹 리더)만 `PENDING` 상태에서 취소(`WITHDRAWN`) 가능.
- **관리자 결재 (`계정·그룹 결재` 화면)**:
  - `SYSTEM_ADMIN` / `USER_ADMIN`이 `계정·그룹 결재`의 `구분` 필터(`전체` · `가입 신청` · `재신청` · `계정 폐기` · `그룹 생성` · `그룹 삭제`)에서 조회하고 단건 승인·반려(사유 필수) 처리.
  - `그룹 생성 요청` 승인 시:
    - 관리자가 승인 모달/인스펙터에서 **리더 지정 여부**를 최종 선택 가능(요청자가 `requestLeader = true`이고 요청자가 여전히 `ACTIVE`인 경우 기본값으로 요청자 선택 제안, 비활성이거나 미지정 선택 시 `leader_id = NULL`로 생성).
    - 생성된 그룹 ID를 `group_requests.group_id`에 기록하고, 요청자에게 알림(`group.create_approved` / `group.create_rejected`)을 보낸다.
  - `그룹 삭제 요청` 승인 시:
    - 사유/재확인 후 3.3절의 연쇄 보호 규칙을 따라 그룹을 삭제(`deleted_at`) 처리하고, 요청자(리더)에게 알림(`group.delete_approved` / `group.delete_rejected`)을 보낸다.
    - 관리자가 직접 `DELETE /admin/api/groups/{id}`로 그룹을 삭제할 때는 대기 중이던 삭제 요청도 `APPROVED`로 닫는다.

### 4.3 스킬 등록 및 다중 그룹 독립 결재
1. **업로드 예약 (`POST /v1/synapse-lab/skills/uploads`)**:
   - 새 스킬(`skillId` 없음) 등록 시 `targetScope: "org" | "groups"` (기본 `"org"`), `targetGroupIds?: string[]` 지정.
   - `targetScope == "groups"`이면 `targetGroupIds`는 비어 있지 않아야 하며, 모든 ID가 **호출자가 현재 속한(`group_members`) 활성 그룹**이어야 한다(`403 not_group_member` / `400 invalid_group`).
   - 기존 스킬(`skillId` 있음)의 새 버전 등록 시:
     - **소유자**가 올릴 때: `targetScope`·`targetGroupIds` 생략 시 현재 스킬 범위 승계, 지정 시 새 버전 결재 대상으로 사용.
     - **비소유자 기여자**(`open` 정책)가 올릴 때: 소유자 동의 없는 범위 확장을 막기 위해 **기존 스킬의 현재 범위만 승계**한다(다른 범위 지정 시 거부 또는 무시).
   - **부분 승인 후 새 버전 업데이트(교착 방지)**:
     - 아직 어떤 그룹에서도 승인되지 않은 `PENDING` 버전이 있으면 `409 skill_review_pending`으로 새 버전 예약을 차단한다.
     - 단, 어느 1개 그룹이라도 이미 승인되어 `skill_versions.status == 'ACTIVE'`가 된 상태라면, 다른 그룹의 리뷰가 아직 `PENDING`으로 남아 있더라도 새 버전을 예약·확정할 수 있다. 새 버전이 확정되면 이전 버전의 미결(`PENDING`) 그룹 리뷰는 자동으로 `WITHDRAWN` 처리한다. (또는 게시자가 특정 그룹의 `PENDING` 리뷰만 개별 취소할 수도 있다.)
2. **확정(`finalize`) 시**:
   - 비밀 정보 검사 `BLOCK` rule 매칭 시 기존과 동일하게 시스템 자동 반려(`REJECTED`)되어 결재함에 오르지 않는다([ADR-0021](adr/0021-secret-scan-and-automatic-rejection.md)).
   - 통과 시 `skill_versions.status = 'PENDING'`, `target_scope` 저장.
   - `target_scope == 'groups'`이면 `target_group_ids` 각각에 대해 `skill_version_group_reviews` (`status = 'PENDING'`) 행을 생성한다.
3. **결재함(`스킬 결재`) 및 승인·반려**:
   - **대기열 조회 (`GET /admin/api/approvals/skill-queue`)**:
     - `SYSTEM_ADMIN` / `SKILL_ADMIN`: 모든 `org` 대기 버전, 모든 그룹별 `PENDING` 리뷰, 스킬 폐기 요청 조회.
     - **스킬 승인 대리자**: `org` 대기 버전 및 (리더 없는 그룹 포함) 글로벌 대기 공유 요청 조회(폐기 요청 제외).
     - **그룹 리더**: 자신이 리더인 그룹 `G`에 대해 `(version_id, G).status == 'PENDING'`인 공유 요청만 조회(폐기 요청 제외).
   - **그룹별 승인 (`POST /admin/api/skills/{id}/versions/{versionId}/approve`)**:
     - 요청 본문: `{ version, scope?, groupId?, targetGroupIds? }`.
     - **그룹 지정 버전 (`target_scope == 'groups'`)을 그룹 리더가 승인**:
       - 해당 리더가 맡은 `groupId`의 리뷰 행을 `APPROVED`로 변경.
       - 해당 버전이 처음 `APPROVED`를 받으면 `skill_versions.status = 'ACTIVE'`, `version_number` 부여.
       - `skills.visibility = 'groups'` 유지 및 `skill_group_scopes`에 `groupId` 추가(이미 있으면 유지).
       - 게시자(및 `open` 기여 시 소유자)에게 그룹 승인 알림(`skill.version_approved`) 발송.
     - **그룹 지정 버전을 글로벌 관리자(`SYSTEM_ADMIN`, `SKILL_ADMIN`)가 승인**:
       - 특정 `groupId` 단위로 승인하거나, 요청 시 범위(`scope: "org"` 또는 `targetGroupIds`)를 재지정하여 승인 처리 가능.
     - **일괄 승인 (`POST /admin/api/skills/bulk-approve`)**:
       - 각 항목이 `org`이면 `org`로, 특정 그룹 리뷰 건이면 **해당 그룹 범위만** 유지해 승인(실수로 `org`로 풀리는 것 원천 차단).
   - **그룹별 반려 (`POST /admin/api/skills/{id}/versions/{versionId}/reject`)**:
     - 해당 그룹 리뷰 행만 `REJECTED` + `decision_reason` 기록.
     - 다른 그룹 리뷰 중 `APPROVED`가 있으면 버전은 계속 `ACTIVE`로 유지(다른 `PENDING` 그룹도 독립 대기).
     - 해당 버전의 모든 대상 그룹 리뷰가 `REJECTED`가 되면 `skill_versions.status = 'REJECTED'`로 종결.
4. **배포 후 범위 변경 (`PATCH /admin/api/skills/{id}/scope`)**:
   - 글로벌 관리자(`SYSTEM_ADMIN`, `SKILL_ADMIN`): `visibility`를 `'org'` ↔ `'groups'`로 전환하거나 `groupIds[]` 전체를 교체(새로 추가된 그룹에는 최신 `ACTIVE` 버전에 대한 승인 상태를 함께 부여).
   - 대상 그룹 리더: 본인이 리더인 `groupId`를 `skill_group_scopes`에서 제거(배포 중단)하거나, 본인이 리더인 그룹 중 해당 스킬이 이미 승인된 버전을 보유한 범위 내에서 재추가 가능(타 그룹 추가·`org` 전환은 `403`).
5. **사용자 API(`/v1/synapse-lab/skills*`) 버전별·그룹별 접근 통제**:
   - `skills.visibility == 'groups'`일 때, **버전 단위 접근 규칙**을 적용해 그룹 B가 반려·보류한 신버전이 그룹 A의 승인 때문에 그룹 B에 노출되는 것을 차단한다:
     - 그룹 `G`의 구성원이 버전 `V`에 접근하려면 `G IN skill_group_scopes(S)` **AND** (`V.target_scope == 'org'` OR `(V, G) IN skill_version_group_reviews WHERE status = 'APPROVED'`)를 만족해야 한다(`BLOCKED` 버전은 해당 그룹에서 차단 안내용으로만 상태 노출, 다운로드는 `403 version_blocked`).
     - 따라서 `v1`은 A·B 승인, `v2`는 A만 승인(B 대기/반려)인 경우 A 사용자는 `v2`를, B 사용자는 `v1`만 조회·다운로드한다(`mine=true`는 본인 소유·게시 스킬 예외).
     - `POST /skills/status`: 사용자가 접근 권한을 상실(그룹 제외·범위 축소·그룹 삭제)한 스킬은 더 이상 접근 불가로 응답해 클라이언트가 로컬 캐시를 정리하도록 안내.

---

## 5. API 계약 요약 (OpenAPI `utoipa` 반영 대상)

### 5.1 연계 클라이언트 API (`/v1/synapse-lab/*`)
- `GET /v1/synapse-lab/signup-settings`: `groups: Vec<SignupGroupDto>` (`{ id, name }`) 필드 추가
- `POST /v1/synapse-lab/signups`, `POST /v1/synapse-lab/signups/resubmit`: `group_id: Option<String>` 추가
- `POST /v1/synapse-lab/skills/uploads`: `target_scope: Option<ApiSkillScope>`, `target_group_ids: Option<Vec<String>>` 추가
- `GET /v1/synapse-lab/skills`, `GET /v1/synapse-lab/skills/{id}`: `visibility`, `allowedGroups: Vec<SkillGroupDto>` 노출

### 5.2 관리 콘솔 API (`/admin/api/*`)
- **인증·계정**:
  - `POST /admin/api/auth/login`, `GET /admin/api/auth/me`: 모든 `ACTIVE` 사용자 허용; `AdminMeResponse`에 `leaderGroups: Vec<AdminAccountGroupDto>`, `memberGroupCount` 등 추가.
  - `GET /admin/api/auth/account`: `AdminAccountResponse.groups`에 실제 소속 그룹(`{ id, name, isLeader }`) 반환.
- **그룹 관리**:
  - `GET /admin/api/groups`: 그룹 목록 (관리자: 전체, 리더: 전체 또는 소속·리더 구분, 일반 사용자: 본인 소속 그룹)
  - `POST /admin/api/groups`: 그룹 직접 생성 (`SYSTEM_ADMIN` / `USER_ADMIN`, `leaderId` 선택)
  - `GET /admin/api/groups/{id}`: 그룹 상세 (기본 정보, 리더, 구성원 목록, 배포 중인 스킬 요약, 대기 중인 삭제 요청)
  - `PATCH /admin/api/groups/{id}`: 그룹 이름·설명 수정 (`SYSTEM_ADMIN` / `USER_ADMIN` / 해당 그룹 리더)
  - `DELETE /admin/api/groups/{id}`: 그룹 직접 삭제 (사유 + 비밀번호 재확인, `SYSTEM_ADMIN` / `USER_ADMIN`)
  - `PUT /admin/api/groups/{id}/leader`: 리더 지정·변경 (`{ userId, version }` — 최초 지정은 관리자만, 이후 변경은 관리자 + 현재 리더)
  - `GET /admin/api/groups/{id}/member-candidates?q=`: 그룹에 추가 가능한 `ACTIVE` 사용자 검색 (`id`, `loginId`, `name`만 반환)
  - `POST /admin/api/groups/{id}/members`: 구성원 추가 (`{ userId }`, 관리자 + 해당 그룹 리더)
  - `DELETE /admin/api/groups/{id}/members/{userId}`: 구성원 제외 (관리자 + 해당 그룹 리더, 현재 리더 본인 제외 불가)
- **그룹 생성·삭제 요청 및 결재**:
  - `GET /admin/api/groups/requests`: 내 요청 목록(일반 사용자·리더) / 전체 대기 목록(관리자)
  - `POST /admin/api/groups/requests`: 그룹 생성 요청 (모든 콘솔 로그인 사용자)
  - `POST /admin/api/groups/{id}/deletion-requests`: 그룹 삭제 요청 (해당 그룹 리더)
  - `DELETE /admin/api/groups/requests/{requestId}`: 대기 요청 취소 (요청자 본인)
  - `POST /admin/api/groups/requests/{requestId}/approve`: 요청 승인 (`SYSTEM_ADMIN` / `USER_ADMIN`; 생성 요청 시 `leaderUserId?` 지정 가능, 삭제 요청 시 재확인 필요)
  - `POST /admin/api/groups/requests/{requestId}/reject`: 요청 반려 (`{ version, reason }`, `SYSTEM_ADMIN` / `USER_ADMIN`)
- **결재함 통합 (`계정·그룹 결재`) 및 스킬 범위**:
  - `GET /admin/api/approvals/summary`: `pendingUsers`, `pendingUserDeletions`, `pendingGroupRequests`, `pendingSkills`, `pendingSkillDeletions` (권한별 필터링된 정확한 건수)
  - `GET /admin/api/approvals/user-queue`: 기존 가입·계정 폐기에 더해 `SYSTEM_ADMIN`/`USER_ADMIN`에게는 `GROUP_CREATE`, `GROUP_DELETE` 항목 병합 반환 (리더에게는 본인 리더 그룹의 `SIGNUP`만 반환)
  - `PATCH /admin/api/skills/{id}/scope`: 배포 범위 변경 (`SYSTEM_ADMIN` / `SKILL_ADMIN` / 제한적으로 대상 그룹 리더)

---

## 6. 콘솔 UI 설계 (시안 A: 표준 원장 + 인라인 인스펙터)

[design-console.md](design-console.md)의 1안 규격(3단 레이아웃, CSS 토큰, `InspectorPane`, `ActionConfirmModal`, `UserSearchInput`, `FilterMenu`, `ToolbarSearch`, `Pager`)을 그대로 따른다.

### 6.1 사이드바 변경 ([App.tsx](../console/src/App.tsx))
- **`결재함` (`inbox`)** *(2메뉴 상한 원칙)*:
  - **`계정·그룹 결재`** *(기존 `사용자 결재` 확장)* — 대기 건수 배지 = `사용자 결재 + 계정 폐기 + 그룹 결재` (권한별 합산)
  - **`스킬 결재`** *(추후 아티팩트·룰·설계문서 추가 시 `배포 결재`로 확장)* — 대기 건수 배지 = 권한 범위 내 대기 스킬 + 스킬 폐기
- **`콘텐츠 통제` (`content`)**:
  - `스킬` *(글로벌 `SYSTEM_ADMIN`/`SKILL_ADMIN` 외에 **그룹 리더**에게도 본인 리더 그룹 스킬에 한해 조회·범위 제어 노출)*
  - `감사 로그`
- **`운영` (`operations`)**:
  - `사용자`
  - **`그룹`** *(아이콘: `UsersRound`, `사용자` 메뉴 바로 아래 배치)*
  - `처리 이력`

### 6.2 `그룹` 화면 (`GroupsPanel`)
1. **헤더**:
   - 제목: `그룹`, 1줄 설명: *"그룹을 구성하고 그룹 리더와 소속 사용자를 관리합니다."*
   - 우측 버튼:
     - `SYSTEM_ADMIN` / `USER_ADMIN`: `+ 그룹 생성` (`btn-outline`)
     - 일반 사용자 / 그룹 리더: `+ 그룹 생성 요청` (`btn-outline`)
2. **툴바 (`ListToolbar`)**:
   - 필터 1 (`FilterMenu`): `보기: 전체` / `내가 리더인 그룹` / `내 요청` (권한에 따라 표시)
   - 필터 2 (`FilterMenu`): `리더: 전체` / `리더 지정됨` / `리더 미지정` (관리자용)
   - 검색 (`ToolbarSearch`): 그룹명·리더 아이디 검색
3. **원장 테이블 (`.ledger-pane`)**:
   - 컬럼: `그룹명` · `그룹 리더` (`이름 (아이디)` 또는 주황 알약 `리더 미지정`) · `구성원` (`N명`) · `배포 스킬` (`N개`) · `생성일`
   - `내 요청` 보기(또는 요청 행 선택) 시: `요청 구분`(`생성 요청` / `삭제 요청` 알약) · `대상 그룹명` · `상태`(`승인 대기` / `승인` / `반려` / `요청 취소`) · `요청일`
4. **우측 인스펙터 (`InspectorPane`)**:
   - **헤더**: 상태 배지(`리더 지정됨` 초록 / `리더 미지정` 주황), `<h2>` 그룹명, 설명
   - **본문 (스크롤)**:
     - **그룹 리더 섹션**: 현재 리더 카드(`이름 (아이디)` + `리더` 알약) 및 `리더 지정` / `리더 변경` 인라인 선택 (`UserSearchInput`)
     - **구성원 섹션 (`N명`)**: 상단에 `UserSearchInput`으로 즉시 `ACTIVE` 사용자 추가 + 구성원 리스트(리더는 `리더` 배지로 고정, 일반 구성원은 `리더 지정` / `삭제` 버튼)
     - **배포 중인 스킬 요약**: 이 그룹이 배포 대상에 포함된 스킬 목록(클릭 시 권한이 있으면 `스킬` 화면으로 이동)
   - **푸터**:
     - 관리자: `그룹 편집` + `그룹 삭제` (`btn-danger`, 사유 + 비밀번호 재확인)
     - 그룹 리더: `그룹 편집` + `그룹 삭제 요청` (`btn-danger`, 사유 필수)
     - 일반 사용자(소속 그룹): 푸터 없음 (읽기 전용)

### 6.3 `계정·그룹 결재` 및 `스킬 결재` 연동
- **`계정·그룹 결재`**:
  - 통합 원장 컬럼: `선택` | `구분` | `대상`(사용자 `이름(아이디)` 또는 `그룹명`) | `요청 정보`(가입: 희망 그룹·부서 / 그룹: 요청자 `이름(아이디)`) | `요청 시각`
  - `구분` 필터에 `전체` · `가입 신청` · `재신청` · `계정 폐기` · `그룹 생성` · `그룹 삭제` 제공(권한에 없는 구분은 숨김).
  - 가입 신청 인스펙터에 `희망 그룹` 항목 추가(`프론트엔드팀` 또는 `미지정`).
  - 그룹 생성 요청 인스펙터: 요청자, 희망 그룹명, 설명, 리더 희망 여부(`요청자 리더 지정 희망`), 사유 + 승인 시 리더 선택/미지정 컨트롤.
  - 그룹 삭제 요청 인스펙터: 대상 그룹명, 현재 리더, 구성원 수, 연결된 스킬 수(경고), 사유 + 재확인 모달.
- **`스킬 결재` & `스킬`**:
  - `스킬 결재` 목록/인스펙터에 **대상 그룹 알약** 표시 (`전체` 또는 그룹별 상태 배지 `프론트엔드팀 · 승인 대기`, `보안팀 · 승인`).
  - 그룹 리더는 자신이 리더인 그룹의 결재 버튼(`승인 확정` / `반려 사유 입력`)만 활성화되어 독립 처리.
  - `스킬` 상세 인스펙터에 **`배포 범위`** 섹션 및 편집 컨트롤 추가.
- **`/signup` 및 `/signup/resubmit`**:
  - `부서(선택)` 아래에 **`소속 그룹`** 드롭다운(`미지정` 기본 + 서버 그룹 목록) 추가.

---

## 7. 구현 단계 계획 (참고)

1. **Step 1 — 문서 & DB 마이그레이션**: `0028_groups.sql` 및 업그레이드 테스트(`server/crates/storage/tests/`)
2. **Step 2 — 도메인 & OpenAPI 계약**: `synapse-lab-domain` 규칙, `dto.rs` `utoipa` 스키마 갱신, `contract/openapi.json` 재생성 및 `console/src/generated/api.ts` 생성
3. **Step 3 — 백엔드 API & 계약 테스트**: `groups`, `approvals`, `admin_skills`, `skills`, `user_auth`, `auth_extractors` 구현 및 `tests/contract/` 통합 테스트
4. **Step 4 — 콘솔 & 가입 페이지 UI**: 시안 A 기반 `GroupsPanel`, `App.tsx` 사이드바·`계정 결재`, `SkillReviewPanel`, `SkillsPanel`, `SignupPage` 구현 및 Vitest/CSP 검증
5. **Step 5 — 시뮬레이터·E2E·문서/테스트 레지스트리**: `TESTS.md` `TEST-GRP-*` 등록 및 `cargo test --workspace`, `e2e`, `linked-client-sim` 전체 검증
