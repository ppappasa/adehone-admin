# Synapse Lab 연계 버전 연동 규격: 가입과 로그인

**대상은 추후 개발할 Synapse Lab 서버 연계 버전(이하 "클라이언트")이다.** 현재의 로컬 버전은 로그인과 서버 연계가 없으며 이 문서와 무관하다.

- 필드와 형식의 기준: [`contract/openapi.json`](../contract/openapi.json)
- 이 문서: 클라이언트가 지켜야 할 동작과, 계약에 드러나지 않는 서버 동작
- 설계 근거: [user-approval.md](user-approval.md) 3~8장, [architecture.md](architecture.md) 7장
- 확인 기준: `develop`, 2026-12-11(가입 이메일·전화번호 필수 [ADR-0026](adr/0026-signup-email-and-phone.md), 계정 폐기 신청 [ADR-0027](adr/0027-user-account-deletion-request.md)). 2026-12-10에 10장 1·2번 수정을 반영했다. 처음 작성할 때(`fc9847a`, 2026-12-04) 주요 동작을 임시 서버로 확인했고, 이후 바뀐 동작은 계약 시험과 [연계 클라이언트 시뮬레이터](../tools/linked-client-sim/README.md)로 확인한다. 설계문서와 다르거나 보완이 필요한 점은 10장에 모았다.

**가입은 클라이언트가 그리지 않는다.** 클라이언트는 로그인만 하고 관리자 서버의 가입 페이지로 가는 링크를 보여 준다. 링크를 누르면 서버가 주는 가입 웹 폼에서 사용자가 입력하고 승인을 요청한다([ADR-0035](adr/0035-signup-on-a-server-web-form.md)). 그래서 5장은 클라이언트가 구현할 화면이 아니라 **그 웹 폼과 API가 지킬 규칙**이고, 클라이언트가 지킬 것은 3·4장의 상태와 로그인 응답 처리다.

범위는 가입, 로그인, 세션이다. 스킬 API와 클라이언트 동작은 [skill-registry-design.md](skill-registry-design.md)(10장이 클라이언트 개발 기준), 아티팩트 API는 [content-sharing.md](content-sharing.md)를 본다. 스킬과 아티팩트는 서버가 TLS로 평문을 내려주며 클라이언트는 콘텐츠 키를 다루지 않는다([ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md)).

## 1. 설치 시 제공할 값

사용자는 아래 값을 입력하지 않는다. 설치 관리자가 관리형 설정으로 제공한다.

| 값 | 얻는 방법 | 용도 |
|---|---|---|
| 서버 origin (`https://...`) | 설치 환경 | 모든 요청의 대상 |
| 신뢰할 인증서(사설 CA) | 설치 환경 | TLS 검증 |

- 서버는 루프백에서 HTTP만 받는다. 클라이언트는 앞단 프록시가 종단하는 **HTTPS**로만 접속한다.
- origin은 설정값과 정확히 비교하고, 리다이렉트를 따라가지 않는다.
- 서버 origin이 바뀌면 세션과 캐시한 스킬·아티팩트 내용을 폐기한다.
- 서버가 사내망이나 VPN에서만 접속된다고 가정하지 않는다.

## 2. 공통 규약

- 경로 접두사는 `/v1/synapse-lab`, 본문은 JSON(`Content-Type: application/json`)이다.
- 인증이 필요한 요청은 `Authorization: Bearer <accessToken>`을 쓴다. 쿠키는 쓰지 않는다.
- 식별자와 토큰은 불투명 문자열이다. 형식을 해석하지 않는다.

| 값 | 단위·형식 |
|---|---|
| `session.expiresAt` | Unix **밀리초** |
| `me.approvedAt` 등 문자열 시각 | `YYYY-MM-DDTHH:MM:SSZ` |
| `retryAfterSeconds`, `Retry-After`, `nextCheckSeconds` | 초 |

**오류 본문**

```json
{ "code": "account_rejected", "message": "Your signup application was rejected", "details": { "reason": "부서 확인 필요" } }
```

- 분기는 **HTTP 상태와 `code`** 로 한다. `message`는 영어이며 바뀔 수 있으므로 화면 문구는 클라이언트가 `code`로 정한다.
- 서버가 읽을 수 없는 본문도 같은 형식으로 답한다: 깨진 JSON `400 malformed_json`, 필드 누락·형식이 다른 값 `422 invalid_body`, `Content-Type`이 JSON이 아니면 `415 unsupported_media_type`. 오류 본문은 보낸 값을 되풀이하지 않는다([ADR-0026](adr/0026-signup-email-and-phone.md)). 그래도 앞단 프록시가 만든 오류처럼 JSON이 아닌 본문에도 동작해야 한다.
- 모든 응답에 `Cache-Control: no-store`가 붙는다. 클라이언트도 응답을 디스크 캐시에 두지 않는다.

## 3. 전체 흐름

```
[가입]    (클라이언트의 링크 ─▶ 서버의 가입 웹 폼, ADR-0035)
          GET signup-settings ─▶ POST signups ─▶ 202 PENDING
                                              │ 관리자(또는 사용자 승인 대리자)가 콘솔에서 처리
                       ┌──────────────────────┴───────────────┐
                     반려                                    승인
        login → 403 account_rejected(reason)                   │
        POST signups/resubmit → 202 PENDING                    ▼
[로그인]  POST auth/login {loginId, password, deviceId} ─▶ 200 {session}
              ├ 403 password_change_required ─▶ POST auth/password ─▶ 204(세션 없음) ─▶ 다시 로그인
              ├ 403 device_registration_required ─▶ "이 PC 등록" 창 ─▶ POST auth/device ─▶ 201 {session}
              └ 403 device_mismatch ─▶ "등록된 PC가 아님" ─▶ POST auth/device/reset-request ─▶ 202 (관리자 결재)
[사용 중] POST session/status (약 60초마다) ─▶ 계정 상태 확인
          POST auth/refresh (액세스 토큰 만료 전)
[종료]    POST auth/logout
```

승인 결과를 알려 주는 알림 API는 없다. 사용자는 클라이언트에서 로그인을 시도해 `account_pending`(승인 대기) 또는 `account_rejected`(반려 사유)로 확인하고, 클라이언트는 그 문구와 함께 가입 페이지 링크를 보여 준다(반려면 `links.resubmit`의 "다시 신청하기"). 링크에는 아이디·비밀번호·반려 사유를 담지 않는다. 반려 뒤 재신청(`signups/resubmit`)도 그 웹 폼(`/signup/resubmit`)에서 하며, 그 화면에서 아이디와 현재 비밀번호를 다시 입력한다. 아이디가 있는지, 반려됐는지를 비밀번호 없이 알려 주는 조회는 없다([ADR-0044](adr/0044-open-account-pages-and-recovery.md)).

## 4. 계정 상태

| 상태 | 로그인 결과(비밀번호가 맞을 때) | 의미 |
|---|---|---|
| `PENDING` | `403 account_pending` | 승인 대기 |
| `ACTIVE` | `200` | 사용 가능 |
| `REJECTED` | `403 account_rejected`, `details.reason` | 반려. 재신청 가능 |
| `REVOKED`(관리자) | `403 account_revoked` | 비활성화. 관리자만 활성화 |
| `REVOKED`(장기 미접속) | `403 account_dormant`, `details.requestPending`·`rejectionReason` | 오래 사용하지 않아 비활성화. 본인이 활성화 요청(콘솔 로그인 화면) |
| `DELETED` | `401 invalid_credentials` | 삭제. 같은 아이디로 다시 가입 불가 |

비밀번호가 틀리거나 없는 아이디면 상태와 관계없이 `401 invalid_credentials`다. 승인 전에는 어떤 토큰도 발급하지 않는다.

## 5. 가입

### 5.1 `GET /v1/synapse-lab/signup-settings` (인증 없음)

