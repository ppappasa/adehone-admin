# Synapse Lab Console 아키텍처

스킬·아티팩트의 메뉴, API, 암호화는 [content-sharing.md](content-sharing.md), 사용자 가입·승인은 [user-approval.md](user-approval.md), 연계 버전의 가입·로그인 연동 규격은 [client-integration-auth.md](client-integration-auth.md)를 본다. [skill-sharing-api.md](skill-sharing-api.md)는 현재 코드를 분석한 참고 자료이며 연동 대상이 아니다.

## 1. 목표

- 관리자 서버는 **추후 개발할 Synapse Lab 서버 연계 버전**(이하 "연계 버전")을 위한 서버다.
- 연계 버전 사용자는 Claude, Codex, Gemini 같은 AI 에이전트를 구독해 사용한다(외부 인터넷 연결 전제).
- 같은 망에 설치한 관리자 서버가 **로그인, 사용자·권한 관리, 스킬 공유, 아티팩트 공유**를 제공한다.
- 관리자가 승인한 사용자만 연계 버전을 사용한다.
- 관리자가 사용자, 스킬, 아티팩트, 이력을 통제한다.
- 공유된 스킬·아티팩트는 외부 유출을 막기 위해 암호화해 관리하고, 연계 버전이 복호화해 사용한다.
- **서버의 API 계약이 기준이며 연계 버전이 이를 구현한다.** 현재 Synapse Lab과의 연동 호환은 고려하지 않는다. 스킬 패키지 형식만 Orca와 같게 둔다(4.5).

## 2. 대상 버전

| 구분 | 로컬 버전 (현재) | 연계 버전 (추후 개발) |
|---|---|---|
| 용도 | 각 사용자 PC의 로컬 개발 | 로컬 개발 + 사내 공유 |
| 관리자 서버 | 연계하지 않음 | 연계 |
| 로그인·권한 관리 | 없음 | 있음 |
| 스킬·아티팩트 공유 | 제공하지 않음 | 제공 |
| 이 설계의 대상 | **아님** | **대상** |

- 현재 Synapse Lab 코드는 기능을 파악하는 참고 자료다. 화면 디자인은 따르지 않는다(4.6). 서버 연동 계약은 새로 정하고, 스킬 패키지는 Orca의 번들 형식을 채택한다.
- 참고: `develop` `2f7e86d8e2`에는 Orca의 Share Skills·Artifacts 메뉴와 코드가 남아 있고, 환경변수로 `onorca.dev`를 지정하면 외부 전송이 가능하다. 로컬 버전에서 이를 제거하는 일은 이 설계 밖의 작업이다.

## 3. 구성

```
 사용자 PC (인터넷 연결)                        관리자 서버 (같은 망)
┌───────────────────────┐   HTTPS (사내 CA) ┌──────────────────────────────────────┐
│ Synapse Lab 연계 버전     │                   │ TLS 종단                              │
│  로그인·가입          │                   │ ┌──────────────────────────────────┐ │
│  스킬 메뉴            ├── /v1/synapse-lab/* ─▶│ │ 사용자 API  가입·로그인·세션·상태 │ │
│  아티팩트 메뉴        │                   │ │ 공유 API    스킬·아티팩트·키 발급 │ │
│  복호화·격리 뷰어     │                   │ │ 관리 API    /admin/api            │ │
│  로그인 상태 확인     │                   │ │ 관리 콘솔   /console              │ │
└──────────┬────────────┘                   │ └───────────────┬──────────────────┘ │
           │ 에이전트                       │ account · session · key            │
           ▼                                │ · skill · artifact · policy · audit  │
   LLM 제공사 (외부)                        │ DB(메타데이터·감싼 키)               │
                                            │ + 파일 저장소(암호문) + 마스터 키    │
 관리자 브라우저 ────────── /console ──────▶│                                      │
                                            └──────────────────────────────────────┘
```

## 4. 기술 선택

### 4.1 언어 선정 기준

백엔드는 **Rust → Java**, 프론트엔드는 **Next → React** 순서로 검토하고, 요구 조건과 기능에 맞는 것을 선택한다. 앞 순위가 요구 조건을 충족하면 그대로 채택하고, 맞지 않는 이유가 있을 때 다음 순위로 넘어간다.

### 4.2 백엔드: Rust 선택

| 요구 조건 | Rust | Java (Spring Boot) |
|---|---|---|
| 고객사 망에 간단히 설치 | 실행 파일 하나. 별도 런타임 불필요 | JVM 설치 또는 동봉 필요 |
| 서버 자원 | 메모리 사용이 적음 | 상대적으로 큼 |
| 암호화 키 취급 | 사용한 키를 메모리에서 지우기 쉬움(`zeroize`) | GC 때문에 삭제 시점을 보장하기 어려움 |
| AES-GCM, Ed25519 | 라이브러리 있음 | 있음 |
| 로그인·세션·CSRF·권한 | **직접 조립해야 함** | Spring Security가 제공 |
| LDAP / OIDC(이후) | 라이브러리 있음 | 성숙. SAML까지 지원 |
| Oracle·Tibero 등 상용 DB | 지원이 약함 | 강함 |
| 패키지의 파일 정렬 규칙 | UTF-16 비교를 직접 지정 | 기본 문자열 비교가 일치 |

