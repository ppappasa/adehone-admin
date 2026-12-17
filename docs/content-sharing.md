# 스킬·아티팩트 공유 설계

전체 구조는 [architecture.md](architecture.md), 사용자 승인은 [user-approval.md](user-approval.md)를 본다.

대상은 **추후 개발할 Synapse Lab 서버 연계 버전**(이하 "연계 버전")이다. 현재의 로컬 버전에는 스킬·아티팩트 공유를 제공하지 않는다.

표기: **[제안]** 새로 정하는 것 · **[미검증]** 구현 전에 확인이 필요한 것

> **스킬의 기준 문서는 [skill-registry-design.md](skill-registry-design.md)다**(2026-12-10 정리). 이 문서의 스킬 부분은 현재 API의 요약과 공유 승인·스킬 사용 권한의 공통 규칙만 둔다. 등록·기여·폐기 요청·통계·상태 조회·알림·비밀 정보 검사와 클라이언트 동작은 그 문서를 따른다. 아티팩트와 암호화는 이 문서가 기준이다.

## 1. 원칙

1. 공유 기능은 연계 버전에만 둔다. 서버의 API 계약이 기준이며 연계 버전이 이를 구현한다.
2. 스킬 패키지는 Orca의 번들 형식을 그대로 쓴다([architecture.md](architecture.md) 4.5).
3. 공유된 스킬·아티팩트는 서버 디스크에 암호화해 보관한다. 승인된 사용자에게는 서버가 메모리에서 복호화해 **TLS로 평문**을 내려준다. PC 쪽 복호화와 기기 키는 쓰지 않는다([ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md)).
4. 모든 공유 API는 로그인과 `ACTIVE` 상태가 필요하다.
5. 게시한 스킬 버전은 관리자가 승인해야 공유된다. 비밀 정보가 든 버전은 승인 대기에 오르기 전에 시스템이 반려한다([ADR-0021](adr/0021-secret-scan-and-automatic-rejection.md)). 관리자가 `경고`로 둔 필터 규칙에 걸리면 반려하지 않고 승인 대기에 경고를 붙인다([skill-registry-design.md](skill-registry-design.md) 5.13).
6. 관리자는 사용자별로 스킬 사용 권한을 끌 수 있다.
7. 소유자가 허용하면 다른 사용자도 같은 스킬의 새 버전을 올릴 수 있다([ADR-0017](adr/0017-contribution-policy-and-publisher-based-visibility.md)).
8. 스킬 폐기는 소유자가 요청하고 관리자가 결정한다. 소유자가 직접 삭제하지 않는다([ADR-0018](adr/0018-skill-deletion-by-request-and-approval.md)).

## 2. 연계 버전의 메뉴

| 메뉴 | 기능 |
|---|---|
| 설정 > `Synapse Lab 스킬`(가제) | 탐색(검색·정렬·상세·파일 열람·설치), 내 스킬(등록·새 버전·기여 정책·요청 상태·폐기 요청), 설치된 스킬(차단·폐기·새 버전 표시). 세부는 [skill-registry-design.md](skill-registry-design.md) 10.1. 사용자가 공유 링크를 만드는 화면은 두지 않는다 |
| 아티팩트 [제안] | 목록, 게시·수정·삭제, 앱 안에서 열람 |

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

## 3. API

모두 `/v1/synapse-lab` 아래이며 `Authorization: Bearer`가 필요하다. 오류 본문은 [user-approval.md](user-approval.md)와 통일한 `{code, message, details?}`다(기존 Synapse Lab 호환용 `error` 필드는 두지 않는다).

### 스킬

