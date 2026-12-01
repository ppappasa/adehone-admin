# 기존 Orca 스킬 공유 API 분석 (참고용)

> **이 문서는 참고 자료다.** adehone의 스킬·아티팩트 공유는 별도 메뉴와 전용 API로 새로 만들며 기존 메뉴는 숨긴다. 구현 기준은 [content-sharing.md](content-sharing.md)다. 아래의 [제안]은 기존 계약 호환 서버를 가정했던 것으로, content-sharing.md에서 다시 채택한 것만 유효하다.

분석 기준: adehone `develop` `2f7e86d8e2` (2026-11-30). 경로는 adehone 저장소 기준이다.

표기: **[실측]** 실제 클라이언트 코드를 HTTPS 스텁에 붙여 확인 · **[코드]** 코드로 확인 · **[제안]** 원본 서버 소스가 없어 새로 정하는 것

## 1. 전제

- 스킬·아티팩트·로그인 **서버 소스는 adehone 저장소에 없다.** `cloud/`에는 모바일 relay, push, connector 관련 코드만 있다. 따라서 이 문서의 계약은 클라이언트가 보내는 값과 요구하는 응답에서 역으로 도출했다.
- 클라이언트 구현: `src/main/skills/cloud/`, 타입: `src/shared/skills/sharing/skill-cloud-contract.ts`

## 2. 호출 흐름

```
[게시]                                           [설치]
 by-name 조회 (packageId 재사용 여부)             GET  skill-shares/{id}       내용·스크립트 검토
 로컬에서 tar.gz 생성 + 자체 검증                  POST .../download-grants     단기 다운로드 URL
 POST skill-packages/uploads      업로드 정책      GET  grant.url               아카이브 다운로드
 POST policy.url (multipart)      파일 전송        크기·SHA-256·매니페스트 검증 후 설치
 POST uploads/{id}/finalize       버전 확정
 POST skill-packages/{id}/shares  링크 발급
```

## 3. 공통 규약

| 항목 | 내용 | 근거 |
|---|---|---|
| Base URL | origin만 허용(경로·쿼리 불가). `/v1/`로 시작 | [실측] |
| 인증 | `Authorization: Bearer <accessToken>` | [실측] |
| 본문 | JSON. 삭제는 `204` | [코드] |
| 리다이렉트 | API·업로드는 거부(`redirect: 'error'`). 다운로드만 같은 origin 안에서 최대 3회 | [코드] |
| 타임아웃 | API 60초, 업로드 최대 15분(정책 만료가 빠르면 그 시각) | [코드] |
| ID | `^[A-Za-z0-9_-]{1,128}$` | [코드] |
| 오류 | 스킬·아티팩트는 `code`, 로그인은 `error` 필드를 읽는다 | [코드] |

서버는 오류 본문을 `{ "code", "error", "message" }`로 통일해 두 방식을 모두 만족시킨다. [제안]

## 4. 엔드포인트

`인증`은 현재 클라이언트가 토큰을 보내는지를 뜻한다. 메서드·경로·인증·요청 본문은 [실측]이며, 5번의 `pinnedVersionId`와 응답 형식은 [코드]다.

| # | 메서드 · 경로 | 인증 | 멱등키 | 요청 | 응답 |
|---|---|---|---|---|---|
| 1 | GET `/v1/skill-packages/by-name/{name}` | O | - | - | `{package:{id}}`, 없으면 404 |
| 2 | POST `/v1/skill-packages/uploads` | O | O | `{expectedArchiveSha256, expectedCompressedBytes}` | `{upload:{id, policy:{url, fields, expiresAt}}}` |
| 3 | POST `{policy.url}` | **X** | - | multipart: `fields` 전부 다음에 `file` | 2xx |
| 4 | POST `/v1/skill-packages/uploads/{id}/finalize` | O | O | `{releaseNotes}` | `{version}` |
| 5 | POST `/v1/skill-packages/{id}/shares` | O | O | `{pinnedVersionId?}` | `{share:{id, url}}` |
| 6 | GET `/v1/skill-shares/{shareId}` | **X** | - | - | `{share:{id, version}}` |
| 7 | POST `/v1/skill-shares/{shareId}/download-grants` | **X** | - | `{versionId?, installTarget?}` | `{grant:{url, expiresAt}, version}` |
| 8 | GET `{grant.url}` | **X** | - | - | 아카이브 바이트 |
| 9 | GET `/v1/skill-shares` | O | - | - | `{shares: OwnedShare[]}` |
| 10 | DELETE `/v1/skill-shares/{shareId}` | O | - | - | 204 |
| 11 | GET `/v1/skill-packages/{id}` | O | - | - | `{package: PackageDetails}` |
| 12 | POST `/v1/skill-packages/{id}/versions/{versionId}/download-grants` | O | - | `{installTarget?}` | 7과 같음 |
| 13 | DELETE `/v1/skill-packages/{id}` | O | - | - | 204 |

