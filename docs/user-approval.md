# 사용자 가입·승인 아키텍처

전체 구조는 [architecture.md](architecture.md), 스킬·아티팩트 공유는 [content-sharing.md](content-sharing.md)를 본다. 연계 버전을 개발할 때의 가입·로그인 연동 규격(현재 서버 동작 기준)은 [client-integration-auth.md](client-integration-auth.md)를 본다.

대상은 **추후 개발할 Synapse Lab 서버 연계 버전**(이하 "연계 버전")이다. 현재의 로컬 버전은 로그인과 서버 연계가 없으며 이 문서와 무관하다.

## 1. 전제와 원칙

**전제**
- 설치된 연계 버전은 관리자 서버 주소를 이미 알고 있다. 사용자는 주소를 입력하지 않는다.
- 연계 버전은 **로그인만** 하고 관리자 서버의 가입 페이지로 가는 링크를 보여 준다. 가입 폼은 서버가 웹 페이지로 주며 사용자가 거기서 입력해 승인을 요청한다([ADR-0035](adr/0035-signup-on-a-server-web-form.md)). 이 문서는 로그인 화면과 가입 웹 폼이 지켜야 할 서버 계약을 정한다.

**원칙**
1. 관리자가 승인한 사용자만 연계 버전을 사용한다. 승인 상태의 기준은 항상 관리자 서버다.
2. 가입 신청은 계정 사용 권한이 아니다. 승인 전에는 어떤 토큰도 발급하지 않는다.
3. 철회·삭제는 서버 API에 즉시, 실행 중인 연계 버전에는 다음 상태 확인 때 반영한다.
4. 모든 관리자 행위는 감사 로그와 **같은 트랜잭션**으로 기록한다.

## 2. 구성

```
 사용자 PC                                     관리자 서버
┌────────────────────────────┐  HTTPS  ┌───────────────────────────────────────────┐
│ Synapse Lab 연계 버전          │         │ 사용자 API  /v1/synapse-lab/*                  │
│ ┌────────────────────────┐ │         │   가입 · 로그인 · 사용 상태 확인           │
│ │ 로그인 화면            │─┼────────▶│ 공유 API    /v1/synapse-lab/*                  │
│ │  로그인 / 가입하기     │ │         │   모든 요청에서 사용자 상태 검사           │
│ └───────────┬────────────┘ │         │ 관리 API    /admin/api/*                   │
│ ┌───────────▼────────────┐ │         ├───────────────────────────────────────────┤
│ │ 사용 제한 (메인 프로세스)│ │         │ account   가입·상태 전이·정보 변경·삭제    │
│ │  로그인 세션           │ │         │ session   토큰 발급·갱신·폐기              │
│ └───────────┬────────────┘ │         │ audit · skill · artifact · policy          │
│        작업 화면·에이전트  │         ├───────────────────────────────────────────┤
└────────────────────────────┘         │ DB · 파일 저장소 · 마스터 키               │
 관리자 브라우저 ──── /console ───────▶│ 관리 콘솔                                  │
                                       └───────────────────────────────────────────┘
```

`account`만 사용자 상태를 바꿀 수 있다. 스킬·아티팩트 모듈은 사용자 상태를 직접 해석하지 않고 공통 인증 미들웨어의 결과만 사용한다.

## 3. 사용자 상태

```
             가입 신청
                │
                ▼    승인          비활성화(관리자·장기 미접속)
 (재신청) ┌▶ PENDING ─────▶ ACTIVE ◀───────────▶ REVOKED
          │     │                     활성화
          │     │ 반려
          └── REJECTED          PENDING·REJECTED·ACTIVE·REVOKED ──삭제──▶ DELETED
```

| 상태 | 로그인 | API | 의미 |
|---|---|---|---|
| `PENDING` | X | X | 승인 대기 |
| `ACTIVE` | O | O | 활성화 |
| `REJECTED` | X | X | 반려. 사유 확인 후 재신청 가능 |
| `REVOKED` | X | X | 비활성화. 다시 활성화할 수 있다(아래) |
| `DELETED` | X | X | 폐기. 복구 불가 |

콘솔에서 관리 대상 사용자의 상태는 **활성화·비활성화·폐기** 세 가지로 보인다. 저장하는 값은 위의 값 그대로이며 `PENDING`·`REJECTED`는 가입 신청의 상태다. 이 문서의 "승인 철회"는 관리자의 비활성화를, "재승인"은 활성화를 뜻한다([ADR-0047](adr/0047-active-inactive-discarded-states.md)).

### 비활성화와 다시 활성화

`REVOKED` 계정은 `revoked_reason`으로 누가 비활성화했는지 남긴다.

| 구분 | 언제 | 로그인 응답 | 다시 활성화 |
|---|---|---|---|
| `ADMIN` | 관리자가 비활성화(사유 필수) | `403 account_revoked` | 관리자가 활성화 |
| `INACTIVITY` | 정한 기간 동안 사용하지 않아 서버가 비활성화 | `403 account_dormant`, `details.requestPending`·`details.rejectionReason` | 본인이 활성화 요청 → 승인. 관리자가 직접 활성화해도 된다 |

**장기 미접속 자동 비활성화**
- 기준 시각은 앱 로그인, 콘솔 로그인, 앱 토큰 갱신, 승인, 활성화 가운데 가장 최근이다(`users.last_active_at`, 없으면 승인·생성 시각).
- 기간은 15·30·60·90일이며 기본 30일이다. `설정 > 계정 비활성화`에서 시스템 관리자가 사유와 비밀번호 재확인을 거쳐 바꾼다. 기존 계정에도 적용한다.
- 1시간마다 정리하고, 로그인과 토큰 갱신은 기록 전에 먼저 확인한다.
- 마지막 시스템 관리자와, 폐기되지 않은 그룹의 리더는 제외한다.
- 비활성화는 세션 종료, 대리 지정 해제, 상태 이력, 감사 `user.auto_deactivate`를 한 트랜잭션으로 처리한다. 미리 알리지 않는다.
- 이 규칙 이전의 토큰 갱신 시각은 남아 있지 않으므로, 업그레이드(`0029`) 때 `ACTIVE`였던 계정은 업그레이드 시점부터 센다.

**활성화 요청**
1. 콘솔 로그인 화면이 `account_dormant`를 받으면 사유(필수, 1~500자) 입력란을 보여 준다. 요청은 아이디와 비밀번호로 본인을 확인하며(`POST /v1/synapse-lab/reactivation-requests`), 틀린 비밀번호는 로그인 잠금에 함께 센다. 계정마다 대기 중인 요청은 하나다.
2. 시스템 관리자, 사용자 관리자, 사용자 결재 대리자, 신청자가 속한 활성 그룹의 리더가 결재함 `활성화 요청` 구분에서 승인·반려한다. 관리자 역할이 있는 계정은 시스템 관리자만 결정한다.
3. 승인하면 `ACTIVE`가 되고 기간을 처음부터 센다. 반려는 사유가 필수이며 다음 로그인 때 보여 준다.

- 비밀번호 연속 실패에 따른 **일시 잠금**(`locked_until`)과 **비밀번호 변경 필요**(`must_change_password`)는 상태와 분리한 속성이다.
- 위 그림에 없는 전이는 409로 거부한다. 관리자 두 명이 동시에 처리하는 경우를 막기 위해 모든 변경 요청은 `version`을 포함하고, 다르면 409를 반환한다.
- 반려·미처리 신청은 보존 기간이 지나거나 시스템 관리자가 이력을 삭제하면 기록 자체가 없어진다(9장 "보존 기간과 이력 삭제"). `DELETED`와 다르게 아이디를 예약하지 않는다.
- `ACTIVE` 사용자는 자기 계정의 **폐기를 신청**할 수 있다(4장 "폐기 신청"). 신청은 상태를 바꾸지 않으며, 시스템 관리자가 승인하면 `DELETED`가 된다([ADR-0027](adr/0027-user-account-deletion-request.md)).

## 4. 흐름

### 가입
```
연계 버전                       서버                              관리자
 │ GET  signup-settings          │                                  │
 │◀── 접수 여부, 약관 ───────────│                                  │
 │ POST signups                  │ 검증, 비밀번호 해시              │
 │◀── 202 PENDING ───────────────│ 상태 PENDING + 감사 로그 ───────▶│ 콘솔 승인 대기 목록
 │ "승인 후 로그인할 수 있습니다"│◀──────────── 승인 / 반려 ────────│
```

### 로그인과 시작
```
시작 → 저장된 세션 있음? ─ 아니오 → 로그인 화면 → POST login ─ 성공 ──┐
           │ 예                                      └ 실패 → 안내     │
           ▼                                                          ▼
      POST session/status ─ ACTIVE ───────────────────▶ 작업 화면
           ├ 철회·삭제·세션 폐기 ─▶ 세션 삭제 → 로그인 화면
           └ 서버 연결 불가 ─▶ 로그아웃하지 않고 작업 화면(연결 끊김 표시)
```

### 비활성화(승인 철회)
1. 한 트랜잭션에서 상태를 `REVOKED`로 바꾸고 모든 세션을 폐기하고 감사 로그를 남긴다.
2. 이후 모든 API 요청은 즉시 거부된다. 액세스 토큰은 불투명 토큰이며 **매 요청 DB에서 상태를 확인**한다(JWT만 검증하면 만료 전까지 철회가 반영되지 않는다).
3. 실행 중인 연계 버전은 1분 주기의 상태 확인에서 철회를 알고 화면을 잠근다.
4. 새 에이전트·터미널·자동화를 차단하고, 실행 중인 작업은 정상 종료를 요청한다. 로컬 소스와 파일은 삭제하지 않는다. 단, 내려받아 둔 공유 스킬·아티팩트의 캐시와 평문은 삭제한다.
5. 철회된 사용자의 공유 스킬은 유지하되, 콘솔에서 소유자 변경 또는 차단을 선택할 수 있다.

상태 확인 주기는 기본 1분이며 서버가 `nextCheckSeconds`로 조정한다. `session/status`는 쓰기 없이 읽기만 한다.

### 폐기 신청
결정 배경은 [ADR-0027](adr/0027-user-account-deletion-request.md). 스킬 폐기 요청([ADR-0018](adr/0018-skill-deletion-by-request-and-approval.md))과 같은 모양이다.

1. `ACTIVE` 사용자가 연계 버전에서 사유(필수, 1~500자)를 적어 신청한다. 계정마다 대기 중인 신청은 하나뿐이다(`409 deletion_request_pending`).
2. 승인 전까지 계정은 그대로 쓴다. 대기 중인 신청은 본인이 취소할 수 있다. 신청 뒤 철회되어도 신청은 대기로 남는다.
3. 사용자 결재의 `폐기` 구분에 나타나며 **시스템 관리자만** 보고 결정한다(계정 삭제가 시스템 관리자 권한이기 때문). 사용자 관리자와 대리 승인자는 볼 수 없다.
4. 승인은 비밀번호 재확인이 필요하고, 소유한 스킬·아티팩트의 처리(이관 또는 폐기)를 **승인할 때 관리자가 고른다**. 아래 "삭제"와 똑같이 지운다. 반려는 사유가 필수이며 신청자에게 알림(`user.deletion_rejected`)으로 사유를 전한다.
5. 자기 계정의 신청은 승인·반려할 수 없다(`403 self_action_forbidden`). 마지막 시스템 관리자 보호도 그대로 적용한다.
6. 관리자가 사용자 상세에서 직접 삭제하면 대기 중이던 신청은 승인된 것으로 닫는다.

### 삭제
- 사용자가 소유한 스킬·아티팩트의 처리(이관 또는 폐기)를 먼저 선택해야 한다.
- 세션을 폐기하고 이름·부서·연락처(이메일·전화번호)·사용 목적·비밀번호 해시와 신청할 때마다 남긴 신청 내용(`signup_applications`)을 지운다. 내부 `user_id`는 감사 추적용으로 남기며 재사용하지 않는다.
- 같은 아이디로 다른 사람이 가입해 과거 이력과 섞이지 않도록 아이디 해시(HMAC)를 남겨 재사용을 막는다.

## 5. 가입 정보

| 항목 | 필수 | 규칙 |
|---|---|---|
| 아이디 | O | `^[a-z][a-z0-9._-]{3,31}$`. 소문자로 정규화, 유일, 변경 불가 |
| 비밀번호 | O | 10~128자, 아이디 포함 금지, 흔한 비밀번호 목록 차단 |
| 비밀번호 확인 | O | **화면에서만** 비교하고 서버로 보내지 않는다 |
| 부서 | 선택 | 사용자가 직접 적는다. 앞뒤 공백 제외 최대 100자. 승인 판단용 정보일 뿐이며 그룹 지정은 관리자가 서버에서 한다([ADR-0015](adr/0015-signup-department-free-text.md)) |
| 이메일 | 선택 | 없거나 비우면 없음([ADR-0043](adr/0043-signup-email-phone-purpose-optional.md)). 적으면 앞뒤 공백 제외 최대 254자, `로컬@도메인.최상위` 형식(공백 없음, `@` 하나). 적은 그대로 저장하며 계정 간 중복을 허용한다([ADR-0026](adr/0026-signup-email-and-phone.md)) |
| 전화번호 | 선택 | 없거나 비우면 없음. 적으면 숫자·하이픈·공백·괄호와 맨 앞 `+`, 숫자 7~15자리, 최대 30자. 국제 형식 포함, 적은 그대로 저장([ADR-0026](adr/0026-signup-email-and-phone.md)) |
| 사용 목적 | O | 10~500자 |
| 이름 | O [추가 제안] | 아이디만으로는 관리자가 신청자를 확인하기 어렵다 |
| 개인정보 수집 동의 | O [추가 제안] | 동의한 약관 버전과 시각 저장. 문구와 보존 기간은 고객사 법무 확인 |

입력 항목은 계약으로 고정하고 서버의 가입 웹 페이지(`/signup`)가 화면을 그린다([ADR-0035](adr/0035-signup-on-a-server-web-form.md), [ADR-0042](adr/0042-signup-page-and-link.md)). 서버는 운영 중 바뀌는 값(접수 여부, 배포 중인 약관의 이름과 본문, 가입 페이지 주소)만 `signup-settings`로 내려 준다. 약관은 버전별로 관리자가 작성·배포한다([ADR-0029](adr/0029-terms-versions.md), 아래 "약관 버전"). 항목을 늘리려면 계약을 바꾸고 연계 버전을 다시 배포한다([ADR-0015](adr/0015-signup-department-free-text.md)).

## 6. 사용자 API

