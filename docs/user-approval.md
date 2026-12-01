# 사용자 가입·승인 아키텍처

전체 구조는 [architecture.md](architecture.md), 스킬·아티팩트 공유는 [content-sharing.md](content-sharing.md), 기존 클라이언트 계약은 [skill-sharing-api.md](skill-sharing-api.md)를 본다.

## 1. 전제와 원칙

**전제**
- 설치된 adehone은 관리자 서버 주소를 이미 알고 있다. 사용자는 주소를 입력하지 않는다.
- adehone 시작 시 나타나는 로그인·가입 화면은 **구현되어 있다고 가정**한다(현재 미구현). 이 문서는 그 화면이 지켜야 할 서버 계약을 정한다.

**원칙**
1. 관리자가 승인한 사용자만 adehone을 사용한다. 승인 상태의 기준은 항상 관리자 서버다.
2. 가입 신청은 계정 사용 권한이 아니다. 승인 전에는 어떤 토큰도 발급하지 않는다.
3. 철회·삭제는 서버 API에 즉시, 실행 중인 adehone에는 다음 상태 확인 때 반영한다.
4. 모든 관리자 행위는 감사 로그와 **같은 트랜잭션**으로 기록한다.

## 2. 구성

```
 사용자 PC                                     관리자 서버
┌────────────────────────────┐  HTTPS  ┌───────────────────────────────────────────┐
│ adehone                    │         │ 사용자 API  /v1/adehone/*                  │
│ ┌────────────────────────┐ │         │   가입 · 로그인 · 사용 상태 확인           │
│ │ 로그인 화면 [가정]     │─┼────────▶│ 공유 API    /v1/adehone/*, /v1/desktop/*   │
│ │  로그인 / 가입하기     │ │         │   모든 요청에서 사용자 상태 검사           │
│ └───────────┬────────────┘ │         │ 관리 API    /admin/api/*                   │
│ ┌───────────▼────────────┐ │         ├───────────────────────────────────────────┤
│ │ 사용 권한 게이트       │ │         │ account   가입·상태 전이·정보 변경·삭제    │
│ │ (메인 프로세스)        │ │         │ session   토큰 발급·갱신·폐기              │
│ │  세션 + 사용 허가증    │ │         │ lease     사용 허가증 서명                 │
│ └───────────┬────────────┘ │         │ audit · skill · artifact · policy          │
│        작업 화면·에이전트  │         ├───────────────────────────────────────────┤
└────────────────────────────┘         │ DB · 파일 저장소 · 서명 키                 │
 관리자 브라우저 ──── /console ───────▶│ 관리 콘솔                                  │
                                       └───────────────────────────────────────────┘
```

`account`만 사용자 상태를 바꿀 수 있다. 스킬·아티팩트 모듈은 사용자 상태를 직접 해석하지 않고 공통 인증 미들웨어의 결과만 사용한다.

## 3. 사용자 상태

```
             가입 신청
                │
                ▼    승인              철회
 (재신청) ┌▶ PENDING ─────▶ ACTIVE ◀───────────▶ REVOKED
          │     │                     재승인
          │     │ 반려
          └── REJECTED          PENDING·REJECTED·ACTIVE·REVOKED ──삭제──▶ DELETED
```

| 상태 | 로그인 | API | 의미 |
|---|---|---|---|
| `PENDING` | X | X | 승인 대기 |
| `ACTIVE` | O | O | 사용 승인 |
| `REJECTED` | X | X | 반려. 사유 확인 후 재신청 가능 |
| `REVOKED` | X | X | 승인 철회. 관리자만 재승인 |
| `DELETED` | X | X | 삭제. 복구 불가 |

- 비밀번호 연속 실패에 따른 **일시 잠금**(`locked_until`)과 **비밀번호 변경 필요**(`must_change_password`)는 상태와 분리한 속성이다.
- 위 그림에 없는 전이는 409로 거부한다. 관리자 두 명이 동시에 처리하는 경우를 막기 위해 모든 변경 요청은 `version`을 포함하고, 다르면 409를 반환한다.

## 4. 흐름

### 가입
```
adehone                         서버                              관리자
 │ GET  signup-form              │                                  │
 │◀── 부서 목록, 약관, 규칙 ─────│                                  │
 │ POST signups                  │ 검증, 비밀번호 해시              │
 │◀── 202 PENDING ───────────────│ 상태 PENDING + 감사 로그 ───────▶│ 콘솔 승인 대기 목록
 │ "승인 후 로그인할 수 있습니다"│◀──────────── 승인 / 반려 ────────│
```