### 응답 타입

```ts
Version = { packageId, versionId, name, description, packageDigest, archiveSha256,
            compressedBytes, createdAt /* ISO */, releaseNotes, manifest }
OwnedShare = { id, url, packageId, name, description, createdAt, expiresAt? }
PackageDetails = { id, name, description, createdAt, canManage, versions: Version[],
                   management?: { shares: { id, url?, pinnedVersionId?, createdAt, expiresAt? }[] } }
```

번들은 `Version.name = manifest.bundleName`, `packageDigest = manifest.bundleDigest`로 채운다. [제안]
클라이언트의 설치 요청은 번들일 때 `manifest.bundleDigest`를 쓴다. [코드]

### 서버가 지켜야 하는 세부 동작

1. **packageId·versionId는 클라이언트가 만든다.** 2번 요청에는 없으므로 finalize에서 아카이브 매니페스트를 읽어야 안다. 응답 `packageId`가 다르면 클라이언트가 실패 처리한다. [코드]
   서버는 **이미 존재하는 packageId의 소유자가 요청자인지** 반드시 확인한다. 그렇지 않으면 남의 패키지에 버전을 추가할 수 있다. [제안]
2. **멱등성.** 같은 키의 재시도는 같은 결과를 돌려준다. 2번 키는 UI 게시에서는 `preparationId`, 4번 키는 `upload.id`, 5번 키는 `{preparationId}_share`다. 키가 같고 본문이 다르면 409. (키 값 [코드], 처리 방식 [제안])
3. **2번이 실패하면** 클라이언트는 11번을 조회해 SHA와 크기가 같은 버전을 찾으면 게시 성공으로 간주한다. [코드]
4. **이름 충돌**은 1번에서 code `skill_package_name_taken`을 반환하면 전용 안내가 나온다. 그 외 1번의 모든 404는 "사용 가능"으로 해석된다. [코드]
5. 6·7번에서 `pinnedVersionId`가 없으면 최신 **사용 가능** 버전을 제공한다. [제안]
6. 7번은 요청한 `versionId`와 다른 버전을 반환하면 안 된다(클라이언트가 거부). [코드] 링크가 옮겨졌으면 409. [제안]
7. 8번 응답의 `Content-Type`은 정확히 `application/vnd.orca.skill+tar+gzip`, `Content-Length`를 보낸다면 실제 크기와 같아야 한다. gzip 등 전송 압축을 적용하지 않는다. (헤더 [코드], 압축 금지 [제안])
8. 4번에서 서버가 아카이브를 **전체 재검증**한다. 클라이언트 검증은 신뢰하지 않는다. [제안]

## 5. 패키지 포맷 [코드]

```
package.tar.gz            결정적 gzip(무압축 stored block) + ustar, 일반 파일만
├─ plugin.json
├─ dev.orca.skill-sharing/manifest.json
└─ skills/{skill-name}/{SKILL.md, scripts/..., ...}
```

| 제한 | 값 |
|---|---|
| 압축 파일 / tar 전개 | 각 40 MiB |
| 매니페스트 | 1 MiB |
| 파일 합계 / 파일 하나 | 32 MiB / 4 MiB |
| 파일 수 / 경로 깊이 | 512 / 16 |
| 스킬 이름 | `^[a-z0-9][a-z0-9-]{0,63}$` (Windows 예약어 제외) |
| 번들 이름 | 1~64자 소문자·숫자·`.`·`-` (한글 불가) |

- 매니페스트는 strict schema다. 부서·분류 등 관리 정보를 여기에 넣지 말고 **DB에 별도 저장**한다.
- 스킬 digest = `sha256(JSON([{path, executable, classification, identitySha256}]))`, 번들 digest = `sha256(JSON([{id, name, digest}]))`. 키 순서와 정렬도 값에 영향을 준다.
- `dev.orca.*` 경로와 MIME은 와이어 포맷이므로 리브랜딩하지 않는다.
- 재사용 대상: `src/shared/skills/packages/`, `src/main/skills/package-archive/`, `src/main/skills/bundle-archive/skill-bundle-extraction.ts`