API의 "스킬"은 번들 하나(스킬 1개 이상)다. `{id}`는 매니페스트의 `packageId`다. 요청·응답의 세부는 [skill-registry-design.md](skill-registry-design.md) 5장과 [`contract/openapi.json`](../contract/openapi.json)을 본다.

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/skills?q=&sort=&mine=&cursor=` | 카탈로그·검색. 소유자, 최신 버전 번호, 기여 정책, 내려받기 통계·순위. `sort`는 `recent`·`popular`·`name`. `mine=true`는 승인 전 상태를 포함한 내 스킬(`latestRequest`에 최신 요청의 상태와 반려 사유) |
| GET `/skills/{id}` | 상세: 버전(번호, 게시자, 설명), 매니페스트, 기여 정책, 통계. 소유자에게는 최근 폐기 요청 |
| POST `/skills/uploads` (멱등키) | `{name, skillId?, baseVersionId?, contributionPolicy?}` → `{uploadId, skillId, versionId, expiresAt}`. 이름과 ID를 예약. `skillId`를 보내면 새 버전이며, 소유자 또는 기여 정책이 `open`인 스킬의 승인 사용자가 올릴 수 있다 |
| PUT `/skills/uploads/{id}/content` | 발급받은 ID로 만든 아카이브 전송. 받는 즉시 암호화해 임시 보관 |
| POST `/skills/uploads/{id}/finalize` (멱등키) | `{archiveSha256, compressedBytes, releaseNotes?}` → 재검증과 비밀 정보 검사, 버전 확정. 통과하면 `PENDING`(공유 요청), 비밀 정보가 발견되면 `REJECTED`(`autoRejection`에 파일·줄·규칙, 값은 없음). `경고` 규칙만 걸리면 `PENDING`에 `scanWarnings`. 검사가 5초를 넘으면 `503 secret_scan_timeout`(같은 업로드로 다시 확정) |
| POST `/skills/{id}/versions/{versionId}/withdraw` | 게시자가 대기 중인 공유 요청을 취소 |
| GET `/skills/{id}/versions/{versionId}/content` | 아카이브 **평문**(서버가 메모리에서 복호화). 응답 헤더 `X-Skill-Archive-Sha256`(매니페스트의 `archiveSha256`), `X-Skill-Version-Id`. 내려받기 집계와 감사 로그 `skill.download`를 같은 트랜잭션으로 남긴다 |
| GET `/skills/{id}/versions/{versionId}/files` · `/files/content?path=` | 설치 전 파일 목록과 텍스트 파일 하나의 평문. 감사 로그 `skill.file_view`, 집계하지 않음 |
| PATCH `/skills/{id}/policy` | 소유자가 기여 정책(`owner_only`·`open`)을 바꾼다 |
| POST `/skills/{id}/deletion-requests` · DELETE `/skills/{id}/deletion-requests/{requestId}` | 소유자의 폐기 요청과 취소. 관리자가 승인·반려한다 |
| POST `/skills/status` | 설치한 스킬(최대 200건)의 차단·폐기·새 버전 여부 |

- 소유자의 `DELETE /skills/{id}`는 없앴다(`405`). 폐기는 요청으로만 한다.
- 공유 링크(`POST /skills/{id}/shares`, `GET`·`DELETE /skill-shares/{shareId}`)는 없앴다([ADR-0022](adr/0022-remove-skill-share-links.md)). 요청하면 `404`이며, 지난 링크의 생성·폐기 기록은 감사 로그에 남아 있다. 설치 때 관리자 서버가 설치 링크를 전달하는 방식은 후속 설계다([skill-registry-design.md](skill-registry-design.md) 14장 Q19).
- 알림(`/notifications`)은 [skill-registry-design.md](skill-registry-design.md) 5.10, 7장을 본다.

### 스킬 공유 승인

결정 배경은 [ADR-0007](adr/0007-skill-share-approval-and-scope.md), 콘솔 화면·관리 API·권한은 [user-approval.md](user-approval.md) 9장을 본다.

```
게시(finalize) ─ 비밀 정보 검사 ─┬─ 통과 ─▶ PENDING ─┬─ 승인(+공유 범위) ──▶ ACTIVE ◀─ 차단·해제 ─▶ BLOCKED
                                 │                    ├─ 반려(사유 필수) ───▶ REJECTED
                                 │                    └─ 게시자 요청 취소 ──▶ WITHDRAWN
                                 └─ 발견 ─▶ REJECTED (시스템 자동 반려. 승인 대기열에 오르지 않는다)
