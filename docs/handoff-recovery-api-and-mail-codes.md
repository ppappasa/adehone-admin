# 인수인계: 열린 입구 접수 제한(#97) 병합 이후 — 찾기 API와 메일 코드 단계

> 작성: 2026-12-18, `develop` `86051b2`(PR #115 병합) 기준. 새 세션이 별도 설명 없이 바로 이어 갈 수 있게 쓴 자료다. 기준 설계는 [ADR-0052](adr/0052-open-entrance-limits.md), [ADR-0049](adr/0049-app-number-matching-second-factor.md), [ADR-0044](adr/0044-open-account-pages-and-recovery.md), [ADR-0051](adr/0051-mail-smtp-connection.md)이고, 다르면 ADR·`CLAUDE.md`가 우선한다. 메일·문자 쪽 이전 인수인계는 [handoff-mail-sms-integration.md](handoff-mail-sms-integration.md)(SMTP 구현 현황, 함정 목록)다.

> **2026-12-18 갱신**: 아래 §5 ②(찾기 열린 API, 앱 숫자 매칭 경로, 이슈 #83)는 PR #118로 `develop`에 병합됐다. **② 보조(관리자 중개 요청)도 브랜치 `ppappasa/admin-mediated-recovery-request`에서 구현·검증을 끝냈다(커밋·PR 전)**: [ADR-0053](adr/0053-admin-mediated-recovery-request.md)(accepted), `TEST-RCV-001`~`006`, 시뮬레이터 `S22`. §4의 "없는 것" 중 관리자 중개 요청은 이미 된 것이다. 남은 것은 **③, ④**다. 구현 위치는 §3의 마지막 줄을 본다.

> **2026-12-18 갱신 2 (브랜치 `ppappasa/issue-93-mail-code-recovery`)**: §5 ③의 **앞 절반**을 구현했다 — 발송 대기열·작업자, 연락처(이메일) 인증 표식, 설정 > 연동의 발송 현황, 계정 화면의 `인증하기`. 기준은 [ADR-0054](adr/0054-mail-queue-and-email-verification.md)(accepted), 시험은 `TEST-MAILQ-001`~`009`·`TEST-VERIFY-001`~`010`이다. **남은 것은 ③의 뒤 절반(찾기 코드 단계)과 ④**다. 이어 갈 사람은 §5 ③을 먼저 본다.

## 1. 한 줄 요약

로그인 없이 부르는 입구(가입·재신청·앱 로그인·콘솔 로그인)에 **접속 주소·아이디·전체별 접수 제한이 들어갔다**(#97, PR #115). 이것은 **찾기(비밀번호·아이디) 열린 API를 열기 위한 선행 조건**이었고, **그 API와 메일 코드 단계는 아직 없다.** 다음 작업은 찾기 API(#83)이고, 메일 발송 대기열과 코드 단계는 그 위에 얹는다.

## 2. 먼저 읽을 것

1. `CLAUDE.md` — 불변 규칙(감사 원자성, 오류 형식, 연락처 봉인, `adehone:v1:` 라벨 유지)
2. [ADR-0052](adr/0052-open-entrance-limits.md) — 방금 병합한 접수 제한(결정 1~8). 2026-12-18에 `accepted`로 올렸다(§6 참고)
3. [ADR-0049](adr/0049-app-number-matching-second-factor.md) 결정 7 — 찾기 API의 모양(진짜·가짜 챌린지, 확인 응답). 결정 11 — `recoveryChannels`
4. [ADR-0044](adr/0044-open-account-pages-and-recovery.md) 결정 6·7 — 관리자 중개 요청(기본 경로), 메일·문자가 더하는 코드 단계
5. [ADR-0051](adr/0051-mail-smtp-connection.md) 결정 3·7 — 메일은 선택 사항, 발송은 대기열로(첫 발송 기능과 함께 만든다)
6. `docs/user-approval.md` §6(API 표, 170~171행이 찾기 API), §11(보안), `TESTS.md`(`TEST-ENTRY-*`, `TEST-2FA-*`)
7. 이슈 [#83](https://github.com/ppappasa/synapse-lab-console/issues/83)(아이디·비밀번호 찾기), [#97](https://github.com/ppappasa/synapse-lab-console/issues/97), [#93](https://github.com/ppappasa/synapse-lab-console/issues/93)

## 3. 이미 된 것

| 영역 | 내용 | 위치 |
|---|---|---|
| 접속 주소 판별 | 소켓 주소 + `SYNAPSE_LAB_TRUSTED_PROXIES`(기본 loopback)의 프록시가 보낸 `X-Forwarded-For`만 오른쪽부터 읽음, IPv6는 /64. 핸들러에서는 `ClientIp` 추출기로 받는다 | `server/crates/api/src/client_ip.rs`, `AppState::resolve_client` |
| 제한기 | 메모리, 응용 시계. `Entry`(입구)·`Scope`(주소·아이디·전체)·`default_rule` 표. `admit`(모든 호출을 센다), `check_failures`+`record_failure`(실패만 센다), 키 상한 20,000, 매시간 정리 | `server/crates/api/src/entry_limit.rs` |
| 연결된 입구 | 가입, 재신청, 앱 로그인, 콘솔 로그인. 모두 핸들러 맨 앞(해시·조회 전)에서 검사 | `handlers/user_auth.rs`, `handlers/admin.rs` |
| 기록·화면 | 전체 한도에 처음 걸릴 때만 감사 `entry.limit_reached`(값 없음), 서버 정보에 신뢰 프록시 목록과 무시된 헤더 경고 | `entry_limit::refuse`, `ServerInfoSettings.tsx`, `GET /admin/api/system/status` |
| 시험 | 계약 7개, 단위 20개(`client_ip` 11 + `entry_limit` 9), 콘솔 2개, 시뮬레이터 S20 | `tests/contract/tests/entry_limits.rs`, `TESTS.md` `TEST-ENTRY-001`~`007` |
| 2차 인증 기반(#94, 이전 작업) | 기기 등록, 챌린지 발급(`issue_challenge`), **가짜 챌린지**(`issue_decoy`), 확인(`confirm_challenge`), 앱 승인·거부 API | `server/crates/api/src/two_factor.rs`, `handlers/two_factor.rs` |
| 메일(#93, 이전 작업) | SMTP 연결 등록·시험 발송(`설정 > 연동`), `available` = 저장됨 **그리고** 마지막 시험 성공 | `server/crates/api/src/mail.rs`, `handlers/mail_settings.rs` |

| 관리자 중개 요청(#83, ADR-0053) | `POST /v1/synapse-lab/recovery/{password,login-id}/admin-request`(항상 열림, 같은 202, 응답 뒤 접수), 관리자 결재함 `RECOVERY` 종류·요약 `pendingRecoveryRequests`, `GET·POST /admin/api/users/recovery-requests…`(시스템·사용자 관리자만), 승인 = 관리자 초기화와 같은 효과를 한 트랜잭션에, 처리 이력 `PASSWORD_RECOVERY_*`·`LOGIN_ID_RECOVERY_*`, 보존·폐기·이력 삭제 연결, 열린 화면의 "관리자에게 요청" | `server/crates/api/src/handlers/recovery_request.rs`, `handlers/recovery.rs`, `migrations/0035_recovery_requests.sql`, `console/src/components/RecoveryRequestDetail.tsx`, `console/src/signup/RecoveryPage.tsx`, `tests/contract/tests/recovery_request.rs`(`TEST-RCV-001`~`005`), `console/src/RecoveryRequest.test.tsx`(`TEST-RCV-006`), 시뮬레이터 `S22` |
| 메일 대기열·이메일 인증(#93, ADR-0054) | `mail_outbox`(주소·코드를 봉인, 끝나면 NULL, 사실만 남김)와 시작할 때 도는 작업자(`mail_outbox::spawn`, 깨우기 `AppState::wake_mail_outbox`), 재시도 30초·2분·10분·최대 4번, 만료·연결 없음은 보내지 않고 닫음, 발송 한도(계정 5·주소 5·전체 500/24시간), 6자리 코드(10분·5회·1회용·계정당 1개·1분 간격), 인증 표식 `users.email_verified_mac`(계정+소문자 주소의 키 해시라 주소가 바뀌면 저절로 풀림), `POST /admin/api/auth/account/email-verification`·`.../confirm`, `GET /auth/account`의 `emailVerification`, 설정 > 연동의 `outbox` 요약, 계정 화면 `인증하기` 팝업 | `server/crates/api/src/mail_outbox.rs`, `handlers/email_verification.rs`, `contact.rs`(`email_mac`·`email_is_verified`), `mail.rs`(`send_message`·`is_available`), `migrations/0036_mail_outbox_email_verification.sql`, `console/src/components/EmailVerificationDialog.tsx`, `tests/contract/tests/mail_outbox.rs`·`email_verification.rs`, `tests/contract/src/fake_smtp.rs`(가짜 SMTP, 받은 메일 해독·코드 추출) |
| 찾기 열린 API(#83, 이 갱신) | `POST /recovery/password`·`/login-id`와 `.../confirm`, 진짜·가짜 챌린지(계정 사유 거절도 가짜), 만료 전에는 `pending`만, 접수 제한(`Entry::PasswordRecovery`·`LoginIdRecovery`), `signup-settings`의 `recoveryChannels`·`links.recoveryPassword`·`recoveryLoginId`, 열린 찾기 화면(숫자·대기·결과·만료), `confirm_challenge`에 용도 인자 | `server/crates/api/src/handlers/recovery.rs`, `entry_limit.rs`, `two_factor.rs`, `console/src/signup/RecoveryPage.tsx`, `tests/contract/tests/two_factor_recovery.rs`(`TEST-2FA-006`·`007`, `TEST-ENTRY-008`), 시뮬레이터 `S21` |

## 4. 아직 없는 것 (확인한 사실)

> 아래 첫 세 줄 중 `recovery` 열린 API, `recoveryChannels`, `links`의 찾기 주소는 이번 갱신으로 생겼다. 관리자 중개 요청과 그 뒤는 그대로 없다.

- `/v1/synapse-lab/recovery/*` 열린 API **전부**. 코드에 `recovery` 라우트는 안내 페이지(`/recovery/password`, `/recovery/login-id`)뿐이고, `RecoveryPage.tsx`는 "관리자에게 문의" 안내만 보여 준다.
- ~~관리자 중개 찾기 요청(ADR-0044 결정 6)~~: 2026-12-18에 구현했다(§3 마지막 줄).
- `signup-settings`의 `recoveryChannels`와 `links`의 찾기 주소. 없다(`grep recoveryChannels`가 비어 있다).
- ~~발송 대기열(`mail_outbox`)·작업자, 연락처 인증 표식~~: 2026-12-18에 구현했다(§3의 `ADR-0054` 줄). **아직 없는 것**: 아이디 찾기용 봉인 주소 검색 색인(HMAC), 찾기 메일 코드 단계(열린 API·화면·`recoveryChannels`의 `email`).
- 문자(SMS) 연동 전부(ADR 포함).

## 5. 다음에 할 일 (우선순위 제안)

### ② 찾기 열린 API — 앱 숫자 매칭 경로 (이슈 #83, ADR-0049 결정 7) — **구현 완료(2026-12-18, 커밋 전)**

구현하면서 정한 것: 계정 사유 거절(재발급 30초 한도, 잠긴 기기, 관리자 역할)도 가짜로 답한다. 거부·실패·교체된 진짜 요청은 만료 전까지 `two_factor_pending`으로 보이게 해 가짜와 구분되지 않게 했다(`Used`만 즉시 `expired`). 확인 주소에는 접수 제한을 두지 않았다(비밀 256비트, 수명 2분). 임시 비밀번호 발급은 챌린지를 쓴 뒤 별도 트랜잭션이라 그 사이 DB 오류가 나면 다시 요청해야 한다. 이름 비교는 공백만 다듬고 정확히 일치(대소문자 구분)이며 아이디는 대소문자 무시다. 아래는 구현 전 계획 원문이다.

전제 기능이 대부분 있어서 가장 작게 끝낼 수 있다.

- `POST /v1/synapse-lab/recovery/password`(아이디·이름), `POST .../recovery/login-id`(이름·부서). 진짜 챌린지는 **`ACTIVE`·관리자 역할 없음·기기 등록됨·잠금 없음**(아이디 찾기는 일치 계정이 정확히 하나)일 때만, 나머지는 `issue_decoy`로 **같은 모양·같은 시간**의 가짜를 준다. 응답 모양은 `docs/user-approval.md` 170행(`202 {challenge:{id, code, secret, expiresAt}}`).
- `POST .../recovery/password/confirm`, `.../login-id/confirm`: `two_factor::confirm_challenge`로 확인하고, 비밀번호는 기존 **관리자 초기화 경로**(임시 비밀번호 24시간·변경 강제·세션 폐기)로 발급해 한 번만 보인다. 감사 `user.password_recovery`·`user.login_id_recovery`(방법 `two_factor`, 값 없음). 응답은 `no-store`.
- **접수 제한을 이 입구에 붙인다.** `entry_limit.rs`에 `Entry::Recovery`를 더하고 `default_rule`에 한도를 정한다. 초안은 주소 1시간 5회, **아이디(입력)당 하루 3회**, 전체 하루 200회(#97 본문). 규칙: 핸들러 맨 앞에서 `admit`, 입력한 값이 있든 없든 같은 `429`, 입력한 아이디의 계정 존재 여부와 무관하게 센다(ADR-0049 결정 7). 아이디 찾기는 이름이 키다. `refuse`는 그대로 쓴다.
- `signup-settings`에 `recoveryChannels`(`["app"]`, 방법이 켜져 있고 `available`인 것만, 순서 `app`·`sms`·`email`)와 `links`의 찾기 주소를 더한다.
- 콘솔 열린 페이지: `RecoveryPage.tsx`에 요청 양식, 숫자·대기·만료 화면, 결과(임시 비밀번호는 한 번만, 아이디는 한 번만) 표시. 관리자 중개 요청은 모든 단계에서 계속 제안한다.
- 시험: 계약(진짜와 가짜가 같은 모양·시각인지, 한도, 확인 1회성, 감사에 값 없음), 시뮬레이터 시나리오(요청 → 앱에서 숫자 승인 → 확인). 챌린지를 승인하는 앱 쪽 호출은 시뮬레이터에 이미 있다(S17~S19가 기기·챌린지를 쓴다).

### ② 보조 — 관리자 중개 요청 (ADR-0044 결정 6) — **구현 완료(2026-12-18, 커밋 전)**

구현하면서 정한 것은 [ADR-0053](adr/0053-admin-mediated-recovery-request.md)에 있다. 요점: ①열린 입구 `POST /v1/synapse-lab/recovery/password/admin-request`·`/login-id/admin-request`는 앱 방법 스위치와 무관하게 항상 열려 있고 접수 제한은 숫자 확인과 따로 센다(`Entry::PasswordRecoveryAdmin`·`LoginIdRecoveryAdmin`). ②맞는 계정이 있든 없든 같은 `202 {received:true}`이고 요청은 응답 뒤 별도 작업에서 만든다(응답 시간이 일치 여부를 드러내지 않게). 테스트는 `AppState::wait_recovery_requests_filed`로 기다린다. ③계정이 활성·관리자 역할 없음·열린 요청 없음일 때만 만들고, 아이디 찾기는 일치 계정이 정확히 하나여야 하며, 입력한 값은 저장하지 않는다. ④**시스템·사용자 관리자만 결정한다(대리 승인자 제외: 임시 비밀번호는 계정에 들어가는 열쇠다)**. ⑤승인은 `admin::apply_password_reset_tx`(직접 초기화와 공유)로 같은 트랜잭션에서 하고 결과(임시 비밀번호·아이디)는 **승인자에게만 한 번** 준다. 서버는 신청자에게 보내지 않는다. ⑥열린 화면(`RecoveryPage.tsx`)은 숫자 확인 옆에 "관리자에게 요청"을 늘 보여 주고 "접수했습니다"만 말한다. 위치: `handlers/recovery_request.rs`(관리자), `handlers/recovery.rs`(열린 입구), 마이그레이션 `0035_recovery_requests.sql`, 콘솔 `components/RecoveryRequestDetail.tsx`. 안 한 것: 신청자에게 결과 알림(메일 단계가 생기면 함께), 한 이름을 둘이 쓰는 경우의 아이디 찾기(관리자에게 직접 문의).

### ③ 발송 대기열·메일 코드 단계 (이슈 #93 후속) — **앞 절반 구현 완료(2026-12-18, 커밋 전)**

**끝낸 것**: 대기열·작업자·재시도·발송 한도, 이메일 인증 표식과 계정 화면(§3의 `ADR-0054` 줄). 인증 방식은 "계정 주인이 `설정 > 계정`에서 받은 코드를 입력"으로 정했다(소유자 확인). 아래 "이어서 만드는 쪽이 알아야 할 것"을 먼저 읽는다.

**남은 것 — 찾기 코드 단계(다음 PR)**:

- **마이그레이션 0037이 먼저다.** `mail_outbox.kind`에 `CHECK (kind IN ('EMAIL_VERIFICATION'))`가 걸려 있어 새 종류(`RECOVERY_PASSWORD_CODE`, `RECOVERY_LOGIN_ID` 등)를 넣으려면 표를 다시 만들어야 한다(SQLite는 CHECK를 바꾸지 못한다). `Kind`(`mail_outbox.rs`)에 종류와 글(`render`)을 더하고 `NewMessage`의 `user_id`가 필수라는 점(찾기는 계정이 있을 때만 보냄)을 확인한다.
- **인증된 주소만 대상**: `contact::email_is_verified`가 곧 조건이다. 인증 안 된 계정·주소 없음·연결 없음·보내기 실패는 모두 "관리자에게 요청"으로 떨어진다(ADR-0044 결정 7).
- **첫 응답은 같은 `202`·같은 시간**: 대기열에 넣고 바로 돌아온다(작업자가 보내므로 이미 지켜진다). 단 **계정 조회·한도 검사·행 쓰기의 시간 차**가 연락처 유무로 달라지지 않게 한다. 가짜 응답은 행을 만들지 않으므로 DB 쓰기 한 번의 시간 차가 생긴다. 관리자 중개 요청처럼 "응답을 먼저 보내고 별도 작업에서 처리"(`begin_recovery_request` 방식)가 가장 단순하다.
- **발송 한도 검사(`check_send_limits_tx`)의 429는 열린 입구에서 그대로 내면 안 된다.** 인증 전용에서는 로그인한 본인의 일이라 429가 맞지만 열린 찾기에서는 "한도에 걸렸다"가 연락처 유무를 드러낼 수 있다. 한도에 걸리면 **조용히 보내지 않고** 같은 `202`를 준다.
- **비밀번호 찾기**: 코드를 받은 사람이 새 비밀번호를 정한다(ADR-0044 결정 7: 모든 세션 종료·감사). 관리자 초기화(`admin::apply_password_reset_tx`)는 임시 비밀번호를 만드는 쪽이라 그대로 쓰지 못한다. 새 비밀번호를 받는 경로를 새로 만든다(비밀번호 정책 검증, 이전 비밀번호와 다름, 잠금 해제, 세션 폐기).
- **아이디 찾기**: 이름·부서가 아니라 **주소**로 찾는다면 봉인된 주소의 검색 색인(HMAC, `hmac_secret`, 라벨은 `contact::email_mac`처럼 계정이 들어가지 **않는** 별도 도메인)이 필요하다. 이메일은 중복 허용(ADR-0026)이라 일치가 둘 이상이면 가짜 응답으로 처리한다. 색인은 인증된 주소만 담는 편이 작고 안전하다(`email_verified_mac`을 올릴 때 함께 쓰고, 주소가 바뀌면 지운다. `discard_for_user_tx`와 계정 삭제 경로 두 곳).
- **`signup-settings`의 `recoveryChannels`에 `email`**을 더한다(`app`·`sms`·`email` 순서, 방법이 켜져 있고 `available`일 때만). 메일 연결이 `available`이어도 계정마다 인증 여부가 달라 화면은 "주소를 쓰는 칸이 없는" 형태여야 한다: 아이디(와 이름)만 받고 **등록된 주소로** 보낸다. 화면에 쓴 주소로 보내지 않는다.
- 접수 제한: 새 `Entry`(`entry_limit.rs`)를 더하고, 위의 발송 한도와 별개로 둔다.
- 코드 확인 쪽은 `email_verifications`와 같은 모양(키 해시·10분·5회·1회용)이지만 용도가 다르므로 **표를 따로** 두거나 `purpose` 열을 더한다. 한 표를 같이 쓰면 인증 코드로 비밀번호를 바꾸는 사고가 난다.

**이어서 만드는 쪽이 알아야 할 것**:

- 작업자는 **서버를 시작할 때만** 돈다(`main.rs`의 `mail_outbox::spawn`). 시험 harness는 돌리지 않으므로 시험은 `TestServer::run_mail_outbox()`로 한 번씩 돌린다(`TEST-MAILQ-006`만 작업자를 직접 띄운다).
- 코드 메일에는 **여섯 자리 숫자만** 있어야 시험의 `six_digit_code`(첫 여섯 자리 연속 숫자)가 맞게 잡는다. 다른 숫자(연도 등)를 글에 넣으면 시험 헬퍼를 고쳐야 한다.
- 메일 글은 한국어·영어 병기다(계정별 언어 설정이 없다). 한글이 들어 있어 lettre가 본문을 base64나 quoted-printable로 인코딩하므로, 시험에서 받은 글을 읽을 때는 `fake_smtp::received_messages`를 쓴다.
- 인증 코드 요청은 로그인한 본인이라 한도에 걸리면 `429`로 알린다(`Retry-After`가 24시간 창에서 가장 오래된 발송이 빠지는 때).
- 한도 숫자(5·5·500)와 재시도 간격은 `mail_outbox.rs` 맨 위 상수 한 곳이다.
- 작업자가 한 서버 프로세스 안에서만 돈다. 같은 DB를 보는 서버를 둘 띄우면 `take_next`의 한 문장 선점이 중복 발송을 막지만 임대(2분) 만료 시 같은 행을 둘이 가져갈 수 있다.
- 계정 삭제(`admin.rs`의 tombstone)와 주소 변경(본인 `PATCH /auth/account`, 관리자 `PATCH /users/{id}`)은 `mail_outbox::discard_for_user_tx`를 부른다. **주소를 바꾸는 새 경로를 만들면 이 함수도 부른다**(인증 표식은 저절로 풀리지만 대기 중 메일·코드는 이 함수가 지운다).
- 관리자 사용자 상세에는 아직 `인증됨` 표시가 없다. 찾기 단계에서 관리자가 "이 사람은 메일 경로가 열려 있나"를 볼 수 있으면 편하므로 같은 PR에서 더하는 것을 고려한다(`GET /users/{id}`에 `emailVerified`).

### ④ 나머지

- 문자(SMS) ADR: 범용 HTTP 방식과 SSRF 방어(사설 대역·리다이렉트·크기·시간 제한).
- `설정 > 인증`의 `이메일`·`문자` 행(ADR-0049 결정 11).
- 실제 서버 확인: SMTP TLS/STARTTLS/사설 CA, 신뢰 프록시를 둔 nginx·Docker(`SYNAPSE_LAB_TRUSTED_PROXIES`). `TESTS.md` 갭 P1 두 줄이 이 확인을 기다린다.

## 6. 정리할 것 (이번 병합에서 남은 것)

- **ADR-0052는 `accepted`다**(2026-12-18, 소유자 확인). 확정된 결정에는 ①**콘솔 로그인에 계정 잠금을 두지 않은 것**(초안은 5회 15분 잠금, 관리자를 일부러 잠그는 공격 때문에 바꿈), ②**가입은 검증 오류도 센다**(NAT 사무실에서 빡빡할 수 있음), ③횟수가 메모리라 재시작하면 지워짐이 포함된다. 한도 숫자를 바꾸는 것은 `entry_limit.rs`의 표 한 곳이다.
- **이슈 #97은 열려 있다.** 찾기 요청 입구의 한도가 남았다(위 ②에서 함께 닫는다). 감사 로그 `client_ip` 칸에 주소를 남길지는 이번에 정하지 않았다(개인정보 성격, 보존 기간과 함께 결정).
- 새 입구를 만들 때마다 같은 규칙을 지킨다: 핸들러 맨 앞에서 검사, 입력값 유무와 무관한 같은 응답, 값은 로그·감사에 남기지 않는다.

## 7. 열린 결정

- ~~연락처 인증 표식의 방식~~, ~~발송 상한의 구체 값~~: ADR-0054에서 정했다(계정 화면에서 코드로 확인, 계정 5·주소 5·전체 500/24시간, 재시도 30초·2분·10분).
- 찾기 코드의 새 비밀번호 설정 화면의 모양, 아이디를 메일로 보낼지 화면에 보일지(ADR-0044는 화면에 아이디를 보이지 않는다고 했다)
- 찾기 요청 한도의 확정(초안: 주소 1시간 5회·아이디 하루 3회·전체 하루 200회)과, 한도에 걸린 요청이 같은 `Idempotency-Key` 재시도일 때의 처리(가입은 똑같이 센다)
- 메일 본문 언어(계정별 언어 설정이 없다. 지금 시험 메일은 영문·한글 병기)
- 문자 호출 양식의 SSRF 방어 방식

## 8. 함정과 규칙 (이번에 부딪힌 것)

- **시험 harness는 제한기를 꺼 둔다**(`tests/contract/src/lib.rs`의 `state.entry_limiter.set_enabled(false)`). 거의 모든 시험이 loopback 한 주소에서 부르기 때문이다. 제한을 시험하는 파일은 `entry_limits.rs`의 `limits_only(&server, &[...])`처럼 **필요한 규칙만 켠다**. 접속 주소는 `X-Forwarded-For`로 고른다(시험 서버의 피어가 loopback이라 기본으로 신뢰된다). 신뢰 프록시를 비운 상태는 `server.state().set_trusted_proxies(TrustedProxies::none())`.
- **시뮬레이터는 통로마다 다른 PC 주소를 보낸다**(`tools/linked-client-sim/src/address.mjs`, `Transport.address`). 같은 주소로 가입을 여러 번 보내는 시나리오는 한도에 걸리므로 시도마다 `ctx.newClient()`와 다른 아이디를 쓴다(S12 참고). `sim --admin-origin`으로 신뢰 목록 밖 서버에 붙이면 헤더가 무시된다.
- **새 감사 이름은 `console/src/lib/i18n.ts`의 한·영 `actions` 표에도 더한다.** 안 하면 `TEST-UI-049`(`console_activity_labels`)가 실패한다(이번에 `entry.limit_reached`를 더했다).
- **새 관리자 API의 필수 필드는 `delegate_approval.rs`의 공통 본문에도** 더한다(안 하면 권한 검사보다 먼저 `422`).
- **`cargo fmt --all --check`는 이전부터 `handlers/two_factor.rs`, `tests/contract/tests/two_factor_required.rs`에서 실패한다**(이번 변경과 무관). 새 파일만 `rustfmt --edition 2021 <파일>`로 맞추고, 무관한 서식 변경은 되돌린다.
- `export-openapi`의 첫 인자는 **출력 경로**다. `--help`를 넘기면 그 이름의 파일이 만들어진다(이번에 지웠다). 갱신은 `cargo run -q -p synapse-lab-api --bin export-openapi -- contract/openapi.json`, 확인은 `-- --check contract/openapi.json`.
- 콘솔에는 prettier가 설정되어 있지 않다. `npx prettier --write`를 돌리면 무관한 서식 변경이 크게 생기니 쓰지 않는다.
- `lettre`는 `=0.11.19`로 고정, `cargo update` 금지(자세한 이유는 `handoff-mail-sms-integration.md` §5).
- 저장 라벨은 `adehone:v1:` 접두어 유지(ADR-0046). 새 봉인 값도 같은 접두어를 쓴다.

## 9. 검증 명령

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -q -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json
cd console && npm run typecheck && npm test -- --run && npm run build && npm run check:csp
# 실제 HTTP 인수 시험(바이너리를 먼저 빌드): 29개가 모두 통과해야 한다
cargo build -p synapse-lab-api --bin synapse-lab-console
node tools/linked-client-sim/bin/sim.mjs scenarios && npm --prefix tools/linked-client-sim test
```