## 6. 클라이언트 변경 지점

기존 화면을 그대로 쓴다면 필요했던 변경이다. 별도 모듈 방식에서의 처리는 다음과 같다.

| 번호 | 처리 |
|---|---|
| C1~C6, C11 | 기존 코드를 수정하지 않는다. 새 모듈이 origin 확인, 인증, 401 처리를 자체 구현하고 기존 기능은 숨김·차단한다 |
| C7~C9 | **필요**. 로그인과 서버 연결에 해당한다 |
| C10 | adehone 공유 링크를 앱으로 열려면 필요. 기존 `orca://`는 두고 `adehone://`를 추가한다 |

| # | 현재 동작 | 위치 | 필요한 변경 |
|---|---|---|---|
| C1 | API 호스트를 `onorca.dev`·`orca.dev`·loopback으로 제한. `https://admin.corp.local` 거부 **[실측]** | `src/main/artifacts/artifact-cloud-config.ts:22` | 설정된 관리자 서버 origin만 허용하고 외부 도메인 제거 |
| C2 | 다운로드는 `https://storage.googleapis.com`만 허용. 추가 origin은 개발 빌드 전용 **[실측]** | `src/main/runtime/integrations/skill/runtime-skill-install-commands.ts:89`, `:157`, `src/main/skills/runtime-transfer/skill-client-mediated-transfer.ts:20` | 세 곳을 공통 함수로 합치고 관리자 서버 origin만 허용. 원격 런타임에도 같은 설정 필요 |
| C3 | 공유 링크 호스트 하드코딩. 사내 링크 인식 불가 **[실측]** | `src/shared/skills/sharing/skill-share-link.ts:2` | 설정된 origin 주입 |
| C4 | 딥링크 처리 시 `https://app.orca.dev/...` 문자열을 만들어 다시 파싱 | `src/renderer/src/components/skills/SkillsPage.tsx:172` | shareId 직접 전달. C3에서 호스트만 지우면 딥링크가 깨진다 |
| C5 | 링크 조회·다운로드 grant에 토큰을 보내지 않음 **[실측]** | `src/main/skills/cloud/skill-cloud-package-service.ts:178`, `:190` | `withAuth`로 변경 |
| C6 | 스킬 API의 401은 `SkillCloudRequestError`라서 토큰 갱신이 일어나지 않음 (오류 타입 [실측], 갱신 조건 [코드]) | `src/main/orca-profiles/cloud-session/profile-cloud-session-refresh.ts:42` | 두 오류 타입의 401을 모두 처리 |
| C7 | 서버 주소를 환경변수로만 받음 | `src/main/orca-profiles/cloud-auth/profile-cloud-auth-config.ts:43` | 설치 시 제공되는 관리형 설정에서 읽음(**제공된다고 전제**) |
| C8 | 저장된 로그인 세션이 **서버 origin에 묶여 있지 않음** | `src/main/orca-profiles/cloud-session/profile-cloud-session-store.ts` | 세션에 origin 저장, 서버 변경 시 폐기. 없으면 이전 토큰이 새 서버로 전송될 수 있다 |
| C9 | Node `fetch`는 사설 CA를 자동 신뢰하지 않음. 미설정 시 `DEPTH_ZERO_SELF_SIGNED_CERT`, `NODE_EXTRA_CA_CERTS` 지정 시 성공 **[실측: Node 24]** | 메인 프로세스 fetch 전반 | 시스템 CA 사용 또는 CA 파일 설정. Electron 패키지에서 별도 검증 필요 |
| C10 | `orca://` 스킴 사용. 원본 Orca를 함께 설치하면 핸들러 충돌 | `config/electron-builder.config.cjs:276`, `src/main/startup/open-routing/orca-protocol-registration.ts` | `adehone://` 등록 및 파싱 |
| C11 | "로그인 없이 누구나 설치", "Orca 계정" 문구 | `src/renderer/src/components/settings/skills/sharing/ShareSkillsSettingsPane.tsx`, 로케일 | 사내 정책에 맞게 수정 |

업로드 URL은 개발 빌드에서도 `http`를 거부한다 **[실측]**. 로컬 개발 서버에도 TLS가 필요하다.

## 7. 로그인 API [코드]