가입 웹 폼의 입력 칸은 이 문서와 계약대로 서버의 웹 페이지가 그린다(클라이언트는 그리지 않는다, [ADR-0035](adr/0035-signup-on-a-server-web-form.md)). 서버는 관리자가 운영 중에 바꾸는 값만 내려 준다([ADR-0015](adr/0015-signup-department-free-text.md)).

```json
{
  "signupEnabled": true,
  "termsVersion": "2026-12-17-v1",
  "termsText": "Synapse Lab 이용 안내 및 개인정보 수집·이용 동의\n\n1. 이용 수칙\n…",
  "links": {
    "signup": "https://admin.example.internal/signup",
    "resubmit": "https://admin.example.internal/signup/resubmit",
    "recoveryPassword": "https://admin.example.internal/recovery/password",
    "recoveryLoginId": "https://admin.example.internal/recovery/login-id"
  },
  "recoveryChannels": ["app"]
}
```

- `signupEnabled`가 `false`면 가입 폼을 열지 않고 접수 중지를 안내한다.
- `links`는 서버의 열린 화면 주소다. `signup`은 새 가입, `resubmit`은 반려 뒤 다시 신청하는 화면이다. 클라이언트는 로그인 화면 아래에 `signup`을 "가입하기"로 보여 주고, 반려 안내(`account_rejected`)에는 `resubmit`을 "다시 신청하기"로 보여 준다. 값이 `null`(설치 때 `SYNAPSE_LAB_PUBLIC_URL`을 정하지 않음)이면 링크를 보여 주지 않는다. `signupEnabled`가 `false`여도 `resubmit`은 쓸 수 있다.
- 링크에는 주소와 경로만 있고 아이디·비밀번호·반려 사유·`returnTo`는 담지 않는다. 클라이언트는 **설정된 서버와 origin이 같은** 링크만 **시스템 브라우저**로 열고(내장 웹뷰로 열지 않는다), 다른 origin이면 열지 않는다. `recoveryPassword`·`recoveryLoginId`는 비밀번호 찾기·아이디 찾기 화면이며, 클라이언트는 로그인 화면 아래에 "비밀번호 찾기"·"아이디 찾기"로 보여 준다([ADR-0044](adr/0044-open-account-pages-and-recovery.md)). 찾기 화면은 숫자 네 자리를 보여 주고, 사용자가 클라이언트의 승인 요청 화면에 그 숫자를 입력해 승인한다(7.7).
- `recoveryChannels`는 서버의 비밀번호·아이디 찾기 화면이 쓸 수 있는 본인 확인 방법이다. 지금은 `["app"]`(앱 숫자 매칭, 7.7)이며, 메일·문자 연동이 생기면 `email`·`sms`가 더해진다. 관리자에게 요청하는 방법은 항상 있고 이 목록에 없다([ADR-0049](adr/0049-app-number-matching-second-factor.md), [ADR-0044](adr/0044-open-account-pages-and-recovery.md)).
- `termsText`를 보여 주고 동의를 받은 뒤, 표시한 `termsVersion`을 그대로 보낸다. 동의 여부 자체는 보내지 않는다. 두 값은 관리자가 배포한 약관의 이름과 본문이며, 관리자가 새 약관을 배포하면 바뀐다([ADR-0029](adr/0029-terms-versions.md)). 이미 동의한 사용자에게 다시 동의를 받는 절차는 없다.
- 입력 칸: 아이디, 비밀번호, 비밀번호 확인, 이름, 부서(선택), 이메일(선택), 전화번호(선택), 사용 목적, 약관 동의. 필수 칸을 채우고 약관에 동의하기 전에는 신청 버튼이 꺼져 있다. 규칙은 5.2의 표를 따른다. **비밀번호 확인은 화면에서만 비교하고 보내지 않는다.**
- 부서는 사용자가 직접 적는다. 서버는 부서 목록을 내려 주지 않으며, 사용자를 묶는 그룹은 관리자가 서버에서 정한다.

### 5.2 `POST /v1/synapse-lab/signups` (인증 없음)

헤더 `Idempotency-Key`(선택, **사용 권장**): 제출 한 번에 UUID 하나를 만들고, 응답을 받지 못해 다시 보낼 때 같은 값을 쓴다. 같은 키와 같은 본문은 같은 `202`, 같은 키에 다른 본문은 `409 idempotency_conflict`다.

```json
{
  "loginId": "jane.doe", "password": "…", "name": "제인",
  "department": "프론트엔드개발팀", "email": "jane.doe@corp.example.com",
  "phone": "010-1234-5678", "purpose": "프로젝트 개발에 사용합니다",
  "termsVersion": "2026-12-17-v1"
}
```

응답 `202 {"status":"PENDING"}`

| 필드 | 규칙 |
|---|---|
| `loginId` | 서버가 앞뒤 공백을 없애고 소문자로 바꾼 뒤 `^[a-z][a-z0-9._-]{3,31}$`. 변경 불가 |
| `password` | 10~128자, 아이디 포함 금지(대소문자 무시), 흔한 비밀번호 거부 |
| `name` | 앞뒤 공백 제외 1~100자 |
| `department` | 선택. 사용자가 적은 부서 이름. 앞뒤 공백 제외 최대 100자. 비우거나 생략하면 부서 없음 |
| `email` | 선택(없거나 비우면 없음, [ADR-0043](adr/0043-signup-email-phone-purpose-optional.md)). 적으면 앞뒤 공백 제외 최대 254자, 공백 없이 `@`가 하나, `@` 앞 1~64자, 뒤는 점으로 나뉜 두 마디 이상(각 1~63자의 글자·숫자·하이픈, 하이픈으로 시작·끝 불가). 적은 그대로 저장하며 다른 계정과 같아도 된다 |
| `phone` | 선택(없거나 비우면 없음). 적으면 숫자·하이픈·공백·괄호와 맨 앞의 `+`만, 숫자 7~15자리, 최대 30자. 국내·국제 형식 모두 적은 그대로 저장 |
| `purpose` | 앞뒤 공백 제외 10~500자 |
| `termsVersion` | 서버의 현재 값과 같아야 한다 |

| 응답 | `code` | 클라이언트 처리 |
|---|---|---|
| 400 | `validation_error` (`details.field`) | 해당 입력란에 안내. `email`·`phone`을 비우거나 형식이 틀려도 이 코드다 |
| 400 | `terms_version_mismatch` | `signup-settings`를 다시 불러와 약관 동의를 다시 받는다 |
| 403 | `signup_disabled` | 접수 중지 안내 |
| 409 | `login_id_unavailable` | 다른 아이디를 입력하게 한다(삭제된 아이디 포함) |
| 409 | `idempotency_conflict` | 새 키로 새 제출 |
| 429 | `too_many_attempts` | 대기 신청이 상한(기본 500)에 도달. `Retry-After`(300초) 뒤 다시 시도 |

### 5.3 `POST /v1/synapse-lab/signups/resubmit` (아이디·비밀번호로 본인 확인)

반려된 신청만 다시 낼 수 있다. `Idempotency-Key`는 쓰지 않는다.

```json
{
  "loginId": "jane.doe", "currentPassword": "…", "newPassword": null,
  "name": "제인", "department": "백엔드개발팀", "email": "jane.doe@corp.example.com",
  "phone": "+82 10-1234-5678", "purpose": "…", "termsVersion": "2026-12-17-v1"
}
```

응답 `202 {"status":"PENDING"}`. `newPassword`를 생략하면 기존 비밀번호를 유지한다. 이름, 부서, 이메일, 전화번호, 사용 목적은 보낸 값으로 바뀐다. 이메일·전화번호·부서는 생략하면 지워진다(적으면 규칙은 5.2). 사용 목적은 다시 보내야 한다.