```

**승인 규칙**
- 승인은 **버전 단위**다. 새 버전이 대기 중이어도 이미 승인된 버전은 계속 배포한다.
- 시스템 관리자와 스킬 관리자, 그리고 스킬 승인 대리자([user-approval.md](user-approval.md) 9장 "대리 승인")가 승인·반려한다. 관리자도 자신의 연계 버전에서 같은 절차로 게시하며, **게시자가 자기 버전을 승인할 수 있다.** 자동 승인이나 예외 절차는 두지 않는다.
- 사용자 승인처럼 대기 중인 공유 요청을 골라 일괄 승인할 수 있다(`POST /admin/api/skills/bulk-approve`, 한 번에 50건까지). 건마다 단건 승인과 같은 검사·기록을 각자의 트랜잭션으로 거치고 건별 결과를 돌려준다([ADR-0025](adr/0025-skill-bulk-approval.md)).
- 소유자가 아닌 사용자의 새 버전(기여 버전)도 같은 절차를 거친다. 소유자의 별도 승인은 없다.
- 스킬당 대기 버전은 1개다. 대기 중에 새 버전을 예약하거나 확정하면 `409 skill_review_pending`이다. 폐기 요청이 대기 중이면 `409 skill_deletion_pending`이다.
- 자동 반려된 버전은 대기 슬롯을 차지하지 않으므로 고쳐서 바로 다시 올릴 수 있다.
- 사용자별 대기 요청 상한은 두지 않는다.
- `REJECTED`와 `WITHDRAWN`은 끝 상태다. 같은 스킬에 새 버전을 게시해 다시 요청한다. 스킬 이름은 스킬에 남으며, 스킬이 폐기되거나 보존 기간 삭제·이력 삭제로 남은 버전이 없어지면 풀린다.
- 게시자가 `ACTIVE`가 아니면 승인할 수 없다(`409 owner_not_active`). 반려는 할 수 있다.
- 요청 취소, 반려 사유 확인, 위의 `ACTIVE` 검사는 **게시자**를 기준으로 한다. 게시자 계정이 없으면 현재 소유자가 대신한다. 대기 중에 소유자가 바뀌어도(관리자의 소유자 변경, 사용자 삭제의 자산 이관) 요청은 유지하며, 처리 이력의 게시자는 **처음 요청한 사용자**다([ADR-0017](adr/0017-contribution-policy-and-publisher-based-visibility.md)).
- 요청 취소는 `PENDING`에서만 가능하다.
- 승인·반려는 버전의 `version`(잠금 값)을 포함하며, 다르면 409다. 위 그림에 없는 전이도 409다.

**공유 범위**

| 승인 시 선택 | 저장 값 (`skills.visibility`) | 사용할 수 있는 사람 | 시점 |
|---|---|---|---|
| 없음 (기본값) | `org` | 모든 승인 사용자 | 지원 |
| 그룹 지정 | 추후 정의 | 지정한 그룹의 사용자 | 추후(D20) |

- `없음`은 **범위를 지정하지 않는다**는 뜻이다. 아무에게도 공유하지 않는다는 뜻이 아니다. 공유를 제한하려면 관리자가 그룹을 지정해야 한다.
- 범위는 스킬에 속하고 승인할 때 정한다. 승인 후 변경과 범위별 접근 검사는 그룹 기능과 함께 정의한다(D20). 지금의 접근 통제는 승인 상태를 기준으로 한다.

**사용자 API에서의 노출**

| 버전 상태 | 게시자 | 다른 사용자 | 내용 |
|---|---|---|---|
| `PENDING` | 상태 확인, 요청 취소 | 보이지 않음 | 누구에게도 전달하지 않음 |
| `REJECTED`, `WITHDRAWN` | 상태와 사유 확인 | 보이지 않음 | 누구에게도 전달하지 않음 |
| `ACTIVE` | 사용 | 사용 | 전달 |
| `BLOCKED` | 상태 확인 | 상태 확인 | 전달하지 않음(`403 version_blocked`) |

- 위 표의 "게시자"는 그 버전을 올린 사람이다. 기여 버전은 승인 전에는 **소유자에게도** 보이지 않으며, 승인되면 소유자에게 알림이 간다. 대기 버전이 있다는 사실은 `409 skill_review_pending`으로만 알 수 있다.
- 승인된 적이 있는(`ACTIVE`·`BLOCKED`) 버전이 없는 스킬은 다른 사용자의 목록·상세에 나타나지 않는다(`404`).
- 승인되지 않은 버전의 `content` 요청은 게시자에게 `403 version_not_approved`, 다른 사용자에게 `404`다.
- 승인된 적이 있는 버전이 없는 스킬에 소유자가 아닌 사용자가 새 버전 예약, 폐기 요청, 요청 취소를 시도해도 `404`다. 번들 이름이 사용 중이라는 사실(`409 skill_name_taken`)은 알 수 있다.
- 반려 사유는 게시자에게만 보인다.
- 관리자도 사용자 API에서는 위 규칙을 따른다. 승인 전 내용 검토는 콘솔의 감사되는 평문 열람으로 한다.

**기록**
- 상태 변경, `skill_review_history`, 감사 로그는 같은 트랜잭션으로 저장한다. 이력은 추가만 하며, 보존 기간 삭제와 시스템 관리자의 이력 삭제만 예외다.
- 이력의 `action`은 `REQUESTED`, `WITHDRAWN`, `APPROVED`, `REJECTED`, `AUTO_REJECTED`(시스템 자동 반려, 처리자 없음), `BLOCKED`, `UNBLOCKED`, `DELETED`(관리자 폐기, 폐기 요청 승인, 사용자 삭제의 자산 폐기), `DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED`, `DELETE_REQUEST_WITHDRAWN`, `OWNER_DELETED`(소유자 직접 삭제를 없애기 전의 기록)다. 폐기와 폐기 요청은 버전이 아니라 스킬에 대한 기록이다. 처리 이력에는 게시자와 처리자를 모두 남긴다.
- 감사 행위는 게시 요청 `skill.publish`(기존 이름 유지), `skill.version_approve`, 일괄 승인 `skill.version_bulk_approve`, `skill.version_reject`, `skill.version_withdraw`, `skill.version_auto_reject`, 폐기 요청의 `skill.delete_request`·`skill.delete_approve`·`skill.delete_reject`·`skill.delete_withdraw`, 관리자 폐기 `skill.admin_delete` 등이다. 전체 목록은 [skill-registry-design.md](skill-registry-design.md) 8장.
- 결정마다 게시자·소유자에게 가는 알림도 같은 트랜잭션으로 쌓는다([skill-registry-design.md](skill-registry-design.md) 7장).
- 스킬이 폐기되면(관리자 폐기, 폐기 요청 승인) 대기 버전은 `WITHDRAWN`이 되어 대기 목록에서 빠지고 폐기 기록이 남는다.
- 반려·취소된 버전과 반려·취소된 폐기 요청의 데이터와 이력은 보존 기간(기본 90일) 뒤 자동 삭제한다. 자동 반려된 버전의 암호문은 반려할 때 바로 지운다. 자동 삭제 설정과 수동 이력 삭제 규칙은 [user-approval.md](user-approval.md) 9장 "보존 기간과 이력 삭제".

**이관**
- 기존 `ACTIVE`·`BLOCKED` 버전은 상태를 유지하고 공유 범위는 `org` 그대로다. 이관 전의 처리는 이력을 만들지 않으며 감사 로그에서 확인한다. 게시자는 업로드 기록에 남아 있으면 채운다.

**승인 인수 기준** (시험 클라이언트로 확인)
1. finalize한 버전은 승인 전까지 다른 사용자의 목록, 상세, 내용, 상태 조회 어느 경로로도 얻을 수 없다.
2. 기본 범위로 승인하면 다른 승인 사용자가 내용을 받는다.
3. 반려는 사유 없이 할 수 없고, 게시자는 사유를 확인한다.
4. 같은 요청을 두 관리자가 동시에 처리하면 한 명만 성공한다.
5. 새 버전이 대기 중이거나 반려되어도 기존 승인 버전은 계속 사용할 수 있다.
6. 관리자가 게시한 버전도 `PENDING`이며, 본인이 승인하면 게시자와 처리자가 모두 기록된다.
7. 상태 변경, 이력, 감사 로그 중 하나라도 저장하지 못하면 모두 반영하지 않는다.
8. 처리 이력은 역할에 허용된 대상만 반환하고, 감사자의 승인·반려 요청은 거부된다.
9. 대기 건수 조회는 관리자 세션의 유휴 만료를 연장하지 않는다.
10. 이관한 기존 스킬은 전과 같이 동작한다(공유 링크는 [ADR-0022](adr/0022-remove-skill-share-links.md)로 없앴다).

### 스킬 사용 권한

결정 배경은 [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md), 관리 API와 콘솔은 [user-approval.md](user-approval.md) 9장 "스킬 사용 권한"을 본다.

- 사용자마다 스킬 사용 권한이 있고 기본은 **허용**이다. 끄면 그 사용자의 `/v1/synapse-lab/skills*` 요청은 모두 `403 skill_access_denied`다(검색, 상세, 파일 열람, 내려받기, 게시, 정책 변경, 폐기 요청, 상태 조회, 요청 취소). 로그인, 세션 갱신, 아티팩트, 알림은 영향이 없다.
- 권한 검사는 인증 직후에 하므로 존재하지 않는 스킬을 요청해도 같은 `403`이다. 승인·차단 규칙은 그대로이며 권한은 그 위에 더해지는 검사다.
- 이미 PC에 내려받은 내용은 회수하지 못한다. 막는 것은 이후의 요청이다.
- 앱은 `GET /me`의 `skillAccess`와 스킬 API의 `403 skill_access_denied`로 현재 값을 안다. 로그인과 `session/status` 응답에는 이 값이 없다. 값이 `false`이거나 `403 skill_access_denied`를 받으면 연계 버전은 스킬 화면을 닫고 캐시한 스킬 내용을 지운다. 로그아웃하지 않는다([skill-registry-design.md](skill-registry-design.md) 10.4).
- 콘솔의 평문 열람·관리 API는 이 권한과 무관하다. 권한을 바꾸는 사람과 규칙은 [user-approval.md](user-approval.md) 9장을 따른다.

**권한 인수 기준** (시험 클라이언트로 확인)
1. 권한을 끈 사용자의 스킬 API 요청은 목록, 상세, 내려받기, 게시, 링크 모두 `403 skill_access_denied`이고, 켜면 곧바로 이전과 같이 동작한다.
2. 끄면 `GET /me`가 `skillAccess: false`를 돌려주고, 같은 사용자의 로그인·아티팩트·알림과 다른 사용자의 스킬 API는 영향이 없다.
3. 끄는 데는 사유가 필요하고, 변경과 감사 로그는 함께 저장된다.
4. 철회 후 재승인, 비밀번호 초기화를 거쳐도 꺼진 권한이 유지된다.

### 아티팩트

| 메서드 · 경로 | 기능 |
|---|---|
| GET `/artifacts?cursor=` | 목록 (`revision` 포함, 생성 시각 역순) |
| POST `/artifacts` (멱등키) | `{content, contentType, fileName, title?}` → `{id, revision, ...}` |
| PUT `/artifacts/{id}` | 수정(소유자 또는 관리자, `expectedRevision` 포함, 불일치 시 409). 새 `revision` 발급 및 새 콘텐츠 키 생성 |
| DELETE `/artifacts/{id}` | 삭제(소유자 또는 관리자). 암호문 파일도 함께 삭제 |
| GET `/artifacts/{id}/content?revision=` | 콘텐츠 **평문**(서버가 메모리에서 복호화, `Content-Type`은 `application/octet-stream`). `revision` 생략 시 최신이며 응답 헤더 `X-Artifact-Revision`, 원래 형식은 `X-Artifact-Content-Type`(`text/html` 또는 `text/markdown`)에 담긴다. 내려받을 때마다 감사 로그 `artifact.download` |

아티팩트 규칙:
- **최신 리비전만 보관한다.** 수정하면 이전 리비전의 암호문과 키는 삭제된다. 다른 `revision`을 지정한 `content` 요청은 `409 revision_mismatch`, 오래된 `expectedRevision`은 `409 revision_conflict`이며, 둘 다 `details.currentRevision`에 최신 값을 담는다.
- "관리자"는 `SYSTEM_ADMIN` 또는 `SKILL_ADMIN` 역할을 가진 사용자다. 소유자가 아니면 이 역할이 있을 때만 수정·삭제할 수 있고, 감사 로그에 `asAdmin`으로 남는다.
- 모든 승인된 사용자는 삭제·만료되지 않은 아티팩트를 목록으로 보고 열람할 수 있다(D18).
- PUT은 전체 교체다. `title`을 보내지 않으면 제목이 지워진다.
- 내용은 1바이트 이상 10 MiB 이하이고, `fileName`은 경로 구분자와 제어 문자가 없는 1~255자, `title`은 200자 이하다. 크기 초과는 `413 payload_too_large`다.
- 요청 본문 상한은 JSON 이스케이프를 고려해 내용 상한의 2배(+64 KiB)다. 이를 넘는 요청은 프레임워크의 기본 413 응답을 받는다.
- 같은 멱등키로 동시에 보낸 요청은 아티팩트를 하나만 만들고 같은 결과를 돌려준다.
- 생성·수정·삭제·내려받기는 감사 로그에 남기며 내용은 기록하지 않는다.

공통 규칙:
- ID는 서버가 발급하며 `^[A-Za-z0-9_-]{1,128}$` 형식이다. 이름 규칙, 크기 제한, 검증 항목은 [architecture.md](architecture.md) 4.5.
- 업로드 예약은 30분 뒤 만료되며 백그라운드 정리가 이름 예약과 임시 암호문 파일을 삭제한다.
- `PUT /skills/uploads/{id}/content`는 수신 크기 상한(40 MiB)을 초과하면 즉시 중단하고, 임시 콘텐츠 키로 암호화해 임시 저장한다. `finalize`에서 임시 파일을 메모리로 복호화해 재검증(동시 검증 수 제한 적용)하고, 매니페스트의 `packageId`, `versionId`, `bundleName` 일치와 `archiveSha256`·`compressedBytes`를 확인한 뒤 확정 버전용 콘텐츠 키로 암호화해 저장하고 임시 파일은 즉시 삭제한다.
- 기존 스킬에 버전을 추가할 때는 소유자를 확인한다.
- 같은 멱등키의 재시도는 같은 결과, 본문이 다르면 409.
- 아티팩트는 `text/html`, `text/markdown`만 허용한다. 클라이언트는 캐시한 내용의 `revision`이 응답 헤더 `X-Artifact-Revision`과 같을 때만 쓴다.
- 소유권은 로그인 계정으로 판단한다.

## 4. 암호화

### 방식

난독화는 되돌릴 수 있어 보호 수단이 아니므로 서버 디스크에는 **암호화**해 저장한다. 결정 배경은 [ADR-0004](adr/0004-envelope-encryption-and-hpke-delivery.md)(저장 암호화)와 [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md)(전달)이다.

| 키 | 용도 | 보관 |
|---|---|---|
| 콘텐츠 키 | 버전(아티팩트는 `revision`)마다 서버가 새로 생성(256-bit), AES-256-GCM | 서버 DB에 마스터 키로 감싸 저장(`kid` 포함) |
| 서버 마스터 키 | 콘텐츠 키 보호(KEK) | DB·파일 저장소와 분리, 백업도 분리 |

클라이언트는 이 키를 만들거나 받지 않는다. 기기 키 쌍과 HPKE는 쓰지 않는다.

**암호화 봉투 규격**
- **콘텐츠 암호화**: AES-256-GCM, 96-bit 랜덤 nonce, AAD에 `adehone:v1:skill:{skillId}:{versionId}` 또는 `adehone:v1:artifact:{artifactId}:{revision}`을 바인딩해 암호문 파일 치환 공격을 막는다.
- **서버 키 감싸기(`wrapped_key`)**: `{kid, nonce, ciphertext}` 구조로 AES-256-GCM 암호화(AAD에 대상 ID·버전 포함). `kid`로 마스터 키 교체를 지원한다.
- **메모리 소거**: 복호화·키 감싸기에 사용한 평문 키와 버퍼는 사용 직후 `zeroize`로 지운다.

### 흐름

```
게시   PC ──TLS──▶ 서버: 메모리에서 검증 → 콘텐츠 키로 암호화 → 암호문만 저장
승인   관리자 ───▶ 콘솔: 내용 확인 → 승인 또는 반려 (스킬)
받기   PC ◀──TLS── 서버: 사용자가 ACTIVE이고 스킬 사용 권한이 있으며 버전이 승인되고 차단되지 않았을 때
                         메모리에서 복호화한 평문
