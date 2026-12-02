# 스킬·아티팩트 공유 설계

전체 구조는 [architecture.md](architecture.md), 사용자 승인은 [user-approval.md](user-approval.md)를 본다.

대상은 **추후 개발할 adehone 서버 연계 버전**(이하 "연계 버전")이다. 현재의 로컬 버전에는 스킬·아티팩트 공유를 제공하지 않는다.

표기: **[제안]** 새로 정하는 것 · **[미검증]** 구현 전에 확인이 필요한 것

## 1. 원칙

1. 공유 기능은 연계 버전에만 둔다. 서버의 API 계약이 기준이며 연계 버전이 이를 구현한다.
2. 스킬 패키지는 Orca의 번들 형식을 그대로 쓴다([architecture.md](architecture.md) 4.5).
3. 공유된 스킬·아티팩트는 서버와 PC에 암호화해 보관하고, 연계 버전이 사용할 때만 복호화한다.
4. 모든 공유 API는 로그인과 `ACTIVE` 상태가 필요하다.

## 2. 연계 버전의 메뉴

| 메뉴 [제안] | 기능 |
|---|---|
| 스킬 | 사내 스킬 검색, 상세·스크립트 검토, 설치·제거, 게시, 내 게시물·링크 관리 |
| 아티팩트 | 목록, 게시·수정·삭제, 앱 안에서 열람 |

### 파생할 때 제거할 Orca 공유 기능 (참고)

연계 버전을 현재 코드에서 파생한다면(D15), 아래 Orca 공유 진입점은 숨기는 것이 아니라 **포함하지 않는다.** 남기면 사내 콘텐츠를 외부 호스트로 보낼 경로가 생긴다.

| 진입점 | 현재 코드의 위치 (`2f7e86d8e2`) |
|---|---|
| 설정 > Share Skills, Artifacts | `settings/navigation/settings-navigation-workflow-sections.ts` (`share-skills`, `artifacts`) |
| 사이드바 Artifacts | `sidebar/chrome/SidebarNav.tsx` (`showArtifactsButton`) |
| App Rail Artifacts | `app-rail/app-rail-layout.ts` |
| Skills 화면의 공유·링크 설치·공유 링크 보기 | `skills/SkillsPage.tsx` |
| CLI `artifacts share` 등, `skills share` | `src/cli/specs/artifacts.ts`, `skills.ts` |
| 스킬 공유 딥링크 | `src/main/startup/open-routing/orca-deep-link-url.ts` |
| 봇 공유 링크 | `src/main/bots/sharing/bot-share-client.ts` |

- 화면 경로는 `src/renderer/src/components/` 기준이다. 전체 목록은 구현 시 다시 점검한다.

## 3. API [제안]

모두 `/v1/adehone` 아래이며 `Authorization: Bearer`가 필요하다. 오류 본문은 [user-approval.md](user-approval.md)와 통일한 `{code, message, details?}`다(기존 adehone 호환용 `error` 필드는 두지 않는다).

### 스킬

API의 "스킬"은 번들 하나(스킬 1개 이상)다. `{id}`는 매니페스트의 `packageId`다.

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/skills?q=&cursor=` | 카탈로그·검색 |
| GET `/skills/{id}` | 상세, 버전, 매니페스트 |
| POST `/skills/uploads` (멱등키) | `{skillId?, name}` → `{uploadId, skillId, versionId, expiresAt}`. 이름과 ID를 예약. `skillId`를 보내면 새 버전 |
| PUT `/skills/uploads/{id}/content` | 발급받은 ID로 만든 아카이브 전송. 받는 즉시 암호화해 임시 보관 |
| POST `/skills/uploads/{id}/finalize` (멱등키) | `{archiveSha256, compressedBytes, releaseNotes}` → 재검증, 버전 확정 |
| GET `/skills/{id}/versions/{versionId}/content` | **암호화된** 아카이브 |
| POST `/skills/{id}/versions/{versionId}/key` | 요청 기기 전용으로 감싼 콘텐츠 키 |
| POST `/skills/{id}/shares` (멱등키) | 링크 발급 |
| GET `/skill-shares/{shareId}` | 링크 대상 조회(로그인 필수) |
| DELETE `/skill-shares/{shareId}`, `/skills/{id}` | 폐기, 삭제 |

### 아티팩트

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/artifacts?cursor=` | 목록 (`revision` 포함, 생성 시각 역순) |
| POST `/artifacts` (멱등키) | `{content, contentType, fileName, title?}` → `{id, revision, ...}` |
| PUT `/artifacts/{id}` | 수정(소유자 또는 관리자, `expectedRevision` 포함, 불일치 시 409). 새 `revision` 발급 및 새 콘텐츠 키 생성 |
| DELETE `/artifacts/{id}` | 삭제(소유자 또는 관리자). 암호문 파일도 함께 삭제 |
| GET `/artifacts/{id}/content?revision=` | **암호화된** 콘텐츠 (`revision` 생략 시 최신, 응답 헤더에 `X-Artifact-Revision` 포함) |
| POST `/artifacts/{id}/key` | `{revision?}` → 요청 기기 전용으로 감싼 콘텐츠 키와 해당 `revision` |

