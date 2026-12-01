# adehone-admin 아키텍처

스킬·아티팩트의 메뉴, API, 암호화는 [content-sharing.md](content-sharing.md), 사용자 가입·승인은 [user-approval.md](user-approval.md), 참고한 기존 Orca 계약은 [skill-sharing-api.md](skill-sharing-api.md)를 본다. `C1`~`C11`은 마지막 문서 6장의 클라이언트 변경 번호다.

## 1. 목표

- adehone 사용자는 Claude, Codex, Gemini 같은 AI 에이전트를 구독해 사용한다(외부 인터넷 연결 전제).
- 같은 망에 설치한 관리자 서버가 **사용 허가, 스킬 공유, 아티팩트 공유**를 제공한다.
- 관리자가 승인한 사용자만 adehone을 사용한다.
- 관리자가 사용자, 스킬, 아티팩트, 이력을 통제한다.
- 공유된 스킬·아티팩트는 외부 유출을 막기 위해 암호화해 관리하고, adehone이 복호화해 사용한다.
- adehone 전용 스킬·아티팩트 메뉴를 추가하고 기존 Orca 공유 메뉴는 숨겨, 기능 추가의 영향을 줄인다.

## 2. 현재 상태

- 2026-11-13 커밋 `ec8c71ab70`에서 Orca 로그인·공유 서버의 기본 주소가 제거되었다. **현재 빌드의 스킬 공유는 주소 미설정 시 동작하지 않으며 Orca 서버로도 전송하지 않는다.** UI와 클라이언트 로직은 남아 있다.
- 그 커밋은 주소만 제거하고 호스트 허용목록은 남겼다. 환경변수로 `onorca.dev`를 넣으면 여전히 외부 전송이 가능하므로, 기존 공유 기능은 메뉴를 숨기는 것에 더해 실행 경로도 차단한다.
- 기존 Orca의 스킬·아티팩트 공유는 **참고용으로 분석**했다. adehone은 전용 API와 클라이언트 모듈을 새로 만들고, MIT 라이선스인 패키지 포맷 코드와 `cloud/packages/cloud-database`를 재사용한다(저작권 고지 유지).

## 3. 구성

```
 사용자 PC (인터넷 연결)                        관리자 서버 (같은 망)
┌───────────────────────┐   HTTPS (사내 CA) ┌──────────────────────────────────────┐
│ adehone               │                   │ TLS 종단                              │
│  로그인·가입          ├── /v1/adehone/* ─▶│ ┌──────────────────────────────────┐ │
│  adehone 스킬 메뉴    │                   │ │ 사용자 API  가입·로그인·상태      │ │
│  adehone 아티팩트 메뉴│                   │ │ 공유 API    스킬·아티팩트·키 발급 │ │
│  복호화·격리 뷰어     │                   │ │ 세션 호환   /v1/desktop/auth/*    │ │
│  세션 갱신            ├── /v1/desktop/* ─▶│ │ 관리 API    /admin/api            │ │
│  (기존 공유 메뉴 숨김)│                   │ │ 관리 콘솔   /console              │ │
└──────────┬────────────┘                   │ └───────────────┬──────────────────┘ │
           │ 에이전트                       │ account · session · lease · key      │
           ▼                                │ · skill · artifact · policy · audit  │
   LLM 제공사 (외부)                        │ DB(메타데이터·감싼 키)               │
                                            │ + 파일 저장소(암호문) + 마스터 키    │
 관리자 브라우저 ────────── /console ──────▶│                                      │
                                            └──────────────────────────────────────┘
```

## 4. 기술 선택

| 영역 | 선택 | 이유 |
|---|---|---|
| 런타임 | Node 24 + TypeScript + Hono + zod | `cloud/apps/push`와 같은 구성. 검증 코드를 그대로 이식 가능 |
| DB | SQLite(WAL) 기본, PostgreSQL 선택 | 설치 단순화. `cloud-database`가 두 방언을 지원한다. 단, upstream에서 SQLite는 테스트·로컬 용도이므로 운영 부하·백업 검증이 필요하다 |
| 파일 저장소 | 로컬 파일시스템(암호문의 SHA-256 이름) | 외부 스토리지 불필요. 인터페이스를 두어 S3 호환 저장소로 교체 가능 |
| 암호화 | AES-256-GCM + 키 감싸기(HPKE, X25519) | [content-sharing.md](content-sharing.md) 4장 |
| 콘솔 | React + Vite, 서버가 정적 제공 | CDN·외부 폰트 사용 금지 |
| 배포 | 컨테이너 이미지 또는 Node 동봉 서비스 패키지 | 고객사 서버 환경에 맞춤 |