### 로그인과 시작
```
시작 → 저장된 세션 있음? ─ 아니오 → 로그인 화면 → POST login ─ 성공 ──┐
           │ 예                                      └ 실패 → 안내     │
           ▼                                                          ▼
      POST session/status ─ ACTIVE ─▶ 허가증 갱신 ───────────▶ 작업 화면
           ├ 철회·삭제·세션 폐기 ─▶ 세션 삭제 → 로그인 화면
           └ 서버 연결 불가 ─▶ 허가증 유효? ─ 예 → 작업 화면(오프라인 표시)
                                            └ 아니오 → 연결 필요 화면
```

### 승인 철회
1. 한 트랜잭션에서 상태를 `REVOKED`로 바꾸고 모든 세션을 폐기하고 감사 로그를 남긴다.
2. 이후 모든 API 요청은 즉시 거부된다. 액세스 토큰은 불투명 토큰이며 **매 요청 DB에서 상태를 확인**한다(JWT만 검증하면 만료 전까지 철회가 반영되지 않는다).
3. 실행 중인 adehone은 1분 주기의 상태 확인에서 철회를 알고 화면을 잠근다.
4. 새 에이전트·터미널·자동화를 차단하고, 실행 중인 작업은 정상 종료를 요청한다. 로컬 소스와 파일은 삭제하지 않는다. 단, 공유 스킬·아티팩트의 콘텐츠 키와 복호화한 평문은 삭제한다.
5. 철회된 사용자의 공유 스킬은 유지하되, 콘솔에서 소유자 변경 또는 차단을 선택할 수 있다.

기존 팀 정책 갱신(첫 15초, 이후 15분 또는 60분)은 철회 감지에 쓰기에 느리므로 **별도 상태 확인**이 필요하다.

### 삭제
- 사용자가 소유한 스킬·아티팩트의 처리(이관 또는 폐기)를 먼저 선택해야 한다.
- 세션을 폐기하고 이름·부서·연락처·사용 목적·비밀번호 해시를 지운다. 내부 `user_id`는 감사 추적용으로 남기며 재사용하지 않는다.
- 같은 아이디로 다른 사람이 가입해 과거 이력과 섞이지 않도록 아이디 해시(HMAC)를 남겨 재사용을 막는다.

## 5. 가입 정보

| 항목 | 필수 | 규칙 |
|---|---|---|
| 아이디 | O | `^[a-z][a-z0-9._-]{3,31}$`. 소문자로 정규화, 유일, 변경 불가 |
| 비밀번호 | O | 10~128자, 아이디 포함 금지, 흔한 비밀번호 목록 차단 |
| 비밀번호 확인 | O | **화면에서만** 비교하고 서버로 보내지 않는다 |
| 부서 | O | 관리자가 등록한 목록에서 선택(오타·중복 방지) |
| 사용 목적 | O | 10~500자 |
| 이름 | O [추가 제안] | 아이디만으로는 관리자가 신청자를 확인하기 어렵다 |
| 사번·이메일·연락처 | 선택 [추가 제안] | 서버 설정으로 항목별 표시·필수 지정 |
| 개인정보 수집 동의 | O [추가 제안] | 동의한 약관 버전과 시각 저장. 문구와 보존 기간은 고객사 법무 확인 |

입력 항목은 `signup-form` 응답으로 제어하므로 고객사마다 항목이 달라도 adehone을 다시 배포하지 않는다. 화면은 응답에 정의된 항목 종류(text, select, textarea, checkbox)만 그린다.

## 6. 사용자 API

| 메서드 · 경로 | 인증 | 요청 | 성공 |
|---|---|---|---|
| GET `/v1/adehone/signup-form` | - | - | `{fields, departments, terms, passwordPolicy}` |
| POST `/v1/adehone/signups` | 멱등키 | `{loginId, password, name, departmentId, purpose, extra?, termsVersion}` | 202 `{status:"PENDING"}` |
| POST `/v1/adehone/signups/resubmit` | 아이디·비밀번호 | 위와 같음(반려 상태만 가능) | 202 |
| POST `/v1/adehone/auth/login` | - | `{loginId, password, localProfileId, device:{name, os, appVersion, publicKey}}` | 200 `{session, lease}` |
| POST `/v1/adehone/auth/password` | Bearer | `{currentPassword, newPassword}` | 200 `{session, lease}`, 다른 세션 폐기 |
| POST `/v1/adehone/session/status` | Bearer | `{appVersion}` | 200 `{status:"ACTIVE", user, lease, nextCheckSeconds}` |
| GET `/v1/adehone/me` | Bearer | - | 내 정보, 승인 일시 |
| POST `/v1/desktop/auth/refresh` | refresh 토큰 | 기존 계약 | 기존 Session |
| POST `/v1/desktop/auth/logout` | Bearer | 기존 계약 | `{}` |