| 응답 | `code` | 처리 |
|---|---|---|
| 401 | `invalid_credentials` | 비밀번호 확인. 실패는 로그인 잠금 횟수에 포함된다 |
| 409 | `invalid_status_transition` | 반려 상태가 아니다. 로그인으로 상태를 확인한다 |
| 400 | `validation_error`, `terms_version_mismatch` | 5.2와 같다 |
| 429 | `too_many_attempts` | `Retry-After` 뒤 다시 시도 |

## 6. 로그인과 비밀번호

### 6.1 `POST /v1/synapse-lab/auth/login`

```json
{ "loginId": "jane.doe", "password": "…", "deviceId": "…" }
```

`deviceId`는 7.7의 규칙으로 만든 이 PC의 기기 ID다. 관리자가 `기기 등록 필수`를 켜 둔 동안(기본) 반드시 보내며, 없거나 형식이 틀리면 `400 validation_error`다. 꺼 둔 동안에는 서버가 보낸 값을 무시한다. 서버가 꺼 두었는지는 로그인 전에 알 수 없으므로 클라이언트는 항상 보낸다([ADR-0050](adr/0050-device-required-for-app-sign-in.md)).

```json
{ "session": { "accessToken": "…", "refreshToken": "…", "expiresAt": 1796376244000 } }
```

| 응답 | `code` | `details` | 처리 |
|---|---|---|---|
| 401 | `invalid_credentials` | | 아이디 또는 비밀번호 오류. 만료된 임시 비밀번호도 이 코드다 |
| 403 | `account_pending` | | 승인 대기 안내 |
| 403 | `account_rejected` | `reason` | 사유 표시, 재신청 제공 |
| 403 | `account_revoked` | | 비활성화 안내 |
| 403 | `account_dormant` | `requestPending`, `rejectionReason` | 오래 사용하지 않아 비활성화되었다고 알리고, 활성화를 요청할 서버 콘솔 로그인 화면(`/console/`)을 연다. 요청 폼은 서버 웹 화면에 있다([ADR-0047](adr/0047-active-inactive-discarded-states.md)) |
| 403 | `password_change_required` | `changeToken` | 6.2로 이동 |
| 403 | `device_registration_required` | `registrationToken` | 이 계정에 등록된 기기가 없다. 7.7의 "이 PC 등록" 창을 보여 준다 |
| 403 | `device_mismatch` | `registrationToken`, `deviceName`, `registeredAt`, `resetRequest?` | 다른 PC가 등록되어 있다. 7.7의 "등록된 PC가 아님" 화면을 보여 준다 |
| 429 | `too_many_attempts` | `retryAfterSeconds` | 남은 시간 안내 |

- 연속 5회 실패하면 15분 잠긴다. 잠긴 동안에는 맞는 비밀번호도 `429`다. 잠금이 끝난 뒤에도 성공하기 전에는 **한 번만 더 틀리면 다시 잠긴다.** 자동 재시도를 하지 않는다.
- 서버는 비밀번호 → 계정 상태 → `password_change_required` → 기기 순으로 확인한다. 비밀번호가 맞기 전에는 계정에 대한 어떤 것도 알려 주지 않는다.
- 비밀번호는 요청에만 쓰고 저장하거나 기록하지 않는다.

### 6.2 `POST /v1/synapse-lab/auth/password`

두 경우에 쓴다. 요청과 성공 응답(6.1과 같은 형식)은 같다.

| 경우 | `Authorization: Bearer` |
|---|---|
| 관리자가 초기화한 뒤의 강제 변경 | `password_change_required`의 `changeToken` |
| 사용자가 스스로 변경 | 현재 `accessToken` |

```json
{ "currentPassword": "…", "newPassword": "…" }
```

- `changeToken`은 10분 동안 한 번만 쓸 수 있다. 다른 API에는 쓸 수 없다.
- 임시 비밀번호는 관리자가 따로 전달하며 24시간 유효하다. 강제 변경의 `currentPassword`는 임시 비밀번호다.
- 성공하면 **기존 세션이 모두 폐기**된다. 로그인한 상태에서 바꾸면 응답의 새 세션으로 바꾼다.
- **`changeToken`으로 바꾸고 기기 등록이 필수이면 `204 No Content`이고 세션을 주지 않는다.** 새 비밀번호로 다시 로그인해 기기 확인(7.7)을 거친다. 관리자의 임시 비밀번호만으로는 기기가 등록되지 않는다. 기기 등록이 필수가 아닌 동안에는 `200`과 세션이다.

| 응답 | `code` | 처리 |
|---|---|---|
| 401 | `invalid_credentials` | 현재 비밀번호가 틀렸거나 임시 비밀번호 만료. **로그아웃하지 않는다.** 틀린 횟수는 로그인 잠금 횟수에 포함된다 |
| 401 | `invalid_change_token` | 로그인부터 다시 |
| 401 | `session_revoked` | 8장의 절차 |
| 403 | `account_revoked` | 철회 처리 |
| 400 | `validation_error` | 비밀번호 규칙 위반, 또는 현재와 같은 비밀번호 |
| 429 | `too_many_attempts` | 잠김. `Retry-After`(`details.retryAfterSeconds`) 뒤 다시 시도. **로그아웃하지 않는다** |

- 현재 비밀번호를 틀리면 로그인과 **같은 횟수**로 센다(`accessToken`·`changeToken` 모두). 연속 5회면 15분 잠기고, 잠긴 동안에는 이 요청과 로그인 모두 맞는 비밀번호도 `429`다. 잠금은 세션을 끝내지 않는다. 변경에 성공하면 횟수가 초기화된다. 자동 재시도를 하지 않는다.

## 7. 세션

### 7.1 토큰 규칙

| 항목 | 값 |
|---|---|
| 액세스 토큰 | 10분 |
| refresh 토큰 | 사용할 때마다 교체. 현재 만료 시각은 없다(10장 3번) |
| 보관 | OS 보안 저장소. 쓸 수 없으면 메모리에만 둔다. 서버 origin에 묶는다 |

### 7.2 `POST /v1/synapse-lab/auth/refresh` (인증 헤더 없음)

요청 `{"refreshToken":"…","deviceId":"…"}`, 응답 `{"session":{...}}`. 실패는 `401 session_revoked`. 기기 등록이 필수인 동안 `deviceId`가 필요하고, 등록 기기가 없으면 `403 device_registration_required`, 다른 기기면 `403 device_mismatch`다. **이 두 `403`은 토큰을 돌리지 않고 세션 계열도 폐기하지 않으며 `registrationToken`도 주지 않는다.** 다른 PC로 복사된 refresh 토큰은 거기서 쓸 수 없고, 주인의 클라이언트는 로그아웃되지 않는다. 클라이언트는 이 `403`을 받으면 세션을 지우고 비밀번호로 다시 로그인하게 한다(그러면 로그인 응답이 같은 안내와 `registrationToken`을 준다).

**클라이언트 필수 규칙**

1. **갱신은 한 번에 하나만 보낸다.** 프로세스와 창을 통틀어 직렬화하고, 기다리던 요청은 그 결과를 함께 쓴다. 같은 토큰으로 동시에 보내더라도 서버는 저장한 같은 후속 토큰 쌍(또는 `401`)을 돌려주지만(10장 1번, 해결), 불필요한 요청과 경쟁을 줄이기 위해 직렬화를 유지한다.
2. 받은 새 토큰 쌍은 이전 것을 지우기 전에 저장한다.
3. 응답을 받지 못했으면 **60초 안에** 같은 refresh 토큰으로 다시 보낸다. 같은 후속 토큰을 받는다.
4. 60초가 지난 뒤 직전 토큰을 다시 쓰면 도난으로 보고 **그 세션 계열 전체를 폐기**한다.
5. 갱신하면 이전 액세스 토큰은 즉시 무효가 된다.
6. (권장) 만료 약 1분 전에 갱신한다.

### 7.3 `POST /v1/synapse-lab/session/status`

요청 본문은 없다.

```json
{ "status": "ACTIVE", "nextCheckSeconds": 60, "unreadNotifications": 2, "pendingTwoFactor": 1 }
```