저장소 구조(제안):

```
adehone-admin/
├─ apps/server/src/
│  ├─ api/         adehone 라우트 (/v1/adehone)
│  ├─ session/     기존 세션 계약 라우트 (/v1/desktop/auth)
│  ├─ admin/       콘솔용 라우트 (/admin/api)
│  ├─ domain/      account, session, lease, key, skill, artifact, policy, audit
│  └─ storage/     db, blob
├─ apps/console/
├─ packages/skill-package/   adehone에서 이식 (출처 커밋 기록)
├─ packages/contract/        zod 요청·응답 스키마
├─ tests/contract/           adehone API와 세션 호환 계약 테스트
└─ docs/
```

## 5. 데이터 모델

| 테이블 | 주요 컬럼 |
|---|---|
| `users`, `departments`, `devices`, `app_sessions`, `admin_sessions` 등 | [user-approval.md](user-approval.md) 10장 |
| `orgs` | 서버당 하나. 기존 Session 형식을 맞추기 위해 유지 |
| `auth_codes` | PKCE 코드(SSO 도입 시) |
| `skill_packages` | id(클라이언트 생성), org_id, owner_id, name, visibility, status, deleted_at |
| `skill_versions` | id, package_id, archive_sha256, blob_sha256, size, manifest, wrapped_key, release_notes, status, created_at |
| `skill_uploads` | id, user_id, expected_sha256, expected_size, 상태, 만료 |
| `skill_shares` | id, package_id, pinned_version_id?, created_by, expires_at?, revoked_at? |
| `artifacts` | id, owner_id, title, content_type, blob_sha256, wrapped_key, expires_at, deleted_at |
| `master_keys` | kid, state (키 본문은 DB 밖에 보관) |
| `idempotency_keys` | user_id, route, key, 요청 해시, 응답, 만료 |
| `policies` | org_id, 기능 플래그 |
| `audit_logs` | 시각, 행위자, 행위, 대상, IP, 결과 (추가만 가능) |

이름은 조직 안에서 삭제되지 않은 패키지 기준으로 유일하다. `packageId`는 전역 유일이며 최초 게시자에게 귀속된다.

## 6. 핵심 흐름

**게시**: PC가 TLS로 아카이브를 보내면 서버가 크기를 제한하며 받고, finalize에서 SHA-256·tar 구조·매니페스트·digest를 재검증한 뒤 암호화해 저장한다. 평문은 남기지 않는다.

**설치·사용**: PC는 암호문을 받고, 서버는 `ACTIVE` 사용자이며 버전이 차단되지 않은 경우에만 기기용 콘텐츠 키를 발급한다. adehone이 사용할 때만 복호화한다.

**로그인**: adehone의 로그인 화면이 아이디·비밀번호를 `/v1/adehone/auth/login`으로 보내고, 승인된 사용자만 세션을 받는다. 응답은 기존 Session 형식이라 저장·갱신 코드를 재사용한다. 기존 PKCE 브라우저 로그인은 향후 SSO에 사용한다.

## 7. 보안 정책

