# adehone 연계 버전 연동 규격: 가입과 로그인

**대상은 추후 개발할 adehone 서버 연계 버전(이하 "클라이언트")이다.** 현재의 로컬 버전은 로그인과 서버 연계가 없으며 이 문서와 무관하다.

- 필드와 형식의 기준: [`contract/openapi.json`](../contract/openapi.json)
- 이 문서: 클라이언트가 지켜야 할 동작과, 계약에 드러나지 않는 서버 동작
- 설계 근거: [user-approval.md](user-approval.md) 3~8장, [architecture.md](architecture.md) 7장
- 확인 기준: `develop` `fc9847a`, 2026-12-04. 주요 동작은 임시 서버를 실제로 호출해 확인했다. 설계문서와 다르거나 보완이 필요한 점은 12장에 모았다.

범위는 가입, 로그인, 세션, 사용 허가증이다. 스킬·아티팩트 API는 [content-sharing.md](content-sharing.md)를 본다.

## 1. 설치 시 제공할 값

사용자는 아래 값을 입력하지 않는다. 설치 관리자가 관리형 설정으로 제공한다.

| 값 | 얻는 방법 | 용도 |
|---|---|---|
| 서버 origin (`https://...`) | 설치 환경 | 모든 요청의 대상 |
| 신뢰할 인증서(사설 CA) | 설치 환경 | TLS 검증 |
| `serverId`, `kid`, `publicKey` | 서버에서 `adehone-admin show-lease-public-key` | 사용 허가증 검증 |

```json
{
  "serverId": "srv_n11E32xSOPXziM9UkY1S0Q",
  "kid": "lk_5FtlYrxxfFwDIKglt79G_w",
  "publicKey": "kzHTjolu9kcPMBpJVgXWFepoA06HSFDhY4GdnbYdNyk="
}
```

- 서버는 루프백에서 HTTP만 받는다. 클라이언트는 앞단 프록시가 종단하는 **HTTPS**로만 접속한다.
- origin은 설정값과 정확히 비교하고, 리다이렉트를 따라가지 않는다.
- 서버 origin이 바뀌면 세션, 허가증, 콘텐츠 키를 폐기한다.
- 서버가 사내망이나 VPN에서만 접속된다고 가정하지 않는다.

## 2. 공통 규약

- 경로 접두사는 `/v1/adehone`, 본문은 JSON(`Content-Type: application/json`)이다.
- 인증이 필요한 요청은 `Authorization: Bearer <accessToken>`을 쓴다. 쿠키는 쓰지 않는다.
- 식별자와 토큰은 불투명 문자열이다. 형식을 해석하지 않는다.

| 값 | 단위·형식 |
|---|---|
| `session.expiresAt` | Unix **밀리초** |
| 허가증의 `issuedAt`, `expiresAt` | Unix **초** |
| `me.approvedAt` 등 문자열 시각 | `YYYY-MM-DDTHH:MM:SSZ` |
| `retryAfterSeconds`, `Retry-After`, `nextCheckSeconds` | 초 |

**오류 본문**

```json
{ "code": "account_rejected", "message": "Your signup application was rejected", "details": { "reason": "부서 확인 필요" } }
```

- 분기는 **HTTP 상태와 `code`** 로 한다. `message`는 영어이며 바뀔 수 있으므로 화면 문구는 클라이언트가 `code`로 정한다.
- 예외: 본문이 JSON이 아니거나(`400`), 필드가 빠졌거나(`422`), `Content-Type`이 틀리면(`415`) **일반 텍스트**가 온다. JSON 해석에 실패해도 동작해야 한다.

## 3. 전체 흐름

```
[가입]    GET signup-form ─▶ POST signups ─▶ 202 PENDING
                                              │ 관리자(또는 사용자 승인 대리자)가 콘솔에서 처리
                       ┌──────────────────────┴───────────────┐
                     반려                                    승인
        login → 403 account_rejected(reason)                   │
        POST signups/resubmit → 202 PENDING                    ▼
[로그인]  POST auth/login ─▶ 200 {session, user, deviceId, lease}
              └ 403 password_change_required ─▶ POST auth/password ─▶ 200 (같은 형식)
[사용 중] POST session/status (약 60초마다) ─▶ 허가증 갱신
          POST auth/refresh (액세스 토큰 만료 전)
[종료]    POST auth/logout
```