아티팩트 규칙:
- **최신 리비전만 보관한다.** 수정하면 이전 리비전의 암호문과 키는 삭제된다. 다른 `revision`을 지정한 `content`·`key` 요청은 `409 revision_mismatch`, 오래된 `expectedRevision`은 `409 revision_conflict`이며, 둘 다 `details.currentRevision`에 최신 값을 담는다.
- "관리자"는 `SYSTEM_ADMIN` 또는 `SKILL_ADMIN` 역할을 가진 사용자다. 소유자가 아니면 이 역할이 있을 때만 수정·삭제할 수 있고, 감사 로그에 `asAdmin`으로 남는다.
- 모든 승인된 사용자는 삭제·만료되지 않은 아티팩트를 목록으로 보고 열람할 수 있다(D18).
- PUT은 전체 교체다. `title`을 보내지 않으면 제목이 지워진다.
- 내용은 1바이트 이상 10 MiB 이하이고, `fileName`은 경로 구분자와 제어 문자가 없는 1~255자, `title`은 200자 이하다. 크기 초과는 `413 payload_too_large`다.
- 요청 본문 상한은 JSON 이스케이프를 고려해 내용 상한의 2배(+64 KiB)다. 이를 넘는 요청은 프레임워크의 기본 413 응답을 받는다.
- 같은 멱등키로 동시에 보낸 요청은 아티팩트를 하나만 만들고 같은 결과를 돌려준다.
- 생성·수정·삭제·키 발급은 감사 로그에 남기며 내용은 기록하지 않는다.

공통 규칙:
- ID는 서버가 발급하며 `^[A-Za-z0-9_-]{1,128}$` 형식이다. 이름 규칙, 크기 제한, 검증 항목은 [architecture.md](architecture.md) 4.5.
- 업로드 예약은 30분 뒤 만료되며 백그라운드 정리가 이름 예약과 임시 암호문 파일을 삭제한다.
- `PUT /skills/uploads/{id}/content`는 수신 크기 상한(40 MiB)을 초과하면 즉시 중단하고, 임시 콘텐츠 키로 암호화해 임시 저장한다. `finalize`에서 임시 파일을 메모리로 복호화해 재검증(동시 검증 수 제한 적용)하고, 매니페스트의 `packageId`, `versionId`, `bundleName` 일치와 `archiveSha256`·`compressedBytes`를 확인한 뒤 확정 버전용 콘텐츠 키로 암호화해 저장하고 임시 파일은 즉시 삭제한다.
- 기존 스킬에 버전을 추가할 때는 소유자를 확인한다.
- 같은 멱등키의 재시도는 같은 결과, 본문이 다르면 409.
- 아티팩트는 `text/html`, `text/markdown`만 허용한다. 클라이언트는 캐시한 암호문의 `revision`과 키 발급 응답의 `revision`이 일치할 때만 복호화한다.
- 소유권은 로그인 계정으로 판단한다.

## 4. 암호화

### 방식 [제안]

난독화는 되돌릴 수 있어 보호 수단이 아니므로 **암호화**를 사용한다.

| 키 | 용도 | 보관 |
|---|---|---|
| 콘텐츠 키 | 버전(아티팩트는 `revision`)마다 새로 생성(256-bit), AES-256-GCM | 서버 DB에 마스터 키로 감싸 저장(`kid` 포함) |
| 서버 마스터 키 | 콘텐츠 키 보호(KEK) | DB·파일 저장소와 분리, 백업도 분리 |
| 기기 키 쌍 (X25519) | 콘텐츠 키를 해당 기기에만 전달(HPKE) | 개인키는 PC의 OS 보안 저장소, 공개키는 로그인 시 등록 |