> 로그인 계약은 참고용이 아니라 adehone이 재사용한다. 1차 로그인은 [user-approval.md](user-approval.md)의 아이디·비밀번호 API를 사용한다. 아래에서 1차 필수는 `refresh`, `capabilities`, `logout`이며 `authorize`, `session`은 SSO 도입 시 구현한다.

관리자 서버가 함께 제공해야 한다.

| 메서드 · 경로 | 요청 | 응답 |
|---|---|---|
| GET `/v1/desktop/auth/authorize` | `client_id, response_type=code, redirect_uri=http://127.0.0.1:{port}/auth/callback, scope, nonce, state, code_challenge, code_challenge_method=S256, local_profile_id` | `code`, `state`를 붙여 리다이렉트 |
| POST `/v1/desktop/auth/session` | `code, codeVerifier, nonce, redirectUri, state, localProfileId` | Session |
| POST `/v1/desktop/auth/refresh` | `refreshToken` | Session |
| POST `/v1/desktop/auth/capabilities` | `{}` | `{cloud?, organizations?, capabilities}` |
| POST `/v1/desktop/auth/org` | `orgId` | `{cloud, organizations?, capabilities}` |
| POST `/v1/desktop/auth/profile` | `orgId?, name?, refreshToken` | Session |
| POST `/v1/desktop/auth/logout` | `refreshToken` | JSON (`{}`. 204는 JSON 파싱 오류) |
| POST `/v1/desktop/console/ticket` | `page, orgId?` | `{url, expiresAt}` (관리 콘솔 자동 로그인, 일회용) |

```ts
Session = { accessToken, refreshToken, expiresAt /* epoch ms */,
            cloud: { cloudProfileId, userId, email, displayName?, activeOrgId?, activeOrgName?, linkedAt? },
            organizations?: { orgId, name, role? }[],
            capabilities: { flags: Record<string, boolean>, refreshedAt?, consoleOrigin?, teamPolicy? } }
```

- refresh 토큰은 회전 방식이다. 응답을 못 받은 클라이언트가 한 번 재시도하므로 **60초 유예** 동안 같은 후속 토큰을 돌려준다.
- 로그아웃 판정은 `401` + `application/json` + `{"error":"invalid_refresh_token"}`일 때만 일어난다. 장애 시 이 조합을 반환하면 전체 사용자가 로그아웃된다.
- 갱신 전후로 `userId`, `cloudProfileId`가 바뀌면 안 된다.
- 디스플레이가 없는 서버용 `/v1/server-sign-in/requests`(+`/poll`, `/close`)와 조직원 API `/v1/desktop/orgs/{orgId}/members|invites`는 후속 범위다.

## 8. 아티팩트 API [코드]

| 메서드 · 경로 | 요청 | 응답 |
|---|---|---|
| GET `/v1/artifacts?cursor=` | - | `{artifacts: Item[], nextCursor?}` |
| POST `/v1/artifacts` | `{content, contentType, fileName, title?}` + 멱등키 | `Item & {editToken}` |
| PUT `/v1/artifacts/{slug}` | 동일 본문 + `x-orca-edit-token` | `Item` |
| DELETE `/v1/artifacts/{slug}` | edit token은 있을 수도 없을 수도 있음 | 204. 없으면 404 + `artifact_not_found` |

- `Item = { artifact: ArtifactMetadata, shareUrl }`. 타입은 `src/shared/artifacts/artifacts.ts`
- `text/html`, `text/markdown`만 지원, 콘텐츠 최대 10 MiB(JSON 본문 11 MiB)
- 목록·미리보기는 `shareUrl`에 `?embed=1`을 붙여 webview로 연다
- 429는 `Retry-After`가 60초 이하면 작업당 한 번 재시도한다

## 9. 현재 API로는 할 수 없는 것 (신규 개발)

- **사내 스킬 카탈로그·검색**: 현재 목록 API는 본인이 만든 링크만 반환하고, 설치는 링크를 아는 경우에만 가능하다.
- 게시 승인·차단, 감사 로그, 부서별 공개 범위
- 관리자의 필수 스킬 배포와 설치 현황. `teamPolicy`에는 플러그인 정책은 있으나 스킬 정책 필드는 없다.
- 스킬 게시 차단 정책. 아티팩트에는 `artifacts.share` 플래그가 있으나 스킬에는 없다.

봇 공유(`/v1/bot-packages`, `/v1/bot-shares`)도 2~4번 업로드 API를 공유한다. 1차에서는 봇 아카이브를 finalize에서 명시적으로 거부하고 봇 경로는 열지 않는다.