승인 결과를 알려 주는 알림 API는 없다. 사용자는 로그인을 시도해 `account_pending` 또는 `account_rejected`로 확인한다.

## 4. 계정 상태

| 상태 | 로그인 결과(비밀번호가 맞을 때) | 의미 |
|---|---|---|
| `PENDING` | `403 account_pending` | 승인 대기 |
| `ACTIVE` | `200` | 사용 가능 |
| `REJECTED` | `403 account_rejected`, `details.reason` | 반려. 재신청 가능 |
| `REVOKED` | `403 account_revoked` | 승인 철회. 관리자만 재승인 |
| `DELETED` | `401 invalid_credentials` | 삭제. 같은 아이디로 다시 가입 불가 |

비밀번호가 틀리거나 없는 아이디면 상태와 관계없이 `401 invalid_credentials`다. 승인 전에는 어떤 토큰도 발급하지 않는다.

## 5. 가입

### 5.1 `GET /v1/adehone/signup-form` (인증 없음)

```json
{
  "signupEnabled": true,
  "fields": [
    { "key": "loginId", "label": "아이디", "fieldType": "text", "required": true },
    { "key": "name", "label": "이름", "fieldType": "text", "required": true },
    { "key": "departmentId", "label": "부서", "fieldType": "select", "required": true },
    { "key": "purpose", "label": "사용 목적", "fieldType": "textarea", "required": true },
    { "key": "termsAccepted", "label": "개인정보 수집 동의", "fieldType": "checkbox", "required": true }
  ],
  "departments": [ { "id": "dep_...", "name": "Engineering", "active": true } ],
  "termsVersion": "2026-12-v1",
  "termsText": "사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.",
  "passwordPolicy": { "minLength": 10, "maxLength": 128, "forbidLoginId": true }
}
```

- `signupEnabled`가 `false`면 가입 화면을 열지 않고 접수 중지를 안내한다.
- 비밀번호와 확인 입력은 `fields`에 없다. `passwordPolicy`로 그린다. **비밀번호 확인은 화면에서만 비교하고 보내지 않는다.**
- `termsAccepted`는 요청 필드가 아니다. `termsText`를 보여 주고 동의를 받은 뒤, 표시한 `termsVersion`을 그대로 보낸다.
- 알 수 없는 `fieldType`이나 `key`가 와도 중단하지 않는다.

### 5.2 `POST /v1/adehone/signups` (인증 없음)

헤더 `Idempotency-Key`(선택, **사용 권장**): 제출 한 번에 UUID 하나를 만들고, 응답을 받지 못해 다시 보낼 때 같은 값을 쓴다. 같은 키와 같은 본문은 같은 `202`, 같은 키에 다른 본문은 `409 idempotency_conflict`다.

```json
{
  "loginId": "jane.doe", "password": "…", "name": "제인",
  "departmentId": "dep_...", "purpose": "프로젝트 개발에 사용합니다",
  "termsVersion": "2026-12-v1", "extra": {}
}
```

응답 `202 {"status":"PENDING"}`

| 필드 | 규칙 |
|---|---|
| `loginId` | 서버가 앞뒤 공백을 없애고 소문자로 바꾼 뒤 `^[a-z][a-z0-9._-]{3,31}$`. 변경 불가 |
| `password` | 10~128자, 아이디 포함 금지(대소문자 무시), 흔한 비밀번호 거부 |
| `name` | 앞뒤 공백 제외 1~100자 |
| `departmentId` | `signup-form`의 부서 `id` |
| `purpose` | 앞뒤 공백 제외 10~500자 |
| `termsVersion` | 서버의 현재 값과 같아야 한다 |
| `extra` | 선택. 임의의 JSON |