오류 본문은 `{code, error, message}`이며 `code`와 `error`는 같은 값이다.

| HTTP | code | 화면 안내 |
|---|---|---|
| 401 | `invalid_credentials` | 아이디 또는 비밀번호가 올바르지 않습니다 |
| 403 | `account_pending` | 관리자 승인을 기다리고 있습니다 |
| 403 | `account_rejected` | 반려 사유 표시, 재신청 |
| 403 | `account_revoked` | 사용 승인이 철회되었습니다 |
| 403 | `password_change_required` | 일회용 변경 토큰을 함께 반환. `auth/password`만 호출 가능 |
| 401 | `session_revoked` | 세션이 종료되었습니다. 다시 로그인해 주세요 |
| 409 | `login_id_unavailable` | 사용할 수 없는 아이디입니다 |
| 429 | `too_many_attempts` | `Retry-After` 뒤 다시 시도 |

- `403 account_*`는 **비밀번호가 맞을 때만** 반환한다. 틀리면 존재 여부와 관계없이 `invalid_credentials`이며, 없는 아이디도 같은 해시 연산을 수행한다.
- 삭제된 계정도 `invalid_credentials`를 반환한다.
- `session/status`는 폐기된 토큰에도 사유를 알려 주기 위해 토큰 해시를 폐기 후 30일간 보관한다. 이 경로에서만 `403 account_revoked`를 반환한다.
- 가입 API의 409로 아이디 존재 여부를 알 수 있다. 사용성을 위해 허용하되 IP별 횟수를 제한한다.

### 기존 adehone 코드와 맞춰야 할 점

| 항목 | 내용 |
|---|---|
| 세션 형식 | `login` 응답의 `session`은 기존 Session과 같다. 로그인 화면은 기존 `commitExchangedCloudSession`으로 저장하고 갱신·보관 로직을 재사용한다 |
| 이메일 필수 | 기존 코드는 `cloud.email`이 비어 있으면 로그인 실패로 처리한다. 이메일이 없으면 서버가 `{loginId}@users.adehone.invalid`를 채우고 화면에는 `displayName`을 표시한다 |
| 식별자 | `userId`, `cloudProfileId`는 가입 때 정한 값을 끝까지 유지한다. 관리자가 사용자 정보를 바꿔도 변하지 않는다 |
| 철회 시 갱신 | `refresh`는 `401` + `{"error":"invalid_refresh_token"}`을 반환해야 기존 코드가 세션을 지운다 |
| 401 처리 지연 | 액세스 토큰 거부 시 강제 갱신은 5분에 한 번으로 제한된다. 철회 판정을 여기에 의존하지 않고 `session/status`의 명시적 결과로 처리한다 |
| 브라우저 로그인 | 앱 화면에서 로그인하므로 PKCE 브라우저 로그인은 1차에서 사용하지 않는다. 향후 SSO에서 사용한다 |

## 7. 사용 허가증 (lease)

서버가 Ed25519로 서명한 짧은 문서다. 서버가 잠시 멈췄을 때 전 사용자의 업무가 중단되지 않게 한다.

```json
{ "v": 1, "kid": "k1", "userId": "...", "deviceId": "...", "serverId": "...",
  "issuedAt": 1796000000, "expiresAt": 1796086400 }
```

- 유효 시간은 기본 24시간, 콘솔에서 0~168시간으로 설정한다. 0이면 항상 온라인이어야 한다.
- **허가증이 남은 PC를 네트워크에서 분리하면 철회가 만료 때까지 반영되지 않는다.** 유효 시간이 그 최대 시간이다.
- 허가증은 앱 사용과 이미 받은 콘텐츠 키의 사용만 허용한다. 서버 API는 허가증을 인증 수단으로 받지 않는다.
- 서명 공개키는 서버 주소와 함께 adehone 설치 설정에 포함한다. 키 교체를 위해 여러 키를 허용한다.
- 시스템 시계를 되돌리는 우회를 줄이기 위해 마지막으로 확인한 서버 시각보다 시계가 이전이면 온라인 확인을 요구한다.