1. **모든 공유 API는 로그인 필수.** 공유 링크도 같다.
2. **저장·전달되는 스킬·아티팩트는 암호화한다.** 보호 범위와 한계는 [content-sharing.md](content-sharing.md) 4장.
3. adehone 모듈은 설정된 관리자 서버 origin에만 요청하며, origin을 설정값과 정확히 비교한다. 리다이렉트는 따라가지 않는다.
4. **서버 주소는 설치 시 관리형 설정 파일로 제공**되며 사용자가 변경할 수 없다(예: macOS `/Library/Application Support/Adehone/`, Windows `%ProgramData%\Adehone\`). 환경변수는 개발 빌드에서만 허용한다.
5. 서버 주소 변경 시 세션과 보관한 콘텐츠 키를 폐기한다(C8).
6. 스킬은 개발자 PC에서 실행될 수 있는 코드다. 스크립트·실행 파일을 콘솔에 표시하고, 관리자가 버전을 차단하면 신규 설치와 키 발급이 즉시 막힌다. 이미 받은 PC는 다음 상태 확인에서 키를 삭제한다. 사용 중 복사된 평문은 회수되지 않는다.
7. 권한 검사는 서버에서 한다. 클라이언트의 정책 플래그는 화면 제어용이다.

### 외부 통신

외부 인터넷 연결은 정상 상태이며, 에이전트의 LLM 통신은 막지 않는다. 대신 adehone이 공유 스킬·아티팩트와 계정 정보를 관리자 서버 외의 공유 서비스로 보내지 않게 한다.

- **에이전트가 사용하는 스킬·아티팩트 내용은 LLM 제공사로 전송된다.** 암호화나 이 서버로 막을 수 없다.
- 코드에는 그 밖의 외부 주소(`orca.dev`의 변경 이력·nudge·플러그인 통계·피드백, GitHub 업데이트, PostHog 등)가 남아 있다. 이 설계의 범위가 아니며 유지 여부를 따로 정한다.

## 8. 관리 콘솔 범위

| 메뉴 | 1차 | 이후 |
|---|---|---|
| 사용자 | 가입 승인·반려, 정보 변경, 승인 철회·재승인, 삭제, 비밀번호 초기화, 세션 종료, 부서, 관리자 역할 | OIDC / LDAP 연동 |
| 스킬 | 목록, 파일·스크립트 열람, 버전 차단, 삭제 | 승인 절차, 카테고리, 필수 배포 |
| 공유 링크 | 조회, 폐기, 만료 | 부서별 공개 범위 |
| 아티팩트 | - | 조회, 삭제, 보존 기간 |
| 감사 로그 | 로그인, 게시, 키 발급, 평문 열람, 폐기 | 내보내기 |
| 시스템 | 용량, 버전, 백업 상태, 마스터 키 상태 | PostgreSQL / S3 설정, 키 교체 |

게시 전 승인은 1차에서 제외한다(D5).

## 9. 단계

| 단계 | 서버 | adehone | 완료 기준 |
|---|---|---|---|
| 0 | 골격, `tests/contract` | **에이전트별 세션 전용 스킬 로딩 검증**, C9 검증 | 지원할 에이전트와 사설 CA 방식 확정 |
| 1 | 가입·승인·로그인·철회, 사용자 콘솔, 감사 로그 | 로그인 화면·게이트(**구현 가정**), C7~C9 | [user-approval.md](user-approval.md) 12장 |
| 2 | 스킬 API, 암호화 저장, 키 발급 | adehone 스킬 메뉴, 기존 메뉴 숨김·차단, C10 | PC A 게시 → PC B 설치·사용, 저장 파일이 암호문이고 세션 종료 후 평문이 없음 |
| 3 | 콘솔에 스킬·링크 관리 추가 | 콘솔 열기 연결 | 버전 차단·링크 폐기 반영 |
| 4 | 아티팩트 API | adehone 아티팩트 메뉴, 격리 뷰어 | 미승인 사용자 열람 차단, 뷰어의 외부 요청 차단 |
| 5 | 설치 패키지, 백업·복구(마스터 키 포함) | 관리형 설정 배포 | 신규 설치·복구 리허설 |

가장 위험한 항목은 **에이전트별 세션 전용 스킬 로딩**과 C9(Electron 패키지의 사설 CA)이므로 먼저 검증한다.

## 10. 결정이 필요한 사항

| # | 질문 | 문서의 가정 |
|---|---|---|
| D1 | 공유 링크에 로그인을 강제하는가 | **확정**: 승인된 사용자만 사용하므로 강제 |
| D2 | 사내 인증 연동(AD / LDAP / OIDC)이 필요한가 | **1차 확정**: 자체 가입·승인. 연동은 이후 |
| D3 | 한 서버를 여러 고객사가 함께 쓰는가 | 고객사별 독립 설치 |
| D4 | 고객사 서버 환경(컨테이너 가능 여부, OS, 사설 CA) | Linux, 사설 CA 있음 |
| D5 | **스킬** 게시 전 관리자 승인이 필수인가(사용자 승인과 별개) | 게시 후 통제 |
| D6 | WSL·SSH·원격 런타임에서 공유 스킬을 써야 하는가 | 1차 미지원(평문이 원격에 생김) |
| D7 | 서버 장애 시 허용할 오프라인 사용 시간 | 24시간 (= 오프라인 PC의 최대 철회 지연) |
| D8 | 철회 시 실행 중인 작업 처리 | 화면 즉시 잠금, 신규 실행 차단, 정상 종료 요청 |
| D9 | 이미 배포된 adehone 사용자의 전환 | 업데이트 후 모두 가입·승인 절차를 거친다 |
| D10 | 사용 중 평문 스킬 파일을 허용하는가 | 세션 동안만 허용하고 종료 시 삭제 |
| D11 | 아티팩트를 일반 브라우저에서도 열어야 하는가 | adehone 안에서만 열람 |
| D12 | 기존 Skills 화면 전체를 숨기는가 | 공유 기능만 숨기고 로컬 스킬 목록은 유지 |