| 응답 | `code` | 클라이언트 처리 |
|---|---|---|
| 400 | `validation_error` (`details.field`) | 해당 입력란에 안내 |
| 400 | `invalid_department` | `signup-form`을 다시 불러와 부서를 다시 고르게 한다 |
| 400 | `terms_version_mismatch` | 약관을 다시 불러와 동의를 다시 받는다 |
| 403 | `signup_disabled` | 접수 중지 안내 |
| 409 | `login_id_unavailable` | 다른 아이디를 입력하게 한다(삭제된 아이디 포함) |
| 409 | `idempotency_conflict` | 새 키로 새 제출 |
| 429 | `too_many_attempts` | 대기 신청이 상한(기본 500)에 도달. `Retry-After`(300초) 뒤 다시 시도 |

### 5.3 `POST /v1/adehone/signups/resubmit` (아이디·비밀번호로 본인 확인)

반려된 신청만 다시 낼 수 있다. `Idempotency-Key`는 쓰지 않는다.

```json
{
  "loginId": "jane.doe", "currentPassword": "…", "newPassword": null,
  "name": "제인", "departmentId": "dep_...", "purpose": "…", "termsVersion": "2026-12-v1"
}
```

응답 `202 {"status":"PENDING"}`. `newPassword`를 생략하면 기존 비밀번호를 유지한다.

| 응답 | `code` | 처리 |
|---|---|---|
| 401 | `invalid_credentials` | 비밀번호 확인. 실패는 로그인 잠금 횟수에 포함된다 |
| 409 | `invalid_status_transition` | 반려 상태가 아니다. 로그인으로 상태를 확인한다 |
| 400 | `validation_error`, `terms_version_mismatch` | 5.2와 같다 |
| 429 | `too_many_attempts` | `Retry-After` 뒤 다시 시도 |

부서는 반드시 `signup-form`에서 방금 받은 목록의 값을 보낸다(12장 4번).

## 6. 로그인과 비밀번호

### 6.1 `POST /v1/adehone/auth/login`

```json
{
  "loginId": "jane.doe", "password": "…",
  "device": { "name": "Dev Mac", "os": "macOS 15", "appVersion": "1.0.0" }
}
```

```json
{
  "session": { "accessToken": "…", "refreshToken": "…", "expiresAt": 1796376244000 },
  "user": { "id": "usr_...", "loginId": "jane.doe", "name": "제인", "departmentId": "dep_...", "skillAccess": true },
  "deviceId": "dev_...",
  "lease": { "payloadB64": "…", "signatureB64": "…" }
}
```

| 응답 | `code` | `details` | 처리 |
|---|---|---|---|
| 401 | `invalid_credentials` | | 아이디 또는 비밀번호 오류. 만료된 임시 비밀번호도 이 코드다 |
| 403 | `account_pending` | | 승인 대기 안내 |
| 403 | `account_rejected` | `reason` | 사유 표시, 재신청 제공 |
| 403 | `account_revoked` | | 철회 안내 |
| 403 | `password_change_required` | `changeToken` | 6.2로 이동 |
| 429 | `too_many_attempts` | `retryAfterSeconds` | 남은 시간 안내 |

- 연속 5회 실패하면 15분 잠긴다. 잠긴 동안에는 맞는 비밀번호도 `429`다. 잠금이 끝난 뒤에도 성공하기 전에는 **한 번만 더 틀리면 다시 잠긴다.** 자동 재시도를 하지 않는다.
- 비밀번호는 요청에만 쓰고 저장하거나 기록하지 않는다.

### 6.2 `POST /v1/adehone/auth/password`

두 경우에 쓴다. 요청과 성공 응답(6.1과 같은 형식)은 같다.

| 경우 | `Authorization: Bearer` |
|---|---|
| 관리자가 초기화한 뒤의 강제 변경 | `password_change_required`의 `changeToken` |
| 사용자가 스스로 변경 | 현재 `accessToken` |

```json
{ "currentPassword": "…", "newPassword": "…" }
```

- `changeToken`은 10분 동안 한 번만 쓸 수 있고, 로그인 요청의 `device`에 묶인다. 다른 API에는 쓸 수 없다.
- 임시 비밀번호는 관리자가 따로 전달하며 24시간 유효하다. 강제 변경의 `currentPassword`는 임시 비밀번호다.
- 성공하면 **기존 세션이 모두 폐기**된다. 응답의 새 세션과 허가증으로 바꾼다.