사용   연계 버전이 해시·매니페스트를 검증하고 사용
```

- 종단 간 암호화는 하지 않는다. 서버가 아카이브를 재검증하고 관리자가 스크립트를 검토해야 하기 때문이다.
- 평문이 네트워크를 지나므로 **TLS는 필수**다. 서버는 루프백에서 HTTP만 받으므로 앞단 프록시가 TLS를 종단해야 한다([architecture.md](architecture.md) 7장).
- 서버는 평문 임시 파일을 남기지 않는다. 내려받기와 관리자의 평문 열람은 감사 로그에 남긴다.
- 오프라인에서 이미 받은 내용을 쓸 수 있는 기간을 서버는 제한하지 않는다([user-approval.md](user-approval.md) 7장).

### PC에서의 사용

PC에 내려받은 내용의 보관은 연계 버전의 몫이며, 서버는 정하지 않는다. 아래는 연계 버전이 지킬 것으로 제안하는 내용이다.

**스킬**: Claude, Codex, Gemini 같은 에이전트는 파일시스템의 스킬 디렉터리를 읽으므로 사용 중에는 평문 파일이 필요하다.
- 에이전트 세션을 시작할 때 현재 사용자만 접근 가능한 세션 전용 디렉터리에 내려받은 내용을 풀어 두고, 종료할 때 삭제한다.
- 비정상 종료로 남은 평문은 다음 시작 때 삭제한다.
- 사용자 홈·프로젝트의 상시 스킬 디렉터리에는 평문을 설치하지 않는다.
- 오프라인 사용을 위해 캐시한다면 사용자별로 분리하고, 철회·권한 차단을 확인하면 삭제한다.
- 에이전트별로 세션 전용 디렉터리를 스킬로 인식시킬 수 있는지는 **[미검증]**이며, 안 되면 이 방식을 다시 정해야 한다.
- WSL·SSH·원격 런타임에서는 평문이 원격 호스트에 생긴다. 1차에서는 지원하지 않는다.

**아티팩트**: 내려받은 내용을 메모리에서 격리된 webview에 표시한다.
- Node 접근 없음, 앱 세션과 분리된 partition, 외부 네트워크 요청 차단, 저장·다운로드 메뉴 없음.
- 일반 브라우저 열람은 제공하지 않는다(D11).

### 보호 범위

| 막을 수 있는 것                          | 막을 수 없는 것                       |
| ---------------------------------- | ------------------------------- |
| 서버 디스크·파일 저장소·백업 유출(마스터 키가 분리된 경우) | 승인된 사용자가 받은 평문을 복사하거나 화면을 캡처 |
| 전송 중 도청(TLS를 종단한 경우)               | 에이전트가 읽은 내용을 다른 파일에 남김          |
| 미승인·철회 사용자의 새 접근                   | 에이전트가 스킬·아티팩트 내용을 LLM 제공사로 전송   |
| 차단된 버전의 다음 내려받기                    | 수정된 연계 버전 빌드의 평문 추출             |
| 스킬 사용 권한을 끈 사용자의 새 요청              | 이미 내려받은 평문의 회수                  |

게시자 PC에 있는 원본 파일과 PC에 내려받은 파일은 서버가 보호하지 못한다. 오프라인 PC에서는 차단·철회·권한 변경이 다음 접속 때까지 늦어질 수 있다. 승인된 사용자의 유출을 암호화로 막을 수 없으므로 승인, 철회, 권한 차단, 감사 로그로 관리한다.