## 8. adehone 게이트 요구사항

로그인 화면을 구현할 때 지켜야 할 조건이다.

1. **판정은 메인 프로세스에서 한다.** 화면만 가리면 다른 진입점으로 우회된다.
2. 다음 진입점에 같은 게이트를 적용한다: 데스크톱 창, `--serve` 헤드리스 실행, 별도 프로세스인 `orcad`, CLI와 로컬 RPC, 모바일·원격 연결, 예약 자동화와 봇, 딥링크.
3. 게이트 통과 전에는 자동화·봇·커넥터를 시작하지 않는다.
4. 비밀번호는 로그인 요청에만 쓰고 저장·기록하지 않는다. 토큰은 OS 보안 저장소에 저장하고, 사용할 수 없으면 메모리에만 둔다.
5. 서버 주소와 인증서를 검증한다. 주소가 바뀌면 세션, 허가증, 콘텐츠 키를 폐기한다.
6. 로그아웃 또는 다른 사용자 로그인 시 이전 사용자의 실행 작업을 종료한다. PC의 작업 데이터는 adehone 프로필을 사용자별로 나누어 분리한다.
7. 헤드리스 서버는 대화형 화면이 없으므로 관리자 발급 **기기 등록 코드**로 승인된 사용자에 연결한다(후속 단계. 그 전에는 실행을 차단).

**한계**: adehone은 사용자 PC에서 실행되는 오픈소스 fork이므로 수정된 빌드까지 막을 수는 없다. 확실히 보호되는 것은 관리자 서버의 자원(스킬, 아티팩트, 정책)이다. 앱 자체의 사용 통제는 관리형 배포와 함께 운영한다.

## 9. 관리 기능

| 화면 | 기능 |
|---|---|
| 승인 대기 | 신청 정보 열람, 승인, 반려(사유 필수), 일괄 승인, 대기 건수 표시 |
| 사용자 목록 | 상태·부서·이름 검색, 최근 접속, 앱 버전 |
| 사용자 상세 | 정보 변경, 승인 철회(사유 필수), 재승인, 삭제, 비밀번호 초기화, 잠금 해제, 세션·기기 강제 종료, 상태 이력, 소유 스킬 |
| 부서 | 추가, 이름 변경, 사용 중지, 사용자 이동 |
| 관리자 | 역할 부여·회수 |
| 설정 | 가입 항목, 약관, 비밀번호 정책, 허가증 유효 시간, 가입 접수 중지 |
| 감사 로그 | 행위자·대상·기간 검색, 내보내기 |

### 관리자 권한

| 기능 | 시스템 관리자 | 사용자 관리자 | 스킬 관리자 | 감사자 |
|---|:-:|:-:|:-:|:-:|
| 가입 승인·반려 | O | O | | |
| 정보 변경·철회·재승인 | O | O | | |
| 비밀번호 초기화·세션 종료 | O | O | | |
| 사용자 삭제 | O | | | |
| 관리자 역할 변경·설정 | O | | | |
| 스킬·아티팩트 관리 | O | | O | |
| 감사 로그 조회 | O | | | O |

- 사용자 관리자는 관리자 역할이 있는 계정을 변경할 수 없다(권한 상승 방지).
- 자기 자신을 승인·철회·삭제하거나 자신의 역할을 바꿀 수 없다.
- **마지막 시스템 관리자**는 철회·삭제·역할 회수가 불가능하다.
- 최초 시스템 관리자는 서버에서 설치 명령으로만 생성한다. 기본 계정과 비밀번호를 제품에 넣지 않는다.
- 콘솔 로그인은 앱 토큰과 분리한 쿠키 세션(`HttpOnly`, `Secure`, `SameSite=Strict`, CSRF 토큰, 유휴 30분)을 사용한다. 앱 토큰으로 관리 API를 호출할 수 없다.
- 삭제와 역할 변경은 비밀번호를 다시 확인한다.

### 관리 API