- 시작할 때와 `nextCheckSeconds`(현재 60초)마다 호출한다. 철회·삭제된 계정은 오류로 알려 준다.
- `unreadNotifications`는 읽지 않은 알림 수다. 배지에 쓰고, 늘었을 때와 알림 화면을 열 때만 `GET /v1/synapse-lab/notifications`를 부른다. 알림 API는 스킬 사용 권한과 무관하다([skill-registry-design.md](skill-registry-design.md) 5.10, 7장).
- `pendingTwoFactor`는 이 계정이 앱에서 승인해야 하는 2차 인증 요청의 수다(기기를 등록하지 않았으면 항상 0). 0보다 크면 7.7의 목록을 한 번 부른다. 푸시가 없으므로 이 값과 앱 창을 다시 열 때, 2차 인증 화면의 새로고침 버튼으로만 알게 된다.
- 사용자 정보와 스킬 사용 권한은 응답에 없다. 필요하면 7.4의 `GET /me`를 쓴다. 관리자가 스킬 사용을 끄면 스킬 API(`/v1/synapse-lab/skills*`)가 `403 skill_access_denied`이며, 로그아웃하지 않는다. 로그인, 갱신, 아티팩트, 알림은 영향이 없다. 이때 스킬 화면을 닫고 캐시한 스킬 내용을 지운다. 스킬 내려받기와 설치는 [skill-registry-design.md](skill-registry-design.md) 4.4, 10.5장을 본다.
- 철회된 계정은 `403 account_revoked`다(폐기 후 30일 동안). 이 사유를 알려 주는 경로는 로그인과 이 API다.

### 7.4 `GET /v1/synapse-lab/me`

`{id, loginId, name, department?, email?, phone?, status, approvedAt?, skillAccess}`. `email`·`phone`은 이 항목을 받기 전에 가입한 계정에는 없다. 본인에게는 가리지 않은 값을 준다. 클라이언트는 화면에 보여 줄 때만 쓰고 로그·진단 정보에 남기지 않는다.

본인이 이름·이메일·전화번호·부서를 바꾸는 `PATCH /v1/synapse-lab/me`는 **만들지 않는다**. 클라이언트는 로그인과 링크만 두므로, 본인 정보 변경은 서버의 웹 페이지에서 하게 되며(사용자의 웹 로그인은 설계 전), 그때까지 앱 사용자는 관리자에게 요청한다([ADR-0035](adr/0035-signup-on-a-server-web-form.md), [ADR-0032](adr/0032-own-details-change-console-only.md)). 이름을 바꾸면 결재 이력 등에는 현재 이름이 보이고, 비밀번호를 바꾸면 모든 앱 세션이 끝나 다시 로그인한다(8장).

### 7.5 계정 폐기 신청 (`/v1/synapse-lab/me/deletion-request`)

사용자가 자기 계정의 삭제를 시스템 관리자에게 신청한다([user-approval.md](user-approval.md) 4장 "폐기 신청", [ADR-0027](adr/0027-user-account-deletion-request.md)). 모두 액세스 토큰 인증이다.

| 요청 | 응답 |
|---|---|
| `GET /v1/synapse-lab/me/deletion-request` | `200 {"request"?: {id, status, reason, decisionReason?, requestedAt, closedAt?}}`. 가장 최근 신청. 없으면 `request`가 없다 |
| `POST /v1/synapse-lab/me/deletion-request` `{"reason":"…"}` | `201 {"request": {…, "status":"PENDING"}}`. 사유는 앞뒤 공백 제외 1~500자(`400 validation_error`). 대기 중인 신청이 있으면 `409 deletion_request_pending` |
| `DELETE /v1/synapse-lab/me/deletion-request/{id}` | `204`. 이미 결정되었거나 취소했으면 `409 deletion_request_closed`, 남의 신청이나 없는 ID는 `404` |

- 신청해도 계정은 승인 전까지 그대로 쓴다. 화면에는 대기 중임과 취소 버튼을 보여 준다.
- 반려되면 `status`가 `REJECTED`, 사유가 `decisionReason`이고, 알림(`user.deletion_rejected`)으로도 온다. 다시 신청할 수 있다.
- 승인되면 계정이 삭제되어 다음 요청이 `401 session_revoked`다(9.3의 "삭제"와 같다). 로컬의 토큰과 캐시를 지운다.

### 7.6 `POST /v1/synapse-lab/auth/logout`

액세스 토큰 인증과 본문 `{"refreshToken":"…"}`이 필요하며 `204`다. 현재 세션 하나를 끝낸다.

- 액세스 토큰이 만료되었으면 `401`이므로, 갱신한 뒤 로그아웃한다.
- **서버 호출이 실패해도** 로컬의 토큰과 캐시한 스킬·아티팩트 내용은 지운다.

### 7.7 앱 숫자 매칭 2차 인증 (`/v1/synapse-lab/two-factor/*`)

이 절은 두 가지를 다룬다. ① **기기 등록**: 서버를 쓰려면 등록된 PC가 있어야 한다(`기기 등록 필수`가 켜진 동안, 기본). 로그인할 때 등록 창을 거치고, 다른 PC는 거절되며, PC를 바꾸는 일은 관리자가 결재한다([ADR-0050](adr/0050-device-required-for-app-sign-in.md)). ② **앱 숫자 매칭**: 사용자가 서버 웹 화면에서 본인 정보를 바꾸거나 비밀번호·아이디를 찾을 때, 웹에 보이는 4자리 숫자를 이 앱에서 입력해 본인임을 확인한다. 관리자 역할 계정은 숫자 매칭의 대상이 아니다([ADR-0049](adr/0049-app-number-matching-second-factor.md)). 기기 등록의 로그인 쪽 호출(`/auth/device*`)은 `registrationToken` 인증이고, 나머지는 액세스 토큰 인증이다.

**로그인에서 기기 등록 (`기기 등록 필수`가 켜진 동안)**

| 요청 | 응답 |
|---|---|
| `POST /auth/device` `{"registrationToken","deviceId","deviceName"}` | `201`과 로그인과 같은 `{"session":{...}}`. 같은 `deviceId`를 다시 보내면 `200`(응답을 잃고 다시 보낸 경우). 비밀번호는 다시 묻지 않는다 |
| `POST /auth/device/reset-request` `{"registrationToken","reason"}` | `202`. 사유는 앞뒤 공백 제외 1~500자. 계정당 한 건만 대기한다 |

- `registrationToken`은 `device_registration_required`·`device_mismatch` 응답이 주는 일회용 토큰이다(10분, 이 두 요청에만 쓴다). 로그·진단 정보에 남기지 않는다.
- **`device_registration_required`**: "이 PC를 등록합니다" 창을 보여 준다. 기기 이름 기본값(예: "JANE-PC (Windows)")을 채워 주고, 사용자가 확인하면 `deviceId`를 만들어(없으면) 보안 저장소에 "대기"로 먼저 저장한 뒤 `POST /auth/device`를 보낸다. `201`·`200`이면 "대기"를 "등록됨"으로 바꾸고 곧바로 로그인된 상태가 된다. 응답을 잃으면 **같은 `deviceId`로 다시 보낸다.** 이미 쓴 토큰으로도 같은 ID의 재전송은 `200`이다. 사용자가 취소하면 "대기"를 지우고 로그인 화면으로 돌아간다.
- **`device_mismatch`**: "등록된 PC가 아닙니다"를 보여 준다. `deviceName`·`registeredAt`으로 어느 PC가 등록되어 있는지 알려 주고, `resetRequest`가 있으면 상태를 함께 보여 준다(`PENDING`: 관리자가 결재 중, `REJECTED`: 반려 사유 `reason`). 두 길을 제공한다. ① 등록된 PC에서 "이 기기 해제"를 누른 뒤 이 PC에서 다시 로그인한다. ② 등록된 PC를 쓸 수 없으면 "기존 PC를 쓸 수 없음"에서 사유를 적어 `reset-request`를 보낸다. 대기 중에 또 보내면 `409 device_reset_request_pending`이다. 승인 여부는 푸시가 없으므로 사용자가 다시 로그인해 보면 안다. 승인되면 등록 기기와 모든 세션이 지워지고 이 PC에서 로그인하면 등록 창이 나온다.
- 같은 PC에서 쓴 `deviceId`는 지우지 않는다(아래 규칙). 다른 PC에서 로그인하면 그 PC가 만든 새 `deviceId`로 보낸다.