| 응답 | `code` | 처리 |
|---|---|---|
| 401 | `invalid_credentials` | 현재 비밀번호가 틀렸거나 임시 비밀번호 만료. **로그아웃하지 않는다** |
| 401 | `invalid_change_token` | 로그인부터 다시 |
| 401 | `session_revoked` | 8장의 절차 |
| 403 | `account_revoked` | 철회 처리 |
| 400 | `validation_error` | 비밀번호 규칙 위반, 또는 현재와 같은 비밀번호 |

## 7. 세션

### 7.1 토큰 규칙

| 항목 | 값 |
|---|---|
| 액세스 토큰 | 10분 |
| refresh 토큰 | 사용할 때마다 교체. 현재 만료 시각은 없다(12장 3번) |
| 보관 | OS 보안 저장소. 쓸 수 없으면 메모리에만 둔다. 서버 origin에 묶는다 |

### 7.2 `POST /v1/adehone/auth/refresh` (인증 헤더 없음)

요청 `{"refreshToken":"…"}`, 응답 `{"session":{...}}`. 실패는 `401 session_revoked`.

**클라이언트 필수 규칙**

1. **갱신은 한 번에 하나만 보낸다.** 프로세스와 창을 통틀어 직렬화하고, 기다리던 요청은 그 결과를 함께 쓴다. 같은 토큰으로 동시에 보내면 `200`을 받고도 쓸 수 없는 토큰이 올 수 있다(12장 1번).
2. 받은 새 토큰 쌍은 이전 것을 지우기 전에 저장한다.
3. 응답을 받지 못했으면 **60초 안에** 같은 refresh 토큰으로 다시 보낸다. 같은 후속 토큰을 받는다.
4. 60초가 지난 뒤 직전 토큰을 다시 쓰면 도난으로 보고 **그 세션 계열 전체를 폐기**한다.
5. 갱신하면 이전 액세스 토큰은 즉시 무효가 된다.
6. (권장) 만료 약 1분 전에 갱신한다.

### 7.3 `POST /v1/adehone/session/status`

요청 `{"appVersion":"1.0.0"}`

```json
{ "status": "ACTIVE", "user": { "...": "..." }, "lease": { "...": "..." }, "nextCheckSeconds": 60 }
```

- 시작할 때와 `nextCheckSeconds`(현재 60초)마다 호출한다.
- 응답의 `user`와 `lease`로 교체한다. 이름과 부서는 바뀔 수 있고 `user.id`는 유지된다.
- `user.skillAccess`가 `false`면 관리자가 이 사용자의 스킬 사용을 끈 것이다. 스킬 화면을 닫고 캐시한 스킬 내용을 지운다. 이 상태에서 스킬 API(`/v1/adehone/skills*`, `/v1/adehone/skill-shares*`)를 부르면 `403 skill_access_denied`이며, 로그아웃하지 않는다. 로그인, 갱신, 아티팩트는 영향이 없다. 스킬 전달 방식은 [content-sharing.md](content-sharing.md)를 본다.
- 철회된 계정은 `403 account_revoked`다(폐기 후 30일 동안). 이 사유를 알려 주는 경로는 로그인과 이 API다.

### 7.4 `GET /v1/adehone/me`

`{id, loginId, name, departmentId, status, approvedAt?, skillAccess}`

### 7.5 `POST /v1/adehone/auth/logout`

액세스 토큰 인증과 본문 `{"refreshToken":"…"}`이 필요하며 `204`다. 현재 세션 하나를 끝낸다.

- 액세스 토큰이 만료되었으면 `401`이므로, 갱신한 뒤 로그아웃한다.
- **서버 호출이 실패해도** 로컬의 토큰, 허가증, 콘텐츠 키와 평문은 지운다.

## 8. `401`과 `403` 처리 절차

`401 session_revoked`는 **액세스 토큰이 만료된 경우에도** 온다. 이 코드만 보고 로그아웃하지 않는다.