**결정: Rust.** 1순위이며, 현재 요구 조건(단일 서버 설치, SQLite 기본, 자체 계정, 암호화 저장)에서 탈락시킬 이유가 없다. 대가는 인증·세션·권한 코드를 직접 작성하고 시험해야 한다는 것이다.

**Java로 바꾸는 조건**(1단계 착수 전에 확인, D13):
- 고객사가 서버를 JVM·Spring 표준으로 요구한다.
- Oracle, Tibero 등 상용 DB를 써야 한다.
- SAML 연동이 필요하다.
- Rust 서버를 유지보수할 인력이 없다.

### 4.3 프론트엔드: React 선택

관리 콘솔은 로그인한 관리자만 쓰는 내부 화면이다. 검색 노출이나 서버 렌더링이 필요 없고, 서버 기능은 Rust API가 담당한다.

| 요구 조건 | Next | React + Vite |
|---|---|---|
| 실행 파일 하나로 배포 | 전체 기능을 쓰면 Node 서버가 추가됨. 정적 빌드(`output: 'export'`)는 가능하나 기능이 제한됨 | 정적 파일을 Rust에 내장 |
| `/users/{id}` 같은 화면 | 정적 빌드에서는 빌드 시점에 모든 ID를 알아야 함 | 클라이언트 라우팅으로 처리 |
| 엄격한 CSP | nonce 방식은 동적 렌더링 필요. 정적 빌드의 대안인 SRI 방식은 실험 기능 | 외부 스크립트 파일만 사용해 `script-src 'self'` 적용(빌드 결과로 확인) |
| 응답 헤더·리다이렉트 | 정적 빌드에서 미지원 | Rust 서버에서 설정 |