| 메서드 · 경로 (`/admin/api`) | 기능 |
|---|---|
| GET `/users?status=&departmentId=&q=&cursor=` | 목록 |
| GET `/users/{id}` | 상세, 상태 이력 |
| PATCH `/users/{id}` | 이름·부서·연락처 변경 |
| POST `/users/{id}/approve` · `/reject` · `/revoke` · `/reinstate` | 상태 전이 |
| DELETE `/users/{id}` | 삭제(자산 이관 대상 포함) |
| POST `/users/{id}/password-reset` | 24시간 유효한 임시 비밀번호 1회 표시, 변경 강제, 세션 폐기 |
| POST `/users/{id}/unlock` | 잠금 해제 |
| DELETE `/users/{id}/sessions[/{sessionId}]` | 강제 로그아웃 |
| GET·POST·PATCH `/departments` | 부서 |
| PUT `/users/{id}/roles` | 관리자 역할 |
| GET·PUT `/settings` | 정책 |
| GET `/audit-logs` | 감사 로그 |

상태·정보를 바꾸는 요청은 모두 `version`을, 반려·철회·삭제는 `reason`도 포함한다.

## 10. 데이터 모델

`architecture.md` 5장의 `users`, `sessions`를 다음으로 대체한다.

| 테이블 | 주요 컬럼 |
|---|---|
| `users` | id, cloud_profile_id, login_id(유일), password_hash, name, department_id, purpose, extra, status, version, must_change_password, failed_count, locked_until, approved_by, approved_at, last_login_at, created_at, deleted_at |
| `user_status_history` | user_id, from, to, reason, actor_id, at (추가만 가능) |
| `user_consents` | user_id, terms_version, agreed_at |
| `departments` | id, name, active |
| `admin_roles` | user_id, role, granted_by, granted_at |
| `devices` | id, user_id, name, os, app_version, public_key, last_seen_at |
| `app_sessions` | id, user_id, device_id, access_hash, refresh_hash, family_id, expires_at, revoked_at, revoke_reason |
| `admin_sessions` | id, user_id, token_hash, csrf_hash, expires_at |
| `lease_keys` | kid, public_key, private_key(암호화), state |
| `reserved_login_ids` | login_id_hmac, deleted_at |

`architecture.md`의 조직(`orgs`)은 서버당 하나로 두고, 부서는 조직과 별개의 속성으로 관리한다. 부서별 스킬 공개 범위는 `department_id`로 판단한다.

## 11. 보안

| 위협 | 대응 |
|---|---|
| 비밀번호 유출 | scrypt(Node 내장, 네이티브 모듈 불필요) + 사용자별 salt. 매개변수를 해시와 함께 저장 |
| 무차별 대입 | IP·아이디별 제한. 5회 실패 시 15분 잠금 |
| 잠금을 악용한 업무 방해 | 잠금은 로그인에만 적용하고 기존 세션은 유지 |
| 대량 가입 신청 | IP별 제한, 대기 건수 상한, 가입 접수 중지 |
| 신청 내용을 이용한 관리자 XSS | 콘솔은 일반 텍스트로만 출력, CSP 적용 |
| 토큰 탈취 | 액세스 10분, refresh 회전, 재사용 감지 시 해당 family 폐기. 저장은 해시만 |
| 감사 로그의 비밀 노출 | 비밀번호·토큰·임시 비밀번호는 기록 금지 |
| 서버 위장 | TLS 인증서 검증, 허가증 공개키 사전 배포 |
| 장기 보관 | 반려·미처리 신청은 기본 90일 뒤 삭제(설정 가능) |

## 12. 인수 기준

1. 승인 전 계정은 올바른 비밀번호로도 토큰을 받지 못한다.
2. 철회 직후 같은 액세스 토큰의 다음 스킬 API 요청이 거부된다.
3. 온라인 상태의 adehone은 철회 후 60초 안팎에 잠긴다.
4. 오프라인 상태의 adehone은 허가증 만료 후 사용할 수 없다.
5. 부서·이름을 변경해도 로그인 상태와 스킬 소유권이 유지된다.
6. 삭제된 사용자의 아이디로 다시 가입할 수 없고, 스킬은 선택한 대로 이관·폐기된다.
7. 같은 신청을 두 관리자가 동시에 처리하면 한 명만 성공한다.
8. 마지막 시스템 관리자와 자기 자신은 철회·삭제할 수 없다.
9. 앱 토큰으로 관리 API를 호출하면 거부된다.
10. CLI, `--serve`, `orcad`, 자동화, 모바일에서도 미승인 사용자는 실행할 수 없다.
11. 철회를 확인한 PC에는 콘텐츠 키와 복호화한 평문이 남지 않는다.