```
보호된 요청 ─▶ 401 session_revoked
   └▶ 이 토큰으로 아직 갱신하지 않았으면 auth/refresh (직렬화)
         ├ 200 ─▶ 새 토큰으로 원래 요청을 한 번 더
         ├ 401 ─▶ 갖고 있던 액세스 토큰으로 session/status 한 번
         │          ├ 403 account_revoked ─▶ 철회 처리
         │          └ 그 밖의 401         ─▶ 세션 삭제, 로그인 화면
         └ 5xx·연결 실패 ─▶ 로그아웃하지 않는다. 허가증 판단(9장)
```

- `401 invalid_credentials`, `401 invalid_change_token`은 세션 종료가 아니다.
- `403 skill_access_denied`도 세션 종료가 아니다. 스킬 기능만 닫는다(7.3).
- `403 account_revoked`: 세션과 허가증을 지우고, 공유 스킬·아티팩트의 콘텐츠 키와 복호화한 평문을 삭제한다. 새 에이전트·터미널·자동화를 막고 실행 중인 작업에는 정상 종료를 요청한다. 사용자의 로컬 소스와 파일은 지우지 않는다.
- `5xx`와 연결 실패로는 로그아웃하지 않는다.

## 9. 사용 허가증 (lease)

서버에 연결할 수 없을 때 계속 사용할 수 있는지 판단하는 서명 문서다. **API 인증에는 쓰지 않는다.**

```json
{ "payloadB64": "<base64>", "signatureB64": "<base64>" }
```

`payloadB64`를 풀면 다음 JSON이다.

```json
{ "v": 1, "kid": "lk_...", "userId": "usr_...", "deviceId": "dev_...", "serverId": "srv_...",
  "issuedAt": 1796375644, "expiresAt": 1796462044 }
```

**검증 순서**

1. 두 값을 표준 base64(패딩 포함)로 푼다. 서명은 64바이트다.
2. 설치 설정의 `publicKey`(원시 32바이트의 base64)로 **풀어낸 payload 바이트 그대로** Ed25519 서명을 확인한다. JSON을 다시 직렬화해 확인하지 않는다.
3. `v`는 1, `kid`와 `serverId`는 설치 설정, `userId`와 `deviceId`는 현재 로그인한 값과 같아야 한다.
4. `expiresAt`이 현재보다 뒤여야 한다.
5. 마지막으로 확인한 서버 시각보다 PC 시계가 이전이면 온라인 확인을 요구한다.

- 유효 시간은 기본 24시간이며 관리자가 0~168시간으로 정한다. **0이면 `expiresAt`이 `issuedAt`과 같아** 항상 온라인이어야 한다.
- 오프라인으로 분리한 PC에는 허가증이 만료될 때까지 철회가 반영되지 않는다.

**검증 시험용 값** (1장의 예시 키로 서명한 값. 만료 판단은 제외하고 서명만 확인한다)

```json
{
  "payloadB64": "eyJ2IjoxLCJraWQiOiJsa181RnRsWXJ4eGZGd0RJS2dsdDc5R193IiwidXNlcklkIjoidXNyX3RGZ1pQbjZwMllLb1VHWTR3SUNLNWciLCJkZXZpY2VJZCI6ImRldl9LeXE4eHJEWVluYlhhQ29RQXZrd1BnIiwic2VydmVySWQiOiJzcnZfbjExRTMyeFNPUFh6aU05VWtZMVMwUSIsImlzc3VlZEF0IjoxNzk2Mzc1NjQ0LCJleHBpcmVzQXQiOjE3OTY0NjIwNDR9",
  "signatureB64": "jgldHwjRdikNBJTz8nWBM/DDqI2LD5Dq718ixcYATtL0xDdJbhmLUmvTXdG6dbT93jX/RP9axDwPB8H/KvFUDg=="
}
```

## 10. 기기