**결정: React.** Next의 강점인 서버 렌더링과 서버 기능을 쓰지 않으며, 정적 빌드로 제한하면 위 제약만 남는다. 근거: Next 공식 문서의 [정적 내보내기](https://nextjs.org/docs/app/guides/static-exports), [CSP](https://nextjs.org/docs/app/guides/content-security-policy).

### 4.4 구성 요소

| 영역 | 선택 | 비고 |
|---|---|---|
| 서버 | Rust, axum + tokio, serde | |
| API 계약 | OpenAPI(`utoipa`로 생성해 `contract/openapi.json` 관리) | 연계 버전과 콘솔의 기준. 계약 DTO 변경→스펙 생성·리뷰→TS 타입 생성→핸들러·콘솔 구현 순서를 지키고 CI에서 드리프트 검사 |
| DB | SQLite(WAL), sqlx | 1차는 SQLite만. 저장 계층을 분리해 PostgreSQL은 이후 추가. `busy_timeout` 설정, `session/status` 읽기 위주 처리로 쓰기 경합 완화. 운영 부하·백업 검증 필요 |
| 파일 저장소 | 로컬 파일시스템(암호문의 SHA-256 이름) | 인터페이스를 두어 S3 호환 저장소로 교체 가능 |
| 비밀번호 | Argon2id | |
| 암호화 | 저장 AES-256-GCM(서버 안), 로그인 세션은 불투명 토큰. 승인된 사용자에게는 TLS로 평문 전달 | [content-sharing.md](content-sharing.md) 4장, [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md). 라이브러리의 감사 이력·버전은 도입 시 확인 |
| 콘솔 | React + TypeScript + Vite, 서버에 내장 | CDN·외부 폰트 사용 금지. 디자인은 4.6 |
| 배포 | 단일 실행 파일, 필요하면 컨테이너 이미지 | 고객사 서버 환경에 맞춤 |

저장소 구조(제안):

```
synapse-lab-console/
├─ server/                  Cargo workspace
│  └─ crates/
│     ├─ api/              연계 버전(/v1/synapse-lab), 콘솔(/admin/api)
│     ├─ domain/           account, session, key, skill, artifact, policy, audit
│     ├─ storage/          db, blob
│     ├─ crypto/           콘텐츠 키, 키 감싸기, 서명
│     └─ skill-package/    Orca 번들 형식 검증 (Rust 구현)
├─ console/                 React + Vite (화면 디자인은 4.6)
├─ contract/                OpenAPI 명세, 패키지 기준 데이터(Orca 코드로 생성)
├─ tests/contract/          API 계약 시험, 연계 버전을 대신하는 시험 클라이언트
└─ docs/
```

### 4.5 스킬 패키지 규격: Orca 번들 형식

스킬 패키지는 **Orca의 번들 형식(`schemaVersion 1`)과 똑같이** 만든다. 연계 버전은 Orca의 생성·압축 해제·검증 코드를 재사용하고(MIT 저작권 고지 유지), 서버는 같은 규칙을 Rust로 구현해 업로드를 다시 검증한다. 기준은 `develop` `2f7e86d8e2`.

- 스킬이 하나여도 번들로 만든다. 단일 패키지 형식은 지원하지 않는다.
- 부서·분류·공개 범위 같은 관리 정보는 매니페스트에 넣지 않고 서버 DB에 둔다. 매니페스트는 정해진 필드 외에는 거부한다.
- 경로 `dev.orca.skill-sharing/`와 스키마 필드 이름은 바꾸지 않는다.
- 암호화는 아카이브 전체를 감싸는 별도 계층이며 패키지 형식을 바꾸지 않는다.

```
package.tar.gz                      gzip + ustar
├─ plugin.json                      ① 첫 번째 항목
├─ dev.orca.skill-sharing/
│  └─ manifest.json                 ② 두 번째 항목
└─ skills/{skill-name}/...          ③ 매니페스트에 적힌 순서
```

**매니페스트**

```
manifest = { schemaVersion: 1, packageId, versionId, bundleName, description, createdAt,
             skills: [{ id, name, description, digest,
                        files: [{ path, size, executable, classification, sha256, identitySha256 }] }],
             bundleDigest }
```

| 제한 | 값 |
|---|---|
| 압축 파일 / tar 전개 | 각 40 MiB |
| `plugin.json`, `manifest.json` | 각 1 MiB |
| 번들 전체 파일 합계 / 파일 하나 | 32 MiB / 4 MiB |
| 번들 전체 파일 수 / 경로 깊이 | 512 / 16 |
| 스킬 이름 | `^[a-z0-9][a-z0-9-]{0,63}$`, Windows 예약어 제외 |
| 번들 이름 | 1~64자 소문자·숫자·`.`·`-`, `..`와 `--` 불가 (한글 불가) |
| 설명 | 4,096자 |

**서버가 검증할 항목**

- tar: ustar 형식, 헤더 체크섬, 일반 파일만. 끝의 빈 블록 뒤에 데이터가 없어야 한다.
- 순서: 위 ①②③과 같아야 하고, 각 항목의 경로·크기·실행 속성이 매니페스트와 같아야 한다.
- `plugin.json`의 `name`은 `bundleName`, `version`은 `versionId`와 같아야 한다.
- 정렬: 스킬은 이름 순, 파일은 경로 순. ID와 이름은 중복될 수 없다.
- 경로: UTF-8 NFC, 절대 경로·`..`·역슬래시·Windows 금지 문자 거부, 대소문자만 다른 이름 거부.
- 스킬마다 `SKILL.md`가 있어야 하고 그 안의 `name`이 스킬 이름과 같아야 한다.
- `.DS_Store`, `Thumbs.db`, `._*` 같은 OS 메타데이터 파일은 목록에 없어야 한다.
- 파일의 `sha256`, `identitySha256`, `classification`, 스킬 `digest`, `bundleDigest`를 다시 계산해 비교한다.
- 서버는 디스크에 풀지 않고 메모리에서 검증한다. 압축 해제 스트림은 40 MiB 상한을 초과하는 즉시 중단해 zip bomb을 차단하고, 동시 업로드·검증 수는 세마포어로 제한해 메모리 고갈(OOM)을 막는다.

**Rust 구현에서 맞춰야 할 해시 규칙**

- 스킬 `digest` = `sha256(JSON.stringify([{path, executable, classification, identitySha256}]))`, `bundleDigest` = `sha256(JSON.stringify([{id, name, digest}]))`. 필드 순서와 공백 없는 형식을 맞춘다.
- 파일 경로는 **UTF-16 코드 단위 순**이다. Rust의 기본 문자열 비교(바이트 순)와 다를 수 있다.
- `classification`은 NUL 바이트가 없고 UTF-8로 읽히면 `text`, 아니면 `binary`.
- 실행 파일이 아닌 텍스트의 `identitySha256`은 CRLF·CR을 LF로 바꾼 뒤 계산하며 **UTF-8 BOM도 제거된다**. 그 밖에는 원본 바이트의 해시다.
- Orca 코드로 만든 정상·거부 사례를 기준 데이터로 두고 Rust 구현을 시험한다.

upstream Orca가 형식을 바꾸면 병합할 때 `schemaVersion`과 기준 데이터를 확인한 뒤 서버를 함께 고친다.

### 4.6 화면 디자인: 1안 채택 (정밀 거버넌스 원장 + 상태 아이콘 언어)

관리 콘솔(`/console`)의 공식 룩앤필은 `ui-design-anthropic` 기반 **1안(정밀 거버넌스 원장 + Orca 인라인 상태 아이콘 언어)**으로 확정한다. 전체 디자인 명세(데스크탑 전용 반응형 브레이크포인트, 라이트·다크 색상 토큰, 타이포그래피, 인라인 상태 아이콘 매핑, 컴포넌트·화면별 구성, 보안 체크리스트)는 [design-console.md](design-console.md), 확정 1안의 데스크탑 룩앤필 시안 HTML은 [synapse-lab-console-anthropic-desktop.html](design/reference/synapse-lab-console-anthropic-desktop.html)에 있다.

- **대상 환경**: 데스크탑 브라우저 전용이며 모바일 세로 스택으로 접지 않는다. 창 폭(`>= 1440px` / `1200~1439px` / `1024~1199px`)에 맞춰 수평 3단 구조(좌측 레일 + 원장 테이블 + 우측 인스펙터, 인스펙터는 행을 선택했을 때만 오른쪽에서 밀려 들어오고 `X`로 닫는다)를 유지하고, 콘솔 좌측 레일은 `<<`·`>>` 버튼으로 접으면 `40px` 띠가 되어 마우스를 올릴 때 본문 위에 떠서 열리고(이슈 #63, ADR-0031), `1024~1199px` 좁은 창에서는 늘 띠로 접혀 있다. 설정 레일은 이 접힘을 따르지 않는다. 펼친 레일은 `200~360px`(창 폭의 1/4 이하)에서 사용자가 너비를 조절할 수 있다. 설정 화면은 인스펙터 없이 `max-w-[720px]` 행 단위로 구성한다.
- **시각 정체성**: 무채색 캔버스(`#ECECEC` / 다크 `#121418`), 좌측 레일(`#F3F3F3` / 다크 `#171A20`), 다크 코드 뷰어(`#1A1F28`), 흰색 메인 거버넌스 시트(`#FFFFFF` / 다크 `#1C2027`), 단일 강조색 잉크 블랙(`#171717`, 다크는 오렌지 `#F07B32`)을 사용한다(ADR-0037).
- **인라인 상태 아이콘**: 각 행 식별자와 상태 문구 앞에 `lucide-react` `14px` 선형 상태 아이콘(`Clock`, `CheckCircle2`, `Lock`, `Ban`, `OctagonAlert`, `Terminal`, `KeyRound`)을 인라인 배치한다.
- **색상·토큰 관리**: 컴포넌트에 임의의 hex/rgb 값을 직접 쓰지 않고 `console/src/styles/tokens.css`의 CSS 변수만 사용한다.

**디자인 방향과 무관하게 지키는 규칙** (보안·기능 요구이며 항상 유지)
- 글꼴·스크립트·스타일을 외부에서 불러오지 않는다(CDN, Google Fonts 금지). 글꼴 파일은 서버에 내장하고 라이선스 문서를 함께 배포한다.
- 사용자가 입력한 값과 스킬 파일 내용은 일반 텍스트로만 표시한다.
- 서버가 처리 결과를 확인하기 전에 "승인했습니다", "삭제했습니다" 같은 완료 문구나 완료 상태 표시를 보여 주지 않는다.
- 알림은 실패에만 띄우고 사용자가 닫을 때까지 둔다. 성공은 다시 불러온 화면으로 보여 준다. 요청 중인 버튼은 잠그고 처리 중임을 표시한다([ADR-0010](adr/0010-console-failure-notices-and-busy-buttons.md), [design-console.md](design-console.md) 7장).
- 철회·삭제·버전 차단처럼 되돌리기 어려운 동작은 다른 동작과 구별되게 표시하고, 사유 입력을 요구한다.
- 한글 조합 입력(IME) 중에는 Enter·Esc가 입력을 확정하거나 제출하지 않는다.
- 라이트·다크 모드를 모두 지원한다.
- 실행 중에 `<style>`을 삽입할 수 있는 라이브러리를 추가할 경우 CSP의 `style-src` 설정을 프로덕션 빌드 결과(`console/dist/`)로 검증한다.
- Electron 타이틀바, 단축키 배지처럼 데스크톱 앱 전용 규칙은 웹 콘솔에 적용하지 않는다.

연계 버전의 로그인 화면과 스킬·아티팩트 메뉴, 그리고 관리자 서버가 주는 가입 웹 폼([ADR-0035](adr/0035-signup-on-a-server-web-form.md))의 디자인은 이 문서가 정하지 않는다.

## 5. 데이터 모델

| 테이블 | 주요 컬럼 |
|---|---|
| `users`, `app_sessions`, `admin_sessions` 등 | [user-approval.md](user-approval.md) 10장 |
| `skills` | id(=packageId, 서버 발급), owner_id, name(=bundleName), visibility(공유 범위. `org` = 범위 지정 없음), status, deleted_at |
| `skill_versions` | id(=versionId), skill_id, bundle_digest, archive_sha256, blob_sha256, size, manifest, wrapped_key, release_notes, status(`PENDING`·`ACTIVE`·`REJECTED`·`WITHDRAWN`·`BLOCKED`), published_by, reject_reason, closed_at, created_at |
| `skill_review_history` | skill_id, version_id?, action, scope?, reason, actor_id, created_at (추가만 가능. 보존 기간 삭제와 이력 삭제만 예외) |
| `approval_delegates` | user_id, kind, expires_at?, granted_by, granted_at ([user-approval.md](user-approval.md) 9장 "대리 승인") |
| `skill_uploads` | id, user_id, skill_id, version_id, name, temp_blob_sha256, temp_wrapped_key, 상태, 만료 |
| `artifacts` | id, owner_id, title, content_type, revision, blob_sha256, wrapped_key, expires_at, deleted_at |
| `master_keys` | kid, state, 키 확인값 (키 본문은 DB 밖에 보관) |
| `server_identity` | server_id, 마스터 키로 감싼 아이디 예약용 HMAC 비밀값 (한 행) |
| `idempotency_keys` | user_id, route, key, 요청 해시, 응답, 만료 |
| `policies` | 기능 플래그, 설정 |
| `audit_logs` | 시각, 행위자, 행위, 대상, IP, 결과 (추가만 가능) |

서버 하나가 한 조직이므로 조직 테이블은 두지 않는다. 스킬 이름은 삭제되지 않은 스킬과 만료되지 않은 업로드 예약 사이에서 유일하다.

### 운영 기본 규약

- **상태 점검**: 무인증 `/healthz`(프로세스 생존)와 `/readyz`(DB·마스터 키·파일 저장소 점검)를 제공한다.
- **주기 정리(GC)**: 백그라운드 작업이 만료된 `skill_uploads`(30분), `idempotency_keys`, 폐기 토큰 해시(30일), 반려·미처리 가입 신청과 반려·취소된 스킬 버전(설정한 보존 기간, 기본 90일, 설정에서 끌 수 있음. [ADR-0008](adr/0008-retention-and-decision-history-deletion.md)), 만료된 세션·아티팩트, 참조 없는 암호문 파일을 주기적으로 정리한다. 이 가운데 반려·미처리 가입 신청 정리만 구현했고 나머지는 아직이다(`TESTS.md`의 Background cleanup 항목).
- **프록시 IP 식별**: 리버스 프록시 뒤에서 실행할 때는 명시적으로 설정한 신뢰 프록시 대역에서 온 요청만 `X-Forwarded-For`를 신뢰한다. 그 외 요청은 소켓 피어 IP를 사용해 레이트리밋·감사 로그 IP 스푸핑을 막는다. 아직 구현하지 않아 IP별 제한이 없고 감사 로그에 클라이언트 IP가 남지 않는다(`TESTS.md`의 Client IP behind the proxy 항목).
- **부트스트랩**: 최초 시스템 관리자 생성과 마스터 키·서명 키 초기화는 서버 CLI 하위 명령으로만 수행한다.

### 서버 키 보관

결정 배경은 [ADR-0005](adr/0005-persistent-server-keys.md)를 본다.

| 값 | 보관 위치 |
|---|---|
| 마스터 키 | 키 파일(`SYNAPSE_LAB_MASTER_KEY_FILE`, 권한 0600). 파일 저장소 안에는 둘 수 없다 |
| 삭제 아이디 HMAC 비밀값, `serverId` | DB `server_identity` (비밀값은 감싸 저장) |

설치 순서:

1. 환경변수 `SYNAPSE_LAB_DATABASE_URL`, `SYNAPSE_LAB_BLOB_DIR`, `SYNAPSE_LAB_MASTER_KEY_FILE`을 정한다. 상대 경로는 실행 위치에 따라 달라지므로 절대 경로를 쓴다.
2. `synapse-lab-console init` — 키를 한 번만 생성한다. 기존 키 파일은 덮어쓰지 않고 재사용한다.
3. `synapse-lab-console bootstrap-admin <아이디> <이름> <비밀번호> [부서]` (부서는 선택, 글자 그대로 저장)
4. `synapse-lab-console` — 서버를 시작한다.

패키지(`packaging/build-package.sh`가 만드는 tar.gz)의 `install.sh`가 1~2를 대신하고 서비스 사용자·디렉터리·systemd 유닛을 구성한다. 첫 관리자 생성 전에는 서비스를 시작하지 않는다. 결정 배경은 [ADR-0006](adr/0006-single-binary-packaging-and-key-separated-backup.md), 운영자용 절차는 `packaging/INSTALL.md`.

- 키 파일이 없거나, 다른 사용자가 읽을 수 있거나, DB의 확인값과 맞지 않으면 서버는 시작하지 않는다. `/readyz`도 확인값을 검사한다.
- 백업은 DB·파일 저장소와 키 파일을 **서로 다른 곳**에 둔다. 키 파일을 잃으면 저장한 스킬은 복구할 수 없다.
- `synapse-lab-console backup <폴더>`는 실행 중에도 일관된 DB 스냅샷과 그것이 참조하는 암호문(체크섬 검증)을 만들고 키 파일은 포함하지 않는다. `verify-backup <폴더>`로 오프라인 검증, `restore <폴더>`는 키 파일이 이미 있고 대상 DB·파일 저장소가 비어 있을 때만 복구하며, 키가 복구한 데이터를 여는지 확인하지 못하면 만든 파일을 모두 되돌린다.
- 서버는 `/console`에서 내장 콘솔을 제공한다(빌드 시 `console/dist` 포함).
- 키 파일 도입 전 빌드로 만든 데이터는 복구할 수 없다. `init`이 거부하므로 새 DB와 파일 저장소로 시작한다.

## 6. 핵심 흐름

**게시(공유 요청)**: 연계 버전이 업로드를 요청하면 서버가 `packageId`, `versionId`를 발급한다. 연계 버전은 그 ID를 넣어 아카이브를 만들고 TLS로 보낸다. 서버는 finalize에서 4.5의 항목과 발급한 ID·이름의 일치를 검증한 뒤 암호화해 저장한다. 평문은 남기지 않는다.

**공유 승인**([ADR-0007](adr/0007-skill-share-approval-and-scope.md)): finalize한 버전은 `PENDING`이다. 시스템 관리자나 스킬 관리자가 콘솔에서 내용을 확인하고 공유 범위를 정해 승인하거나 사유를 적어 반려한다. 승인해야 `ACTIVE`가 되어 공유된다. 상태와 규칙은 [content-sharing.md](content-sharing.md) 3장.

**설치·사용**: 서버는 `ACTIVE` 사용자이고 스킬 사용 권한이 있으며 버전이 승인되었고 차단되지 않은 경우에만 메모리에서 복호화한 평문을 TLS로 내려주고, 내려받을 때마다 감사 로그에 남긴다([ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md)). 연계 버전은 암호를 풀 필요가 없다.

**스킬 사용 권한**: 시스템 관리자와 사용자 관리자가 사용자별로 스킬 사용을 끌 수 있다. 끄면 그 사용자의 스킬 API가 모두 `403 skill_access_denied`가 된다([user-approval.md](user-approval.md) 9장).

**로그인**: 연계 버전의 로그인 화면이 아이디·비밀번호를 `/v1/synapse-lab/auth/login`으로 보내고, 승인된 사용자만 세션을 받는다. 세션 형식은 [user-approval.md](user-approval.md) 6장에서 정한다. SSO는 이후에 추가한다.

## 7. 보안 정책

1. **모든 공유 API는 로그인 필수.** (공유 링크는 [ADR-0022](adr/0022-remove-skill-share-links.md)로 없앴다.)
2. **저장·전달되는 스킬·아티팩트는 암호화한다.** 보호 범위와 한계는 [content-sharing.md](content-sharing.md) 4장.
3. 연계 버전은 설정된 관리자 서버 origin에만 계정·공유 요청을 보내며, origin을 설정값과 정확히 비교한다. 리다이렉트는 따라가지 않는다. 사설 CA를 신뢰하는 방법을 제공해야 한다.
4. **서버 주소는 설치 시 관리형 설정 파일로 제공**되며 사용자가 변경할 수 없다(예: macOS `/Library/Application Support/Synapse Lab/`, Windows `%ProgramData%\Synapse Lab\`). 환경변수는 개발 빌드에서만 허용한다.
5. 서버 주소 변경 시 세션과 보관한 콘텐츠 키를 폐기한다. 저장한 세션은 서버 origin에 묶는다.
6. 스킬은 개발자 PC에서 실행될 수 있는 코드다. 게시한 버전은 관리자가 승인하기 전까지 배포하지 않는다. 스크립트·실행 파일을 콘솔에 표시하고, 관리자가 버전을 차단하면 신규 설치와 키 발급이 즉시 막힌다. 이미 받은 PC는 다음 상태 확인에서 키를 삭제한다. 사용 중 복사된 평문은 회수되지 않는다.
7. 권한 검사는 서버에서 한다. 클라이언트의 정책 플래그는 화면 제어용이다.
8. 관리자 서버가 사내망이나 VPN에서만 접속된다고 가정하지 않는다(2026-12-04 확인). 인터넷에서 접속될 수 있다는 전제로 설계하며, 접속 위치만으로 사용자를 신뢰하지 않는다([ADR-0009](adr/0009-deputy-approvers.md)).

### 외부 통신

외부 인터넷 연결은 정상 상태이며, 에이전트의 LLM 통신은 막지 않는다. 대신 연계 버전이 공유 스킬·아티팩트와 계정 정보를 관리자 서버 외의 공유 서비스로 보내지 않게 한다.

- **에이전트가 사용하는 스킬·아티팩트 내용은 LLM 제공사로 전송된다.** 암호화나 이 서버로 막을 수 없다.
- 현재 Synapse Lab 코드에는 그 밖의 외부 주소(`orca.dev`의 변경 이력·nudge·플러그인 통계·피드백, GitHub 업데이트, PostHog 등)가 있다. 연계 버전에서 유지할지 따로 정한다.

## 8. 관리 콘솔 범위

| 메뉴 | 1차 | 이후 |
|---|---|---|
| 결재함 | 사용자 결재, 스킬 결재(공유 범위 선택), 처리 이력(시스템 관리자 삭제 가능), 대기 건수, 자동 삭제·보존 기간 설정 | 그룹별 공유 범위, 승인 후 범위 변경 |
| 사용자 | 가입 승인·반려, 정보 변경, 승인 철회·재승인, 삭제, 비밀번호 초기화, 세션 종료, 관리자 역할 | OIDC / LDAP 연동, 그룹(관리자가 지정, 한 사용자가 여러 그룹), 사용자별 권한 |
| 스킬 | 목록, 파일·스크립트 열람, 버전 차단, 삭제 | 카테고리, 필수 배포 |
| 아티팩트 | - | 조회, 삭제, 보존 기간 |
| 감사 로그 | 로그인, 게시, 키 발급, 평문 열람, 폐기 | 내보내기 |
| 시스템 | 용량, 버전, 백업 상태, 마스터 키 상태 | PostgreSQL / S3 설정, 키 교체 |

콘솔의 공통 동작(실패 알림, 처리 중 표시, 임시 비밀번호 팝업)은 [design-console.md](design-console.md) 7장을 따른다.

스킬 게시 전 승인은 필수다(D5). 콘솔 메뉴는 `결재함`(사용자 결재, 스킬 결재), `콘텐츠 통제`(스킬, 감사 로그), `운영`(사용자, 처리 이력)으로 묶는다. 처리 이력에는 사용자별 스킬 사용 권한 변경도 나온다([ADR-0014](adr/0014-skill-access-in-decision-history.md)).

## 9. 단계

연계 버전이 아직 없으므로 **서버는 시험 클라이언트만으로 완료를 확인할 수 있게** 만든다.

| 단계 | 서버 | 서버 완료 기준 (단독 확인) | 연계 버전에서 할 일 |
|---|---|---|---|
| 0 | API 계약, 골격, 시험 클라이언트, 패키지 검증의 Rust 구현 | Orca 코드로 만든 기준 데이터와 일치 | **에이전트별 세션 전용 스킬 로딩 검증**, 사설 CA 방식 확인 |
| 1 | 가입·승인·로그인·철회, 사용자 콘솔, 감사 로그 | [user-approval.md](user-approval.md) 12장의 서버 항목 | 로그인 화면(가입은 서버의 웹 폼, ADR-0035) |
| 2 | 스킬 API, 암호화 저장, 평문 전달 | 저장 파일이 암호문, 철회 사용자와 스킬 사용 권한을 끈 사용자의 내려받기 거부 | 스킬 메뉴, 세션 전용 디렉터리 |
| 3 | 콘솔의 스킬·링크 관리 | 버전 차단·링크 폐기 반영 | 차단 상태 반영 |
| 4 | 아티팩트 API | 미승인 사용자 열람 거부 | 아티팩트 메뉴, 격리 뷰어 |
| 5 | 설치 패키지(콘솔 내장 단일 실행 파일, systemd 설치기, 컨테이너 파일), 백업·복구(마스터 키는 별도 보관) | 신규 설치·복구 리허설 (`TEST-PKG-003`, `TEST-BAK-001`) | 관리형 설정 배포, 통합 시험(PC A 게시 → PC B 사용) |
| 6 | 스킬 게시 전 승인, `결재함` 메뉴, 대기 건수, 처리 이력과 삭제, 보존 기간 자동 삭제 | [content-sharing.md](content-sharing.md) 3장의 승인 인수 기준, [user-approval.md](user-approval.md) 9장의 삭제 인수 기준 | 공유 요청 상태·반려 사유 표시, 요청 취소 |

가장 위험한 항목은 **에이전트별 세션 전용 스킬 로딩**이다. 안 되면 암호화한 스킬의 사용 방식을 다시 정해야 하므로 먼저 검증한다.

## 10. 결정이 필요한 사항

| # | 질문 | 문서의 가정 |
|---|---|---|
| D1 | 공유 링크에 로그인을 강제하는가 | **확정**: 승인된 사용자만 사용하므로 강제. 이후 공유 링크는 [ADR-0022](adr/0022-remove-skill-share-links.md)로 없앴다 |
| D2 | 사내 인증 연동(AD / LDAP / OIDC)이 필요한가 | **1차 확정**: 자체 가입·승인. 연동은 이후 |
| D3 | 한 서버를 여러 고객사가 함께 쓰는가 | 고객사별 독립 설치 |
| D4 | 고객사 서버 환경(컨테이너 가능 여부, OS, 사설 CA) | Linux, 사설 CA 있음 |
| D5 | **스킬** 게시 전 관리자 승인이 필수인가(사용자 승인과 별개) | **필수**. 버전마다 승인하며 기본 공유 범위는 지정 없음(모든 승인 사용자). 게시자 본인 승인 허용. [ADR-0007](adr/0007-skill-share-approval-and-scope.md) |
| D6 | WSL·SSH·원격 런타임에서 공유 스킬을 써야 하는가 | 1차 미지원(평문이 원격에 생김) |
| D7 | 서버 장애 시 허용할 오프라인 사용 시간 | 제한하지 않는다. 오프라인 허가증은 두지 않는다. [ADR-0013](adr/0013-remove-offline-lease-and-device.md) |
| D8 | 철회 시 실행 중인 작업 처리 | 화면 즉시 잠금, 신규 실행 차단, 정상 종료 요청 |
| D9 | 로컬 버전 사용자가 연계 버전으로 옮길 때 데이터를 이전하는가 | 별도 설치. 설정·로컬 스킬을 자동 이전하지 않음 |
| D10 | 사용 중 평문 스킬 파일을 허용하는가 | 세션 동안만 허용하고 종료 시 삭제 |
| D11 | 아티팩트를 일반 브라우저에서도 열어야 하는가 | 연계 버전 안에서만 열람 |
| D12 | 연계 버전에 PC의 로컬 스킬 목록도 두는가 | 둔다. 사내 공유 스킬과 구분해 표시 |
| D13 | 서버를 Java로 바꿔야 하는 조건(고객사 표준, 상용 DB, SAML, 유지보수 인력)이 있는가 | 없음. Rust + React |
| D14 | 관리 콘솔의 화면 디자인 방향 | **확정**: `ui-design-anthropic` 기반 1안(정밀 거버넌스 원장 + Orca 인라인 상태 아이콘, 데스크탑 브라우저 전용 3단 반응형). 상세는 [design-console.md](design-console.md) 및 4.6 |
| D15 | 연계 버전은 현재 Synapse Lab 코드에서 파생하는가 | 파생(TypeScript·Electron). 서버 계약은 이 선택에 의존하지 않음 |
| D16 | 스킬 패키지에 기존 Orca 형식을 재사용하는가 | **확정**: Orca 번들 형식(`schemaVersion 1`)을 그대로 사용 |
| D17 | 한 PC에 로컬 버전과 연계 버전을 함께 설치하는가 | 가능. 앱 식별자·데이터 폴더·URL 스킴·보안 저장소 항목을 분리 |
| D18 | 승인된 일반 사용자 사이에 세부 권한 차이(게시 가능 여부, 그룹별 공유 등)가 필요한가 | 1차는 모두 같은 권한. 그룹별 공유 범위는 이후(D20) |
| D19 | 승인·철회와 무관하게 로컬 버전은 누구나 쓸 수 있어도 되는가 | 허용. 통제 대상은 연계 버전과 서버의 공유 자원 |
| D20 | 사용자 그룹을 어떻게 정의하고, 공유 범위·승인 후 범위 변경·사용자별 권한 부여에 어떻게 연결하는가 | 추후 논의. 그룹은 관리자가 서버에서 정하고 한 사용자가 여러 그룹에 속할 수 있다. 가입 때 사용자가 적는 부서는 정보일 뿐 그룹과 관계없다([ADR-0015](adr/0015-signup-department-free-text.md)). 그 전에는 공유 범위가 `지정 없음` 하나이며, 관리자 권한은 기존 4개 역할. 승인만 대신하는 대리 지정은 [ADR-0009](adr/0009-deputy-approvers.md) |
| D21 | 처리 이력과 반려된 데이터(가입 신청, 스킬 버전 암호문)를 얼마나 보관하는가 | 반려·미처리 가입 신청과 반려·취소된 스킬 버전은 이력까지 기본 90일 뒤 자동 삭제(설정 가능). 승인된 대상의 이력은 계속 보관하며 시스템 관리자가 수동 삭제할 수 있다. 감사 로그는 삭제하지 않는다. [ADR-0008](adr/0008-retention-and-decision-history-deletion.md) |
| D22 | 승인된 사용자에게 어떻게 전달하고, 문제 사용자를 어떻게 막는가 | 서버 디스크는 암호화해 두고 TLS로 평문을 내려준다. 기기 키(HPKE) 전달은 쓰지 않는다. 관리자가 사용자별로 스킬 사용 권한을 끈다. 아티팩트에는 권한을 적용하지 않는다. [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md) |