| 응답 | `code` | 처리 |
|---|---|---|
| 401 | `invalid_registration_token` | 토큰이 틀렸거나 만료·사용됨. 로그인부터 다시 한다 |
| 400 | `validation_error` (`details.field`: `deviceId`·`deviceName`·`reason`) | 형식 오류 |
| 409 | `device_reset_request_pending` | 이미 대기 중인 요청이 있다. 결재를 기다린다 |
| 409 | `two_factor_device_required` | (reset-request) 이 계정에 등록 기기가 없다. 등록 창으로 간다 |

**`기기 등록 필수`가 꺼져 있는 동안**: 로그인·갱신은 `deviceId`를 보아도 무시하고 위 `403`을 주지 않는다. 등록은 선택이며 아래 "설정에서 등록"으로 한다. `GET /two-factor/device`의 `required`가 `false`이면 이 상태다. 서버를 클라이언트보다 먼저 올렸거나 클라이언트에 문제가 있을 때 관리자가 끈다.

**기기 해제와 초기화는 세션을 끝낸다**: `POST /two-factor/device/release`가 `204`이면 이 계정의 앱 세션이 **모두**(이 세션 포함) 끝난다. 저장된 `deviceId`를 지우고 로그인 화면으로 돌아간다. 관리자의 직접 초기화와 결재 승인도 같다. 다음 로그인에서 등록 창이 나온다. 쓰던 PC가 살아 있는 사람은 "거기서 해제 → 새 PC에서 로그인·등록"으로 관리자 없이 옮긴다.

**설정에서 등록 (`기기 등록 필수`가 꺼져 있는 동안의 선택 기능)**

**기기 등록 (계정당 1대, 기기 ID는 클라이언트가 만든다)**

| 요청 | 응답 |
|---|---|
| `GET /two-factor/device` | `200 {"enabled": bool, "required": bool, "registered": bool, "deviceName"?, "registeredAt"?, "resetRequest"?: {"id","requestedAt"}}`. `enabled`는 관리자가 숫자 매칭을 켜 두었는지, `required`는 기기 등록이 필수인지, `resetRequest`는 이 계정의 기기 초기화 요청이 관리자 결재를 기다리는 동안만 있다(요청 사유와 요청한 PC는 주지 않는다). 어느 설치인지는 알려 주지 않는다. "이 기기가 그 기기인가"는 앱이 저장한 `deviceId`가 있는지로 안다 |
| `POST /two-factor/device` `{"deviceId","deviceName","currentPassword"}` | `201 {"registered": true, "deviceName", "registeredAt"}`. 같은 `deviceId`를 다시 보내면 `200`(멱등) |
| `POST /two-factor/device/release` `{"deviceId"}` | `204` |

| 등록·해제 응답 | `code` | 처리 |
|---|---|---|
| 400 | `validation_error` (`details.field`: `deviceId`·`deviceName`) | 형식 오류. 아래 `deviceId` 규칙을 다시 확인한다 |
| 401 | `invalid_credentials` | 현재 비밀번호 오류. 앱 로그인 잠금 횟수에 센다(6.2와 같다). 자동 재시도하지 않는다 |
| 403 | `two_factor_disabled` | 관리자가 앱 숫자 매칭을 꺼 두었다. 등록·승인 화면을 막고 "관리자가 2차 인증을 사용하지 않도록 설정했습니다"를 보여 준다. 이미 등록된 `deviceId`는 지우지 않는다(다시 켜지면 그대로 쓴다) |
| 409 | `two_factor_device_exists` | 이미 다른 기기가 등록되어 있다. **비밀번호가 맞아도 덮어쓰지 않는다.** 이전 설치의 "등록 해제" 또는 관리자 초기화 안내를 보여 준다 |
| 403 | `two_factor_device_mismatch` | 해제할 때 보낸 `deviceId`가 등록된 것과 다르다 |
| 429 | `too_many_attempts` | 로그인 잠금. `retryAfterSeconds`를 보여 준다 |

**`deviceId` 규칙 (클라이언트 구현 기준)**

- **만드는 쪽은 클라이언트다.** 서버는 만들어 주지 않으며, 응답에도 담지 않는다.
- 시스템 난수(CSPRNG, 예: Node `crypto.randomBytes(32)`)로 32바이트를 만들어 **URL-safe base64, 패딩 없음**(43자, `A-Za-z0-9_-`)으로 쓴다. 같은 바이트의 반복(예: 모두 0)은 서버가 거절한다(`400 validation_error`).
- `deviceName`은 사용자에게 보일 표시용 글자(앞뒤 공백 제외 1~100자, 예: "JANE-PC (Windows)")다. 식별에 쓰지 않는다. MAC 주소, 일련번호, 하드웨어 정보 등 **환경 정보는 보내지도 모으지도 않는다.**
- **저장**: OS 보안 저장소에 `서버 origin + 로그인 아이디` 단위로 둔다. Electron이면 `safeStorage`(macOS 키체인, Windows DPAPI)이며, 암호화가 실제로 되는 경우(`isEncryptionAvailable()`이 참, 봉인 종류가 `os-keychain`)에만 저장한다. **다른 비밀이 쓰는 평문 대체 저장으로 내려가지 않는다**: 평문 파일은 복사만으로 이 PC를 사칭할 수 있고, DPAPI·키체인으로 봉인한 값은 다른 PC나 다른 사용자 계정에서 열리지 않는다. 쓸 수 없으면(키체인이 잠겼거나 접근이 막힌 경우 포함) 로그인 화면에서 서버 로그인을 막고 이유("이 PC의 보안 저장소를 쓸 수 없어 서버에 연결할 수 없습니다")를 알려 준다. 메모리에만 두면 시작할 때마다 새 ID가 생겨 초기화 요청이 반복되므로 허용하지 않는다. 로그·진단 정보·화면·클립보드에 남기지 않는다.
- **로그아웃, 비밀번호 변경·초기화, 사용자 전환으로 지우지 않는다.** 기기는 세션이 아니라 사람의 설치에 붙는다. 지우는 때는 ① 등록 해제에 성공했을 때 ② 계정이 삭제되어 `401 session_revoked`로 로컬 데이터를 모두 지울 때(7.5)다.

**설정에서 등록하는 절차 (`required: false`일 때)**

1. 설정의 "2차 인증 기기" 화면에서 `GET /two-factor/device`로 상태를 본다. `required: true`이면 등록은 로그인 때 이미 끝나 있으므로 "등록됨(이 기기)"과 "등록 해제"만 보여 준다.
   - `enabled: false` → 등록·승인 기능을 보여 주지 않고 꺼져 있다는 안내만 보여 준다. 대기 요청도 오지 않는다(`pendingTwoFactor`는 0).
   - `registered: false` → "이 기기를 등록" 버튼을 보여 준다.
   - `registered: true`이고 앱에 저장된 `deviceId`가 있다 → "등록됨(이 기기)"과 "등록 해제"를 보여 준다.
   - `registered: true`인데 앱에 `deviceId`가 없다 → "다른 기기가 등록되어 있습니다. 이전 기기에서 해제하거나 관리자에게 초기화를 요청하세요."를 보여 주고 등록 버튼은 막는다.
