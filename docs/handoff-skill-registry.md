# 인수인계: 스킬 레지스트리(`Synapse Lab 스킬`) 서버·콘솔 개발

> 작성: 2026-12-09, `develop` `100bb87` 기준. 이 문서는 **다른 창(세션)에서 이 대화 없이 개발을 시작하기 위한 자료**다. 설계 문서가 기준이고 이 문서는 길잡이다. 둘이 다르면 설계 문서와 ADR이 맞다.
> 4장의 빈틈은 2026-12-09에 정해졌고 설계 문서에 반영되었다(4장 참고).
> **진행 상황(2026-12-10, `develop` `f94f0f0` 기준):** 서버·콘솔 단계 **S0~S7을 모두 마쳤다**(5장 표). S6에서 공유 링크를 없앴고(ADR-0022), S7에서 설정 > `필터 규칙`(비밀 정보 검사 규칙 관리)을 넣었다. `content-sharing.md`와 `user-approval.md`도 설계에 맞게 정리했다. 8장은 개발을 시작하기 전(12/9)의 코드 기록이라 지금 코드와 다르다.
> **남은 것(5장 아래 표):** 설치 링크 설계·구현(설계 14장 Q19), 관리자 지시 전달(Q10), 클라이언트 C1~C5(별도 저장소).

## 1. 한 줄 요약

Synapse Lab 클라이언트의 설정 메뉴 `Synapse Lab 스킬`(가제)에서 사용자가 스킬을 등록·검색·설치하고, 관리자가 승인한다. **이 저장소에서는 서버와 콘솔만 개발한다.** 클라이언트는 별도 저장소에서 나중에 개발하며, 설계 문서 10장이 그 기준이다.

## 2. 먼저 읽을 것 (순서대로)

1. `CLAUDE.md` — 불변 규칙, 계약 우선 절차, 스킬 안내
2. `docs/skill-registry-design.md` — **개발 기준 문서.** 특히 3장(상태·기여 정책), 5장(API), 6~8장(통계·알림·DB), 9장(서버·콘솔 범위), 11~12장(단계·인수 시험), 14장(열린 결정)
3. `docs/adr/0017`~`0021` — 이번 결정의 근거(모두 accepted)
4. `docs/adr/0007`, `0008`, `0009`, `0011` — 보완 표기가 달린 기존 결정
5. 현재 동작을 알아야 할 때만: `docs/content-sharing.md`(기존 스킬 API), `docs/user-approval.md` 9장(관리 기능), `docs/client-integration-auth.md`

**주의:** `content-sharing.md`와 `user-approval.md`는 2026-12-10에 설계에 맞게 정리했다. 스킬은 `skill-registry-design.md`가 기준 문서이고, `content-sharing.md`의 스킬 절은 요약이다. `docs/skill-sharing-api.md`는 로컬 버전 분석 자료이며 구현 대상이 아니다.

## 3. 결정 현황

**확정**(설계 문서 1.3장의 D-1~D-17, 14장): 재배포 = 타인이 같은 이름 스킬의 새 버전을 올리는 것, 폐기는 요청 후 관리자 승인, 설치는 클라이언트 몫, 기여자의 승인 전 버전은 소유자에게도 비공개(예외 `409 skill_review_pending`), 비밀 정보 검사 발견 시 자동 반려, 설명 = Orca 출시 노트 입력창, 소유자 아이디·이름 노출, 파일 열람 API·일괄 상태 조회 API 추가, 알림은 폴링, 통계는 고유 사용자 기준.

**S7에서 정한 것**(설계 5.13, 2026-12-10): 규칙 동작은 `차단`(`REJECT`)·`경고`(`WARN`, 승인 대기 + 게시자·승인자에게 경고)·`해제`(`OFF`). 사용자 정의 규칙은 입력 방식 `글자 그대로`(기본)·`정규식`, 대소문자 무시 기본, 동작 기본 `경고`. 예외(허용 목록)는 `값`·`경로`. 검사가 5초를 넘으면 확정 거부(`503 secret_scan_timeout`). 규칙은 내장 포함 100개. 감사에 `scan_rule.enable`은 두지 않는다. 화면은 `기본 규칙`·`사용자 규칙` 두 목록, 규칙마다 `차단│경고` + 켜기·끄기 토글, `? 필터 동작` 설명 카드, `예외 편집`, 추가·수정 창의 시험(규칙 줄에는 시험·복제 없음).