| 메서드 · 경로 | 인증 | 요청 | 성공 |
|---|---|---|---|
| GET `/v1/synapse-lab/signup-settings` | - | - | `{signupEnabled, termsVersion, termsText, links, recoveryChannels}` (`links`는 `{signup, resubmit, recoveryPassword, recoveryLoginId}`, `SYNAPSE_LAB_PUBLIC_URL`이 없으면 `null`. `recoveryChannels`는 찾기 화면이 쓸 수 있는 본인 확인 방법으로 지금은 `["app"]`(관리자가 끄면 `[]`). 가입 접수를 멈춰도 내려간다. [ADR-0044](adr/0044-open-account-pages-and-recovery.md)) |
| POST `/v1/synapse-lab/signups` | 멱등키 | `{loginId, password, name, department?, email, phone, purpose, termsVersion}` | 202 `{status:"PENDING"}` |
| POST `/v1/synapse-lab/signups/resubmit` | 아이디·비밀번호 | `{loginId, currentPassword, newPassword?, name, department?, email, phone, purpose, termsVersion}` (반려 상태만 가능) | 202 `{status:"PENDING"}` |
| POST `/v1/synapse-lab/auth/login` | - | `{loginId, password, deviceId}` | 200 `{session}`. 기기 등록이 필수인 동안(기본) `deviceId`가 필요하고(없으면 `400`), 비밀번호·상태·`password_change_required` 다음에 기기를 확인해 등록 기기가 없으면 `403 device_registration_required`, 다른 기기면 `403 device_mismatch`다([ADR-0050](adr/0050-device-required-for-app-sign-in.md)). 끈 동안에는 `deviceId`를 무시한다 |
| POST `/v1/synapse-lab/reactivation-requests` | 아이디·비밀번호 | `{loginId, password, reason}` (장기 미접속으로 비활성화된 계정) | 202 `{requestedAt}`. `409 reactivation_request_pending`·`invalid_status_transition` |
| POST `/v1/synapse-lab/auth/password` | Bearer 또는 일회용 `changeToken` | `{currentPassword, newPassword}` | 200 `{session}`, 다른 세션 폐기. `changeToken`으로 바꾸고 기기 등록이 필수이면 `204`(세션 없음, 다시 로그인해 기기 확인) |
| POST `/v1/synapse-lab/session/status` | Bearer | - | 200 `{status:"ACTIVE", nextCheckSeconds}` |
| GET `/v1/synapse-lab/me` | Bearer | - | 내 정보, 승인 일시, `skillAccess` |
| GET `/v1/synapse-lab/me/deletion-request` | Bearer | - | 200 `{request?}`. 가장 최근 폐기 신청(`status`: `PENDING`·`REJECTED`·`WITHDRAWN`, 반려면 `decisionReason`), 없으면 `request` 생략 |
| POST `/v1/synapse-lab/me/deletion-request` | Bearer | `{reason}` | 201 `{request}`. 대기 중인 신청이 있으면 `409 deletion_request_pending` |
| DELETE `/v1/synapse-lab/me/deletion-request/{requestId}` | Bearer | - | 204. 대기 중이 아니면 `409 deletion_request_closed` |
| GET·POST `/v1/synapse-lab/two-factor/device`, POST `.../device/release` | Bearer | 등록 `{deviceId, deviceName, currentPassword}`, 해제 `{deviceId}` | 앱 숫자 매칭 2차 인증 기기를 계정당 1대 등록·해제한다. 등록 기기가 필수인 동안 등록은 로그인 창(`auth/device`)에서 하고 이 등록은 `기기 등록 필수`가 꺼진 동안의 선택 기능이다. GET은 `required`도 준다. 해제는 이 계정의 앱 세션을 모두 끝내고 대기 중인 초기화 요청을 거둔다. `deviceId`는 클라이언트가 만든 32바이트 난수(43자)이며 서버는 만들지 않고 SHA-256만 저장한다. 같은 값을 다시 보내면 200(멱등), 다른 기기가 있으면 비밀번호가 맞아도 덮어쓰지 않고 `409 two_factor_device_exists`, 다른 `deviceId`로 해제하면 `403 two_factor_device_mismatch` ([client-integration-auth.md](client-integration-auth.md) 7.7, [ADR-0049](adr/0049-app-number-matching-second-factor.md)) |
| POST `/v1/synapse-lab/two-factor/device/reset-request/withdraw` | Bearer | `{deviceId}` | 등록된 PC가 자기 계정에 접수된 기기 초기화 요청을 철회한다("내가 요청하지 않았다"). 요청은 `WITHDRAWN`이 되어 결재함에서 사라지고 기기와 세션은 그대로다. 등록된 PC가 아니면 `403 two_factor_device_mismatch`, 대기 요청이 없으면 `409 device_reset_request_closed`, 감사 `two_factor.device_reset_withdrawn`. 요청이 접수되면 같은 트랜잭션에서 알림 `device.reset_requested`(접수 시각만, 사유·요청 PC 없음)가 알림함에 쌓이며 세션이 있는 등록된 PC만 읽는다. `GET /two-factor/device`는 대기 중이면 `resetRequest {id, requestedAt}`를 준다 |
| GET `/v1/synapse-lab/two-factor/challenges`, POST `.../challenges/{id}/approve`·`/deny` | Bearer | 승인 `{deviceId, code}`, 거부 `{deviceId}` | 앱이 대기 중인 요청을 보고 웹에 보이는 4자리 숫자를 입력해 승인한다. 숫자는 목록에 없다. 요청당 3번 틀리면 끝나고 연속 5번 틀리면 15분 동안 승인이 `429`다(거부는 항상 된다) |
| POST `/v1/synapse-lab/recovery/password` · `/recovery/login-id` | - | 비밀번호 `{loginId, name}`, 아이디 `{name, department?}` | 202 `{challenge:{id, code, secret, expiresAt}}`. 같은 입력이든 아니든 같은 모양이다(승인할 수 있는 계정일 때만 진짜 요청, 아니면 가짜 요청). 승인할 수 있는 계정이 아니거나 같은 계정에 30초 안에 다시 요청해도(재발급 한도, 잠긴 기기 포함) 가짜 요청이다. 접수 제한은 접속 주소 1시간 5회, 아이디(아이디 찾기는 이름) 하루 3회, 전체 하루 200회이며(ADR-0052) 입력한 값이 있든 없든 같은 `429`다. 방법이 꺼져 있으면 누구에게나 `403 two_factor_disabled`다 |
| POST `/v1/synapse-lab/recovery/password/confirm` · `/recovery/login-id/confirm` | 요청 `secret` | `{challengeId, secret}` | 승인됐으면 200 `{temporaryPassword, expiresAt}`(24시간, 변경 강제, 세션 폐기) 또는 `{loginId}`. 한 번만 보여 주며 `no-store`. 그 밖에는 `409 two_factor_pending`, 시간이 지나면 `409 two_factor_expired`(거부·실패·다른 요청으로 바뀐 것도 만료 때까지는 `two_factor_pending`으로 보여 존재 여부가 드러나지 않는다. 다른 용도의 확인 주소나 틀린 `secret`은 요청을 쓰지 못한다. 감사 `user.password_recovery`·`user.login_id_recovery`는 값 없이 방법 `two_factor`만 남긴다) |
| POST `/v1/synapse-lab/recovery/password/admin-request` · `/recovery/login-id/admin-request` | - | 비밀번호 `{loginId, name}`, 아이디 `{name, department?}` | 관리자에게 도움을 요청한다(ADR-0044 결정 6, [ADR-0053](adr/0053-admin-mediated-recovery-request.md)). 앱 방법이 꺼져 있어도 항상 열려 있다. 맞는 계정이 있든 없든 같은 202 `{received: true}`이고, 접수는 응답 뒤에 이뤄진다. 계정이 활성이고 관리자 역할이 없고 열린 요청이 없을 때만 요청이 생기며(한 계정에 하나, 종류 무관), 아이디 찾기는 일치하는 계정이 정확히 하나여야 한다. 입력한 값은 저장하지 않는다. 접수 제한은 숫자 확인과 따로 같은 값(주소 1시간 5회, 아이디(이름) 하루 3회, 전체 하루 200회)이고 입력한 값이 있든 없든 같은 `429`다. 감사 `user.recovery_requested`는 행위자 없이 `{kind, requestId}`만 남긴다 |
| POST `/v1/synapse-lab/auth/refresh` | refresh 토큰 | `{refreshToken, deviceId}` | 200 `{session}`. 기기 등록이 필수인 동안 기기를 확인해 `403 device_registration_required`·`device_mismatch`를 주며, 이때 토큰을 돌리지 않고 세션 계열도 폐기하지 않으며 `registrationToken`도 주지 않는다 |
| POST `/v1/synapse-lab/auth/device` | `registrationToken` | `{registrationToken, deviceId, deviceName}` | 로그인 중 등록 창. 201 `{session}`(같은 `deviceId`를 다시 보내면 200). 감사 `two_factor.device_registered`(`via: sign_in`). 틀리거나 만료된 토큰은 `401 invalid_registration_token` |
| POST `/v1/synapse-lab/auth/device/reset-request` | `registrationToken` | `{registrationToken, reason}` | 다른 PC에서 기기 초기화를 요청한다(사유 1~500자). 202. 계정당 대기 한 건(`409 device_reset_request_pending`), 등록 기기가 없으면 `409 two_factor_device_required`. 감사 `two_factor.device_reset_requested` |
| POST `/v1/synapse-lab/auth/logout` | Bearer | `{refreshToken}` | 204 |

오류 본문은 [content-sharing.md](content-sharing.md)와 통일한 `{code, message, details?}`다.

| HTTP | code | 화면 안내 |
|---|---|---|
| 401 | `invalid_credentials` | 아이디 또는 비밀번호가 올바르지 않습니다 |
| 403 | `account_pending` | 관리자 승인을 기다리고 있습니다 |
| 403 | `account_rejected` | 반려 사유 표시(`details.reason`), 재신청 |
| 403 | `account_revoked` | 계정이 비활성화되었습니다(관리자) |
| 403 | `account_dormant` | 오래 사용하지 않아 비활성화됨. 콘솔 로그인 화면에서 활성화 요청 |
| 403 | `password_change_required` | `details.changeToken`(짧은 수명의 일회용 토큰) 반환. `auth/password`만 호출 가능 |
| 401 | `session_revoked` | 세션이 종료되었습니다. 다시 로그인해 주세요 |
| 409 | `login_id_unavailable` | 사용할 수 없는 아이디입니다 |
| 429 | `too_many_attempts` | `Retry-After` 뒤 다시 시도 |

- `403 account_*`는 **비밀번호가 맞을 때만** 반환한다. 틀리면 존재 여부와 관계없이 `invalid_credentials`이며, 없는 아이디도 같은 해시 연산을 수행한다.
- 삭제된 계정도 `invalid_credentials`를 반환한다.
- `signups/resubmit`과 `auth/password`는 `currentPassword`로 본인 확인을 거치며, 비밀번호 실패 횟수 잠금·레이트리밋을 로그인과 동일하게 적용한다(같은 횟수를 함께 센다). `auth/password`는 Bearer 액세스 토큰과 `changeToken` 어느 쪽으로 호출해도 같다.
- `session/status`는 폐기된 토큰에도 사유를 알려 주기 위해 토큰 해시를 폐기 후 30일간 보관한다. 이 경로에서만 `403 account_revoked`를 반환한다.
- 가입 API의 409로 아이디 존재 여부를 알 수 있다. 사용성을 위해 허용하되 주소·아이디·전체별 횟수를 제한한다(11장, [ADR-0052](adr/0052-open-entrance-limits.md)).

### 세션 규칙

```
session = { accessToken, refreshToken, expiresAt /* epoch ms */ }
```

- 토큰은 불투명 문자열이다. 액세스 토큰은 10분이며 refresh 토큰은 사용할 때마다 바꾼다.
- 응답을 받지 못한 재시도를 위해 직전 refresh 토큰은 **60초 동안** 같은 후속 토큰을 돌려준다. 그 뒤의 재사용은 해당 세션 계열을 폐기한다.
- 클라이언트는 `401 session_revoked` 또는 `403 account_revoked`를 받을 때만 로그아웃한다. 서버 장애(5xx)나 연결 실패로는 로그아웃하지 않는다.

## 7. 오프라인 동작

오프라인 사용 허가증은 없다([ADR-0013](adr/0013-remove-offline-lease-and-device.md)). 서버에 연결할 수 없어도 연계 버전은 로그아웃하지 않고 작업을 계속할 수 있다.

- 철회·삭제는 연계 버전이 서버와 다시 통신할 때 반영된다. 네트워크에서 분리된 PC에는 반영되지 않는다.
- 서버 API는 어떤 경우에도 매 요청 DB에서 사용자 상태를 확인한다.
- 오프라인 연장 기능이 필요해지면 그때 새로 설계한다.

## 8. 연계 버전의 실행 제한 요구사항

로그인 화면과 함께 지켜야 할 조건이다.

1. **판정은 메인 프로세스에서 한다.** 화면만 가리면 다른 진입점으로 우회된다.
2. 모든 진입점에 같은 제한을 적용한다: 데스크톱 창, 화면 없는 서버 실행, 백그라운드 프로세스, CLI와 로컬 RPC, 모바일·원격 연결, 예약 자동화, 딥링크.
3. 로그인 확인 전에는 자동화·봇·커넥터를 시작하지 않는다.
4. 비밀번호는 로그인 요청에만 쓰고 저장·기록하지 않는다. 토큰은 OS 보안 저장소에 저장하고, 사용할 수 없으면 메모리에만 둔다.
5. 서버 주소와 인증서를 검증한다. 주소가 바뀌면 세션과 내려받은 콘텐츠를 폐기한다.
6. 로그아웃 또는 다른 사용자 로그인 시 이전 사용자의 실행 작업을 종료한다. PC의 작업 데이터는 사용자별로 분리한다.

**한계**
- 사용자 PC에서 실행되므로 수정된 빌드까지 막을 수는 없다. 확실히 보호되는 것은 관리자 서버의 자원(스킬, 아티팩트, 정책)이다.
- 로컬 버전은 로그인이 없으므로, 철회된 사용자도 로컬 버전으로 개발할 수 있다(D19). 승인·철회가 통제하는 것은 연계 버전과 서버의 공유 자원이다.

## 9. 관리 기능

`결재함`(사용자 결재, 스킬 결재), `운영`의 처리 이력과 보존 기간 설정까지 구현했다([architecture.md](architecture.md) 9장 6단계).

콘솔은 처리에 **실패했을 때만** 알리고 성공은 다시 불러온 화면으로 보여 준다. 승인, 재승인, 비밀번호 초기화, 세션 강제 종료, 잠금 해제처럼 한 번 눌러 실행하는 동작은 요청 중에 버튼을 잠그고, 사용자 상세의 동작은 끝나면 상세를 다시 불러온다([design-console.md](design-console.md) 7장, [ADR-0010](adr/0010-console-failure-notices-and-busy-buttons.md)).