2. 사용자가 비밀번호를 입력하고 등록을 누르면 `deviceId`를 새로 만들어 보안 저장소에 **"대기" 상태로 먼저 저장**한 뒤 `POST /two-factor/device`를 보낸다.
3. `201` 또는 `200`이면 "대기"를 "등록됨"으로 바꾼다.
4. 응답을 받지 못했거나 네트워크가 끊겼으면 **같은 `deviceId`로 다시 보낸다**(`200`이면 이미 등록된 것이다). 새 값을 만들지 않는다. 사용자가 취소하면 "대기"를 지운다.
5. `409 two_factor_device_exists`로 거절되면 "대기"를 지운다.

**해제 절차**: 설정에서 "등록 해제"를 누르고 "모든 세션이 끝나고 다음 로그인에서 이 PC 또는 다른 PC를 등록한다"는 설명을 확인한 뒤 `POST /two-factor/device/release`에 저장된 `deviceId`를 보낸다. `204`이면 저장된 값을 지우고 로그인 화면으로 돌아간다. 이 앱에서 해제할 수 없는 경우(`deviceId`를 잃음)는 로그인 화면의 기기 초기화 요청(`device_mismatch`)이나 관리자의 직접 초기화로 푼다.

**기기를 바꿀 때**: 새 설치는 새 `deviceId`가 되므로 이전 설치가 등록되어 있는 동안 등록할 수 없다. ① 이전 설치에서 해제하거나 ② 이전 설치를 잃었다면 로그인 화면에서 기기 초기화를 요청한다. 관리자(또는 사용자 결재 대리자)가 결재하며, 승인되면 등록 기기와 모든 세션이 지워진다. 이전 기기의 승인으로 새 기기를 옮기는 방법은 아직 없다([ADR-0050](adr/0050-device-required-for-app-sign-in.md) 결정 8).

**화면 흐름: 앱과 콘솔을 구분한다 (기기 등록·교체·초기화)**

사용자는 **앱(클라이언트)** 에서만, 관리자는 **콘솔(웹)** 에서만 진행한다. 일반 사용자가 서버 웹에 로그인해서 기기를 등록·해제·초기화 요청하는 화면은 없다(일반 사용자의 콘솔 로그인은 아직 설계 전이다). 푸시가 없으므로 결과는 앱에서 다시 로그인해 보아야 안다.

| 앱 화면 | 언제 | 사용자가 하는 일 |
|---|---|---|
| 이 PC를 등록합니다 | 로그인했는데 등록된 기기가 없을 때 | 기기 이름을 확인하고 "등록하고 로그인", 또는 취소 |
| 등록된 PC가 아닙니다 | 다른 PC가 등록되어 있을 때 | 등록 PC 이름·등록일 확인, 요청 상태(대기·반려 사유) 확인, "기존 PC를 쓸 수 없음"(사유 입력 후 요청) |
| 설정 > 2차 인증 기기 | 로그인한 뒤 | 등록 상태 확인, "기기 해제", 접수된 초기화 요청 철회 |

| 콘솔 화면 | 하는 사람 | 하는 일 |
|---|---|---|
| 사용자 결재 > 기기 초기화 | `SystemAdmin`·`UserAdmin`·사용자 결재 대리자 | 요청 확인 → 시스템 밖에서 본인 확인 → 승인(재인증) 또는 반려(사유). 본인 요청은 결정할 수 없고, 관리자 역할 계정의 요청은 시스템 관리자만 결정한다(버튼이 막히고 이유가 보인다) |
| 사용자 상세 > 2차 인증 기기 초기화 | 위와 같음 | 요청 없이 사유·비밀번호로 직접 초기화(이미 본인 확인을 마친 경우) |
| 설정 > 인증 > 기기 | 시스템 관리자 | `기기 등록 필수` 스위치 |

| 상황 | 앱(사용자) | 콘솔(관리자) |
|---|---|---|
| **PC를 바꾼다(기존 PC가 살아 있음)** | 기존 PC 설정에서 "기기 해제"(세션이 모두 끝남) → 새 PC에서 로그인 → "이 PC를 등록합니다" | 관여하지 않는다 |
| **새 PC에서 먼저 로그인했다** | "등록된 PC가 아닙니다"에 등록 PC 이름이 보인다. 그 PC에서 해제한 뒤 다시 로그인한다 | 관여하지 않는다 |
| **PC를 잃었다·고장났다·재설치로 기기 ID를 잃었다** | 새 PC 로그인 → "등록된 PC가 아닙니다" → "기존 PC를 쓸 수 없음" + 사유 → 요청. 대기 중에는 클라이언트를 쓸 수 없고, 다시 로그인해 승인 여부를 본다(승인: 등록 창, 반려: 사유가 보이고 고쳐서 다시 요청) | 사용자 결재 > 기기 초기화에서 본인 확인 후 승인·반려 |
| **누군가 내 계정으로 초기화를 요청했다** | 등록된 PC의 알림과 설정에 접수 안내 → "내가 요청하지 않았다"로 철회 | 철회되면 결재함에서 사라진다 |
| **관리자가 직접 초기화했다** | 사용 중이던 앱은 다음 요청에서 세션이 끝나 로그인 화면으로 돌아간다 → 로그인 → "이 PC를 등록합니다". 알림은 없으므로 관리자가 미리 알리는 것이 운영 절차다 | 사용자 상세에서 사유·비밀번호로 실행 |
| **관리자 계정의 PC 교체** | 계획된 교체는 "기기 해제". 분실이면 위와 같이 요청한다 | **다른** 시스템 관리자가 결정한다. 본인은 자기 요청을 결정할 수 없으므로 운영 시 시스템 관리자를 2명 이상 두는 것을 권장한다 |
| **임시 비밀번호를 받았다** | 로그인 → 비밀번호 변경 → 로그인 화면으로 돌아가 다시 로그인 → 기기 등록(변경만으로는 등록되지 않는다) | 임시 비밀번호 발급 |
| **`기기 등록 필수`가 꺼져 있다** | 등록 창이 나오지 않는다. 설정에서 비밀번호로 선택 등록한다 | 시스템 관리자가 스위치를 켜고 끈다 |
| **첫 로그인(가입 승인 직후)** | 로그인하면 바로 "이 PC를 등록합니다" | 가입 승인 |

**등록하지 않은 계정**: `기기 등록 필수`가 꺼져 있는 동안에만 있을 수 있다. 숫자 매칭을 쓰지 않으며, 서버 웹 화면은 관리자에게 요청하는 방법으로 안내한다. 앱은 승인할 요청이 없으므로 `pendingTwoFactor`가 항상 0이다.

**내 계정의 기기 초기화 요청을 알림으로 받고 철회한다**

| 요청 | 응답 |
|---|---|
| `GET /notifications` | 초기화 요청이 접수되면 `kind: "device.reset_requested"`, `ref: {"type":"device_reset","requestId"}`인 알림이 온다. 본문은 접수 시각만 말하고 사유·요청한 PC는 없다. 알림은 세션이 있어야 읽으므로 **등록된 PC에만** 간다 |
| `POST /two-factor/device/reset-request/withdraw` `{"deviceId"}` | `204`. "내가 요청하지 않았다". 요청은 `WITHDRAWN`으로 끝나고 결재함에서 사라진다. 등록 기기와 세션은 그대로다 |

| 철회 응답 | `code` | 처리 |
|---|---|---|
| 400 | `validation_error` (`deviceId`) | 형식 오류 |
| 403 | `two_factor_device_mismatch` | 등록된 PC가 아니다. 비밀번호만으로는 철회할 수 없다 |
| 409 | `device_reset_request_closed` | 대기 중인 요청이 없다(이미 결정되었거나 철회됨). 알림을 읽음으로 하고 안내만 한다 |