**미정** — 사용자에게 묻고 정한다. 정하기 전에는 추측으로 구현하지 않는다.
- **Q19 설치 링크:** Synapse Lab에서 고른 스킬을 설치할 때 관리자 서버가 설치 링크를 전달한다(방향 확정). 발급 주체, 수명, 감사, 승인 규칙은 미정. 사용자가 만들던 공유 링크(ADR-0022로 제거)와는 별개다.
- **Q10 관리자 지시 전달(`admin.message`):** 받는 쪽(알림 `kind`, 목록, 읽음)은 S0에 있다. 콘솔 `알림 보내기` 화면의 대상(전체·선택), 읽음 확인 열람 범위, 감사 항목이 미정.
- Q6 평문 설치 기본 위치, Q8 차단된 스킬의 수정 사본 처리 — 클라이언트 사항이며 서버 구현에는 영향이 거의 없다.

**해소:** Q9는 S6에서 완전 제거로 정했다(ADR-0022). `content-sharing.md`·`user-approval.md` 정리도 끝났다.

## 4. 설계 빈틈 처리 결과 (결정됨, 2026-12-09)

인수인계 문서를 쓰다가 찾은 빈틈 세 가지를 사용자와 정했고 설계 문서(8장, 11장)에 반영했다.

1. **비밀 정보 검사(5.12)** → 별도 단계 **S2b**로 둔다. 첫 배포 전에 반드시 포함한다.
2. **알림 의존 순서** → 알림 기반(테이블·생성 함수·목록·읽음·`session/status` 필드)을 **S0**으로 앞당긴다. S2·S2b·S3은 이벤트만 연결하고, S4에는 남은 이벤트 연결과 보존 삭제 작업만 남는다.
3. **이행(backfill)** → `0014`에서 처리한다.
   - `version_number`: 승인된(`ACTIVE`·`BLOCKED`) 버전에 스킬별 `created_at`, `id` 순으로 1부터 부여한다. 그 밖의 버전은 `NULL`.
   - `skill_downloads`: 0에서 시작한다(`audit_logs`로 채우지 않는다).

## 5. 개발 단계와 권장 순서

설계 11장이 기준이다. **단계마다 별도 브랜치·PR**로 한다.