| 메뉴 그룹 | 메뉴 |
|---|---|
| 결재함 | 사용자 결재(대기 건수), 스킬 결재(대기 건수) |
| 콘텐츠 통제 | 스킬, 감사 로그 |
| 운영 | 사용자, 처리 이력 |

| 화면 | 기능 |
|---|---|
| 사용자 결재 | 요청 구분 필터(`신규`·`재신청`·`폐기`, 목록에 `구분` 열). 기본값 `전체`는 폐기 신청도 함께 최신 순으로 보여 준다(시스템 관리자, 이슈 #61). 가입 신청·재신청: 신청 정보 열람, 승인, 반려(사유 필수), 일괄 승인. 폐기 신청(시스템 관리자만): 사유·계정 상태·관리자 역할·소유 스킬·아티팩트 수 열람, 승인(소유물 이관·폐기 선택, 비밀번호 재확인), 반려(사유 필수). 대기 건수 표시(폐기 신청 포함) ([ADR-0027](adr/0027-user-account-deletion-request.md)) |
| 스킬 결재 | 요청 구분 필터(`신규`·`변경`·`폐기`, 목록에 `구분` 열). 기본값 `전체`는 폐기 요청도 함께 최신 순으로 보여 준다(시스템 관리자·스킬 관리자, 이슈 #61). 공유 요청: 열람, 소유자가 아닌 사용자의 버전(기여) 표시와 기준 버전이 최신 `ACTIVE`가 아닐 때의 경고, 설명(`releaseNotes`), 파일·스크립트 확인, 가장 최근 `ACTIVE` 버전 대비 추가·변경·삭제 파일, 공유 범위 선택, 승인, 일괄 승인, 반려(사유 필수). 폐기 요청: 사유 열람, 승인(비밀번호 재확인), 반려(사유 필수). 대기 건수 표시(폐기 요청 포함). 자동 반려된 버전은 대기열에 오르지 않고 처리 이력에서 본다. `경고` 필터 규칙에 걸린 요청은 목록에 `경고 N건`, 상세에 규칙·파일·줄을 보여 준다([skill-registry-design.md](skill-registry-design.md) 5.13, 9.2) |
| 설정 > 필터 규칙 | 스킬 확정 때 비밀 정보 검사 규칙. 규칙마다 `차단`·`경고`·`해제`, 사용자 정의 규칙(글자 그대로·정규식) 추가·수정·삭제(추가·수정 창에서 패턴 시험), 규칙별 예외 편집. 변경은 시스템 관리자(사유·비밀번호 재확인), 스킬 관리자는 조회만([skill-registry-design.md](skill-registry-design.md) 5.13) |
| 설정 > 서버 정보 | 서버 버전, 활성 마스터 키 `kid`, 저장소 엔진 조회(시스템 관리자·감사자). 레일 상단 서버 상태 카드는 없앴다(이슈 #64) |
| 처리 이력 | 사용자·스킬의 처리 내역 최신 순 목록, 대상·처리 종류 필터, 상세 흐름, 이력 삭제(시스템 관리자) |
| 사용자 목록 | 상태·이름 검색, 최근 접속 |
| 사용자 상세 | 정보 변경, 승인 철회(사유 필수), 재승인, 삭제, 비밀번호 초기화, 잠금 해제, 세션 강제 종료, 상태 이력, 소유 스킬 |
| 관리자 | 역할 부여·회수 |
| 설정 | 가입 항목, 약관(버전별 작성·편집·배포·삭제), 비밀번호 정책, 가입 접수 중지, 자동 삭제 여부와 보존 기간, 대리 승인자 지정, 내 계정 화면(프로필·아바타·권한·활동 목록, 내 비밀번호 변경, 모든 콘솔 계정) |
| 감사 로그 | 행위자·대상·기간 검색 (내보내기는 이후 단계, [architecture.md](architecture.md) 8장) |

### 처리 이력

목록은 **처리 1건이 1행**이며 최신 순이다. 열은 `종류`(사용자·스킬, 각 메뉴의 아이콘과 글자), `처리`(상태 아이콘과 글자), `대상`(사용자는 처리자와 같은 `이름(아이디)`, 이름이 없으면 아이디만, 삭제된 사용자는 `삭제된 사용자`, 스킬은 번들 이름), `처리 시각` 순이다. 처리자, 사유, 스킬 게시자는 상세 패널에서 본다. 행을 선택하면 우측 상세 패널에 선택한 처리의 내용을 보여 준다. 대상의 전체 흐름은 사용자·스킬 상세 패널에서 본다([ADR-0016](adr/0016-signup-submissions-in-decision-history.md)).

| 대상 | 목록에 표시하는 처리 | 상세 흐름에만 표시 | 원본 |
|---|---|---|---|
| 사용자 | 승인, 반려, 철회, 재승인, 삭제, 폐기 신청 반려, 스킬 사용 차단, 스킬 사용 허용 | 가입 신청, 재신청, 폐기 신청, 폐기 신청 취소 | `user_status_history`, `user_skill_access_history`, `user_deletion_requests` |
| 스킬 | 승인, 반려, 자동 반려, 차단, 차단 해제, 삭제(폐기), 폐기 요청 반려 | 게시 요청, 요청 취소, 폐기 요청, 폐기 요청 취소, 게시자 삭제(소유자 직접 삭제를 없애기 전의 기록) | `skill_review_history` |

- 사용자 처리 종류는 상태 전이로 판단한다: `PENDING→ACTIVE` 승인, `REVOKED→ACTIVE` 재승인, `→REJECTED` 반려, `→REVOKED` 철회, `→DELETED` 삭제. 일괄 승인은 승인으로 표시한다.
- 스킬 사용 권한을 끄고 켠 기록(아래 "스킬 사용 권한")은 사용자 처리로 함께 보여 준다. 끈 사유를 표시하고, 상세 흐름에서는 같은 계정의 승인·철회 단계와 시간 순서대로 놓인다([ADR-0014](adr/0014-skill-access-in-decision-history.md)).
- 자동 반려는 비밀 정보 검사가 확정 단계에서 한 처리라 처리자가 `시스템`이고, 사유에 규칙·파일·줄을 보여 준다(발견된 값은 없다). 폐기 요청 승인은 `삭제`로 표시하고 처리 사유에 관리자의 승인 사유를 남긴다. 사용자의 폐기 신청 승인도 `삭제`로 표시한다.
- 비밀번호 초기화, 잠금 해제, 세션 종료, 소유자 변경은 승인 처리가 아니므로 감사 로그에만 남긴다.
- 목록 위 도구 줄 맨 앞에 `대상: 전체`, `처리: 전체` 필터 버튼을 둔다. 버튼을 누르면 아래로 값 목록이 열리고(처리 종류는 상태 아이콘과 함께), 하나를 고르면 닫히며 버튼에 고른 값이 나온다. 초기값은 둘 다 `전체`이다. 대상 필터는 두 대상을 모두 읽을 수 있는 역할에만 보인다.
- 그 옆의 `기간` 필터는 `최근 30일`로 시작한다. 빠른 선택(전체, 오늘, 최근 7일·30일·90일, 오늘 포함)은 누르면 바로 적용된다. `직접 지정`은 시작일·종료일을 넣고 `적용`을 눌러야 조회하며, 한쪽만 넣을 수 있고 시작일이 종료일보다 늦으면 적용할 수 없다. 빠른 선택은 조회할 때마다 오늘 기준으로 다시 계산한다. 날짜는 관리자 PC의 하루(00:00~23:59:59)를 UTC로 바꿔 보낸다. 대상·기간 검색도 제공한다. 필터는 서버에서 적용하고 `(시각, ID)` 복합 커서로 나눠 받는다.
- 상세 패널에서는 승인·반려 같은 처리를 하지 않는다. 변경 동작은 아래의 이력 삭제(시스템 관리자)뿐이다. 아이디, 이름(스킬은 번들 이름과 버전), 부서, 현재 상태와 선택한 처리의 종류·시각·처리자(`이름(아이디)`, 흐름과 같은 규칙)·사유를 보여 준다. 해당 대상을 관리할 권한이 있으면 사용자·스킬 화면으로 이동하는 링크를 둔다. 계정의 현재 연락처와 세션은 보여 주지 않는다(신청 내용 사본의 연락처는 아래).
- **신청 내용** ([ADR-0016](adr/0016-signup-submissions-in-decision-history.md)): 가입 신청과 재신청마다 보낸 이름·부서·이메일·전화번호·사용 목적을 그 단계의 ID로 `signup_applications`에 남긴다. 승인·반려를 선택하면 그 처리가 판단한 신청의 내용(가입 신청 또는 재신청, 신청 시각, 이름, 부서, 이메일, 전화번호, 사용 목적)을 함께 보여 준다. 이메일·전화번호는 가린 값으로 보여 주고, `연락처 보기`를 누르면 서버가 감사 로그(`user.contact_view`)를 남긴 뒤 전체 값을 준다. 마이그레이션 0023 이전의 신청에는 없어 `-`로 표시한다([ADR-0026](adr/0026-signup-email-and-phone.md)). 재신청해도 앞선 반려가 판단한 신청 내용은 그대로 남는다. 처리 이력을 읽을 수 있는 사람(감사자, 사용자 승인 대리자 포함)은 모두 볼 수 있다. 마이그레이션 0012 이전의 신청은 계정마다 마지막 신청만 남아 있고, 그 이전 신청에는 "신청 내용이 남아 있지 않습니다"라고 표시한다.
- **흐름의 위치**: 사용자 상세에서는 `가입 목적` 바로 아래, `관리자 역할` 위에 `처리 흐름`을 두고 작업 버튼은 그 아래에 둔다. 스킬 상세에서는 패널 맨 아래에 둔다. 흐름의 각 단계에는 처리 결과, 시각, 처리한 사람, 사유를 적는다. 처리한 사람은 `처리자` 같은 제목 없이 `이름(아이디)`로 적는다(이름이 없으면 아이디만, 자동 반려는 `시스템`, 삭제된 계정은 `삭제된 사용자`). 사용자·스킬 상세의 흐름은 처리 단계만 보여 주고 신청 내용은 넣지 않는다. 상세 위쪽에 현재 값이 있고, 단계마다 넣으면 흐름이 너무 길어지기 때문이다. 신청 내용은 처리 이력 화면에서 본다. 처리 이력 화면의 흐름 안 신청 내용은 상세 패널과 같은 바탕색에 외곽선만 둘러 구분한다. 마지막 처리 1건만 보이고, 그 앞에 처리가 더 있으면 점 위로 세로선의 일부를 같은 색으로 짧게 그려 위에 내용이 있음을 알린다. `전체 보기 (N건)`으로 펼치면 오래된 순으로 모두 보이며 최대 높이(`320px`)를 넘으면 그 안에서 세로로 스크롤한다. 처리 이력 화면에는 대상 화면을 열 수 없는 사람(감사자, 대리자)과 삭제된 대상에 한해 흐름을 계속 보여 준다.
- 이력 삭제 확인 창에는 함께 삭제되는 처리 이력 건수를 적는다. 흐름이 이 화면에 없어도 무엇이 지워지는지 알 수 있게 하기 위해서다.
- 삭제된 사용자는 개인정보가 지워졌으므로 `삭제된 사용자`로 표시한다.

### 보존 기간과 이력 삭제

결정 배경은 [ADR-0008](adr/0008-retention-and-decision-history-deletion.md).

**자동 삭제 설정** (`설정` 화면, 시스템 관리자. 저장 버튼 없이 변경을 마치면 적용한다. [design-console.md](design-console.md))

| 항목 | 기본값 | 규칙 |
|---|---|---|
| 자동 삭제 | 켜짐 | 끄면 결재 기록을 자동으로 지우지 않는다. 결재 기록 보존 기간 값은 유지한다. 사용자 알림에는 영향이 없다 |
| 사용자 결재 보존 기간 | 90일 | 1~365일의 정수. 가입 신청과 계정 폐기 신청에 적용한다 |
| 스킬 결재 보존 기간 | 90일 | 1~365일의 정수. 스킬 버전과 스킬 폐기 요청에 적용한다 |
| 읽은 알림 보존 기간 | 30일 | 1~365일의 정수. 읽은 때부터 센다. 자동 삭제 스위치와 관계없이 적용한다 |
| 읽지 않은 알림 보존 기간 | 90일 | 1~365일의 정수. 받은 때부터 센다. 자동 삭제 스위치와 관계없이 적용한다 |

콘솔은 결재 기록(자동 삭제 스위치와 두 보존 기간)과 사용자 알림(두 기간, 스위치 없음)을 나눠 보여 준다. 알림은 지우지 않으면 사용자 수만큼 계속 쌓이므로 끌 수 없다. 결정 배경은 [ADR-0036](adr/0036-separate-retention-periods.md).

| 자동 삭제 대상 | 기간의 기준 시각 | 지우는 것 |
|---|---|---|
| 반려된 가입 신청(`REJECTED`) | 반려 시각 | 신청 정보(계정 행, 개인정보, 약관 동의)와 사용자 이력 |
| 처리하지 않은 가입 신청(`PENDING`) | 마지막 신청·재신청 시각 | 위와 같음 |
| 반려·취소된 스킬 버전(`REJECTED`, `WITHDRAWN`, 자동 반려 포함) | 반려·취소 시각 | 버전 정보, 감싼 키, 암호문 파일(자동 반려는 처음부터 없음), 그 버전의 이력 |
| 반려·취소된 스킬 폐기 요청(`REJECTED`, `WITHDRAWN`) | 반려·취소 시각 | 요청과 그 요청의 이력(`request_id`로 연결) |
| 반려·취소된 계정 폐기 신청(`REJECTED`, `WITHDRAWN`) | 반려·취소 시각 | 신청(이력 단계는 신청 행에서 만들므로 함께 없어진다). 계정은 남는다 |

- 대기 중인 스킬 요청과 폐기 요청·폐기 신청, 승인된 사용자(이후 철회·삭제 포함), 승인되었거나 차단된 스킬 버전과 그 이력, 승인된 폐기 요청은 자동으로 지우지 않는다.
- 기간은 대상 종류별로 따로 적용한다. 가입 신청과 계정 폐기 신청은 사용자 결재 보존 기간, 스킬 버전과 스킬 폐기 요청은 스킬 결재 보존 기간을 쓰고, 감사 로그 `approval_history.auto_delete`의 `retentionDays`에는 실제로 적용한 기간을 적는다.
- **사용자 알림**은 자동 삭제 스위치와 관계없이 읽은 알림은 읽은 때부터 읽은 알림 보존 기간(기본 30일), 읽지 않은 알림은 만든 때부터 읽지 않은 알림 보존 기간(기본 90일)이 지나면 지운다. 한 번 정리할 때 지운 것이 있으면 건수와 적용한 기간(`readDays`, `unreadDays`)을 담은 감사 로그 `notification.auto_delete`를 1건 남긴다([ADR-0019](adr/0019-notification-inbox-with-polling.md), [ADR-0036](adr/0036-separate-retention-periods.md)).
- 자동 삭제로 스킬에 남은 버전이 없으면 스킬과 남은 이력도 지우고 이름을 풀어 준다. 그 스킬에 열려 있던 업로드 예약은 닫는다.
- 정리는 서버 시작 때와 1시간마다 실행한다. 대상마다 하나의 트랜잭션에서 상태와 기간을 다시 확인한 뒤 삭제하고 감사 로그를 남긴다.
- 보존 기간 설정이 없는 이전 버전의 저장값에는 기본값(켜짐, 90일)이 적용된다. 따라서 업그레이드 후 첫 시작 때 90일이 지난 반려·미처리 신청이 삭제된다.
- 보존 기간이 하나(`retentionDays`)였던 이전 버전의 저장값은 읽을 때 그 값을 사용자 결재·스킬 결재 보존 기간 둘에 그대로 옮기고, 알림 기간에는 기존 고정값(30일·90일)을 넣는다. 그래서 업그레이드 뒤에도 삭제 동작이 바뀌지 않는다. 365일을 넘던 값은 365일로 맞춘다. DB 마이그레이션은 없고, 다음 저장 때 새 필드로 다시 쓴다.
- 자동 삭제를 켜거나 결재 기록 보존 기간을 줄이면 이미 기간이 지난 데이터가 다음 정리에서 삭제된다. 알림 보존 기간을 줄이면 자동 삭제 스위치와 관계없이 이미 기간이 지난 알림이 다음 정리에서 삭제된다. 콘솔은 적용하기 전에 이를 확인받는다.

**이력 삭제** (처리 이력 상세 패널, 시스템 관리자)

삭제 단위는 선택한 **대상(사용자 또는 스킬)의 처리 이력 전체**다.

| 대상의 상태 | 삭제되는 것 | 남는 것 |
|---|---|---|
| 반려된 가입 신청 | 신청 정보와 이력 | 감사 로그 |
| 승인·철회·삭제된 사용자 | 처리 이력 | 계정(삭제된 사용자는 지워진 상태 그대로) |
| 승인된 버전이 있는 스킬 | 처리 이력, 반려·취소된 버전의 데이터, 반려·취소된 폐기 요청 | 스킬, 승인·차단된 버전 |
| 승인된 적 없이 반려·취소된 버전만 있는 스킬 | 스킬, 버전 데이터, 이력 | 감사 로그 |
| 대기 중인 요청(가입 신청, 공유 요청, 폐기 요청, 계정 폐기 신청)이 있는 사용자·스킬 | 삭제 불가(`409 pending_review_exists`). 먼저 승인하거나 반려한다 | 전부 |

- 사유 입력과 최근 비밀번호 재확인이 필요하며, 대상의 `version`을 포함한다. 되돌릴 수 없다.
- 자기 계정을 대상으로 한 처리 이력은 삭제할 수 없다(`403 self_action_forbidden`).
- 남은 이력이 없는 승인 대상의 삭제 요청은 `404`다.
- 사용자 이력을 삭제하면 사용자 상세의 상태 이력과 스킬 사용 권한 변경 기록도 비워진다. 현재 스킬 사용 권한 값은 바뀌지 않는다.
- 지운 가입 신청의 아이디는 다시 가입에 쓸 수 있다.

**공통**
- 감사 로그는 지우지 않는다. 삭제마다 대상 ID, 삭제 범위, 수동 삭제의 사유와 관리자를 같은 트랜잭션으로 기록하며 개인정보는 넣지 않는다. 자동 삭제의 행위자는 시스템이다.
- 이미 만든 백업에는 삭제한 데이터가 남아 있다.

**인수 기준** (시험 클라이언트로 확인)
1. 설치 직후 설정은 자동 삭제 켜짐, 사용자 결재·스킬 결재 90일, 읽은 알림 30일, 읽지 않은 알림 90일이다.
2. 보존 기간이 지난 대상만 삭제하고, 기간 전의 대상과 승인된 사용자·스킬은 남는다.
3. 자동 삭제를 끄면 기간이 지나도 삭제하지 않는다.
4. 시스템 관리자가 아니거나 재확인·사유가 없으면 이력을 삭제할 수 없다.
5. 승인된 사용자의 이력을 삭제해도 로그인과 스킬 소유권은 유지된다.
6. 대기 중인 요청은 삭제할 수 없다.
7. 삭제와 감사 로그 중 하나라도 실패하면 아무것도 지우지 않는다.
8. 반려된 가입 신청을 삭제한 아이디로 다시 가입할 수 있다.

### 관리자 권한

| 기능 | 시스템 관리자 | 사용자 관리자 | 스킬 관리자 | 감사자 |
|---|:-:|:-:|:-:|:-:|
| 가입 승인·반려 | O | O | | |
| 정보 변경·철회·재승인 | O | O | | |
| 스킬 사용 권한 변경 | O | O | | |
| 비밀번호 초기화·세션 종료 | O | O | | |
| 사용자 삭제 | O | | | |
| 관리자 역할 변경·설정 | O | | | |
| 스킬·아티팩트 관리 | O | | O | |
| 스킬 승인·반려 | O | | O | |
| 스킬 폐기 요청 승인·반려 | O | | O | |
| 필터 규칙 조회·시험 | O | | O | |
| 필터 규칙 변경 | O | | | |
| 처리 이력 조회: 사용자 | O | O | | O |
| 처리 이력 조회: 스킬 | O | | O | O |
| 처리 이력 삭제 | O | | | |
| 감사 로그 조회 | O | | | O |

- **시스템 관리자는 슈퍼 관리자**로 사용자 관리자, 스킬 관리자, 감사자의 권한을 모두 가진다. 여러 역할을 가진 계정의 권한은 합산한다.
- 감사자는 기록을 확인하는 역할이며 승인·반려·변경을 할 수 없다.
- 사용자 관리자는 관리자 역할이 있는 계정을 변경할 수 없다(권한 상승 방지).
- 자기 **계정**은 승인·철회·삭제할 수 없고, 자신의 역할도 바꿀 수 없다. 시스템 관리자도 같다.
- 이 본인 제한은 **스킬 승인에는 적용하지 않는다.** 게시자가 승인 권한을 가지면 자기 스킬 버전을 승인할 수 있고, 소유자가 관리자이면 자기 폐기 요청을 승인할 수 있다([ADR-0007](adr/0007-skill-share-approval-and-scope.md), [ADR-0018](adr/0018-skill-deletion-by-request-and-approval.md)).
- **마지막 시스템 관리자**는 철회·삭제·역할 회수가 불가능하다.
- 사용자별 권한 부여 방식은 추후 정한다([architecture.md](architecture.md) D20). 현재는 시스템 관리자가 위 역할을 사용자에게 부여·회수한다.
- 최초 시스템 관리자는 서버에서 설치 명령으로만 생성한다. 기본 계정과 비밀번호를 제품에 넣지 않는다.
- 콘솔 로그인은 앱 토큰과 분리한 쿠키 세션(`HttpOnly`, `Secure`, `SameSite=Strict`, CSRF 토큰, 유휴 만료)을 사용한다. 앱 토큰으로 관리 API를 호출할 수 없다.
- **유휴 만료 시간**은 콘솔에 로그인하는 계정마다 `설정 > 로그인 세션`에서 직접 고른다. 15분·30분·1시간·3시간·6시간 중 하나이고 기본은 30분이며, "제한 없음"은 두지 않는다. 모든 역할과 대리자가 자기 값만 바꿀 수 있고, 다른 계정의 값은 아무도 바꾸지 않는다. 바꾸면 `admin.idle_timeout.update` 감사 기록(이전 값, 새 값)이 남고, 계정의 `version`은 바뀌지 않는다([ADR-0023](adr/0023-configurable-admin-idle-timeout.md)).
  - 바꾼 세션은 새 시간으로 다시 시작한다. 같은 계정의 다른 브라우저 세션은 줄이면 바꾼 시각부터 새 시간 안에 끝나고, 늘리면 다음에 사용될 때부터 적용된다. 다른 계정에는 영향이 없다.
  - 콘솔에서 클릭·키 입력·휠·스크롤·포인터 이동이 있으면 사용으로 보고 타이머를 리셋한다(화면에 보이는 탭만). 처음 사용하면 바로, 같은 1분 안의 사용은 그 1분이 끝날 때 한 번 더 연장 요청(`POST /auth/session/extend`)을 보내 1분에 최대 한 번만 보낸다. 그 밖의 관리 요청도 전처럼 세션을 연장한다.
  - 사용 없이 만료 시간이 지나면 콘솔이 스스로 로그인 화면으로 돌아가 "세션 만료 시간이 초과되었습니다."라고 알린다. 계정의 설정 값이 드러나지 않도록 시간은 적지 않는다. 콘솔은 남은 시간을 `GET /auth/session`(연장하지 않음)으로 읽고 그 시간이 되면, 늦어도 5분마다 서버에 다시 묻는다. 서버가 `401`을 줄 때만 로그아웃하므로 다른 탭에서 쓰는 중이면 로그아웃하지 않는다. 만료 예고 창은 띄우지 않는다.
- 세션 쿠키에는 자체 만료 시각(`Max-Age`·`Expires`)을 두지 않는다. 로그인할 때 정한 만료 시각은 갱신되지 않아 사용 중에도 그 시각에 쿠키가 사라지기 때문이다. 유휴 만료는 서버가 요청마다 판단하고 연장하며, 로그아웃하면 쿠키를 지운다(`Max-Age=0`).
- 삭제(처리 이력 삭제 포함)와 역할 변경은 비밀번호를 다시 확인한다.

### 스킬 사용 권한

결정 배경은 [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md), 앱 API에서의 효과는 [content-sharing.md](content-sharing.md) 3장 "스킬 사용 권한"을 본다.

문제가 있는 사용자의 계정은 두고 **스킬만** 쓰지 못하게 한다. 기본은 허용이다.

| 항목 | 규칙 |
|---|---|
| 누가 | 시스템 관리자와 사용자 관리자. 감사자와 대리 승인자는 바꿀 수 없다 |
| 대상 | `ACTIVE` 사용자. 자기 계정은 바꿀 수 없다. 관리자 역할이나 대리 지정을 가진 계정은 사용자 관리자가 바꿀 수 없다(권한 상승 방지). 시스템 관리자는 다른 계정에 한해 바꿀 수 있다 |
| 끄기 | 사유 필수(1~500자). 콘솔은 사유 입력 창을 연다 |
| 켜기 | 사유는 선택. 콘솔은 확인 창을 연다 |
| 같은 상태로 바꾸기 | `409 invalid_status_transition` |
| 동시 처리 | `version`이 다르면 `409 version_conflict`. 변경하면 `version`이 1 늘어난다 |
| 기록 | 변경, 처리 이력(`user_skill_access_history`의 `SKILL_ACCESS_REVOKED`·`SKILL_ACCESS_GRANTED`), 감사 로그(`user.skill_access_revoke`, `user.skill_access_grant`, 사유 포함)는 같은 트랜잭션으로 저장한다 |
| 유지 | 철회·재승인, 비밀번호 초기화, 정보 변경으로 값이 바뀌지 않는다. 철회 중에는 바꿀 수 없다(`ACTIVE`만 가능) |
| 보임 | 사용자 목록에 차단 표시, 상세에 상태·사유·시각, 처리 이력 목록과 상세 흐름에 변경 기록. 사용자에게는 사유를 보여 주지 않고 `skillAccess`만 알린다 |

- 효과: 앱 API의 스킬 요청이 `403 skill_access_denied`가 된다. 이미 받은 평문은 회수할 수 없고, 막는 것은 이후의 요청이다.
- 문제 사용자를 알아내기 위해 스킬 내려받기는 `skill.download`로 감사 로그에 남는다. 사용자별 내려받기 요약 화면은 후속이다.
- 아티팩트에는 적용하지 않는다. 범위를 넓힐지는 별도로 정한다.

### 대리 승인

결정 배경은 [ADR-0009](adr/0009-deputy-approvers.md). 관리자가 오래 자리를 비울 때 다른 사용자가 **승인과 반려만** 대신한다. 요청을 사람 확인 없이 자동 승인하는 기능은 두지 않는다.

**지정** (`설정 > 대리 승인`, 시스템 관리자)
- 대상은 `ACTIVE` 사용자이며 이름이나 아이디로 검색해 선택한다(사용자 목록 API의 `status=ACTIVE`, `q`). 본인과 이미 같은 종류로 지정된 사용자는 선택할 수 없다. 종류는 `사용자 승인`과 `스킬 승인`이고, 한 사람이 둘 다 맡을 수 있다. 종류마다 여러 명을 지정할 수 있다.
- 지정이 있으면 켜진 것이며 별도의 토글은 없다.
- 종료일은 선택 입력이다. 비우면 해제할 때까지 유지한다. 입력하면 관리자 현지 시각으로 그 날 23:59:59까지 유효하고, 지나면 별도 작업 없이 효력이 없어진다. 지난 시각은 지정할 수 없다.
- 지정과 해제는 최근 비밀번호 재확인이 필요하며 감사 로그(`approval_delegate.grant`, `approval_delegate.revoke`)와 같은 트랜잭션으로 저장한다.
- 자기 자신은 지정할 수 없다(`403 self_action_forbidden`). 같은 사람에게 같은 종류의 유효한 지정이 있으면 `409 delegate_exists`다. 기간을 바꾸려면 해제하고 다시 지정한다.
- 계정을 철회하거나 삭제하면 지정도 해제하고 감사 로그를 남긴다. 재승인해도 되살아나지 않는다.

**대리자가 할 수 있는 일**

| 기능 | 사용자 승인 대리 | 스킬 승인 대리 |
|---|:-:|:-:|
| 콘솔 로그인(자기 계정) | O | O |
| 대기 건수 | 사용자 | 스킬 |
| 승인 대기(`PENDING`) 가입 신청의 목록·상세, 승인·일괄 승인·반려 | O | |
| 대기 중인 스킬 공유 요청의 목록·상세·평문 열람(감사 기록), 승인·일괄 승인·반려 | | O |
| 스킬 폐기 요청의 목록·승인·반려 | | 불가 |
| 계정 폐기 신청의 목록·승인·반려 | 불가 | |
| 처리 이력 조회 | 사용자 | 스킬 |

- 그 밖의 관리 API는 모두 `403`이다. 정보 변경, 철회, 재승인, 비밀번호 초기화, 세션 종료, 삭제, 스킬 목록·차단·소유자 변경·삭제, **스킬 폐기 요청**, 감사 로그, 설정, 처리 이력 삭제는 할 수 없다. 대리자의 대기 건수에는 폐기 요청(`pendingSkillDeletions`)과 계정 폐기 신청(`pendingUserDeletions`)이 없다([ADR-0018](adr/0018-skill-deletion-by-request-and-approval.md), [ADR-0027](adr/0027-user-account-deletion-request.md)).
- 대기 상태가 아닌 가입 신청의 상세, 대기 버전이 없는 스킬의 상세, 대기 중이 아닌 버전의 평문 열람도 `403`이다.
- 스킬 승인 대리자도 자기가 게시한 버전을 승인할 수 있다([ADR-0007](adr/0007-skill-share-approval-and-scope.md)).
- 유효한 대리 지정이 있는 계정은 관리자 역할이 있는 계정과 같이 보호한다. 사용자 관리자는 그 계정을 변경할 수 없다(`403 privilege_escalation_forbidden`).
- 대리 지정은 관리자 역할(`admin_roles`)이 아니다. 역할과 지정이 모두 없으면 콘솔에 로그인할 수 없고, 열려 있던 콘솔 세션의 요청은 `403`이 된다.

**인수 기준** (시험 클라이언트로 확인)
1. 시스템 관리자만 지정·해제할 수 있고, 재확인이 필요하다.
2. 대리자는 위 표의 API만 쓸 수 있고 나머지 관리 API는 모두 거부된다.
3. 대리자는 대기 중이 아닌 대상을 승인 처리하거나 내용을 볼 수 없다.
4. 종료 시각이 지나거나 해제하면 다음 요청부터 권한이 없다.
5. 사용자 관리자는 대리자 계정을 변경할 수 없다.
6. 계정을 철회·삭제하면 지정이 해제되고 재승인해도 돌아오지 않는다.
7. 지정·해제와 감사 로그 중 하나라도 저장하지 못하면 모두 반영하지 않는다.

### 관리 API

모든 상태 변경 요청은 쿠키 세션 + CSRF 헤더(`X-CSRF-Token`)가 필요하다. 삭제와 역할 변경은 최근 비밀번호 재확인(`POST /auth/reauth`, 유효 5분)을 요구한다.

| 메서드 · 경로 (`/admin/api`) | 기능 |
|---|---|
| POST `/auth/login` · `/auth/logout` | 콘솔 쿠키 세션 발급·종료 (관리자 역할 필수). 비밀번호가 맞은 뒤에만 승인 전 계정의 상태를 알려 준다: `403 account_pending`, `account_rejected`(`details.reason`), `account_revoked`. 틀린 비밀번호와 없는 아이디는 같은 `401 invalid_credentials`이다. 콘솔 로그인 화면은 이 상태를 오류가 아니라 안내로 보여 주고, 반려면 `/signup/resubmit` 링크를 준다. 화면 아래에 아이디 찾기·비밀번호 찾기·회원가입 링크가, 위에 한국어·English 전환이 있으며, 비밀번호 아래의 "아이디 저장"을 고르면 아이디만(비밀번호는 아니다) 이 브라우저에 남긴다([ADR-0044](adr/0044-open-account-pages-and-recovery.md)) |
| GET `/auth/me` | 현재 관리자 정보, 역할, 대리 승인 종류, 아바타(`avatar`, 사이드바용), CSRF 토큰. 로그인 응답도 같다 |
| POST `/auth/reauth` | 민감 작업(삭제·역할 변경) 전 비밀번호 재확인. 틀린 비밀번호는 `/auth/password`·`PATCH /auth/account`와 함께 센다. 연달아 5회 틀리면 15분 동안 이 셋이 `429 too_many_attempts`(`Retry-After`, `details.retryAfterSeconds`)로 막히고 옳은 비밀번호도 거절한다. 세션은 끝내지 않는다. 앱 로그인 잠금과 별개의 횟수이다. 틀린 비밀번호의 `401 invalid_credentials`와 `429`의 `details`에 `failedAttempts`(연속 몇 번째 오답인지)와 `maxAttempts`(5)가 있다([ADR-0033](adr/0033-console-current-password-lock.md)) |
| GET `/auth/session` | 현재 세션의 유휴 만료 시간(`idleMinutes`)과 남은 초(`remainingSeconds`). 조회는 사용으로 보지 않아 세션을 연장하지 않는다. 대리자를 포함한 모든 콘솔 세션 |
| POST `/auth/session/extend` | 유휴 만료 타이머를 다시 시작하고 같은 응답을 돌려준다. 콘솔이 다른 요청 없이 화면을 쓰는 동안(입력·스크롤 등) 1분에 최대 한 번 보낸다. CSRF 필요 |
| PUT `/auth/idle-timeout` | 내 계정의 유휴 만료 시간 변경 `{idleMinutes}`(15·30·60·180·360). 이 세션은 새 시간으로 다시 시작하고, 같은 계정의 다른 세션은 넘는 만큼 줄인다. 응답은 `/auth/session`과 같다. 모든 콘솔 계정, CSRF 필요 |
| GET `/auth/password` | 내 계정의 비밀번호를 계정 주인이 마지막으로 바꾼 시각 `{changedAt}`(콘솔·앱 어느 쪽에서 바꿨든, 바꾼 적 없으면 `null`). 관리자의 비밀번호 초기화는 포함하지 않는다. 콘솔 화면에는 보이지 않는다. 모든 콘솔 계정 |
| POST `/auth/password` | 내 계정의 비밀번호 변경 `{currentPassword, newPassword}`. 앱 로그인과 같은 비밀번호이며 같은 정책(10~128자, 아이디 포함 금지, 흔한 비밀번호 차단, 현재와 같은 값 금지)을 적용한다. 이 세션은 유지하고 같은 계정의 다른 콘솔 세션과 모든 앱 세션을 끝낸다. 현재 비밀번호가 틀리면 `401 invalid_credentials`이며 `/auth/reauth`처럼 앱 로그인 실패 횟수에는 넣지 않고 콘솔 확인 횟수에 센다(5회 연속이면 15분 `429`, ADR-0033). 감사 `admin.password_change`(끝낸 세션 수). 응답은 `GET`과 같다. 모든 콘솔 계정, CSRF 필요 ([ADR-0024](adr/0024-console-own-password-change.md)) |
| GET `/auth/account` | 내 계정 화면용 정보 `{id, loginId, name, department?, email?, phone?, avatar, groups[], emailVerification}`. `emailVerification`은 `{verified, available, pending?}`이다: `verified`는 지금 등록된 이메일 주소가 인증된 것이고(주소가 바뀌면 자동으로 거짓), `available`은 주소가 있고 시험을 통과한 메일 연결이 있어 코드를 받을 수 있다는 뜻이며, `pending`은 아직 쓰지 않은 코드가 있을 때 `{delivery(QUEUED·SENT·FAILED), expiresAt, resendAfterSeconds}`다([ADR-0054](adr/0054-mail-queue-and-email-verification.md)). 이메일·전화번호는 계정 주인 본인에게 전체 값으로 주고(앱 `/me`와 같다, ADR-0026) 감사 기록은 남기지 않는다. 가입 때 받지 않았거나 `bootstrap-admin`으로 만든 계정은 없다. `groups`는 그룹 기능(D20)이 생길 때까지 항상 빈 배열. 현재 비밀번호 확인이 잠겨 있으면 남은 초를 `passwordCheckLockedSeconds`로 준다(없으면 생략, ADR-0033). 모든 콘솔 계정, `no-store` |
| PATCH `/auth/account` | 내 이름·이메일·전화번호·부서 변경 `{currentPassword, name?, email?, phone?, department?}`(하나 이상이 바뀌어야 한다. 부서는 빈 값이면 지워진다, ADR-0015). 현재 비밀번호를 먼저 확인하고 틀리면 `401 invalid_credentials`(`/auth/reauth`처럼 앱 로그인 잠금 횟수에는 세지 않고 콘솔 확인 횟수에 센다. 5회 연속이면 15분 동안 `429 too_many_attempts`, ADR-0033). 값은 가입 규칙으로 검사하며(앞뒤 공백 제거, 이메일·전화번호는 비울 수 없다) 어기면 `400 validation_error`, 바뀐 것이 없어도 `400 validation_error`. 이메일·전화번호는 한 쌍으로 다시 봉인하고 `version`을 올려 같은 때의 관리자 수정은 `409`로 거절한다. `admin.account.update`를 같은 트랜잭션에서 바뀐 항목 이름(`nameChanged`, `emailChanged`, `phoneChanged`, `departmentChanged`)만 담아 남기며 값은 남기지 않는다. 응답은 `GET /auth/account`와 같다. 모든 콘솔 계정, CSRF 필요 |
| POST `/auth/account/email-verification` | 내 이메일 주소에 6자리 코드를 보내도록 대기열에 넣는다([ADR-0054](adr/0054-mail-queue-and-email-verification.md)). 본문 없음. 코드는 **등록된 주소로만** 가고 10분 동안 유효하며, 새로 요청하면 앞의 코드는 못 쓴다. 응답 `202 {expiresAt, resendAfterSeconds}`는 대기열에 넣었다는 뜻이지 도착했다는 뜻이 아니다(상태는 `GET /auth/account`의 `pending.delivery`). `409 email_not_registered`(주소 없음), `409 email_already_verified`, `409 mail_unavailable`(시험을 통과한 메일 연결 없음), `429 too_many_attempts`(직전 요청 1분 안, 또는 하루 발송 한도: 계정 5·주소 5·전체 500). 감사 `account.email_verification_request`(값 없음). 모든 콘솔 계정, CSRF 필요 |
| POST `/auth/account/email-verification/confirm` | 받은 코드 `{code}`(6자리 숫자, 앞뒤 공백 제외)로 주소를 인증한다. 성공하면 `200`으로 `GET /auth/account`와 같은 응답이고 `emailVerification.verified`가 참이다. 코드가 틀렸거나 만료·교체·소진됐거나 다른 주소용이면 모두 같은 `400 verification_code_invalid`이며 틀린 경우 `details.remainingAttempts`(남은 시도)가 있다. 5번 틀리면 코드가 지워져 다시 받아야 한다. 형식이 틀리면 `400 validation_error`(시도로 세지 않음). 감사 `account.email_verified`·`account.email_verification_failed`(주소·코드 값 없음). 모든 콘솔 계정, CSRF 필요 |
| PUT `/auth/avatar` | 내 아바타 변경 `{avatar}`. `initial` 또는 4개 분류(`face-`, `critter-`, `geo-`, `pixel-`)의 `01`~`23` 총 93개 ID만 받고(ADR-0040, ADR-0041) 그 밖은 `400 validation_error`. 계정 주인의 설정이므로 `version`을 올리지 않으며 `admin.avatar.update`(`{from, to}`)를 같은 트랜잭션에서 감사 기록으로 남긴다. 모든 콘솔 계정, CSRF 필요 |
| GET `/auth/activity?cursor=` | 내가 행위자인 감사 기록을 최신순으로 10건씩 `{items[], nextCursor?}`. 한 건은 `{id, createdAt, action, targetType, targetId?, targetLabel?, result, details[]}`이며 `targetLabel`은 대상이 아직 있을 때의 로그인 아이디(사용자)나 스킬 이름이다. `details`는 `{key, value}` 목록으로, 서버가 동작마다 정한 키만 담는다: `changed`(`admin.account.update`·`user.update`에서 바뀐 항목 이름 `name,email,phone,department`, 값은 아님), `from`·`to`(`admin.avatar.update`·`admin.idle_timeout.update`의 이전·새 값, 둘 다 있을 때만), `endedConsoleSessions`·`endedAppSessions`(`admin.password_change`가 끝낸 수), `reason`(어느 동작이든 기록에 사유가 있으면 앞뒤 공백을 뺀 본인이 입력한 사유, 최대 500자). 감사 기록의 `metadata`는 그대로 주지 않으며 그 밖의 값(다른 계정의 ID·이름·이메일·역할, 검사 결과 등)은 어떤 경우에도 나가지 않는다. `/audit-logs`와 달리 시스템 관리자·감사자 한정이 아니라 모든 콘솔 계정(대리자 포함)이 자기 것만 본다 |
| GET `/users?status=&q=&from=&to=&skillAccess=&managed=&cursor=` | 사용자 목록. 상태를 지정하지 않으면 삭제된 계정은 빼고, `managed=true`이면 한 번이라도 승인된 계정만 보여 주며(승인 대기·반려·승인 전에 삭제된 계정은 뺀다) 상태를 지정하지 않아도 승인된 적 있는 삭제 계정은 포함한다(ADR-0039. 콘솔 사용자 화면이 쓴다. 결재 대기열과 시뮬레이터는 쓰지 않는다), `from`·`to`는 가입 시각, `skillAccess`는 `allowed`·`blocked`. 응답의 `total`은 조건에 맞는 전체 건수 |
| GET `/users/summary` | 사용자 화면 요약: `total`(한 번이라도 승인된 계정 중 삭제 제외. 승인 대기·반려는 세지 않음), `active`(사용 승인, 잠김 포함), `revoked`(승인 철회), `locked`(사용 승인 중 지금 로그인 실패로 잠긴 수). 목록의 필터·페이지와 무관. 시스템 관리자·사용자 관리자 |
| GET `/users/{id}` | 상세, 상태 이력, 세션, 스킬 사용 권한, 가장 최근 약관 동의(`termsVersion`, 동의한 본문 `termsText`, `termsAgreedAt`. 가입한 적 없는 계정은 없고, 본문 사본이 없는 이전 동의는 `termsText`가 없음). 이메일·전화번호는 가린 값(`emailMasked` `j***@corp.example.com`, `phoneMasked` `***-****-5678`)만 담는다 |
| POST `/users/{id}/contact` | 이메일·전화번호 전체 값 `{email, phone}`. 같은 트랜잭션에서 감사 `user.contact_view`(`{source:"account"}`, 값은 남기지 않음). 상세를 읽을 수 있는 사람(시스템·사용자 관리자, 사용자 승인 대리자는 승인 대기만), CSRF 필요 ([ADR-0026](adr/0026-signup-email-and-phone.md)) |
| PATCH `/users/{id}` | 이름·부서(글자)·이메일·전화번호 변경. 부서를 빈 값으로 보내면 지운다. 이메일·전화번호는 가입과 같은 규칙이며 지울 수 없다(빈 값은 `400`). 콘솔에는 아직 변경 화면이 없다 |
| POST `/users/{id}/approve` · `/reject` · `/revoke` · `/reinstate` | 상태 전이 |
| GET `/users/reactivation-requests?q=&from=&to=&cursor=` | 대기 중인 활성화 요청. 리더는 자기 그룹 구성원의 것만 |
| POST `/users/reactivation-requests/{requestId}/approve` · `/reject` | `{version, reason?}`. 반려는 사유 필수. 응답 204, 처리된 요청은 `409 reactivation_request_closed`, 범위 밖은 `404` |
| GET·PUT `/settings/two-factor` | 2차 인증 방법 사용 여부와 `기기 등록 필수` `{version, methods:[{method, enabled, available, registeredDevices?}], device:{required, registeredAccounts, unregisteredAccounts}, reason?}`. PUT은 `deviceRequired`(생략하면 그대로)도 받는다. `기기 등록 필수`(기본 켜짐)는 같은 저장값의 일부이며 시스템 관리자만, 최근 재확인과 함께 바꾸고 **끌 때는 사유가 필요하다**(방법을 끌 때와 같다). 켜도 열린 세션은 끊지 않고 다음 갱신에서 `403`을 받는다. 감사 `settings.two_factor_update`에 `deviceRequired`·`previousDeviceRequired`. 개수는 활성 계정 기준. 지금 방법은 `app` 하나이며 `sms`·`email`은 메일·문자 연동(#93)이 생길 때 목록에 더해진다. `available`은 쓸 수 있는 상태인지(`app`은 항상, `sms`·`email`은 연동 저장·시험 발송 성공 뒤)이고 `available:false`인 방법은 켤 수 없다(`409 two_factor_method_unavailable`). `registeredDevices`는 `app`의 기기 등록 계정 수. PUT은 모든 방법의 `enabled`가 필요하며 모르는 방법은 `400 validation_error`. **끄는 변경은 사유 필수**(1~500자), 켜는 변경은 사유가 없어도 된다. 시스템 관리자, 비밀번호 재확인, `version` 낙관적 잠금. 끄면 새 요청을 만들지 않고 대기 중인 요청을 끝내며 기기 등록은 지우지 않는다. 감사 `settings.two_factor_update`(방법, 이전→새 값, 사유). 기본은 `app` 켜짐. 한도(4자리·120초·3회·5회·15분)는 설정으로 바꾸지 않는다([ADR-0049](adr/0049-app-number-matching-second-factor.md) 결정 11) |
| GET·PUT·DELETE `/settings/mail` | 메일(SMTP) 연결 ([ADR-0051](adr/0051-mail-smtp-connection.md), 이슈 #93). 시스템 관리자만. GET은 `{version, configured, available, host?, port?, security?, username?, hasPassword, fromAddress?, fromName?, caPem?, testedAt?, updatedAt?, outbox}`이며 `outbox`는 `{queued, sentLast24Hours, failedLast24Hours, lastFailure?}`(대기·최근 24시간 성공·실패 건수와 마지막 실패의 고정 코드, 주소·본문 없음, [ADR-0054](adr/0054-mail-queue-and-email-verification.md))이고 **비밀번호는 어떤 응답에도 없다**(`hasPassword`만). `version`은 저장한 적이 없으면 `0`이고 삭제해도 계속 증가한다. PUT은 `{version, host, port, security(TLS·STARTTLS·NONE), username?, password?, fromAddress, fromName?, caPem?, reason}`, `password`를 생략하면 저장된 비밀번호를 유지하고 `username`을 비우면 비밀번호도 지운다. `security: NONE`에 계정은 `400`(비밀번호는 암호화 없이 보내지 않는다). 주소·이름은 한 줄·한 주소만, `caPem`은 인증서(PEM)만(개인 키가 들어 있으면 `400`). DELETE는 `{version, reason}`, 저장된 것이 없으면 `404`. 변경(PUT·DELETE)은 **사유 필수**(1~500자)와 최근 비밀번호 재확인, 낡은 `version`은 `409 version_conflict`. 저장하면 `testedAt`이 지워져 시험 발송에 성공해야 `available`이 된다. 감사 `settings.mail_create`·`settings.mail_update`(바뀐 항목 **이름**·암호화 방식·사유)·`settings.mail_delete`(사유)는 같은 트랜잭션이며 주소·계정·비밀번호 값은 남기지 않는다 |
| POST `/settings/mail/test` | 저장된 연결로 시험 메일 한 통을 보낸다. 본문 `{version, to}`(받는 주소 한 개, 저장·기록하지 않는다). 시스템 관리자, 최근 재확인, 저장 안 됨 `409 mail_not_configured`, 낡은 `version` `409`, 직전 시험 10초 안 `429 too_many_attempts`. 응답은 항상 `200 {ok, failure?, settings}`이고 실패 `failure`는 `connect_failed`·`timeout`·`tls_failed`·`auth_failed`·`rejected`·`send_failed` 가운데 하나뿐이며 메일 서버가 돌려준 글은 담지 않는다. 성공하면 그 `version`에만 `testedAt`이 찍힌다. 감사 `settings.mail_test`(결과와 실패 코드) |
| GET·PUT `/settings/inactivity` | 미접속 비활성화 기간 `{version, days, reason}`. 시스템 관리자, 변경은 비밀번호 재확인. 감사 `settings.inactivity_update` |
| POST `/groups/{id}/disable` · `/enable` | 그룹 비활성화·활성화 `{version, reason}`. 시스템·사용자 관리자 |
| POST `/skills/{id}/disable` · `/enable` | 스킬 비활성화·활성화 `{version, reason}`. 시스템·스킬 관리자 |
| POST `/users/bulk-approve` | 일괄 승인 (`items:[{userId, version}]`, 건별 결과 반환) |
| DELETE `/users/{id}` | 삭제(자산 이관 대상 또는 폐기 선택 포함). 대기 중인 계정 폐기 신청은 승인으로 닫는다 |
| POST `/users/{id}/deletion-requests/{requestId}/approve` | 계정 폐기 신청 승인 `{version, assetDisposition, transferToUserId?, reason?}`(`version`은 신청의 값). 시스템 관리자, 비밀번호 재확인. 계정 삭제와 같은 처리, 감사 `user.delete_approve` ([ADR-0027](adr/0027-user-account-deletion-request.md)) |
| POST `/users/{id}/deletion-requests/{requestId}/reject` | 계정 폐기 신청 반려 `{version, reason}`(사유 필수). 시스템 관리자. 감사 `user.delete_reject`, 신청자 알림 `user.deletion_rejected` |
| POST `/users/{id}/skill-access` | 스킬 사용 권한 변경 `{version, allowed, reason?}`. 끌 때(`allowed:false`)는 사유 필수(1~500자). 응답 200 |
| POST `/users/{id}/password-reset` | 24시간 유효한 임시 비밀번호 1회 표시(콘솔은 팝업으로 보여 주고 저장하지 않는다), 변경 강제, 세션 폐기 |
| POST `/users/{id}/two-factor/reset` | 2차 인증 기기 등록을 지운다 `{reason}`(사유 필수 1~500자). 대기 중인 숫자 요청과 기기 초기화 요청을 끝내고 틀린 횟수 잠금을 풀며, 이 계정의 앱 세션을 모두 끝낸다(비밀번호는 그대로). 감사에 `via: "direct"`. 시스템·사용자 관리자, 최근 비밀번호 재확인. 자기 계정은 불가, 관리자 역할·대리 승인 지정·그룹 리더 계정은 시스템 관리자만(다른 계정 변경과 같은 규칙). 감사 `two_factor.device_reset`. 사용자 상세(`twoFactorDevice`)에는 기기 이름·등록일·마지막 사용·승인 잠금 만료만 보이고 기기 ID는 어디에도 없다([ADR-0049](adr/0049-app-number-matching-second-factor.md)) |
| GET `/users/device-reset-requests?q=&from=&to=&cursor=` | 대기 중인 기기 초기화 요청(최신 순). 항목마다 사유, 요청 시각, 등록 기기 이름·등록일, 요청한 사용자(`/users` 항목). 시스템·사용자 관리자와 사용자 대리 승인자 |
| GET `/users/recovery-requests?q=&from=&to=&cursor=` | 대기 중인 찾기 요청(최신 순, 관리자 중개, ADR-0053). 항목은 `kind`(`PASSWORD`·`LOGIN_ID`), 요청한 계정(`loginId`, `name`, `department`), `requestedAt`, `accountIsProtected`(그룹장·대리 승인자 계정). 시스템 관리자와 사용자 관리자만 보며 대리 승인자는 `403` |
| POST `/users/recovery-requests/{requestId}/approve` · `/reject` | `{version, reason?}`. 승인은 최근 재확인 필요, 반려는 사유 필수. 승인은 200 `{kind, temporaryPassword?, expiresAt?, loginId?}`로 승인자에게 **한 번** 결과를 주고(`no-store`) 서버는 신청자에게 보내지 않는다. 비밀번호 요청은 관리자 초기화와 같은 효과(임시 비밀번호 24시간, 변경 강제, 모든 세션 종료)를 같은 트랜잭션에서 내고, 아이디 요청은 계정을 바꾸지 않는다. 반려는 204. 처리된 요청이거나 그 사이 계정이 비활성이 됐거나 관리자 역할을 받았으면 `409 recovery_request_closed`, 자기 계정은 `403 self_action_forbidden`, 그룹장·대리 승인자 계정은 시스템 관리자만(`403 privilege_escalation_forbidden`). 감사 `user.recovery_request_approved`·`_rejected`(값 없음)와, 비밀번호 승인에는 `user.password_reset`(`via: recovery_request`) |
| POST `/users/device-reset-requests/{requestId}/approve` · `/reject` | `{version, reason?}`. 승인은 최근 재확인 필요, 반려는 사유 필수. 응답 204, 처리된 요청은 `409 device_reset_request_closed`. 자기 계정의 요청은 `403 self_action_forbidden`이고, 관리자 역할이 있는 계정의 요청은 시스템 관리자만 결정한다(사용자 관리자·대리 승인자는 `403 privilege_escalation_forbidden`). 목록 항목의 `requesterIsAdmin`이 이를 알려 화면이 버튼을 막는다. 승인은 기기를 지우고 대기 중인 숫자 요청을 끝내며 앱 세션을 모두 끝낸다. 감사 `two_factor.device_reset`(`via: "request"`)·`two_factor.device_reset_rejected`. 요청한 사람이 같은 `deviceId`로 로그인하면 `details.resetRequest`로 상태와 반려 사유를 본다([ADR-0050](adr/0050-device-required-for-app-sign-in.md)) |
| POST `/users/{id}/unlock` | 잠금 해제 |
| DELETE `/users/{id}/sessions[/{sessionId}]` | 강제 로그아웃 |
| PUT `/users/{id}/roles` | 관리자 역할 |
| GET `/delegates` | 유효한 대리 지정 목록. 시스템 관리자 |
| POST `/delegates` | 대리자 지정 `{kind: user\|skill, loginId, expiresAt?}`. 시스템 관리자, 재확인 필요 |
| DELETE `/delegates/{delegateId}` | 대리 해제. 시스템 관리자, 재확인 필요 |
| GET `/secret-scan/rules` | 필터 규칙 목록, `rulesVersion`, `maxRules`. 시스템 관리자·스킬 관리자 |
| POST `/secret-scan/rules` · PATCH·DELETE `/secret-scan/rules/{id}` | 사용자 정의 규칙 추가·변경·삭제, 내장 규칙은 동작·허용 목록만 변경. 시스템 관리자, 사유·재확인 필요 |
| POST `/secret-scan/test` | 저장하지 않은 패턴도 샘플로 시험(위치만 반환, 샘플은 저장·기록 안 함). 시스템 관리자·스킬 관리자 |
| GET `/skills?q=&status=&cursor=` · GET `/skills/{id}` | 스킬 목록·상세. 목록 응답의 `total`은 조건에 맞는 전체 건수 |
| GET `/skills/summary` | 스킬 화면 요약: 삭제되지 않은 스킬의 `total`, 승인 버전이 있는 `approved`, 전체 `versions`, `blockedVersions`. 목록의 필터·페이지와 무관 |
| GET `/skills/{id}/versions/{versionId}/files` | 스킬 파일·스크립트 평문 열람 (감사 로그 기록) |
| POST `/skills/{id}/versions/{versionId}/block` · `/unblock` | 버전 차단·해제 |
| PATCH `/skills/{id}/owner` · DELETE `/skills/{id}` | 소유자 변경·관리자 직접 폐기(사유, 재확인 필요). 직접 폐기하면 열려 있던 폐기 요청은 `APPROVED`로 닫힌다 |
| GET `/approvals/summary` | 대기 건수 `{pendingUsers?, pendingSkills?, pendingSkillDeletions?, pendingUserDeletions?}`. 권한이 없는 항목은 생략(대리자에게 `pendingSkillDeletions`는 없고, `pendingUserDeletions`는 시스템 관리자에게만 있다). 사용자 결재 배지는 `pendingUsers + pendingUserDeletions` |
| GET `/approvals/skills?q=&kind=&from=&to=&cursor=` | 대기 중인 스킬 공유 요청(최신 순). `q`는 번들 이름 또는 소유자 아이디, `kind`는 `new_skill`·`new_version`, `from`·`to`는 요청 시각. 항목에 게시자, 기여 여부(`isContribution`), 기준 버전과 최신 승인 버전(`baseOutdated`), 설명이 있다 |
| GET `/approvals/skill-deletions?q=&from=&to=&cursor=` | 대기 중인 폐기 요청(최신 순). `q`는 번들 이름 또는 소유자 아이디. 시스템 관리자·스킬 관리자 |
| GET `/approvals/user-deletions?q=&from=&to=&cursor=` | 대기 중인 계정 폐기 신청(최신 순). `q`는 아이디 또는 이름. 항목마다 사유, 계정 상태, 관리자 역할, 소유 스킬·아티팩트 수. 시스템 관리자만 |
| GET `/approvals/skill-queue?q=&from=&to=&cursor=` | 스킬 결재 `구분: 전체`(이슈 #61): 공유 요청과 폐기 요청을 요청 시각 최신 순으로 합친 목록. 항목은 `kind`(`VERSION`·`DELETION`), `requestedAt`, 그리고 `versionRequest`(`/approvals/skills` 항목) 또는 `deletionRequest`(`/approvals/skill-deletions` 항목) 하나. `total`은 두 종류의 합. 폐기 요청은 시스템 관리자·스킬 관리자에게만 들어가고, 스킬 대리 승인자는 공유 요청만 받는다 |
| GET `/approvals/user-queue?q=&from=&to=&cursor=` | 사용자 결재 `구분: 전체`(이슈 #61): 가입 신청·재신청과 계정 폐기 신청을 최신 순으로 합친 목록. 항목은 `kind`(`SIGNUP`·`DELETION`·`DEVICE_RESET`·`RECOVERY`), `requestedAt`(가입 신청은 가입 시각), 그리고 `user`(`/users` 항목), `deletionRequest`(`/approvals/user-deletions` 항목) `deviceResetRequest`(`/users/device-reset-requests` 항목) 또는 `recoveryRequest`(`/users/recovery-requests` 항목) 하나. 계정 폐기 신청은 시스템 관리자에게만 들어가고, 사용자 관리자는 가입 신청·기기 초기화 요청·찾기 요청을, 사용자 대리 승인자는 가입 신청과 기기 초기화 요청을 받는다. 요약 `GET /approvals/summary`에 `pendingDeviceResets`가 있고, 시스템·사용자 관리자에게는 `pendingRecoveryRequests`도 있다(찾기 요청은 대리 승인자에게 보이지 않는다) |
| POST `/skills/{id}/deletion-requests/{requestId}/approve` | 폐기 요청 승인 `{version, reason?}`. 재확인 필요. 스킬을 폐기한다(관리자 직접 폐기와 같은 처리) |
| POST `/skills/{id}/deletion-requests/{requestId}/reject` | 폐기 요청 반려 `{version, reason}` |
| POST `/skills/{id}/versions/{versionId}/approve` | 승인 `{version, scope?}`. `scope`는 현재 `org`(범위 지정 없음, 기본값)만 허용 |
| POST `/skills/bulk-approve` | 일괄 승인 (`items:[{skillId, versionId, version}]`, 50건까지, 범위 `org`, 건별 결과 반환, 감사 `skill.version_bulk_approve`. [ADR-0025](adr/0025-skill-bulk-approval.md)) |
| POST `/skills/deletion-requests/bulk-approve` | 스킬 폐기 요청 일괄 승인 (`items:[{skillId, requestId, version}]`, 50건까지, 최근 재확인 필요, 건별 결과 `{skillId, requestId, ok, errorCode?}`, 감사 `skill.delete_bulk_approve`). 시스템 관리자·스킬 관리자. [ADR-0028](adr/0028-bulk-approval-of-deletion-requests.md) |
| POST `/users/deletion-requests/bulk-approve` | 계정 폐기 신청 일괄 승인 (`items:[{userId, requestId, version}]`, 50건까지, 최근 재확인 필요, 소유 스킬·아티팩트는 함께 폐기, 본인 계정은 건별 `self_action_forbidden`, 감사 `user.delete_bulk_approve`). 시스템 관리자만. [ADR-0028](adr/0028-bulk-approval-of-deletion-requests.md) |
| POST `/skills/{id}/versions/{versionId}/reject` | 반려 `{version, reason}` |
| GET `/approvals/history?targetType=&action=&q=&from=&to=&cursor=` | 처리 이력 목록. `targetType`은 `user`, `skill` |
| GET `/approvals/history/{targetType}/{targetId}` | 대상 하나의 전체 흐름. 공통 필드에 `user` 또는 `skill` 정보를 담는다. 신청 내용의 이메일·전화번호는 가린 값만 담는다. 사용자 흐름의 `entries[]`에는 감사 로그에서 읽은 기기 단계(`DEVICE_REGISTERED`·`DEVICE_RELEASED`·`DEVICE_RESET_DIRECT`, 사유는 직접 초기화만, 기기 이름·ID 없음)가 시간 순으로 섞여 있고 처리 이력 목록에는 나오지 않는다(요청을 거친 초기화는 `DEVICE_RESET_APPROVED`로 나온다). 사용자 흐름에는 `profileChanges[]`(`{id, createdAt, fields[], actorId?, actorLoginId?, actorName?}`, 오래된 순, 비면 생략)가 함께 온다. 본인 또는 관리자가 이름·이메일·전화번호·부서를 바꾼 기록(`audit_logs`의 `admin.account.update`·`user.update`, 성공만)이며 바뀐 항목 이름만 담고 값은 담지 않는다. 결재 단계가 아니므로 `entries`·목록·필터·삭제 대상에는 들어가지 않고, 처리 이력을 지워도 남는다([ADR-0034](adr/0034-profile-changes-in-the-users-flow.md)) |
| POST `/approvals/history/user/{userId}/applications/{requestId}/contact` | 신청 내용 하나의 이메일·전화번호 전체 값. 감사 `user.contact_view`(`{source:"application", requestId}`). 사용자 처리 이력을 읽을 수 있는 사람(감사자, 사용자 승인 대리자 포함), CSRF 필요 |
| DELETE `/approvals/history/{targetType}/{targetId}` | 대상의 처리 이력 삭제 `{version, reason}`(사유 1~500자). 시스템 관리자, 재확인 필요. `version`은 상세 응답의 값 |
| GET·PUT `/settings` | 정책. `signupEnabled`, `maxPendingSignups`, `autoDeleteEnabled`(기본 `true`), `userApprovalRetentionDays`·`skillApprovalRetentionDays`(기본 `90`), `readNotificationRetentionDays`(기본 `30`), `unreadNotificationRetentionDays`(기본 `90`)를 담는다. 모든 기간은 1~365일의 정수이고 범위를 벗어나면 `400 validation_error`다. PUT은 모든 필드가 필요하다. 약관은 담지 않는다([ADR-0029](adr/0029-terms-versions.md)) |
| GET `/terms` | 약관 버전 목록(시스템 관리자). 배포 중인 약관, 배포 전(작성 최신 순), 이력(배포 순번 내림차순). 각 항목: `id`, `version`, `text`, `seq?`, `status`(`UNPUBLISHED`·`PUBLISHED`·`RETIRED`), `createdAt`, `createdByLoginId?`, `createdByName?`, `updatedAt`, `publishedAt?`, `retiredAt?`, `revision` |
| POST `/terms` | 약관 추가 `{version, text}`. 배포 전 상태로 저장. 이름은 대소문자 무시 중복 불가(`409 terms_version_exists`). 감사 `terms.create` |
| PATCH `/terms/{id}` | 배포 전 약관 편집 `{version, text, revision}`. 배포한 약관은 `409 terms_not_editable`. 감사 `terms.update`(이전·새 이름, 본문 변경 여부) |
| POST `/terms/{id}/publish` | 배포 `{revision}`. 같은 트랜잭션에서 배포 순번 `seq`(최대값 + 1)를 부여하고 배포 중이던 약관을 이력으로 옮긴다. 배포 전 약관만 가능(`409 terms_not_publishable`). 감사 `terms.publish` |
| DELETE `/terms/{id}` | 삭제 `{revision, reason}`. 배포 전·이력 약관만 가능, 배포 중이면 `409 terms_published`. 감사 `terms.delete`. 동의 기록의 본문 사본은 남는다 |
| GET `/audit-logs?actor=&target=&outcome=&q=&from=&to=&cursor=` | 감사 로그. `outcome`은 `success`(성공) 또는 `other`(성공 외), `q`는 행위자 아이디 또는 대상 ID. 시각 조건은 `YYYY-MM-DDTHH:MM:SSZ` 형식만 받는다 |
| GET `/system/status` | 용량, 서버 버전, 백업 상태, 마스터 키 상태 |

상태·정보를 바꾸는 요청은 모두 `version`을, 반려·철회·삭제·버전 차단은 `reason`도 포함한다. 약관은 이름이 `version`이므로 잠금 값을 `revision`이라 부른다.

#### 약관 버전

- 서버의 최초 약관은 `2026-12-17-v1`(콘텐츠 무단 복제·재배포 금지와 개인정보 수집·이용 안내)이다. 손대지 않은 이전 기본 약관이 배포 중인 설치만 업그레이드 때 교체하며, 문구는 법률 판단이 필요한 표현을 뺀 일반 안내이며 법률 자문이 아니므로, 고객사 법무 확인은 권장 사항이다([ADR-0048](adr/0048-default-terms.md)).
- 상태는 한 방향이다: 배포 전 → 배포 중 → 이력. 이력 약관은 다시 배포할 수 없다. 같은 내용을 다시 내보내려면 새 약관을 추가한다(복사 기능은 없다).
- 배포 순번 `seq`는 배포하는 순간 부여한다. 배포 전에는 번호가 없어서, 약관을 여러 개 저장해 두고 어떤 순서로 배포해도 번호가 배포된 순서와 일치한다. 이름은 순서와 무관하다.
- 배포 전 약관만 이름과 본문을 편집할 수 있다. 한 번이라도 배포한 약관은 고치지 못하므로, 동의한 사용자가 본 본문은 바뀌지 않는다.
- 배포 중인 약관은 항상 하나다. 삭제할 수 없고, 다른 약관을 배포하면 이력으로 옮겨진다.
- 새 약관을 배포해도 이미 동의한 사용자에게 재동의를 요구하지 않는다. 가입 중이던 사용자는 `terms_version_mismatch`로 약관을 다시 받는다.

승인 API의 세부 규칙:

- 스킬 대기 목록·승인·반려는 시스템 관리자와 스킬 관리자, 스킬 승인 대리자가 호출한다. 폐기 요청 목록·승인·반려는 시스템 관리자와 스킬 관리자만 호출한다. 상태와 전이 규칙은 [content-sharing.md](content-sharing.md) 3장과 [skill-registry-design.md](skill-registry-design.md) 3장·5.8.
- 폐기 요청의 `version`은 요청 행의 잠금 값이다. 이미 반려·취소된 요청은 `409 deletion_request_closed`, 승인되어 스킬이 폐기된 뒤에는 `404`다.
- 처리 이력은 역할에 허용된 대상만 반환한다. `targetType`을 생략하면 허용된 대상만 합쳐 반환하고, 허용되지 않은 대상을 지정하면 403이다.
- 목록의 `action` 필터는 관리자 처리(와 자동 반려)만 받는다. 가입 신청·재신청, 요청 취소, 폐기 요청, 폐기 요청 취소, 게시자 삭제는 상세 흐름에만 나온다.
- `from`·`to`는 저장 형식과 같은 `YYYY-MM-DDTHH:MM:SSZ`만 받는다.
- `approvals/summary`는 콘솔이 주기적으로(기본 60초) 조회하므로 **유휴 만료를 연장하지 않는다.**

스킬 API의 세부 규칙:

- 시스템 관리자와 스킬 관리자만 호출할 수 있다.
- `version`은 대상 행의 잠금 값이다(차단·해제는 스킬 버전, 소유자 변경·삭제는 스킬, 폐기 요청 결정은 요청). 새 버전 게시와 사용자 삭제의 자산 처리도 스킬의 값을 올린다.
- 파일 열람은 `?skill=&path=`로 파일 하나씩 요청한다. 감사 기록을 저장하지 못하면 평문을 반환하지 않으며, 바이너리는 내용 없이 해시만 반환한다.
- 소유자 변경은 `{version, ownerLoginId}`이며 대상은 `ACTIVE` 사용자다. 스킬 관리자가 사용자 목록 권한 없이 지정할 수 있게 아이디를 받는다.
- 스킬 삭제는 최근 비밀번호 재확인이 필요하다.
- 공유 링크 조회·폐기 API(`/skill-shares*`)와 콘솔 `공유 링크` 메뉴는 없앴다([ADR-0022](adr/0022-remove-skill-share-links.md)). 지난 링크의 기록은 감사 로그에서 본다.

## 10. 데이터 모델

`architecture.md` 5장의 `users`, `sessions`를 다음으로 대체한다.

| 테이블 | 주요 컬럼 |
|---|---|
| `users` | id, login_id(유일), password_hash, name, department?, contact_sealed?(이메일·전화번호를 함께 암호화한 값, [ADR-0026](adr/0026-signup-email-and-phone.md)), purpose, status, version, must_change_password, temp_password_expires_at, failed_count, locked_until, approved_by, approved_at, last_login_at, created_at, deleted_at, skill_access_revoked_at?, skill_access_revoked_reason? |
| `user_status_history` | user_id, from, to, reason, actor_id, at (추가만 가능. 보존 기간 삭제와 이력 삭제만 예외) |
| `user_deletion_requests` | id, user_id, reason, status(`PENDING`·`APPROVED`·`REJECTED`·`WITHDRAWN`), decided_by?, decision_reason?, created_at, decided_at?, closed_at?, version. 계정마다 대기 중인 신청 하나. 처리 이력의 폐기 신청·반려·취소 단계는 이 행에서 만든다([ADR-0027](adr/0027-user-account-deletion-request.md)) |
| `user_reactivation_requests` | id, user_id, reason, status(`PENDING`·`APPROVED`·`REJECTED`·`WITHDRAWN`), decided_by?, decision_reason?, created_at, decided_at?, closed_at?, version. 계정마다 대기 중인 요청 하나. `users`에는 `revoked_reason`(`ADMIN`·`INACTIVITY`)과 `last_active_at`을 더했다([ADR-0047](adr/0047-active-inactive-discarded-states.md)) |
| `user_skill_access_history` | user_id, action(`SKILL_ACCESS_REVOKED`·`SKILL_ACCESS_GRANTED`), reason, actor_id, at (추가만 가능. 이력 삭제와 가입 신청 삭제만 예외) |
| `signup_applications` | history_id(가입 신청·재신청 단계의 `user_status_history.id`), user_id, name, department?, contact_sealed?(그 신청의 이메일·전화번호, 암호화), purpose, created_at (추가만 가능. 이력 삭제, 가입 신청 삭제, 계정 삭제 때 지운다. [ADR-0016](adr/0016-signup-submissions-in-decision-history.md)) |
| `terms_versions` | id, version(이름, 대소문자 무시 유일), text, seq?(배포 순번, 배포할 때 부여), revision, created_by?, created_at, updated_at, published_at?, retired_at?. 배포 전(`published_at` 없음)·배포 중(`published_at`만)·이력(둘 다). 배포 중인 행은 하나만 둘 수 있다([ADR-0029](adr/0029-terms-versions.md)) |
| `user_consents` | user_id, terms_version, terms_text?(동의한 약관 본문 사본. 사본 보관 전 기록은 동의 버전이 그때의 현재 버전일 때만 채움), agreed_at |
| `two_factor_devices` | user_id(유일), device_hash(SHA-256), name, failed_count, locked_until?, registered_at, last_used_at?. 계정당 1행이며 계정을 삭제하면 함께 지운다. 세션·로그인과 무관하다([ADR-0049](adr/0049-app-number-matching-second-factor.md)) |
| `device_registration_tokens` | id, user_id, token_hash(SHA-256, 유일), created_at, expires_at(10분), used_at?. 로그인 중 기기 등록·초기화 요청에만 쓰는 일회용 토큰. 계정을 삭제하면 함께 지운다([ADR-0050](adr/0050-device-required-for-app-sign-in.md)) |
| `device_reset_requests` | id, user_id, reason, device_name, device_registered_at, status(`PENDING`·`APPROVED`·`REJECTED`·`WITHDRAWN`), decided_by?, decision_reason?, created_at, decided_at?, closed_at?, version. 계정마다 대기 중인 요청 하나(부분 유일 인덱스). 결정된 요청은 사용자 결재 보존 기간이 지나면 지운다 |
| `two_factor_challenges` | id, user_id?(가짜 요청은 없음), purpose(`profile_change`·`password_recovery`·`login_id_recovery`), summary_fields?(바뀔 항목 이름), code_hmac, secret_hash, action_digest?, status, wrong_count, created_at, expires_at, approved_at?. 숫자 원문은 저장하지 않는다. 알림과 별개이며 만료 10분 뒤 지운다 |
| `policies`의 `two_factor_methods` 항목 | 방법별 켜짐(`{"app":true}`, 키는 `app`·`sms`·`email`로 고정하되 지금은 `app`만 쓴다)과 `version`. 별도 표가 아니라 다른 운영 설정과 같은 `policies` 행이며 `설정 > 인증`이 바꾼다. `two_factor_challenges`에는 `method` 열이 있다 |
| `mail_settings` | 항상 한 행(`id = 1`): host?, port?, security?(`TLS`·`STARTTLS`·`NONE`), username?, password_sealed?(암호화, 행 고정 AAD), from_address?, from_name?, ca_pem?, version, tested_at?, updated_by?, updated_at?. `host`가 없으면 "연결 안 됨". 삭제해도 행은 남고 `version`만 증가한다. 백업·복원에 함께 들어간다([ADR-0051](adr/0051-mail-smtp-connection.md)) |
| `mail_outbox` | 보낼 메일 대기열([ADR-0054](adr/0054-mail-queue-and-email-verification.md), 마이그레이션 0036): id, kind(`EMAIL_VERIFICATION`), user_id?, recipient_mac(주소의 키 해시, 주소별 발송 수 세기용), message_sealed?(주소·코드를 함께 암호화, 행 고정 AAD, **끝나면 NULL**), status(`QUEUED`·`SENDING`·`SENT`·`FAILED`), attempts, next_attempt_at, expires_at, created_at, finished_at?, failure?(고정 코드). 끝난 행은 30일 뒤 지운다 |
| `email_verifications` | 계정마다 최대 한 행: user_id, code_mac(코드의 키 해시), address_mac(코드를 보낸 주소의 키 해시), outbox_id?, wrong_count, created_at, expires_at. 5번 틀리면 지운다 |
| `users`의 `email_verified_mac`·`email_verified_at` | 인증된 주소를 계정과 함께 키 해시한 값과 시각. 지금 등록된 주소의 해시와 같을 때만 "인증됨"이며, 주소가 바뀌면 저절로 인증되지 않은 것이 된다 |
| `admin_roles` | user_id, role, granted_by, granted_at |
| `approval_delegates` | id, user_id, kind(`user`·`skill`), expires_at?, granted_by, granted_at. 사용자·종류마다 하나 |
| `app_sessions` | id, user_id, access_hash, refresh_hash, family_id, expires_at, revoked_at, revoke_reason |
| `password_change_tokens` | id, user_id, token_hash, expires_at, used_at |
| `admin_sessions` | id, user_id, token_hash, csrf_hash, reauth_at, expires_at |
| `reserved_login_ids` | login_id_hmac, deleted_at |

스킬 공유 범위의 기본값은 지정 없음(`org`)이며 모든 승인 사용자가 접근한다. 범위를 좁히는 사용자 그룹은 관리자가 서버에서 정하며, 한 사용자가 여러 그룹에 속할 수 있다. 세부는 추후 정한다([architecture.md](architecture.md) D20). 가입 때 적은 부서는 그룹과 관계없다. 스킬 처리 이력 테이블은 [architecture.md](architecture.md) 5장의 `skill_review_history`다.

## 11. 보안

| 위협 | 대응 |
|---|---|
| 비밀번호 유출 | Argon2id + 사용자별 salt. 매개변수를 해시와 함께 저장 |
| 무차별 대입 | 앱 로그인·`signups/resubmit`은 아이디별 5회 실패 시 15분 잠금. 열린 입구는 주소별 제한을 더한다: 앱·콘솔 로그인은 **실패만** 세어 주소당 10분에 50회, 콘솔 로그인에는 계정 잠금이 없다(관리자를 일부러 잠가 두는 공격을 막기 위해, ADR-0052). 한도에 걸리면 비밀번호 해시 전에 `429 too_many_attempts`(`Retry-After`) |
| 콘솔 현재 비밀번호 확인 | 본인 정보 변경·비밀번호 변경·`reauth`는 계정별로 연속 5회 틀리면 15분 잠금(옳은 비밀번호도 `429`). 세션은 끝내지 않고 앱 로그인 잠금과 따로 센다. 콘솔 로그인에는 잠금이 없다 (ADR-0033) |
| 프록시 헤더 IP 스푸핑 | `SYNAPSE_LAB_TRUSTED_PROXIES`(기본 loopback, 비우면 없음)에 든 프록시가 보낸 요청에서만 `X-Forwarded-For`를 읽는다. 헤더 안에서는 신뢰 목록에 없는 가장 오른쪽 주소를 쓰고, 목록 밖에서 온 헤더는 무시하며 10분에 한 번 경고한다. `설정 > 서버 정보`에 신뢰 목록과 무시된 헤더가 있었는지 표시한다. IPv6는 /64 단위로 센다 |
| 잠금을 악용한 업무 방해 | 잠금은 로그인에만 적용하고 기존 세션은 유지 |
| 대량 가입 신청 | 가입: 주소당 10분에 5회·아이디당 1시간에 5회·전체 1시간에 600회, 재신청: 10분 10회·1시간 10회·1시간 600회(모든 호출을 세고 어떤 조회보다 먼저 검사해 아이디 존재 여부와 무관하게 같은 `429`). 대기 건수 상한, 가입 접수 중지. 횟수는 서버 메모리에 두어 재시작하면 지워지고, 전체 한도에 처음 걸릴 때만 감사 로그 `entry.limit_reached`(값 없음) 1건 |
| 신청 내용을 이용한 관리자 XSS | 콘솔은 일반 텍스트로만 출력, CSP 적용 |
| 토큰 탈취 | 액세스 10분, refresh 회전, 재사용 감지 시 해당 family 폐기. 저장은 해시만 |
| 감사 로그의 비밀 노출 | 비밀번호·토큰·임시 비밀번호는 기록 금지. 이메일·전화번호도 값은 남기지 않고 변경·열람 사실만 남긴다 |
| 연락처(이메일·전화번호) 유출 | 값마다 새 키로 AES-256-GCM 암호화해 저장하고 키는 마스터 키로 감싼다. 행 ID를 연관 데이터로 묶어 다른 행으로 옮기면 열리지 않는다. 콘솔 응답에는 가린 값만 담고, 전체 값은 열람 API로만 주며 열람마다 감사 로그를 남긴다([ADR-0026](adr/0026-signup-email-and-phone.md)) |
| 응답의 캐시 저장 | 모든 `/admin/api/*`, `/v1/synapse-lab/*` 응답에 `Cache-Control: no-store` |
| 오류 응답의 입력값 노출 | 읽을 수 없는 본문도 `{code, message}`로 답하고 보낸 값을 되풀이하지 않는다 |
| 서버 위장 | TLS 인증서 검증 |
| 장기 보관 | 반려·미처리 신청과 반려·취소된 스킬 버전은 기본 90일 뒤 삭제(설정에서 끄거나 사용자·스킬별 기간 변경, 사용자 알림 기간도 따로 설정, 9장) |
| 도난 비밀번호로 다른 PC에서 로그인 | 기기 등록이 필수인 동안 로그인·갱신은 등록된 PC의 `deviceId`가 있어야 한다(해시만 저장). 다른 PC는 `device_mismatch`이고 복사한 refresh 토큰은 거기서 쓸 수 없다. 기기 교체는 사유를 적은 요청을 관리자·대리 승인자가 결재하며 감사에 남는다. 액세스 토큰(10분)은 기기에 묶지 않는다 |
| 도난 비밀번호로 2차 인증 승인 | 승인은 액세스 토큰과 등록된 기기의 `deviceId`가 함께 맞아야 한다(해시만 저장). 기기는 계정당 1대이며 비밀번호만으로 덮어쓸 수 없고 관리자만 초기화한다. 숫자 3번 오답 시 요청 폐기, 연속 5번 오답 시 15분 잠금(앱 로그인·콘솔 확인 잠금과 따로 센다) |
| 찾기 화면으로 계정·기기·승인 여부 탐색 | 열린 화면에는 항상 같은 모양의 숫자와 [인증 완료 확인]이 나오고(승인할 수 없는 입력은 가짜 요청), "대기"와 "만료"만 알려 준다. 거부·실패·잠금도 `expired`로만 보인다 |
| 문제 사용자의 스킬 반출 | 스킬 사용 권한을 꺼 새 요청을 거부, 내려받기마다 감사 로그. 이미 받은 평문은 회수할 수 없음([ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md)) |
| 대리 권한의 남용·확대 | 승인 전용 API만 허용, 지정·해제는 시스템 관리자와 재확인, 대리자 계정은 사용자 관리자가 변경 불가, 모든 처리를 처리자와 함께 기록([ADR-0009](adr/0009-deputy-approvers.md)) |

서버가 사내망이나 VPN에서만 접속된다고 가정하지 않는다([architecture.md](architecture.md) 7장). 찾기 요청 접수(ADR-0044 결정 6)의 한도(주소 1시간 5회·아이디 하루 3회·전체 하루 200회 초안)는 그 기능을 만들 때 확정한다.

## 12. 인수 기준

1·2·4~8번, 11~14번과 17~20번은 서버 항목이라 시험 클라이언트로 확인한다. 3·9·10번은 연계 버전이 준비된 뒤 확인한다.

1. 승인 전 계정은 올바른 비밀번호로도 토큰을 받지 못한다.
2. 철회 직후 같은 액세스 토큰의 다음 스킬 API 요청이 거부된다.
3. 온라인 상태의 연계 버전은 철회 후 60초 안팎에 잠긴다.
4. 부서·이름을 변경해도 로그인 상태와 스킬 소유권이 유지된다.
5. 삭제된 사용자의 아이디로 다시 가입할 수 없고, 스킬은 선택한 대로 이관·폐기된다.
6. 같은 신청을 두 관리자가 동시에 처리하면 한 명만 성공한다.
7. 마지막 시스템 관리자와 자기 계정은 철회·삭제할 수 없다.
8. 앱 토큰으로 관리 API를 호출하면 거부된다.
9. 연계 버전의 CLI, 서버 실행, 자동화, 모바일 등 모든 진입점에서 미승인 사용자는 실행할 수 없다.
10. 철회를 확인한 PC에는 내려받은 스킬·아티팩트의 캐시와 평문이 남지 않는다.
11. 스킬 사용 권한을 끈 사용자는 스킬 API 전체에서 `403 skill_access_denied`를 받고, 켜면 곧바로 복구된다. 다른 사용자와 로그인·아티팩트는 영향이 없다.
12. 권한은 사유(끌 때)와 함께 감사 로그와 같은 트랜잭션으로 저장되고, 자기 계정·관리자 역할 계정(사용자 관리자가 변경하는 경우)·`ACTIVE`가 아닌 계정은 변경할 수 없다.
13. 철회 후 재승인, 비밀번호 초기화를 거쳐도 꺼진 권한이 유지된다.
14. 사용자가 사유와 함께 계정 폐기를 신청하면 승인 전까지 계정을 그대로 쓰고 취소할 수 있다. 시스템 관리자만 승인·반려하며(대리자·사용자 관리자·본인 불가), 승인은 직접 삭제와 같이 계정을 지우고 반려는 사유를 신청자에게 알린다.
15. 정한 기간 동안 쓰지 않은 계정은 비활성화되어 토큰을 받지 못하고, 토큰을 갱신하며 쓰는 계정은 비활성화되지 않는다. 마지막 시스템 관리자와 그룹 리더는 남는다.
16. 장기 미접속으로 비활성화된 계정은 활성화 요청을 보낼 수 있고, 승인 전에는 로그인할 수 없다. 관리자가 비활성화한 계정은 요청할 수 없다.
17. 2차 인증 기기는 계정당 1대이며 비밀번호만으로 덮어쓸 수 없다. 등록하지 않은 계정과 `deviceId`가 다른 세션은 요청을 승인할 수 없다. 관리자 초기화는 사유와 감사 기록을 남기고, 자기 계정과 관리자 역할 계정에는 쓸 수 없다.
18. 2차 인증 요청은 120초 뒤 만료되고, 승인된 뒤에는 한 번만 쓸 수 있다. 숫자를 3번 틀리면 요청이 끝나고, 요청을 다시 받아도 연속 5번 틀리면 15분 동안 승인이 잠긴다. 잠금은 세션을 끝내지 않으며 다른 잠금에 영향이 없다.
19. 비밀번호·아이디 찾기의 첫 응답은 계정이 있든 없든, 기기가 있든 없든 모양이 같고, 거부·실패·잠금은 열린 화면에서 `expired`로만 보인다. 승인되면 임시 비밀번호(세션 모두 폐기, 변경 강제) 또는 아이디를 한 번만 보여 주고, 숫자·비밀·임시 비밀번호는 로그와 감사 기록에 남지 않는다.
20. `설정 > 인증`은 시스템 관리자만 바꿀 수 있고(최근 비밀번호 재확인, 사유와 감사 기록과 같은 트랜잭션, `version` 충돌은 `409`) 끄는 변경은 사유가 필요하다. 끄면 새 요청이 만들어지지 않고 대기 중인 요청이 끝나며, 기기 등록은 남아 다시 켜면 그대로 쓸 수 있다. 끈 동안 `GET /two-factor/device`는 `enabled:false`, 등록은 `403 two_factor_disabled`이고 찾기 화면의 `recoveryChannels`에서 `app`이 빠진다. `available:false`인 방법은 켤 수 없다.
21. 기기 등록이 필수인 동안(기본) 로그인·갱신은 `deviceId`가 필요하고, 기기가 없거나 다르면 `403 device_registration_required`·`device_mismatch`이며 갱신의 거절은 토큰을 돌리지 않는다. 임시 비밀번호의 변경은 `204`이며 기기를 등록하지 못한다. 로그인 중 등록은 일회용 `registrationToken`(10분)으로만 하고, 같은 `deviceId`의 재전송은 `200`이다.
22. 기기 초기화 요청은 사유(1~500자)가 필요하고 계정마다 하나만 대기한다. 시스템·사용자 관리자와 사용자 대리 승인자가 결정하되 자기 계정의 요청은 결정할 수 없고, 관리자 역할이 있는 계정의 요청은 시스템 관리자만 결정한다(운영 시 시스템 관리자 2명 이상 권장). 등록된 기기는 접수 알림을 받고 요청을 철회할 수 있다(ADR-0050 결정 10). 승인(최근 재확인)은 기기와 모든 앱 세션을 지우고, 반려는 사유가 필요하며 요청한 사람에게 보인다. 해제와 직접 초기화도 모든 앱 세션을 끝내고 대기 중인 요청을 거둔다. 모두 감사 기록과 같은 트랜잭션이다.
23. `기기 등록 필수`는 시스템 관리자만 최근 재확인과 함께 바꾸며 끌 때 사유가 필요하다. 끄면 로그인·갱신이 `deviceId`를 보지 않고(무시) 등록 기기는 지우지 않는다. 켜도 열린 세션은 다음 갱신까지 유지된다.