- 알림이 오면(또는 `GET /two-factor/device`의 `resetRequest`가 있으면) 설정의 "2차 인증 기기" 화면 맨 위에 "기기 초기화 요청이 접수되었습니다(시각)"와 **"내가 요청하지 않았다"** 버튼을 보여 준다. 누르면 철회를 보내고 `204`이면 안내를 닫는다. 내가 낸 요청(분실로 다른 PC에서 낸 것)은 이 PC가 없거나 쓸 수 없으니 이 화면을 보지 못하는 것이 정상이다.
- 철회해도 요청한 쪽은 다시 요청할 수 있다. 계속 오면 관리자에게 알리도록 안내한다.
- 이 알림은 숫자 매칭을 꺼 두어도 온다. 기기 초기화는 기기 등록의 일이다.

**대기 중인 요청과 승인**

| 요청 | 응답 |
|---|---|
| `GET /two-factor/challenges` | `200 {"challenges":[{id, purpose, summary:{fields?}, createdAt, expiresAt}]}`. 승인 대기 중이고 만료되지 않은 것만. **숫자는 없다.** `purpose`는 `profile_change`·`password_recovery`·`login_id_recovery`. `fields`는 바뀔 항목 이름(`name`·`email`·`phone`·`department`)이며 값은 없다. 마지막 조회 후 2초 안에 다시 부르면 `429 too_many_attempts`(`Retry-After`) |
| `POST /two-factor/challenges/{id}/approve` `{"deviceId","code"}` | `200 {"status":"APPROVED"}` |
| `POST /two-factor/challenges/{id}/deny` `{"deviceId"}` | `204`. "내가 요청하지 않았다". 잠겨 있어도 된다 |

| `approve` 응답 | `code` | `details` | 처리 |
|---|---|---|---|
| 403 | `two_factor_device_mismatch` | | 등록된 기기가 아니다. 횟수에 세지 않는다. 등록 화면으로 안내 |
| 400 | `two_factor_code_invalid` | `failedAttempts`, `maxAttempts` | 숫자가 틀렸다. 그 요청에서 3번째 오답이면 `409`(`failed`), 연속 5번째 오답이면 `429`가 된다 |
| 409 | `two_factor_challenge_closed` | `reason` (`expired`·`failed`·`denied`·`used`) | 요청이 끝났다. 웹에서 새 번호를 받는다 |
| 404 | `two_factor_challenge_not_found` | | 없는 ID이거나 남의 요청 |
| 429 | `too_many_attempts` | `retryAfterSeconds` | 틀린 숫자가 연속 5번이라 15분 잠겼다. 이때는 맞는 숫자도 거절한다. 로그아웃하지 않는다 |

- 숫자는 4자리(`0000`~`9999`)이고 앞의 `0`도 입력한다. 요청 하나에서 3번 틀리면 그 요청은 끝나고, 새로 받아도 연속 틀린 횟수는 이어진다. 승인에 성공하면 0으로 돌아간다.
- 요청은 만들어진 뒤 120초 안에 승인해야 한다.
- **보여 줄 것**: 무슨 일인지 문장(`profile_change`는 "내 정보 변경: 이름, 전화번호", 복구는 "비밀번호 찾기"·"아이디 찾기"), 바뀔 항목 이름, 요청 시각, 숫자 입력 칸, "승인"과 "내가 요청하지 않았다" 버튼. 내가 방금 웹에서 받은 숫자일 때만 입력하라는 문구를 반드시 둔다. 서버는 숫자를 앱에 내려 주지 않으므로 앱 화면에는 숫자가 나올 수 없다.
- **언제 조회하는가**: `session/status`의 `pendingTwoFactor`가 0보다 클 때, 앱 창이 포커스를 얻을 때, 2차 인증 화면의 새로고침 버튼을 눌렀을 때. 어느 경우든 **3초 안에 다시 부르지 않는다**(포커스 연타·버튼 연타 방지). 짧은 주기로 조회하지 않는다.
- 승인 뒤에는 사용자가 웹 화면에서 [인증 완료 확인]을 누를 때 서버가 일을 처리한다. 앱은 결과를 기다리지 않는다. 비밀번호 찾기에서 임시 비밀번호가 발급되면 이 앱의 세션도 끝나므로 로그인 화면으로 돌아가고, 다음 로그인에서 `password_change_required`(6.1)로 이어진다.
- 숫자, `deviceId`는 로그와 진단 정보에 남기지 않는다.

## 8. `401`과 `403` 처리 절차

`401 session_revoked`는 **액세스 토큰이 만료된 경우에도** 온다. 이 코드만 보고 로그아웃하지 않는다.

```
보호된 요청 ─▶ 401 session_revoked
   └▶ 이 토큰으로 아직 갱신하지 않았으면 auth/refresh (직렬화)
         ├ 200 ─▶ 새 토큰으로 원래 요청을 한 번 더
         ├ 403 device_registration_required·device_mismatch ─▶ 세션 삭제, 로그인 화면(7.7). 토큰은 돌지 않았다
         ├ 401 ─▶ 갖고 있던 액세스 토큰으로 session/status 한 번
         │          ├ 403 account_revoked ─▶ 철회 처리
         │          └ 그 밖의 401         ─▶ 세션 삭제, 로그인 화면
         └ 5xx·연결 실패 ─▶ 로그아웃하지 않는다
```

- `401 invalid_credentials`, `401 invalid_change_token`은 세션 종료가 아니다.
- `403 device_registration_required`·`device_mismatch`: 갱신에서 받으면 로컬 세션만 지우고 로그인 화면으로 간다(`registrationToken`은 주지 않으므로 비밀번호로 다시 로그인하면 7.7의 창이 나온다). 캐시한 스킬·아티팩트는 지우지 않는다.
- `403 skill_access_denied`도 세션 종료가 아니다. 스킬 기능만 닫는다(7.3).
- `403 account_revoked`: 세션을 지우고, 서버에서 내려받아 캐시한 스킬·아티팩트 내용을 삭제한다. 새 에이전트·터미널·자동화를 막고 실행 중인 작업에는 정상 종료를 요청한다. 사용자의 로컬 소스와 파일은 지우지 않는다.
- `5xx`와 연결 실패로는 로그아웃하지 않는다.

## 9. 클라이언트 동작

### 9.1 시작

```
저장한 세션이 있는가
  ├ 없음 ─▶ 로그인 화면
  └ 있음 ─▶ (필요하면 갱신) session/status
              ├ 200            ─▶ 작업 화면
              ├ 401, 403       ─▶ 8장
              └ 5xx, 연결 실패 ─▶ 로그아웃하지 않고 작업 화면(연결 끊김 표시)
```

### 9.2 실행 제한 요구사항

[user-approval.md](user-approval.md) 8장을 따른다. 요지는 다음과 같다.

- 판정은 메인 프로세스에서 한다.
- 데스크톱 창, 화면 없는 실행, 백그라운드, CLI·로컬 RPC, 모바일·원격, 예약 자동화, 딥링크에 같은 제한을 적용한다.
- 통과하기 전에는 자동화·봇·커넥터를 시작하지 않는다.
- 로그아웃이나 다른 사용자 로그인 때 이전 사용자의 작업을 끝내고, 데이터를 사용자별로 분리한다.

### 9.3 관리자의 처리가 클라이언트에 보이는 모습

| 관리자 처리 | 실행 중인 클라이언트 | 이후 로그인 |
|---|---|---|
| 가입 승인 | - | `200` |
| 가입 반려 | - | `account_rejected`(사유) |
| 정보 변경 | 세션 유지 | 변경한 정보 |
| 승인 철회 | `session/status`는 `account_revoked`, 다른 API와 갱신은 `session_revoked` | `account_revoked` |
| 재승인(활성화) | 철회 전 토큰은 계속 `account_revoked`. **다시 로그인해야 한다** | `200` |
| 장기 미접속 비활성화 | `session/status`는 `account_revoked`, 다른 API와 갱신은 `session_revoked` | `account_dormant` |
| 삭제, 계정 폐기 신청 승인 | `session_revoked` | `invalid_credentials`, 재가입 불가 |
| 계정 폐기 신청 반려 | 세션 유지, 알림 `user.deletion_rejected`, 7.5의 조회에 `REJECTED`와 사유 | `200` |
| 비밀번호 초기화 | `session_revoked` | 임시 비밀번호 → `password_change_required` |
| 잠금 해제 | - | 바로 가능. 로그인과 비밀번호 변경의 오류 횟수도 함께 초기화된다 |
| 세션 강제 종료 | `session_revoked` | `200` |
| 가입 접수 중지 | - | 로그인에는 영향 없음. 새 가입은 `signup_disabled` |