| 순서 | 내용 | 비고 |
|---|---|---|
| S0 | 알림 기반(테이블, 생성 함수, `GET /notifications`, `POST /notifications/read`, `session/status`의 `unreadNotifications`) | 완료(PR #34). 이벤트 연결은 각 단계 |
| S1 | 목록·상세 메타데이터(`owner`, `latestVersionNumber`, `contributionPolicy` 자리), 통계 수집·`popularityRank`·`sort`, 파일 열람, `POST /skills/status` | 완료(PR #35). `version_number`·`skill_downloads` 이행 포함 |
| S2 | 기여 정책, `baseVersionId`, 게시자 기준 가시성, 승인 화면 변경, 기여 승인 알림 | 완료(PR #36) |
| S2b | 비밀 정보 검사(5.12): `finalize` 검사, 자동 반려의 이력·감사·알림, 암호문 즉시 삭제, 규칙 시드 | 완료(PR #37) |
| S3 | 폐기 요청(서버·콘솔), 소유자 직접 삭제 제거, 폐기 승인·반려 알림 | 완료(PR #38) |
| S4 | 알림 나머지 이벤트 연결, 보존 삭제 작업 | 완료(PR #39) |
| S5 | 시뮬레이터에 스킬 흐름 시나리오 | 완료(PR #40, 메뉴 안내 PR #44). 최신 버전 선택 결함 수정 포함 |
| S6 | 공유 링크 제거 | 완료(PR #48, ADR-0022, `skill_shares` 삭제 마이그레이션 `0019`) |
| S7 | 비밀 정보 검사 규칙 관리(설정 > 필터 규칙, 차단·경고·해제, 글자 그대로·정규식, 예외(허용 목록), 추가·수정 창의 시험, 검사 5초 상한, `0020`) | 완료(PR #50) |

**다음 할 일**(권장 순서)

| 순서 | 내용 | 비고 |
|---|---|---|
| 1 | 설치 링크(Q19) 설계 | 설계 문서에 절을 먼저 쓰고 결정 사항을 사용자에게 묻는다. 클라이언트 C2(설치)가 이 방식에 기대므로 클라이언트 개발 전에 정한다. 정해지면 계약 → 서버 → 콘솔 순서로 구현 |
| 2 | 관리자 지시 전달(Q10) | 필요해질 때. 받는 쪽은 S0에 있으므로 보내는 API·콘솔 화면·감사만 남는다 |
| 3 | 시뮬레이터에 S7 흐름(경고 규칙·예외) 시나리오 | 선택 사항. 설계 12.3의 요구 항목은 아니다 |
| 4 | 콘솔 다크 모드·영문 표시 눈으로 확인 | 사용자가 추후에 보기로 했다 |
| - | 클라이언트 C1~C5 | 별도 저장소. 설계 10장이 기준이고 서버 계약은 준비됐다 |

각 단계의 절차: **계약(`utoipa` DTO) → `contract/openapi.json` 재생성·diff 검토 → 콘솔 타입 재생성 → 서버 → 콘솔 → 테스트 → `TESTS.md`의 `TEST-*` 등록 → 필요 시 ADR.** 설계 12.1장이 서버 인수 시험 목록이다.

## 6. 개발 명령 (저장소 루트에서)

| 목적 | 명령 |
|---|---|
| 서버 전체 테스트 | `cargo test --workspace` |
| 계약 테스트 | `cargo test -p synapse-lab-contract-tests` |
| 포맷·린트 | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings` |
| 계약 파일 다시 만들기 | `cargo run -p synapse-lab-api --bin export-openapi -- contract/openapi.json` |
| 계약 어긋남 검사 | `cargo run -p synapse-lab-api --bin export-openapi -- --check contract/openapi.json` |
| 콘솔 타입 재생성 | `npm --prefix console run generate:api-types` |
| 콘솔 검사·테스트 | `npm --prefix console run typecheck && npm --prefix console test` |
| 콘솔 빌드·CSP 검사 | `npm --prefix console run build && npm --prefix console run check:csp` |
| 시험판 실행(수동 확인) | `/test-board up`(`--keep`으로 데이터 유지), 끝나면 `/test-board stop` |
| 시뮬레이터 시나리오 | `/test-board scenarios` |

- 콘솔 변경을 시험판에서 보려면 **콘솔을 먼저 빌드한 뒤** `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo build -p synapse-lab-api --bin synapse-lab-console`을 해야 실행 파일에 들어간다.
- `tsc -b`를 돌리면 `console/tsconfig.tsbuildinfo`가 생긴다. `.gitignore`에 없으니 **커밋하지 말고 지운다.**
- 마이그레이션은 `server/crates/storage/migrations/`에 있고(현재 `0020`까지, 다음은 `0021`), 임베드되어 FK를 끈 채 실행된 뒤 `foreign_key_check`로 검증된다. SQLite의 `CHECK` 변경은 `0005`처럼 테이블을 다시 만든다. **마이그레이션마다 업그레이드 시험을 둔다**(`server/crates/storage/tests/upgrade_*.rs` 참고).

## 7. 코드 지도

| 영역 | 위치 |
|---|---|
| 라우트 등록 | `server/crates/api/src/lib.rs` |
| 사용자 스킬 API(대부분 이 파일) | `server/crates/api/src/handlers/skills.rs` (기여 `skill_contribution.rs`, 폐기 요청 `skill_deletion.rs`, 파일 열람 `skill_files.rs`) |
| 알림 | `handlers/notifications.rs` (`notify_tx`) |
| 비밀 정보 검사·필터 규칙 | `secret_scan.rs`(검사기, 허용 목록, 시간 상한), `handlers/secret_scan_rules.rs`(관리자 API) |
| 관리자 스킬·승인 | `handlers/admin_skills.rs`, `handlers/approvals.rs`, `skill_review.rs` |
| DTO·OpenAPI | `server/crates/api/src/dto.rs`, `openapi.rs` |
| 오류·멱등키·페이지네이션 | `error.rs`, `idempotency.rs`, `pagination.rs` |
| 보존 삭제·대리 승인 | `retention.rs`, `delegation.rs`, `handlers/delegates.rs` |
| 상태기계·권한 | `server/crates/domain/src/lib.rs` |
| 번들 검증 | `server/crates/skill-package/` |
| DB | `server/crates/storage/` (`migrations/`, `tests/`) |
| 계약 테스트·시험 클라이언트 | `tests/contract/` (`src/lib.rs`, `src/skill_fixtures.rs`, `tests/*.rs`) |
| 콘솔 | `console/src/` (`App.tsx`, `components/{SkillsPanel,SkillReviewPanel,SkillDeletionList,HistoryPanel,FilterRuleSettings,PolicySettings,DelegateSettings}.tsx`, 공용 `components/{FilterMenu,ToggleSwitch,InfoTip,ActionConfirmModal}.tsx`, `lib/api-client.ts`, `lib/i18n.ts`, `generated/api.ts`, 토큰 `styles/tokens.css`) |
| 시뮬레이터 | `tools/linked-client-sim/` (`README.md`, `src/scenarios.mjs`) |

콘솔 문구는 `lib/i18n.ts`의 **한국어와 영어 두 곳을 함께** 고친다. 화면 규칙은 `docs/design-console.md`와 `ui-admin-custom` 스킬을 따른다.

## 8. 현재 서버 코드에서 확인한 사실 (설계의 "변경"이 바꿀 곳)

2026-12-09에 `skills.rs`와 마이그레이션을 직접 읽어 확인했다.

- **새 버전 예약**(`POST /skills/uploads`): `skillId`가 있고 요청자가 소유자가 아니면 `not_owner_error`가 `403 not_skill_owner`(승인된 버전이 있을 때) 또는 `404`(없을 때)를 준다. 이름이 다르면 `400 skill_name_mismatch`. 대기 버전이 있으면 `409 skill_review_pending`.
- **승인 전 접근**(`require_distributable(status, is_owner)`): `ACTIVE`면 통과, `BLOCKED`면 `403 version_blocked`, 그 밖에는 **스킬 소유자**에게 `403 version_not_approved`, 나머지는 `404`. 설계는 이 기준을 **게시자**(`published_by`)로 바꾼다.
- **`latest_request()`**: 게시자와 상관없이 그 스킬의 가장 최근 버전을 준다. `mine=true`는 `owner_id`로 거른다. 기여 버전을 소유자에게 숨기도록 고쳐야 한다.
- **공유 링크 발급**(`POST /skills/{id}/shares`)은 소유자만, 폐기는 발급자 또는 소유자다. **`DELETE /skills/{id}`는 소유자가 바로 삭제**한다(설계 S3에서 제거).
- **목록**: 50건씩, `ORDER BY created_at DESC, id DESC` 커서. 승인된(`ACTIVE`·`BLOCKED`) 버전이 있는 스킬만 보이고, 요약(`description`)은 최신 `ACTIVE` 버전의 매니페스트에서 가져온다.
- **DB**: `skill_versions.published_by`는 이미 있다. 스킬당 `PENDING` 하나는 부분 유니크 인덱스(`idx_skill_versions_one_pending`). `skill_review_history.action`과 버전 `status`에는 `CHECK`가 걸려 있다. `skills.name`은 삭제되지 않은 것끼리 유니크.
- **`session/status`**는 `{status, nextCheckSeconds}`만 준다(S0에서 `unreadNotifications` 추가). `skillAccess`는 `GET /me`에만 있다(ADR-0011과 `content-sharing.md`의 옛 문장은 정정했다).
- 기존 감사 행위: `skill.publish`, `skill.version_withdraw`, `skill.download`, `skill.delete`, 관리자의 `skill.version_approve`·`skill.version_reject` 등. 설계 8장이 추가할 이름을 정한다.

## 9. 지켜야 할 불변 규칙 (단계마다 다시 확인)

`CLAUDE.md`의 목록이 기준이다. 이번 개발에서 특히 깨지기 쉬운 것:
- **승인 전 버전**이 새 API(목록, 상세, 파일 열람, 상태 조회, 통계, 알림) 어디로도 다른 사용자에게 드러나지 않는다. 기여자의 대기 버전은 소유자에게도 안 보인다. 예외는 `409 skill_review_pending` 하나(게시자·설명·내용 없음).
- **원자적 감사:** 상태 변경, 이력, 감사 로그, 알림, 통계 집계는 같은 트랜잭션이다.
- **평문은 디스크에 쓰지 않는다.** 파일 열람 API와 비밀 정보 검사도 메모리에서만 다루고, **발견된 비밀 값은 응답·이력·감사·알림·서버 로그 어디에도 남기지 않는다.**
- **스킬 사용 권한 차단**(`403 skill_access_denied`)은 새 스킬 API(파일 열람, 상태 조회, 폐기 요청 등)에도 적용하고, 알림 API와 `session/status`에는 적용하지 않는다.
- 폐기 요청: 대리 승인자는 거부, 소유자인 관리자의 본인 승인은 허용. 계정에 대한 본인 승인·철회·삭제·역할 변경 금지는 그대로.
- 오류는 `{code, message, details?}`이며 내부 정보를 노출하지 않는다.

## 10. 일하는 방식 (사용자 선호와 이번에 얻은 교훈)

- **응답은 한국어.** 결정이 필요하면 추측하지 말고 선택지와 추천을 보여 주며 묻는다. 이전 대화에서 사용자는 추천안을 확인하고 하나씩 정하는 방식을 선호했다.
- **`develop`에서 직접 개발하지 않는다.** 단계마다 브랜치를 만들고, **커밋·푸시·PR·병합은 사용자가 요청할 때만** 한다. 병합은 이전과 같이 병합 커밋(`gh pr merge --merge --match-head-commit <sha>`)으로 한다.
- 커밋 메시지는 한국어, 끝에 저장소 지침의 `Co-Authored-By` 줄. PR 본문에는 **사용자가 확인해야 할 항목**을 따로 적는다.
- **결과를 있는 그대로 보고한다.** 목표에 못 미친 수치, 실패한 시험, 건너뛴 단계는 숨기지 않는다.
- **`git checkout -- .`나 `git restore .`를 쓰지 않는다.** 이번 대화에서 커밋 전 작업을 한 번 지웠다가 복구한 적이 있다. 작업은 브랜치에 자주 커밋(로컬)해 둔다.
- 새로 정하는 중요한 절충은 `docs/adr/`에 ADR로 남긴다(`doc-adr-ecc` 스킬). 다음 번호는 `0023`.
- 설계를 바꿔야 할 때는 코드보다 **설계 문서를 먼저 고치고** 사용자 확인을 받는다.
- **콘솔 화면은 사용자가 시험판에서 직접 보며 다듬는다.** 콘솔을 고칠 때마다 콘솔 빌드 → 실행 파일 빌드 → `/test-board up --keep`(데이터 유지)으로 다시 띄워 확인을 받는다. S7에서 화면을 이렇게 여러 번 조정했다.
- **화면 문구는 적게.** 사용자는 설정 화면의 안내 글(예: "변경하면 바로 적용됩니다", "저장 중...", 빈 목록 안내, 목록 위 설명)을 지우는 쪽을 택했다. 새 화면에 안내 글을 넣기 전에 꼭 필요한지 먼저 묻는다.
- **같은 종류의 조작에는 같은 컴포넌트**(`ui-admin-custom` 3장): 값 하나 고르기는 `FilterMenu`(기본 `<select>` 금지), 켜기·끄기는 `ToggleSwitch`, 설명은 `InfoTip`(`? 라벨` 버튼 → 아래로 열리는 설명 카드, 마우스 올리기 말풍선 아님), 폼 안의 한 줄 삭제는 휴지통 아이콘.
- **prettier를 기존 파일에 돌리지 않는다.** 저장소에 prettier 설정이 없고 기존 코드는 prettier로 정리된 상태가 아니라서, 돌리면 수백 줄이 바뀐다(S7에서 `i18n.ts`에 한 번 일어나 되돌렸다). 새 파일에만 `--print-width 100 --trailing-comma es5`로 쓴다.
- **문서를 스크립트로 고칠 때는 범위를 확인한다.** `TESTS.md`의 마지막 `TEST-*` 항목을 바꾸다 뒤의 5~7장을 지운 적이 있다(S7, 되살림). 고친 뒤 `git diff --stat`의 삭제 줄 수를 본다.

## 11. 새 창에서 처음 할 일 (제안)

1. 위 2장의 문서를 읽는다(설계 11장 표는 S0~S7이 끝난 상태다).
2. 5장의 **다음 할 일** 가운데 사용자가 고른 것부터 한다. 설치 링크(Q19)라면 코드보다 먼저 **설계 문서에 절을 쓰고** 정해야 할 것(발급 주체, 수명, 한 번만 쓰는지, 감사 항목, 승인·스킬 사용 권한과의 관계, 클라이언트 흐름)을 선택지와 추천으로 묻는다.
3. 결정이 끝나면 계약(DTO와 `openapi.json` diff)을 보여 주고 승인을 받은 뒤 서버·콘솔을 구현한다.
4. 새 브랜치에서 진행하고, 커밋·푸시·PR은 사용자가 요청할 때만 한다.

## 12. 새 창에 붙여 넣을 첫 메시지

```
docs/handoff-skill-registry.md를 읽고 스킬 레지스트리 서버·콘솔 개발을 이어서 해줘.
5장의 다음 할 일 중 설치 링크(Q19) 설계부터 시작해서, 정해야 할 것을 선택지와 추천으로 정리해줘.
코드는 내가 승인하기 전까지 작성하지 말고, develop이 아닌 새 브랜치에서 시작해줘.
```