- 클라이언트는 키도 ID도 만들거나 보관하지 않는다. 로그인 때 `device: {name, os, appVersion}`만 보내고 `name`은 PC 이름, `os`는 OS 이름과 버전을 쓴다([ADR-0012](adr/0012-device-identity-without-public-key.md)).
- `name`·`os`는 앞뒤 공백을 지운 뒤 1~100자여야 한다. 어기면 `400 validation_error`이고 `details.field`는 `device.name` 또는 `device.os`다.
- 같은 사용자가 같은 `name`·`os`로 다시 로그인하면 같은 `deviceId`를 받고 버전만 갱신한다. 이름·OS가 같은 PC 두 대는 한 기기로 합쳐지고, PC 이름을 바꾸면 새 기기가 된다.
- 새 PC이거나 관리자가 기기를 폐기했으면 새 `deviceId`를 받는다.

## 11. 클라이언트 동작

### 11.1 시작

```
저장한 세션이 있는가
  ├ 없음 ─▶ 로그인 화면
  └ 있음 ─▶ (필요하면 갱신) session/status
              ├ 200            ─▶ 허가증 갱신, 작업 화면
              ├ 401, 403       ─▶ 8장
              └ 5xx, 연결 실패 ─▶ 허가증이 유효하면 작업 화면(오프라인 표시), 아니면 연결 필요 화면
```

### 11.2 게이트 요구사항

[user-approval.md](user-approval.md) 8장을 따른다. 요지는 다음과 같다.

- 판정은 메인 프로세스에서 한다.
- 데스크톱 창, 화면 없는 실행, 백그라운드, CLI·로컬 RPC, 모바일·원격, 예약 자동화, 딥링크에 같은 게이트를 적용한다.
- 통과하기 전에는 자동화·봇·커넥터를 시작하지 않는다.
- 로그아웃이나 다른 사용자 로그인 때 이전 사용자의 작업을 끝내고, 데이터를 사용자별로 분리한다.
- 화면 없는 실행을 위한 기기 등록 코드는 아직 없다. 그 전에는 실행을 차단한다.

### 11.3 관리자의 처리가 클라이언트에 보이는 모습

| 관리자 처리 | 실행 중인 클라이언트 | 이후 로그인 |
|---|---|---|
| 가입 승인 | - | `200` |
| 가입 반려 | - | `account_rejected`(사유) |
| 정보 변경 | 세션 유지, 다음 `session/status`의 `user`에 반영 | 변경한 정보 |
| 승인 철회 | `session/status`는 `account_revoked`, 다른 API와 갱신은 `session_revoked` | `account_revoked` |
| 재승인 | 철회 전 토큰은 계속 `account_revoked`. **다시 로그인해야 한다** | `200` |
| 삭제 | `session_revoked` | `invalid_credentials`, 재가입 불가 |
| 비밀번호 초기화 | `session_revoked` | 임시 비밀번호 → `password_change_required` |
| 잠금 해제 | - | 바로 가능 |
| 세션 강제 종료 | `session_revoked` | `200` |
| 기기 폐기 | `session_revoked` | `200`, 새 `deviceId` |
| 허가증 유효 시간 변경 | 다음에 받는 허가증부터 적용 | - |
| 가입 접수 중지 | - | 로그인에는 영향 없음. 새 가입은 `signup_disabled` |

## 12. 설계문서와 다르거나 서버 보완이 필요한 점