**암호화 봉투 규격 [제안]**
- **콘텐츠 암호화**: AES-256-GCM, 96-bit 랜덤 nonce, AAD에 `adehone:v1:skill:{skillId}:{versionId}` 또는 `adehone:v1:artifact:{artifactId}:{revision}`을 바인딩해 암호문 파일 치환 공격을 막는다.
- **서버 키 감싸기(`wrapped_key`)**: `{kid, nonce, ciphertext}` 구조로 AES-256-GCM 암호화(AAD에 대상 ID·버전 포함). `kid`로 마스터 키 교체를 지원한다.
- **기기 키 전달(HPKE)**: RFC 9180 Base mode — `DHKEM(X25519, HKDF-SHA256)` / `HKDF-SHA256` / `AES-256-GCM`. `info`/`aad`에 `serverId`, `deviceId`, 대상 ID, 버전(`versionId` 또는 `revision`)을 바인딩한다.
- **메모리 소거**: 복호화·키 감싸기에 사용한 평문 키와 버퍼는 사용 직후 `zeroize`로 지운다.

### 흐름

```
게시   PC ──TLS──▶ 서버: 메모리에서 검증 → 콘텐츠 키로 암호화 → 암호문만 저장
받기   PC ◀──────  암호문 + (ACTIVE 사용자·차단되지 않은 버전일 때) 기기용 콘텐츠 키
보관   PC: 암호문과 감싼 키만 저장
사용   연계 버전의 메인 프로세스가 복호화 → 해시·매니페스트 검증 → 사용 → 평문 삭제
```

- 종단 간 암호화는 하지 않는다. 서버가 아카이브를 재검증하고 관리자가 스크립트를 검토해야 하기 때문이다.
- 서버는 평문 임시 파일을 남기지 않는다. 키 발급과 관리자의 평문 열람은 감사 로그에 남긴다.
- 감싼 키는 사용 허가증([user-approval.md](user-approval.md) 7장)이 유효할 때만 사용한다.

### PC에서의 사용

**스킬**: Claude, Codex, Gemini 같은 에이전트는 파일시스템의 스킬 디렉터리를 읽으므로 사용 중에는 평문 파일이 필요하다.
- 에이전트 세션을 시작할 때 현재 사용자만 접근 가능한 세션 전용 디렉터리에 복호화하고, 종료할 때 삭제한다.
- 비정상 종료로 남은 평문은 다음 시작 때 삭제한다.
- 사용자 홈·프로젝트의 상시 스킬 디렉터리에는 평문을 설치하지 않는다.
- 에이전트별로 세션 전용 디렉터리를 스킬로 인식시킬 수 있는지는 **[미검증]**이며, 안 되면 이 방식을 다시 정해야 한다.
- WSL·SSH·원격 런타임에서는 평문이 원격 호스트에 생긴다. 1차에서는 지원하지 않는다.

**아티팩트**: 메모리에서 복호화해 격리된 webview에 표시한다.
- Node 접근 없음, 앱 세션과 분리된 partition, 외부 네트워크 요청 차단, 저장·다운로드 메뉴 없음.
- 일반 브라우저 열람은 제공하지 않는다(D11).

### 보호 범위

| 막을 수 있는 것                          | 막을 수 없는 것                       |
| ---------------------------------- | ------------------------------- |
| 서버 디스크·파일 저장소·백업 유출(마스터 키가 분리된 경우) | 승인된 사용자가 사용 중인 평문을 복사하거나 화면을 캡처 |
| PC에 보관된 파일 복사                      | 에이전트가 읽은 내용을 다른 파일에 남김          |
| 미승인·철회 사용자의 새 접근                   | 에이전트가 스킬·아티팩트 내용을 LLM 제공사로 전송   |
| 차단된 버전의 다음 사용(온라인 확인 이후)           | 수정된 연계 버전 빌드의 키·평문 추출           |

게시자 PC에 있는 원본 파일은 암호화 대상이 아니다. 오프라인 PC에서는 차단·철회가 허가증 만료 때까지 늦어질 수 있다.
