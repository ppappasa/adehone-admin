# 인수인계: 메일(SMTP)·문자(SMS) 연동 (#93) — SMTP 구현 완료, 다음 단계

> 작성: 2026-12-18, 브랜치 `ppappasa/feat-smtp-sms` (`2896503` 기반). 새 세션이 별도 설명 없이 바로 이어 갈 수 있게 쓴 자료다. 기준 설계는 [ADR-0051](adr/0051-mail-smtp-connection.md)이고, 다르면 ADR·`CLAUDE.md`가 우선한다.

> **2026-12-18 갱신**: 아래 §4의 1번(발송 대기열·백그라운드 발송)은 구현했다([ADR-0054](adr/0054-mail-queue-and-email-verification.md)). 이어서 볼 문서는 [handoff-recovery-api-and-mail-codes.md](handoff-recovery-api-and-mail-codes.md) §5 ③이다.

## 1. 한 줄 요약

[이슈 #93](https://github.com/ppappasa/synapse-lab-console/issues/93) 중 **메일(SMTP) 연결 등록 화면과 API가 구현되어 있다**(설정 > 연동). **발송 대기열·백그라운드 발송, 문자(SMS) 연동, 메일을 쓰는 기능(복구 코드·이메일 2차 인증)은 아직 없다.**

## 2. 먼저 읽을 것

1. `CLAUDE.md` — 불변 규칙(연락처 봉인, 감사 원자성, 오류 형식, `adehone:v1:` 라벨 유지)
2. [ADR-0051](adr/0051-mail-smtp-connection.md) — 이번에 정한 것 전부(결정 1~9)
3. [ADR-0044](adr/0044-open-account-pages-and-recovery.md) 결정 7 — 메일·문자가 찾기 화면에 더하는 코드 단계(모든 응답 동일 `202`, 10분·5회·1회용, 등록된 연락처로만)
4. [ADR-0049](adr/0049-app-number-matching-second-factor.md) 결정 11 — `설정 > 인증`의 `sms`·`email` 행, `available` 규칙
5. `docs/user-approval.md`(`/settings/mail` 행, `mail_settings` 표), `docs/design-console.md`("연동 설정"), `TESTS.md`(`TEST-MAIL-001`~`009`)

## 3. 이미 된 것

| 영역 | 내용 | 파일 |
|---|---|---|
| 저장 | 한 행짜리 `mail_settings`(마이그레이션 0034). 비밀번호만 봉인(`adehone:v1:mail-settings:smtp-password`), 삭제해도 행이 남고 `version`이 계속 증가 | `server/crates/storage/migrations/0034_mail_settings.sql` |
| 봉인 공용부 | `contact.rs`의 봉인·열기를 `sealed.rs`(`seal_bytes`/`open_bytes`)로 뺐다. 저장 형식은 그대로 | `server/crates/api/src/sealed.rs`, `contact.rs` |
| 메일 | 입력 검증, 저장 행 읽기, `lettre`로 시험 발송, 실패를 고정 코드 6종으로 환원, 시험 간격 10초(`TestGuard`) | `server/crates/api/src/mail.rs` |
| API | `GET·PUT·DELETE /admin/api/settings/mail`, `POST /admin/api/settings/mail/test` | `server/crates/api/src/handlers/mail_settings.rs`, `dto.rs`, `openapi.rs`, `lib.rs` |
| 콘솔 | 설정 > `연동`(`IntegrationSettings`), `ActionConfirmModal`에 양식을 끼운 등록·수정·시험·삭제 | `console/src/components/IntegrationSettings.tsx`, `SettingsNav.tsx`, `App.tsx`, `lib/{api-client,i18n,admin-errors}.ts` |
| 시험 | 계약 7개(가짜 SMTP 서버 포함), 서버 단위 7개, 콘솔 7개 | `tests/contract/tests/mail_settings.rs`, `mail.rs`의 `tests`, `console/src/IntegrationSettings.test.tsx` |

`available` = 저장됨 **그리고** 마지막 시험 발송 성공(저장하면 지워짐). 메일을 쓰는 기능은 이 값만 본다. 서버 안에서는 `mail::load()`로 행을 읽어 `host`와 `tested_at`을 확인한다(전용 헬퍼는 쓰는 곳이 없어 만들지 않았다).

## 4. 다음에 할 일 (우선순위 제안)

1. **발송 대기열과 백그라운드 발송** (ADR-0051 결정 7). 첫 발송 기능과 함께 만든다.
   - `mail_outbox` 표(종류·수신자 해시나 봉인·상태·시도 횟수·다음 시도·시각), 시작할 때 도는 tokio 작업(종료 신호로 멈춤, `be-rust-custom` §4 GC 방식), 재시도 상한, 수신자별·전체 일일 상한.
   - **발송 기록에는 사실만**: 종류·시각·결과. 주소·본문은 남기지 않는다.
   - 가입·로그인 흐름은 대기열에 넣고 바로 돌아오며, 응답 시간이 연락처 유무로 달라지면 안 된다(ADR-0044 결정 7).
   - 발송 코드는 `mail::send_test`를 일반화해 `mail::send(config, message)`로 만들 수 있다. 연결 구성(`MailConfig`, `config_from_stored`)은 그대로 쓴다.
2. **복구 코드 단계.** 먼저 알아 둘 것(2026-12-18 확인): `/v1/synapse-lab/recovery/*` 열린 API가 **아직 없고**, `docs/user-approval.md`는 이를 #97(접수 제한) 뒤에 열라고 한다. 따라서 순서는 ① #97 접수 제한(구현됨, 브랜치 `ppappasa/issue-97-entry-rate-limit`, [ADR-0052](adr/0052-open-entrance-limits.md), accepted) → ② 찾기 요청 API(ADR-0049 챌린지, 찾기 요청 한도도 이때 확정) → ③ 대기열·작업자·코드 단계다. 아래는 ③의 전제다. `/recovery/password`·`/recovery/login-id`에 코드 단계를 더한다. 등록된 연락처로만 보내고(화면에 쓴 주소 금지), "인증된 연락처만" 조건 때문에 **연락처 인증 표식**이 먼저 필요하다. 아이디 찾기는 봉인된 주소의 **검색용 색인**(HMAC)이 필요하다는 점이 ADR-0044에 남아 있다.
3. **`설정 > 인증`의 `이메일` 행** (ADR-0049). 행은 `available`일 때만 켤 수 있고 `409 two_factor_method_unavailable`을 쓴다. 코드 형식(웹에서 코드를 입력)과 여러 방법이 켜졌을 때 무엇을 제시할지는 이때 정한다. 이 화면의 `GET /settings/two-factor`는 `methods`에 `email`을 더하고 `recoveryChannels`(`signup-settings`)에 반영한다.
4. **문자(SMS) 연동 ADR과 구현.** 방향은 정해졌다: 같은 모양(연결 하나·봉인 비밀·시험 전에는 사용 불가·같은 보호), **범용 HTTP 방식**(호출 주소·헤더·본문에 `{to}`·`{text}` 자리). 이 ADR에서 **SSRF**를 따로 정해야 한다(사설 대역·리다이렉트·크기·시간 제한, 허용 주소 목록 여부). 문자는 비용이 들어 수신 번호별 일일 상한을 더한다. `설정 > 연동`의 SMS 구역과 `sms` 인증 행이 같이 생긴다.
5. **실제 서버 확인.** TLS·STARTTLS·사설 CA는 가짜 서버(평문)로만 시험했다. 한 번씩 실제 서버로 시험 발송을 돌려 `TESTS.md` 갭(P1 "Mail and SMS connections")을 닫는다.

## 5. 함정과 규칙 (이번에 부딪힌 것)

- **`lettre`는 `=0.11.19`로 고정**했다. Rust 1.80에서 새 버전은 `edition2024` 때문에 내려받기부터 실패한다. `Cargo.lock`에 `email-encoding 0.4.1`, `email_address 0.2.9`, `psm 0.1.26`, `stacker 0.1.21`도 낮춰 고정되어 있으니 `cargo update`를 함부로 하지 말 것(툴체인을 올리면 풀 수 있다). TLS는 `rustls`+`ring`+`webpki-roots`이고 사설 CA는 공개 루트에 **더해** 신뢰한다.
- **`cargo fmt`는 이 저장소의 다른 파일(`handlers/two_factor.rs`, `tests/contract/tests/two_factor_required.rs`)도 고친다**(원래부터 형식이 어긋나 있음). 새 파일만 `rustfmt --edition 2021 <파일>`로 맞추고 무관한 변경은 되돌린다.
- **`console_activity_labels` 시험**: `record_audit_tx`에 새 감사 이름을 쓰면 `console/src/lib/i18n.ts`의 한·영 `actions` 표에 같은 이름을 더해야 한다(안 하면 `TEST-UI-049` 실패).
- **대리 승인자 경로 점검(`delegate_approval.rs`)**: 모든 `/admin/api/*` 경로를 공통 본문으로 두드린다. 새 관리자 API의 필수 필드를 이 본문에 더하지 않으면 본문 역직렬화가 권한 검사보다 먼저 `422`를 낸다.
- **`DELETE`도 `ApiJson` 본문**을 받는다(사유·`version`). 이 프로젝트의 관례다.
- **저장 라벨은 `adehone:v1:` 접두어 유지**(ADR-0046). 새 봉인 값도 같은 접두어를 쓴다.
- 콘솔 의존성은 `console/`에서 `npm install`(락 파일은 전역 gitignore). 타입은 `npm run generate:api-types`.
- 설정 > 연동에 문구를 더할 때는 `i18n.ts`의 `settings.mail`(한·영) 구조를 따르고 화면 값은 일반 글자로만 그린다.

## 6. 검증 명령

```bash
cargo fmt --check -p synapse-lab-api   # 기존 two_factor.rs 차이는 이번 변경과 무관
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -q -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json
cd console && npm run typecheck && npm test -- --run && npm run build && npm run check:csp
```

## 7. 열린 결정

- 발송 상한의 구체 값(수신자별·전체 일일 상한, 재시도 횟수와 간격)
- 연락처 인증 표식의 방식(코드 보내서 확인? 가입 때 한 번?) — 복구 코드 단계의 전제
- 메일 본문 언어(계정별 언어 설정이 없다. 지금 시험 메일은 영문·한글 병기)
- 문자 호출 양식의 SSRF 방어 방식(위 4번)
