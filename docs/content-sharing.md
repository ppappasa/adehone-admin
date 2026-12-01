# 스킬·아티팩트 공유 설계

전체 구조는 [architecture.md](architecture.md), 사용자 승인은 [user-approval.md](user-approval.md), 참고한 기존 Orca 계약은 [skill-sharing-api.md](skill-sharing-api.md)를 본다.

표기: **[코드]** adehone `develop` `2f7e86d8e2` 코드로 확인 · **[제안]** 새로 정하는 것 · **[미검증]** 구현 전에 확인이 필요한 것

## 1. 원칙

1. adehone 전용 메뉴, 전용 클라이언트 모듈, 전용 API를 새로 만든다. 기존 Orca 공유 코드는 수정하지 않고 숨긴다.
2. 기존 코드 중 부작용이 없는 라이브러리(패키지 포맷, 아카이브 생성·검증)는 가져다 쓴다.
3. 공유된 스킬·아티팩트는 서버와 PC에 암호화해 보관하고, adehone이 사용할 때만 복호화한다.
4. 모든 공유 API는 로그인과 `ACTIVE` 상태가 필요하다.

## 2. 클라이언트 메뉴

### 새 메뉴 [제안]

| 메뉴 | 기능 |
|---|---|
| adehone 스킬 | 사내 스킬 검색, 상세·스크립트 검토, 설치·제거, 게시, 내 게시물·링크 관리 |
| adehone 아티팩트 | 목록, 게시·수정·삭제, 앱 안에서 열람 |

새 코드는 별도 디렉터리에 두고, 기존 파일 수정은 메뉴 등록과 숨김에 필요한 곳으로 한정한다.

### 기존 메뉴 숨김 [코드: 위치]

| 진입점 | 위치 | 처리 [제안] |
|---|---|---|
| 설정 > Share Skills, Artifacts | `settings/navigation/settings-navigation-workflow-sections.ts` (`share-skills`, `artifacts`) | 항목 제외 |
| 사이드바 Artifacts | `sidebar/chrome/SidebarNav.tsx` (`showArtifactsButton`) | 숨김 |
| App Rail Artifacts | `app-rail/app-rail-layout.ts` | 제외 |
| Skills 화면의 공유·링크 설치·공유 링크 보기 | `skills/SkillsPage.tsx` | 공유 기능만 숨김. 로컬 스킬 목록은 유지(D12) |
| CLI `artifacts share` 등, `skills share` | `src/cli/specs/artifacts.ts`, `skills.ts` | **실행 차단** |
| 스킬 공유 딥링크 | `src/main/startup/open-routing/orca-deep-link-url.ts` | 처리하지 않음 |
| 봇 공유 링크 | `src/main/bots/sharing/bot-share-client.ts` | 숨김·차단 (같은 Orca 클라우드 설정을 사용) |

- 화면 경로는 `src/renderer/src/components/` 기준이다.
- **메뉴만 숨기면 CLI와 딥링크로 기존 기능이 실행될 수 있으므로 실행 경로도 차단한다.** adehone 로그인은 기존 세션 저장소를 재사용하므로, 기존 기능이 관리자 서버 토큰을 `--api-url`로 지정한 Orca 호스트에 보낼 가능성이 있다. [미검증]
- 전체 진입점 목록은 구현 시 다시 점검한다.

## 3. API [제안]

모두 `/v1/adehone` 아래이며 `Authorization: Bearer`가 필요하다. 오류 본문은 `{code, error, message}`다.

### 스킬

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/skills?q=&cursor=` | 카탈로그·검색 |
| GET `/skills/{id}` | 상세, 버전, 매니페스트 |
| POST `/skills/uploads` (멱등키) | `{name, expectedArchiveSha256, expectedCompressedBytes}` → 업로드 ID |
| PUT `/skills/uploads/{id}/content` | 아카이브 전송 |
| POST `/skills/uploads/{id}/finalize` (멱등키) | 재검증, 암호화, 버전 확정 |
| GET `/skills/{id}/versions/{versionId}/content` | **암호화된** 아카이브 |
| POST `/skills/{id}/versions/{versionId}/key` | 요청 기기 전용으로 감싼 콘텐츠 키 |
| POST `/skills/{id}/shares` (멱등키) | 링크 발급 |
| GET `/skill-shares/{shareId}` | 링크 대상 조회(로그인 필수) |
| DELETE `/skill-shares/{shareId}`, `/skills/{id}` | 폐기, 삭제 |

### 아티팩트

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/artifacts?cursor=` | 목록 |
| POST `/artifacts` (멱등키) | `{content, contentType, fileName, title?}` |
| PUT·DELETE `/artifacts/{id}` | 수정·삭제(소유자 또는 관리자) |
| GET `/artifacts/{id}/content` | **암호화된** 콘텐츠 |
| POST `/artifacts/{id}/key` | 요청 기기 전용으로 감싼 콘텐츠 키 |

기존 계약에서 가져오는 규칙:
- ID는 `^[A-Za-z0-9_-]{1,128}$`, 이름 규칙과 크기 제한은 [skill-sharing-api.md](skill-sharing-api.md) 5장과 같다.
- 이미 있는 packageId에 버전을 추가할 때는 소유자를 확인한다.
- 같은 멱등키의 재시도는 같은 결과, 본문이 다르면 409.
- 아티팩트는 `text/html`, `text/markdown`, 최대 10 MiB.
- 소유권은 로그인 계정으로 판단하므로 edit token은 두지 않는다.

## 4. 암호화

### 방식 [제안]

난독화는 되돌릴 수 있어 보호 수단이 아니므로 **암호화**를 사용한다.

| 키 | 용도 | 보관 |
|---|---|---|
| 콘텐츠 키 | 버전(아티팩트는 수정본)마다 새로 생성, AES-256-GCM | 서버 DB에 마스터 키로 감싸 저장 |
| 서버 마스터 키 | 콘텐츠 키 보호 | DB·파일 저장소와 분리, 백업도 분리 |
| 기기 키 쌍 (X25519) | 콘텐츠 키를 해당 기기에만 전달(HPKE) | 개인키는 PC의 OS 보안 저장소, 공개키는 로그인 시 등록 |

### 흐름

```
게시   PC ──TLS──▶ 서버: 메모리에서 검증 → 콘텐츠 키로 암호화 → 암호문만 저장
받기   PC ◀──────  암호문 + (ACTIVE 사용자·차단되지 않은 버전일 때) 기기용 콘텐츠 키
보관   PC: 암호문과 감싼 키만 저장
사용   adehone 메인 프로세스가 복호화 → 해시·매니페스트 검증 → 사용 → 평문 삭제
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

| 막을 수 있는 것 | 막을 수 없는 것 |
|---|---|
| 서버 디스크·파일 저장소·백업 유출(마스터 키가 분리된 경우) | 승인된 사용자가 사용 중인 평문을 복사하거나 화면을 캡처 |
| PC에 보관된 파일 복사 | 에이전트가 읽은 내용을 다른 파일에 남김 |
| 미승인·철회 사용자의 새 접근 | 에이전트가 스킬·아티팩트 내용을 LLM 제공사로 전송 |
| 차단된 버전의 다음 사용(온라인 확인 이후) | 수정된 adehone 빌드의 키·평문 추출 |

게시자 PC에 있는 원본 파일은 암호화 대상이 아니다. 오프라인 PC에서는 차단·철회가 허가증 만료 때까지 늦어질 수 있다.