## 10. 설계문서와 다르거나 서버 보완이 필요한 점

| # | 중요도 | 현재 동작 | 클라이언트 대응 | 서버 보완안 |
|---|---|---|---|---|
| 1 | 해결 | 같은 refresh 토큰으로 동시에 갱신하면 경쟁에서 진 요청도 저장된 같은 후속 토큰 쌍을 받는다(60초 재전송과 같은 응답). 받을 수 없으면 `401 session_revoked`이며 계열은 폐기하지 않는다. 이전에는 `200`을 받고도 쓸 수 없는 토큰이 왔다(2026-12-10 수정, `TEST-AUTH-014`) | 7.2의 직렬화 유지 | - |
| 2 | 해결 | 비밀번호 변경의 현재 비밀번호 오류가 로그인과 같은 횟수·잠금에 포함된다(6.2). 실패 횟수는 DB에서 더하므로 동시에 틀려도 모두 센다(2026-12-10 수정, `TEST-AUTH-015`) | 자동 재시도 금지 | - |
| 3 | 중간 | refresh 토큰에 만료 시각이 없어 폐기하기 전까지 유효하다. 직전 세대보다 오래된 토큰의 재사용은 `401`일 뿐 계열을 폐기하지 않는다 | 로그아웃 때 반드시 호출 | 절대 만료와 미사용 만료 결정 |
| 4 | 해결 | 부서 목록이 없어지고 부서를 글자로 받으므로 해당 없다([ADR-0015](adr/0015-signup-department-free-text.md)) | - | - |
| 5 | 해결 | 본문 해석 오류도 `{code, message}`로 답하고 보낸 값을 되풀이하지 않는다(2026-12-11, [ADR-0026](adr/0026-signup-email-and-phone.md), `TEST-API-003`). 이전에는 입력값이 들어갈 수 있는 일반 텍스트였다 | 2장 | - |
| 6 | 중간 | 액세스 토큰 만료와 세션 폐기가 같은 `401 session_revoked`다. [user-approval.md](user-approval.md) 6장의 "이 코드를 받으면 로그아웃" 문장만으로는 만료 때 로그아웃하게 된다 | 8장의 절차 | 만료 코드를 나누거나 설계문서를 8장에 맞춤 |
| 7 | 낮음 | 잠금이 끝난 뒤 한 번만 틀려도 다시 15분 잠긴다 | 남은 시간 안내 | 잠금 만료 때 횟수 초기화 여부 결정 |
| 8 | 낮음 | 가입 접수를 중지해도 재신청은 접수된다 | - | 의도인지 결정 |
| 9 | 해결 | 가입 항목을 계약으로 고정하고 `extra`를 없앴다([ADR-0015](adr/0015-signup-department-free-text.md)) | 5.1 | - |
| 10 | 부분 해결 | 가입·재신청·앱 로그인·콘솔 로그인에 주소별 제한을 두었다(2026-12-18, [ADR-0052](adr/0052-open-entrance-limits.md), `TEST-ENTRY-001`~`007`). 가입의 `409`로 아이디 존재를 알 수 있는 점은 제한 안에서 남아 있다. 클라이언트는 `429 too_many_attempts`의 `Retry-After`(초)만큼 기다린 뒤 다시 시도한다 | 8장의 절차 | [user-approval.md](user-approval.md) 11장 |

[user-approval.md](user-approval.md) 6장의 오류 표에는 `validation_error`, `terms_version_mismatch`, `signup_disabled`, `idempotency_conflict`, `invalid_change_token`, `unauthorized`(인증 헤더 없음)가 빠져 있다.

## 11. 클라이언트 인수 시험

실제 서버를 대상으로 확인한다.

1. 승인 전 계정은 맞는 비밀번호로도 토큰을 받지 못하고, 대기·반려(사유 표시)·재신청이 화면에서 이어진다.
2. 가입 응답을 잃고 다시 제출해도 신청은 하나다.
3. 임시 비밀번호 로그인에서 강제 변경을 거쳐 작업 화면에 들어간다.
4. 액세스 토큰이 만료되어도 로그아웃하지 않고 갱신한다.
5. 여러 요청이 동시에 만료를 만나도 갱신 요청은 한 번이다.
6. 갱신 응답을 잃고 60초 안에 다시 보내면 세션이 유지된다.
7. 철회하면 클라이언트는 60초 안팎에 잠기고, 캐시한 스킬·아티팩트 내용이 남지 않는다.
8. 로그아웃과 사용자 전환 뒤 이전 사용자의 세션과 작업이 남지 않는다.
9. CLI, 화면 없는 실행, 자동화, 모바일 등 모든 진입점에서 미승인 사용자는 실행할 수 없다.
10. 관리자가 스킬 사용 권한을 끄면 스킬 API만 `403 skill_access_denied`를 받고 로그아웃 없이 로그인, 갱신, 아티팩트는 계속 쓸 수 있으며, `/me`의 `skillAccess`가 `false`로 바뀐다. 켜면 곧바로 복구된다.
11. 계정 폐기를 신청해도 승인 전까지 계속 쓰고 취소할 수 있다. 반려되면 사유를 보여 주고, 승인되면 로그인 화면으로 돌아가 캐시를 지운다.
12. 기기 등록이 필수인 동안 로그인은 `deviceId`를 보내고, 기기가 없으면 등록 창(`device_registration_required`)을 거쳐 `POST /auth/device`로 등록·로그인한다(자동 등록은 없다). 계정당 1대이며 같은 `deviceId`를 다시 보내면 `200`이다. 응답이 유실된 뒤 같은 `deviceId`로 재시도해 등록이 끝난다. 다른 PC는 비밀번호가 맞아도 `device_mismatch`이고 등록 PC 이름이 보이며, 복사한 refresh 토큰은 다른 PC에서 `403 device_mismatch`이되 주인의 세션은 그대로다. 관리자의 임시 비밀번호는 기기를 등록하지 못한다(변경은 `204`, 다시 로그인). 기기 초기화를 사유와 함께 요청하고 `PENDING`·`REJECTED`(사유)를 로그인 때 보여 주며, 승인되면 모든 세션이 끝나고 새 PC를 등록한다. 해제도 모든 세션을 끝낸다. `기기 등록 필수`가 꺼진 동안에는 `deviceId` 없이도 로그인된다. 숫자 매칭은 등록 기기가 있는 계정·`deviceId`가 같은 세션만 승인할 수 있다. 로그아웃·비밀번호 변경·사용자 전환 뒤에도 `deviceId`가 남아 있다. 초기화 요청이 접수되면 등록된 PC의 알림함에 `device.reset_requested`가 오고(사유·요청 PC 없음), 그 PC만 "내가 요청하지 않았다"로 철회할 수 있다(다른 PC는 `403`). `deviceId`는 OS 보안 저장소가 실제로 봉인할 때만 저장하고, 쓸 수 없으면 평문으로 내려가지 않고 서버 로그인을 막고 이유를 보여 준다.
13. 웹에서 만든 요청이 `session/status`의 `pendingTwoFactor`, 앱 포커스, 새로고침 버튼으로 보이고, 숫자를 입력하면 승인되며, 3초 안의 반복 조회는 하지 않는다. 숫자를 3번 틀리면 그 요청이 끝나고 연속 5번이면 15분 잠긴다.