| # | 중요도 | 현재 동작 | 클라이언트 대응 | 서버 보완안 |
|---|---|---|---|---|
| 1 | 높음 | 같은 refresh 토큰으로 동시에 갱신하면 여러 요청이 `200`을 받지만 저장되는 것은 하나뿐이다. 6건 동시 요청을 5회 반복해 최대 5건이 쓸 수 없는 토큰이었다 | 7.2의 직렬화 | 갱신이 반영되지 않은 요청에는 저장된 후속 토큰이나 `401`을 반환 |
| 2 | 높음 | 로그인한 상태의 비밀번호 변경에서 현재 비밀번호를 틀려도 횟수를 세거나 잠그지 않는다(8회 확인). 액세스 토큰이 유출되면 비밀번호를 계속 시험할 수 있다 | 자동 재시도 금지 | 로그인과 같은 실패 횟수·잠금 적용 |
| 3 | 중간 | refresh 토큰에 만료 시각이 없어 폐기하기 전까지 유효하다. 직전 세대보다 오래된 토큰의 재사용은 `401`일 뿐 계열을 폐기하지 않는다 | 로그아웃 때 반드시 호출 | 절대 만료와 미사용 만료 결정 |
| 4 | 중간 | 재신청은 부서를 검사하지 않는다. 없는 부서는 `500`, **비활성 부서는 접수**된다 | 방금 받은 부서 목록만 사용 | 가입과 같은 `invalid_department` 검사 |
| 5 | 중간 | 본문 해석 오류는 `{code, message}`가 아니라 일반 텍스트다(`TESTS.md`에 기록된 항목) | 2장의 예외 처리 | 공통 JSON 추출기 |
| 6 | 중간 | 액세스 토큰 만료와 세션 폐기가 같은 `401 session_revoked`다. [user-approval.md](user-approval.md) 6장의 "이 코드를 받으면 로그아웃" 문장만으로는 만료 때 로그아웃하게 된다 | 8장의 절차 | 만료 코드를 나누거나 설계문서를 8장에 맞춤 |
| 7 | 낮음 | 잠금이 끝난 뒤 한 번만 틀려도 다시 15분 잠긴다 | 남은 시간 안내 | 잠금 만료 때 횟수 초기화 여부 결정 |
| 8 | 낮음 | 가입 접수를 중지해도 재신청은 접수된다 | - | 의도인지 결정 |
| 9 | 낮음 | 가입 항목은 고정이다. 설계의 항목별 표시·필수 설정(사번·이메일 등)은 없고 `extra`는 검사하지 않는다 | 5.1 | 항목 설정 범위 결정 |
| 10 | 낮음 | IP별 가입·로그인 제한이 없고, 가입의 `409`로 아이디 존재를 알 수 있다 | - | [user-approval.md](user-approval.md) 11장 |
| 11 | 낮음 | 허가증 서명 키는 하나이며 교체 명령이 없다 | `kid`가 다르면 거부 | 교체 절차와 여러 키 배포 |

[user-approval.md](user-approval.md) 6장의 오류 표에는 `validation_error`, `invalid_department`, `terms_version_mismatch`, `signup_disabled`, `idempotency_conflict`, `invalid_change_token`, `unauthorized`(인증 헤더 없음)가 빠져 있다.

## 13. 클라이언트 인수 시험

실제 서버를 대상으로 확인한다.

1. 승인 전 계정은 맞는 비밀번호로도 토큰을 받지 못하고, 대기·반려(사유 표시)·재신청이 화면에서 이어진다.
2. 가입 응답을 잃고 다시 제출해도 신청은 하나다.
3. 임시 비밀번호 로그인에서 강제 변경을 거쳐 작업 화면에 들어간다.
4. 액세스 토큰이 만료되어도 로그아웃하지 않고 갱신한다.
5. 여러 요청이 동시에 만료를 만나도 갱신 요청은 한 번이다.
6. 갱신 응답을 잃고 60초 안에 다시 보내면 세션이 유지된다.
7. 철회하면 온라인 클라이언트는 60초 안팎에 잠기고, 콘텐츠 키와 평문이 남지 않는다.
8. 서버를 끄면 허가증이 유효한 동안만 사용할 수 있고, 시계를 되돌려도 연장되지 않는다.
9. 서명, `serverId`, `kid`, 사용자, 기기가 다른 허가증을 거부한다.
10. 로그아웃과 사용자 전환 뒤 이전 사용자의 세션과 작업이 남지 않는다.
11. CLI, 화면 없는 실행, 자동화, 모바일 등 모든 진입점에서 미승인 사용자는 실행할 수 없다.
12. 관리자가 스킬 사용 권한을 끄면 스킬 API만 `403 skill_access_denied`를 받고 로그아웃·게이트 차단 없이 로그인, 갱신, 아티팩트는 계속 쓸 수 있으며, `session/status`의 `user.skillAccess`가 `false`로 바뀐다. 켜면 곧바로 복구된다.
