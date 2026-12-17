# Synapse Lab 스킬 등록·공유·설치 설계 (서버·콘솔·클라이언트)

> **상태: 초안** (2026-12-09, `develop` `fa853d2` 기준). `[제안]`은 승인 전까지 확정이 아니다. ADR 0017~0021에 기록된 결정은 `accepted`다. 승인하면 [content-sharing.md](content-sharing.md) 2·3장과 [user-approval.md](user-approval.md) 9장을 이 문서에 맞춰 고친다(13장).

대상은 **추후 개발할 Synapse Lab 서버 연계 버전**(이하 "클라이언트")과 이 저장소의 관리자 서버(이하 "서버")·콘솔이다. 이 문서는 **스킬 기능의 서버·콘솔·클라이언트 개발 범위를 정하는 기준 문서**다. 클라이언트는 이 문서와 `contract/openapi.json`만 보고 개발할 수 있어야 한다.

## 0. 문서의 위치와 표기

- 필드와 형식의 기준은 [`contract/openapi.json`](../contract/openapi.json)이다. 이 문서의 신규·변경 API는 **계약을 먼저 고친 뒤** 구현한다(`CLAUDE.md`의 계약 우선 절차).
- 가입·로그인·세션·`401`/`403` 처리는 [client-integration-auth.md](client-integration-auth.md)를 따른다. 이 문서는 스킬만 다룬다.
- 저장 암호화와 평문 전달은 [ADR-0011](adr/0011-plaintext-delivery-and-skill-access-permission.md), 승인 규칙은 [ADR-0007](adr/0007-skill-share-approval-and-scope.md), 번들 형식은 [architecture.md](architecture.md) 4.5를 따른다.
- `docs/skill-sharing-api.md`는 로컬 버전(Orca) 분석 자료이며 연동 대상이 아니다.

| 표기 | 뜻 |
|---|---|
| **[확정]** | 사용자(프로젝트 소유자)가 정한 것 |
| **[제안]** | 이 문서가 제안하는 것. 승인이 필요하다 |
| **[확인 필요]** | 정의가 비어 있어 답을 받아야 하는 것(14장) |
| 기존 / 변경 / 신규 / 폐기 예정 | 현재 서버(`fa853d2`)와 비교한 API·기능의 상태 |

## 1. 목표와 범위

### 1.1 기능 목록

| # | 기능 | 요약 | 서버 | 콘솔 | 클라이언트 |
|---|---|---|---|---|---|
| F1 | 스킬 등록 | 사용자가 로컬 스킬을 번들로 만들어 서버에 올리고, 설명(선택)을 쓴다. 관리자가 승인해야 공유된다 | 기존, 일부 변경 | 변경 | 신규 |
| F2 | 소유권과 수정 재등록 정책 | 최초 등록자가 소유자이며, 다른 사용자가 같은 스킬의 개선 버전을 올리는 것을 허용할지 정한다 | 신규 | 변경 | 신규 |
| F3 | 목록·상세 | 승인된 스킬을 검색하고 상세·파일을 본다. 다운로드 수와 순위를 함께 본다 | 변경, 신규 | 변경 | 신규 |
| F4 | 설치 | 선택한 버전을 내려받아 검증하고 설치한다. 설치 범위·위치는 클라이언트가 정한다 | 기존 | - | 신규 |
| F5 | 상태 동기화 | 설치한 스킬의 차단·삭제·새 버전을 확인하고 설치본에 반영한다 | 신규 | - | 신규 |
| F6 | 폐기 요청 | 소유자는 폐기를 요청만 하고, 관리자가 승인해 폐기한다 | 신규 | 변경 | 신규 |
| F7 | 알림 | 서버가 사용자별 알림을 쌓고 클라이언트가 폴링으로 가져간다. 관리자 지시 전달에도 쓴다 | 신규 | 후속 | 신규 |
| F8 | 통계 | 스킬별 다운로드 횟수와 순위를 집계해 목록에 준다 | 신규 | 변경 | 신규 |

### 1.2 이번 범위가 아닌 것

- 서버가 제공하는 **사용자용 웹 페이지**(목록·상세는 클라이언트 메뉴 안에 있다) **[확정]**
- 클라이언트 쪽 암호화, 워터마크, 유사도 대조, 서버 실행형(MCP) 스킬 **[확정]**
- 푸시·이메일 알림(7장은 폴링만 정한다. 전송 수단은 나중에 바꿀 수 있게 설계한다) **[확정]**
- 그룹 단위 공유 범위(D20), 아티팩트
- 서버가 설치 범위·위치를 알거나 관리하는 것

### 1.3 이미 확정된 결정

| # | 결정 | 출처 |
|---|---|---|
| D-1 | 서버는 암호문만 저장하고, 승인된 사용자에게 TLS로 평문을 준다 | ADR-0011 |
| D-2 | 승인되지 않은 버전은 다른 사용자에게 보이지 않고 내용도 전달하지 않는다 | `CLAUDE.md` |
| D-3 | 사용자별 스킬 사용 권한을 끄면 모든 스킬 API가 `403 skill_access_denied`다 | ADR-0011 |
| D-4 | **"재배포"는 다른 사용자가 스킬 A를 내려받아 개선한 뒤 같은 이름의 스킬(새 버전)로 서버에 등록하는 것**이다. 소유자가 등록할 때 허용 여부를 정한다 | 2026-12-09 |
| D-5 | 스킬 폐기는 소유자가 **요청**만 하고 관리자가 승인한다. 소유자가 관리자면 본인 요청을 승인할 수 있고, 대리 승인자는 폐기 요청을 처리하지 못한다 | 2026-12-09 |
| D-6 | 목록·상세·설치·등록은 Synapse Lab **설정 메뉴의 `Synapse Lab 스킬`(가제)** 한 곳에 둔다 | 2026-12-09 |
| D-7 | 설치 범위와 방식은 클라이언트가 정한다. 서버는 내려받기를 제공한다. 사용자가 만드는 공유 링크는 없앴고(ADR-0022), 설치 때 관리자 서버가 설치 링크를 전달하는 방식은 후속으로 설계한다(14장 Q19) | 2026-12-09, 2026-12-10 갱신 |
| D-8 | 스킬당 대기 버전은 1개, 정책을 허용에서 허용 안 함으로 바꿔도 대기 중인 타인 버전은 유지, 소유권은 기여로 바뀌지 않는다 | 2026-12-09 |
| D-9 | 설치 전 파일 열람 API와 설치한 스킬의 일괄 상태 조회 API를 추가한다 | 2026-12-09 |
| D-10 | 관리자의 지시를 전달하는 알림 기능을 도입한다. 처음에는 폴링이다 | 2026-12-09 |
| D-11 | 등록할 때 사용자가 설명을 쓸 수 있다(선택). 목록에서 다운로드 횟수와 순위를 함께 준다 | 2026-12-09 |
| D-12 | 외부 유출 대책은 실수 유출 차단, 이상 징후 알림, 차단 시 설치본 삭제, 약관을 기본으로 한다 | 2026-12-09 |
| D-13 | **설명**은 Orca의 "출시 노트 추가(선택사항)" 입력창과 같은 것이며 화면에서는 "설명"이라 부른다. 용도는 사용자가 스킬을 검색할 때 그 스킬을 더 자세히 이해하는 것이다 | 2026-12-09 |
| D-14 | 목록·상세에서 소유자의 아이디와 이름을 다른 사용자에게 보여 준다(부서는 제외) | 2026-12-09 |
| D-15 | 게시할 때 **비밀 정보 검사**를 한다. 번들에서 비밀 정보로 보이는 내용이 발견되면 **관리자 개입 없이 서버가 자동으로 반려**하고, 승인 대기열에는 오르지 않는다. 그 사실(시스템 자동 반려)은 처리 이력·감사 로그·알림에 남긴다 | 2026-12-09 |
| D-16 | 기여자의 승인 전 버전은 소유자에게도 보이지 않는다. 소유자에게는 승인된 뒤에 알린다. 예외는 대기 버전이 있다는 사실만 알리는 `409 skill_review_pending`이다 | 2026-12-09 |
| D-17 | 비밀 정보 검사의 초기 규칙은 형식이 분명한 키·토큰으로 한정하고 `password=` 대입문과 사내 주소·IP는 제외한다. **관리자가 탐지 규칙과 오탐 필터(허용 목록)를 직접 만들고, 기본 규칙도 켜기·끄기·동작·허용 목록을 설정할 수 있는 기능**을 후속으로 추가한다 | 2026-12-09 |

## 2. 용어

| 용어 | 뜻 |
|---|---|
| 소유자 | 스킬(`skillId`)의 현재 소유자. 최초 등록자이며 관리자가 바꿀 수 있다. 새 버전 등록(기본), 정책 변경, 폐기 요청을 한다 |
| 게시자 | 버전(`versionId`)을 올린 사용자(`published_by`). 처음 요청한 사용자로 고정된다 |
| 기여자 | 소유자가 아닌 게시자 |
| 설치자 | 버전을 내려받아 설치한 사용자 |
| **공유 범위** | **누가** 스킬을 쓸 수 있는가. 서버가 관리한다(`visibility`, 지금은 `org` 하나) |
| **설치 범위** | **PC의 어디에** 설치하는가(사용자 전체·프로젝트, 에이전트). 클라이언트만 안다 |
| 설명 | Orca의 "출시 노트 추가(선택사항)"와 같은 입력창에 쓰는 자유 글(선택). 서버는 버전마다 `releaseNotes`로 저장하고, 클라이언트는 직전 승인 버전의 설명을 기본값으로 채워 **스킬 소개글처럼** 유지한다(10.3) |
| 요약 | 번들 매니페스트의 `description`(작성자의 `SKILL.md` 요약). 목록에 쓴다 |
| 폐기 | 스킬 전체를 삭제하는 것. 버전 하나를 막는 **차단**과 다르다 |
| 설치 영수증 | 클라이언트가 설치할 때 저장하는 기록(10.5). 상태 조회와 수정본 등록의 기준이 된다 |

## 3. 상태 모델

**버전 상태** (기존. 확정 단계에 비밀 정보 검사와 자동 반려를 더한다)

```
확정(finalize) ─ 비밀 정보 검사 ─┬─ 통과 ─▶ PENDING ─┬─ 승인 ─▶ ACTIVE ◀─ 차단·해제 ─▶ BLOCKED
                                 │                    ├─ 반려(사유) ─▶ REJECTED
                                 │                    └─ 게시자 취소 ─▶ WITHDRAWN
                                 └─ 발견 ─▶ REJECTED (시스템 자동 반려, 승인 대기열에 오르지 않음. 5.12)
```

**스킬 상태** ([ADR-0047](adr/0047-active-inactive-discarded-states.md))

| 저장 값 | 콘솔 표시 | 뜻 |
|---|---|---|
| `ACTIVE` | 활성화 | 승인된 버전을 설치할 수 있다 |
| `DISABLED` | 비활성화 | 시스템·스킬 관리자가 사유와 함께 끄고 켠다(`POST /admin/api/skills/{id}/disable`·`/enable`). 카탈로그에서 감추고 새 설치·새 버전·승인을 막는다(`409 skill_disabled`). 소유자와 이미 내려받은 사용자는 계속 내려받아 쓴다. 처리 이력 `DISABLED`·`ENABLED`, 감사 `skill.disable`·`skill.enable`, 소유자 알림 |
| `DELETED` | 폐기 | 폐기 요청 승인 또는 관리자의 직접 폐기. 되돌릴 수 없다 |

**폐기 요청 상태** (신규)

```
PENDING ─┬─ 관리자 승인 ─▶ APPROVED (스킬 DELETED)
         ├─ 관리자 반려(사유) ─▶ REJECTED (스킬 유지)
         └─ 소유자 취소 ─▶ WITHDRAWN
```

**기여 정책** (신규, 스킬 속성 `contributionPolicy`)

| 값 | 뜻 | 기본 |
|---|---|---|
| `owner_only` | 소유자만 새 버전을 올린다(지금 동작) | 기본값 |
| `open` | 승인된 버전이 있는 스킬에 모든 승인 사용자가 같은 이름으로 새 버전을 올릴 수 있다 | |

- 어느 쪽이든 새 버전은 **관리자 승인**을 거친다. 소유자의 별도 승인은 없다(D-8, 14장 Q2).
- 정책은 같은 이름의 스킬에 올리는 경로만 통제한다. 다른 이름으로 복사본을 새 스킬로 올리는 것은 서버가 가려내지 못하며, 관리자 승인 검토와 약관으로 다룬다.

**기여 버전의 권한 규칙** [확정, 14장 Q13]

S1까지 서버는 승인 전 버전의 접근·취소·반려 사유 열람·`ACTIVE` 검사를 **스킬 소유자** 기준으로 판정했다. 기여 버전이 생기면 게시자와 소유자가 달라지므로 S2에서 모두 **게시자** 기준으로 바꿨다. 게시자 계정이 없으면(계정 삭제로 게시자 기록이 비면) 현재 소유자가 대신한다.

| 규칙 | 소유자가 올린 버전 | 기여 버전 |
|---|---|---|
| 승인 전 존재·내용을 보는 사람 | 게시자(올린 소유자) | **게시자(기여자)만.** 소유자도 승인 전에는 볼 수 없다(불변 규칙 유지) |
| 승인 전 내용 요청 | 게시자 `403 version_not_approved`, 그 밖 `404` | 게시자 `403 version_not_approved`, 그 밖(소유자 포함) `404` |
| 요청 취소, 반려 사유 열람 | 게시자. 그 뒤 소유자가 바뀌어도 새 소유자가 아니라 게시자다 | 게시자 |
| 승인할 때 `ACTIVE`여야 하는 계정(`409 owner_not_active`) | 게시자 | 게시자 |
| 소유자가 알 수 있는 시점 | - | **승인된 뒤**(`skill.contribution_approved`). 대기 중에는 알리지 않는다 |

- 소유자는 대기 중인 기여 건에 할 수 있는 일이 없다(승인은 관리자만, D-8). 그래서 대기 중 알림의 가치가 작고, 승인 전 버전은 다른 사용자에게 보이지 않는다는 불변 규칙을 바꾸지 않아도 된다.
- 처리 이력의 게시자는 처음 요청한 사용자로 고정된다(기존).
- 스킬당 대기 버전은 1개이므로 `409 skill_review_pending`은 승인 전 버전이 **있다는 사실**을 소유자와 기여자에게 알린다. 응답에는 게시자·설명·내용을 넣지 않는다. 이것이 대기 버전의 존재가 드러나는 유일한 경로다.

## 4. 흐름

### 4.1 전체

```
소유자·기여자              관리자 서버                           관리자(콘솔)
  │ 등록(예약→전송→확정) ──▶ PENDING ─────────────────────────────▶ 승인 대기
  │                           │            승인(+공유 범위) / 반려(사유 필수)
  │ ◀─ 알림(폴링) ────────────┤◀───────────────────────────────────┘
  │                        ACTIVE ──▶ 목록·상세·설치 (모든 승인 사용자)
  │                           │
  │ 폐기 요청 ─────────────▶ 폐기 요청 PENDING ───────────────────▶ 승인 / 반려
  │ ◀─ 알림(폴링) ────────────┘          승인: 스킬 DELETED → 설치자는 상태 조회로 확인
```

### 4.2 등록 (신규 스킬)

```
클라이언트                                              서버
 로컬 스킬 선택 → 번들 생성·자체 검증
 검토 화면: 파일·스크립트·실행 파일, 설명(선택), 기여 허용 여부
 POST /skills/uploads {name, contributionPolicy}   ─▶  skillId·versionId 발급, 이름 예약(30분)
 발급받은 ID로 번들 생성
 PUT  /skills/uploads/{id}/content                 ─▶  메모리에서 검증, 암호화해 임시 보관
 POST /skills/uploads/{id}/finalize
      {archiveSha256, compressedBytes, releaseNotes}─▶ 전체 재검증 → 비밀 정보 검사(5.12)
                                                          ├ 통과: 버전 확정 → PENDING
                                                          └ 발견: REJECTED (시스템 자동 반려)
 "승인 대기" 또는 "자동 반려(파일·줄·규칙)" 표시 → 내 스킬에서 상태·반려 사유 확인
```

### 4.3 기여 (타인 스킬의 새 버전)

```
설치 영수증에서 skillId·versionId를 알고 있다(= baseVersionId) → 로컬에서 수정
내 스킬이 아닌 스킬의 "새 버전으로 올리기"
POST /skills/uploads {name(같은 이름), skillId, baseVersionId}
   ├ 정책 owner_only, 소유자 아님         → 403 not_skill_owner
   ├ 대기 중인 버전이 있음                → 409 skill_review_pending
   ├ 폐기 요청이 대기 중                  → 409 skill_deletion_pending
   └ 통과 → 4.2의 전송·확정과 같다 → PENDING (게시자 = 기여자, 소유자 불변)
승인 화면: "소유자가 아닌 사용자의 버전" 표시, baseVersionId가 최신 ACTIVE와 다르면 경고
승인되면 소유자에게 알림(7장). 대기 중에는 소유자에게도 보이지 않는다(3장)
```

### 4.4 탐색과 설치

```
GET /skills?q=&sort=                          목록: 요약, 소유자, 버전, 통계, 순위
GET /skills/{id}                              상세: 버전, 설명, 정책, 게시자
GET /skills/{id}/versions/{v}/files           설치 전 파일 목록 (집계 제외, 감사 기록)
GET /skills/{id}/versions/{v}/files/content?path=   파일 하나의 평문
설치 선택 ─▶ GET /skills/{id}/versions/{v}/content ─▶ 평문 + X-Skill-Archive-Sha256
 클라이언트: 해시·매니페스트 검증 → 설치 범위·위치 결정 → 설치 → 설치 영수증 저장
 서버: 다운로드 집계와 감사 `skill.download`를 한 트랜잭션으로 기록
```

### 4.5 상태 동기화

```
(스킬 메뉴를 열 때, 로그인 직후, 약 10분마다)
POST /skills/status {items:[설치 영수증의 {skillId, versionId}]}
  ├ versionStatus BLOCKED 또는 skillState DELETED → 설치본을 사용 중지하고 안내 (10.6)
  ├ updateAvailable                                → "새 버전" 표시 (자동 설치 없음)
  └ 403 skill_access_denied                        → 스킬 메뉴를 닫고 캐시한 스킬 내용 삭제
```

### 4.6 폐기 요청

```
소유자: POST /skills/{id}/deletion-requests {reason}  → PENDING
        (대기 중에도 스킬은 계속 사용할 수 있고, 새 버전은 올릴 수 없다)
        취소: DELETE /skills/{id}/deletion-requests/{requestId}
관리자: 승인 ─▶ 스킬 DELETED (대기 버전 WITHDRAWN, 이력·감사를 한 트랜잭션으로) ─▶ 소유자 알림
        반려(사유 필수) ─▶ 스킬 유지 ─▶ 소유자 알림(사유)
설치자: 4.5의 상태 조회에서 DELETED를 확인한다
```

### 4.7 알림

```
서버의 상태 변경 ─(같은 트랜잭션)─▶ notifications 행 생성
session/status (약 60초마다) 응답의 unreadNotifications ≥ 1 ─▶ 배지 표시
알림 열기 ─▶ GET /notifications ─▶ 표시 ─▶ POST /notifications/read
```

## 5. 서버 API

모두 `/v1/synapse-lab` 아래이며 `Authorization: Bearer`가 필요하다. 오류는 `{code, message, details?}`이고, 계정이 `ACTIVE`가 아니거나 스킬 사용 권한이 꺼져 있으면 기존과 같이 거부한다(`403 skill_access_denied`는 아래 `/notifications`와 `session/status`에는 적용하지 않는다).

### 5.1 일람

| 메서드 · 경로 | 상태 | 요지 |
|---|---|---|
| GET `/skills` | 변경 | 필드 추가(소유자, 버전 번호, 정책, 통계, 순위), `sort` 추가 |
| GET `/skills/{id}` | 변경 | 설명, 게시자, 정책, 통계, 내 폐기 요청 추가 |
| POST `/skills/uploads` | 변경 | `contributionPolicy`, `baseVersionId` 추가. 정책이 `open`이면 기여자도 예약할 수 있다 |
| PUT `/skills/uploads/{id}/content` | 기존 | 변경 없음 |
| POST `/skills/uploads/{id}/finalize` | 변경 | `releaseNotes`(설명)를 최대 4,000자 일반 텍스트로 제한. **비밀 정보 검사(5.12)에서 발견되면 응답의 버전이 `REJECTED`다** |
| POST `/skills/{id}/versions/{versionId}/withdraw` | 기존 | 변경 없음 |
| GET `/skills/{id}/versions/{versionId}/content` | 변경 | 다운로드 집계 추가. 응답 형식은 같다 |
| GET `/skills/{id}/versions/{versionId}/files` | **신규** | 설치 전 파일 목록 |
| GET `/skills/{id}/versions/{versionId}/files/content?path=` | **신규** | 파일 하나의 평문 |
| PATCH `/skills/{id}/policy` | **신규** | 소유자가 기여 정책을 바꾼다 |
| POST `/skills/{id}/deletion-requests` | **신규** | 폐기 요청 |
| DELETE `/skills/{id}/deletion-requests/{requestId}` | **신규** | 폐기 요청 취소 |
| DELETE `/skills/{id}` | **제거** (ADR-0018) | 소유자 직접 삭제를 없앤다. 폐기는 요청으로만 한다 |
| POST `/skills/status` | **신규** | 설치한 스킬의 상태 일괄 조회 |
| GET `/notifications` | **신규** | 내 알림 목록 |
| POST `/notifications/read` | **신규** | 읽음 처리 |
| POST `/session/status` | 변경 | 응답에 `unreadNotifications` 추가 |
| POST `/skills/{id}/shares`, GET·DELETE `/skill-shares/{id}` | **제거** (ADR-0022) | 공유 링크를 없앴다(S6). 요청하면 `404`다 |

관리자용 `/admin/api/*` 변경은 9장에 둔다.

### 5.2 `GET /skills` (변경)

쿼리: `q`(이름 검색), `mine`, `cursor`, **`sort`** = `recent`(기본, 지금 동작) · `popular` · `name`. 한 페이지는 50건이며 `nextCursor`가 불투명 값인 것은 그대로다. `sort`를 바꾸면 이전 `cursor`는 쓸 수 없다(`422`).

```json
{
  "items": [{
    "id": "pkg_01",
    "name": "corp.guard",
    "description": "사내 코드 가드 규칙 모음",
    "owner": { "id": "usr_01", "loginId": "kim.dev", "name": "김개발" },
    "contributionPolicy": "open",
    "latestVersionId": "ver_03",
    "latestVersionNumber": 3,
    "updatedAt": "2026-12-09T01:02:03Z",
    "createdAt": "2026-11-20T00:00:00Z",
    "stats": { "downloadCount": 42, "installerCount": 17, "recentInstallerCount": 9, "popularityRank": 3 },
    "latestRequest": null
  }],
  "nextCursor": null
}
```

- 기존 필드(`id`, `name`, `description`, `latestVersionId`, `createdAt`, `latestRequest`, `visibility`)는 그대로다. `latestRequest`는 `mine=true`일 때만 채우며, 요청자가 **볼 수 있는 가장 최근 버전**(승인된 버전이거나 요청자가 게시한 버전)의 상태를 준다. 지금 서버는 게시자와 상관없이 가장 최근 버전을 주므로 기여 버전이 생기면 고쳐야 한다.
- `owner`는 소유자의 아이디와 이름이다(D-14). 부서는 주지 않는다.
- `latestVersionNumber`는 승인된 버전의 순번이다(8장). 승인 전 버전에는 번호가 없다.
- `stats`의 정의와 `popularityRank`는 6장이다. `sort=popular`는 `popularityRank` 순서다.
- 승인된 버전이 하나도 없는 스킬은 `mine=true`가 아니면 보이지 않는다(기존).

### 5.3 `GET /skills/{id}` (변경)

기존 필드(`id`, `name`, `ownerId`, `visibility`, `canManage`, `createdAt`, `versions`)에 다음을 더한다.

| 필드 | 설명 |
|---|---|
| `owner` | 5.2와 같다 |
| `contributionPolicy` | 현재 기여 정책 |
| `stats` | 5.2와 같다 |
| `versions[].versionNumber` | 승인된 버전의 순번 |
| `versions[].releaseNotes` | 설명(선택, 일반 텍스트). 승인된 버전과 내 버전만 준다. 상세 화면 위쪽의 설명은 **최신 `ACTIVE` 버전의 설명**이다 |
| `versions[].publisher` | `{id, loginId, name}`. 소유자와 다르면 기여 버전이다 |
| `versions[].baseVersionId` | 기준 버전(있을 때) |
| `deletionRequest` | 소유자에게만: `{id, status, reason, decisionReason?, requestedAt}`. 가장 최근 요청 |

- 버전 노출 규칙은 기존과 같고, 기준을 소유자에서 게시자로 바꾼다(3장). 반려 사유는 게시자에게만 보인다. 소유자에게도 기여자의 승인 전 버전은 보이지 않는다.
- 공유 링크 목록(`shares`)은 S6에서 응답에서 뺐다(ADR-0022).

### 5.4 `POST /skills/uploads` (변경)

```json
{ "name": "corp.guard", "skillId": "pkg_01", "baseVersionId": "ver_02", "contributionPolicy": "open" }
```

- `skillId` 없음(신규): 이름을 예약한다. `contributionPolicy`는 선택이며 기본 `owner_only`. 이름이 쓰이고 있으면 `409 skill_name_taken`.
- `skillId` 있음(새 버전): `name`은 그 스킬의 이름과 같아야 한다(다르면 `400 skill_name_mismatch`). 요청자가 소유자이면 통과한다. **소유자가 아니면 정책이 `open`일 때만** 통과하고, 아니면 `403 not_skill_owner`.
  - 소유자가 아닌 사용자가 승인된 적 없는 스킬에 요청하면 `404`(기존).
  - 대기 버전이 있으면 `409 skill_review_pending`, 폐기 요청이 대기 중이면 `409 skill_deletion_pending`.
- `baseVersionId`(선택): 이 수정본의 기준이 된 버전. 그 스킬의 버전이 아니면 `422 invalid_base_version`. 서버는 거부하지 않고 저장만 하며, 승인 화면이 최신 `ACTIVE`와 다르면 경고한다(14장 Q7).
- `contributionPolicy`는 `skillId`가 없을 때만 받는다. 새 버전 예약에 담으면 무시한다(바꾸려면 5.7).
- 응답과 멱등키(`Idempotency-Key`), 30분 유효 기간은 기존과 같다.

### 5.5 파일 열람 (신규)

설치 전에 `SKILL.md`와 스크립트를 읽기 위한 API다. 아카이브 전체를 내려받지 않는다.

`GET /skills/{id}/versions/{versionId}/files`

```json
{ "versionId": "ver_03", "skills": [{ "name": "guard", "files": [
  { "path": "skills/guard/SKILL.md", "size": 1820, "executable": false, "classification": "text" },
  { "path": "skills/guard/scripts/run.sh", "size": 410, "executable": true, "classification": "text" } ] }] }
```

`path`는 번들 안의 전체 경로(`skills/<스킬 이름>/<경로>`)이며 목록의 `path`를 그대로 쓴다. `GET .../files/content?path=skills/guard/SKILL.md` → 평문(`text/plain; charset=utf-8`, 텍스트만. 바이너리는 `415 binary_file`, 4 MiB 초과는 `413`).

- 대상 버전은 내려받기와 같은 규칙이다: `ACTIVE`는 모든 승인 사용자, `BLOCKED`는 `403 version_blocked`, 승인 전 버전은 **게시자**에게 `403 version_not_approved`이고 다른 사용자(기여 버전의 소유자 포함)에게는 `404`.
- **다운로드 집계에 넣지 않는다.** 감사 로그에는 `skill.file_view`로 남긴다(사용자, 스킬, 버전, 경로).
- 평문은 메모리에서만 복호화하며 임시 파일을 만들지 않는다.

### 5.6 `GET .../content` (변경)

응답은 그대로다(평문 아카이브, `X-Skill-Archive-Sha256`, `X-Skill-Version-Id`). 성공(`200`)할 때마다 감사 로그 `skill.download`와 **다운로드 집계(6장)를 같은 트랜잭션**에 기록한다.

### 5.7 `PATCH /skills/{id}/policy` (신규)

`{ "contributionPolicy": "open" | "owner_only" }`. 소유자만(`403 not_skill_owner`). 감사 `skill.policy_change`. 대기 중인 타인 버전은 그대로 둔다(D-8). 응답은 갱신된 스킬 상세다.

### 5.8 폐기 요청 (신규)

`POST /skills/{id}/deletion-requests`

```json
{ "reason": "더 이상 유지하지 않습니다" }
```

- 소유자(현재 소유자)만. 사유는 필수(1~500자). 승인된 버전이 있는 스킬만(없으면 `404`).
- 이미 대기 중이면 `409 deletion_request_pending`. 응답 `201`: `{request:{id, status:"PENDING", reason, requestedAt}}`.
- 소유자가 사용자 삭제(자산 이관) 등으로 바뀌면 요청은 유지하고 **현재 소유자** 기준으로 취소한다.

`DELETE /skills/{id}/deletion-requests/{requestId}`: 소유자가 `PENDING`인 요청을 취소(`204`). 이미 처리된 요청은 `409 deletion_request_closed`.

**관리자 API** (`SYSTEM_ADMIN`·`SKILL_ADMIN`만, 대리 승인자는 `403`)

| API | 설명 |
|---|---|
| `GET /admin/api/approvals/skill-deletions` | 대기 중인 폐기 요청. `q`, `from`, `to`, `cursor`. 항목: 요청 `id`·잠금값 `version`·스킬·현재 소유자·사유·통계·대기 버전 유무 |
| `POST /admin/api/skills/{id}/deletion-requests/{requestId}/approve` | 승인(`204`). 직접 폐기와 같이 **최근 재인증이 필요**하다(`403 reauth_required`). 사유는 선택 |
| `POST /admin/api/skills/{id}/deletion-requests/{requestId}/reject` | 반려(`204`). 사유 필수. 소유자 알림에 사유가 담긴다 |

- 폐기가 승인되면 스킬이 삭제되므로, **이미 승인된 요청을 다시 처리하면 `404`**다(`409 deletion_request_closed`는 스킬이 남아 있는 반려·취소 요청에 쓴다).
- 관리자가 폐기를 직접 하거나 계정 정리로 스킬이 삭제될 때 대기 중인 요청은 같은 트랜잭션에서 `APPROVED`로 닫는다. 폐기 요청이 대기 중인 스킬은 처리 이력을 수동으로 삭제할 수 없다(대기 버전과 같다).
- 반려·취소된 요청과 그 이력(`request_id`로 연결)은 반려된 버전과 같은 보존 기간으로 자동 삭제한다(8장).
- 폐기 요청은 버전이 아니므로 **승인 대기열과 별도 목록**으로 두고, 콘솔이 한 화면에서 `폐기` 구분으로 보여 준다(9.2). 버전 목록(`/approvals/skills`)의 `requestKind`는 바뀌지 않는다. 콘솔의 기본 구분 `전체`는 두 목록을 요청 시각 최신 순으로 합친 `GET /admin/api/approvals/skill-queue`(항목 `kind`가 `VERSION`·`DELETION`)를 쓴다. 대리 승인자에게는 공유 요청만 들어간다(이슈 #61). 폐기 요청도 비밀번호 재확인 한 번으로 일괄 승인할 수 있다(`POST /admin/api/skills/deletion-requests/bulk-approve`, [ADR-0028](adr/0028-bulk-approval-of-deletion-requests.md)).
- `GET /admin/api/approvals/summary`에 `pendingSkillDeletions`를 더한다. 대리 승인자에게는 이 필드가 없다. 승인 배지는 `pendingSkills + pendingSkillDeletions`다.
- 관리자 스킬 요약에 `pendingDeletionRequestId`를 더한다. 처리 이력의 처리 종류에 `DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED`, `DELETE_REQUEST_WITHDRAWN`을 더하고, 승인은 기존 `DELETED`로 남긴다.

### 5.9 `POST /skills/status` (신규)

설치한 스킬의 현재 상태를 한 번에 묻는다. 읽기 전용이며 관리자 세션의 유휴 만료에 영향이 없다.

```json
{ "items": [ { "skillId": "pkg_01", "versionId": "ver_02" } ] }
```

최대 200건(초과 시 `422`).

```json
{ "items": [ {
  "skillId": "pkg_01", "versionId": "ver_02",
  "skillState": "ACTIVE", "versionStatus": "ACTIVE",
  "latestVersionId": "ver_03", "latestVersionNumber": 3, "updateAvailable": true
} ] }
```

| 필드 | 값 |
|---|---|
| `skillState` | `ACTIVE` · `DISABLED`(비활성화. 설치본은 그대로 쓴다) · `DELETED` · `NOT_FOUND`(없거나 승인된 적이 없어 알 수 없음) |
| `versionStatus` | `ACTIVE` · `BLOCKED` · `NOT_FOUND` |
| `updateAvailable` | 더 새로운 `ACTIVE` 버전이 있으면 `true` |

- 요청자가 게시자인 승인 전 버전은 그 상태를 준다. 그 밖의 승인 전 버전은 `NOT_FOUND`다.
- 스킬 사용 권한이 꺼져 있으면 `403 skill_access_denied`.

### 5.10 알림 (신규)

`GET /notifications?unread=&cursor=` (한 페이지 50건, 최신 순)

```json
{ "items": [ {
  "id": "ntf_01", "kind": "skill.version_approved",
  "title": "스킬이 승인되었습니다", "body": "corp.guard v3이 공유되었습니다.",
  "ref": { "type": "skill", "skillId": "pkg_01", "versionId": "ver_03" },
  "createdAt": "2026-12-09T01:02:03Z", "readAt": null } ],
  "nextCursor": null }
```

`POST /notifications/read` → `{ "ids": ["ntf_01"] }` 또는 `{ "all": true }`, 응답 `204`. 남의 알림이나 없는 `id`는 무시한다. `ids`는 1~100개이며, 둘 다 없거나 둘 다 보내면 `400 validation_error`다.

`POST /session/status` 응답은 `{status, nextCheckSeconds, unreadNotifications}`가 된다. **필드 추가뿐**이므로 기존 클라이언트는 영향이 없다. 알림 API는 스킬 사용 권한과 무관하다(`403 skill_access_denied` 없음).

### 5.11 오류 코드

| 상태 · 코드 | 언제 |
|---|---|
| 403 `skill_access_denied` | 스킬 사용 권한이 꺼짐(기존) |
| 403 `not_skill_owner` | 소유자 전용 동작, 또는 정책이 `owner_only`인 스킬의 새 버전(기존 코드 재사용) |
| 403 `version_not_approved` · `version_blocked` | 기존 |
| 404 | 없음, 또는 다른 사용자에게 보이지 않는 스킬·버전 |
| 400 `skill_name_mismatch` | 새 버전을 예약할 때 이름이 기존 스킬과 다름(기존) |
| 409 `skill_name_taken` · `skill_review_pending` | 기존 |
| 409 `skill_deletion_pending` | 폐기 요청이 대기 중인 스킬에 새 버전을 예약 |
| 409 `deletion_request_pending` | 이미 대기 중인 폐기 요청이 있음 |
| 409 `skill_disabled` | 비활성화된 스킬에 새 버전을 예약·확정하거나 버전을 승인 |
| 409 `deletion_request_closed` | 이미 승인·반려·취소된 폐기 요청을 다시 처리함 |
| 413 | 파일이 4 MiB 초과(파일 열람) |
| 415 `binary_file` | 바이너리 파일 열람 |
| 422 `invalid_base_version` | `baseVersionId`가 그 스킬의 버전이 아님 |
| 422 | 잘못된 `sort`·`cursor` 조합, 상태 조회 200건 초과 등 |

### 5.12 비밀 정보 검사 (게시 확정 단계) [확정]

스킬에는 스크립트와 설정이 들어가고, 승인되면 모든 사용자에게 평문으로 배포된다. 작성자가 실수로 넣은 키·토큰이 퍼지지 않도록 **확정할 때 서버가 검사하고, 발견되면 자동으로 반려한다.**

| 항목 | 내용 |
|---|---|
| 시점 | `finalize`에서 번들 전체 재검증을 마친 직후, 버전을 `PENDING`으로 만들기 **전**. 평문은 메모리에서만 다룬다 |
| 대상 | 번들의 모든 텍스트 파일(`classification=text`: `SKILL.md`, 스크립트, 설정). 바이너리는 검사하지 않는다(한계) |
| 발견 없음 | 지금과 같이 `PENDING` |
| 발견 | 버전을 `REJECTED`로 확정한다(**시스템 자동 반려**). 관리자 승인 대기열과 대기 건수에 오르지 않는다 |

확정 응답(`200`)은 버전이 만들어졌으므로 `200`이다. 응답은 지금과 같이 **버전 객체 그대로**(`SkillVersionDto`)이고, 발견되면 `status`가 `REJECTED`가 되며 `autoRejection`이 더해진다(같은 필드가 게시자의 스킬 상세에도 나온다).

```json
{ "id": "ver_04", "status": "REJECTED",
  "rejectionReason": "비밀 정보로 보이는 내용이 발견되어 자동 반려되었습니다: AWS 액세스 키 ID (skills/guard/scripts/run.sh:12). 해당 내용을 지우고 새 버전으로 다시 올려 주세요.",
  "autoRejection": { "code": "secret_detected", "rulesVersion": 1, "totalFindings": 1, "findings": [
    { "path": "skills/guard/scripts/run.sh", "line": 12, "ruleId": "aws_access_key_id", "ruleName": "AWS 액세스 키 ID" } ] } }
```

- `findings`는 번들 순서로 **최대 50건**이고, 전체 건수는 `totalFindings`다. `path`는 번들 안의 전체 경로다.

- **발견된 값은 어디에도 저장·표시·기록하지 않는다.** 경로, 줄 번호, 규칙 ID만 남긴다(응답, 이력, 감사 로그, 알림, 서버 로그 모두).
- **기록(같은 트랜잭션):**
  - 처리 이력: 스킬 이력 `AUTO_REJECTED`. 콘솔에는 처리 종류 `자동 반려`, 처리자 `시스템`, 게시자(올린 사용자), 사유(규칙·파일·줄)로 보인다.
  - 감사 로그 `skill.version_auto_reject`(행위자 시스템, 대상 스킬·버전, 발견 건수와 규칙 ID).
  - 게시자에게 알림 `skill.version_rejected`(자동 반려 사유 포함).
- **내용은 바로 폐기한다**(ADR-0021): 자동 반려된 버전은 **암호문을 아예 저장하지 않는다**(임시 업로드 암호문도 지운다). 그래서 버전 행의 `blob_sha256`은 빈 문자열이고 내용 열람·백업·보존 삭제는 이를 건너뛴다. 아무도 볼 일이 없고 비밀이 서버에 오래 남지 않게 하기 위해서다. 이력 메타데이터는 반려와 같은 보존 기간(기본 90일)을 따른다.
- **대기 슬롯을 차지하지 않는다.** 자동 반려된 버전은 `PENDING`이 아니므로 `409 skill_review_pending`을 만들지 않는다. 비밀을 고친 새 버전을 바로 다시 올릴 수 있다. 스킬 이름 보유 규칙은 일반 반려와 같다.
- 소유자가 올린 버전과 기여 버전 모두 같은 검사를 받는다.
- **초기 규칙**(Q15, ADR-0021): 형식이 분명한 것만 검사하고, 발견되면 **자동 반려**한다.
  - 개인 키 블록(`-----BEGIN … PRIVATE KEY-----`)
  - AWS 액세스 키 ID(`AKIA`/`ASIA` + 16자)
  - GitHub 토큰(`ghp_`·`gho_`·`ghu_`·`ghs_`·`github_pat_`)
  - Slack 토큰(`xox[abprs]-`)
  - Google API 키(`AIza` + 35자)
  - 모델 API 키 형식(`sk-ant-`, `sk-`, 길이·문자 조건 포함)
  - 위 항목은 접두사와 길이가 정해져 있어 오탐이 거의 없다.
- **초기에는 검사하지 않는 것** [확정]: `password=…` 같은 대입문과 사내 주소·IP. 예제·설정 틀(`changeme`, `10.0.0.1`, `localhost`)과 구분하기 어려워 오탐이 많다. 그만큼 **놓칠 수 있다**는 한계가 있다. 관리자가 이런 규칙을 직접 추가하는 기능은 5.13에서 후속으로 한다.
- 규칙은 **규칙 테이블에서 읽는다**. 초기에는 내장 규칙만 시드하고, 관리자 기능(5.13)은 나중에 API와 화면만 더하면 되게 한다(ADR-0021). 규칙이 바뀔 때마다 `rulesVersion`이 올라가고 이력에 남는다.
- 오탐은 당분간 게시자가 내용을 바꿔 다시 올려서 푼다. 관리자가 허용 목록과 규칙을 조정하는 기능은 5.13이다(Q14).
- 클라이언트의 사전 검사는 이 문서의 범위가 아니다. 판정은 서버가 한다.

### 5.13 비밀 정보 검사 규칙 관리 (관리자, S7) [확정]

5.12가 쓰는 규칙 테이블을 관리자가 직접 관리한다. 콘솔에서는 설정 > `필터 규칙`이다(2026-12-10 사용자 결정).

**규칙**

| 항목 | 내용 |
|---|---|
| 규칙 종류 | **내장**(`BUILTIN`): 5.12의 알려진 형식(개인 키, AWS 키, GitHub 토큰 등). 서버가 시드한다. **사용자 정의**(`CUSTOM`): 관리자가 이름, 패턴, 설명으로 추가한다. `password=` 대입문, 사내 주소·IP 같은 것은 이 방식으로 넣는다 |
| 입력 방식(`matchType`) | **`TEXT`(글자 그대로, 사용자 정의의 기본값)**: 입력한 글자가 들어 있으면 맞는다. 특수 문자는 서버가 처리한다. **`REGEX`(정규식)**: 값 부분까지 정밀하게 잡을 때 쓴다. 내장 규칙은 모두 `REGEX`다. 둘 다 `caseInsensitive`(대소문자 무시, 사용자 정의의 기본값 켜짐)를 둔다(2026-12-10 사용자 결정) |
| 용도 안내 | `TEXT`는 그 자체로 나오면 안 되는 고유한 글자(사내 도메인, 내부 서버 이름)를 **차단**하거나, 흔한 키워드(`password=`)를 **경고**로 사람에게 보이는 데 맞는다. 흔한 키워드를 차단하면 설명서 예시까지 반려되고, 형식이 조금 다르면(`password: …`) 놓친다. 이런 경우의 `VALUE` 허용은 늘 같은 글자를 비교하므로 효과가 없고 `PATH` 허용만 쓸 수 있다. 실제 값이 있을 때만 잡으려면 정규식을 쓴다(화면의 예시 버튼) |
| 동작 | `REJECT`(차단: 자동 반려), `WARN`(경고: 요청은 승인 대기로 받고 관리자에게 규칙·파일·줄을 보여 주어 승인 여부를 고르게 함), `OFF`(해제: 검사하지 않음). 내장·사용자 정의 모두 바꿀 수 있다. **기본값은 내장 `REJECT`, 사용자 정의 `WARN`**이다. 사용자 정의는 시험으로 오탐이 적은 것을 확인한 뒤 차단으로 올린다 |
| 내장 규칙의 패턴 | 이름·패턴·설명은 수정·삭제할 수 없다(`422 builtin_rule_readonly`). 동작과 허용 목록만 바꾼다. 패턴을 바꾸고 싶으면 같은 형식의 사용자 정의 규칙을 새로 만든다(Q16, ADR-0021). 콘솔에 `복제` 버튼은 두지 않는다(2026-12-10 사용자 결정) |
| 허용 목록(오탐 필터) | 규칙마다 둔다. 항목은 둘 중 하나다. `VALUE`: 발견된 문자열과 **정확히** 같으면 무시한다(문서의 예제 키 등). `PATH`: 번들 안 경로가 패턴(`*`는 `/`를 넘지 않음, `**`는 넘음, `?`는 한 글자)과 맞으면 무시한다(테스트 폴더 등). 규칙당 50개, 항목당 500자. 화면에서는 `예외`라 부르고 두 종류의 뜻만 설명한다(실제 비밀을 넣지 말라는 별도 경고 문구는 2026-12-10 사용자 결정으로 두지 않는다) |
| 상한 | 규칙은 **내장을 포함해 100개**(`409 rule_limit_reached`), 패턴 500자, 이름 100자, 설명 500자 |
| 정규식 | 선형 시간 엔진(Rust `regex`)만 쓴다. look-around·역참조는 컴파일되지 않는다. 컴파일 크기 1 MiB 상한. 저장할 때 컴파일해 검증한다(`422 invalid_pattern`). `TEXT`는 서버가 글자를 이스케이프해 같은 엔진으로 검사한다 |
| 규칙 ID | 내장은 고정 ID(`aws_access_key_id` 등). 사용자 정의는 서버가 만든다(`custom_` + 무작위). 이름은 바꿀 수 있고, 이미 남은 발견 기록은 그 당시 이름을 그대로 보여 준다 |
| 동시 수정 | 규칙마다 `version`(낙관적 잠금, 어긋나면 `409 version_conflict`) |
| 적용 시점 | 저장한 뒤의 게시 확정부터 적용한다. **이미 올라간 버전은 다시 검사하지 않는다**(Q18, ADR-0021). 추가·수정·삭제마다 `rulesVersion`(`policies.secret_scan_rules.version`)이 1 오르고, 발견 기록에 그 값이 남는다 |

**검사 결과** (5.12를 확장한다)

- 한 줄에서 규칙이 맞으면, 맞은 문자열마다 그 규칙의 허용 목록을 확인한다. 허용된 것은 발견이 아니다. 같은 줄·같은 규칙은 한 건으로 센다(지금과 같다).
- `REJECT` 발견이 하나라도 있으면 5.12의 자동 반려다. 이때 `autoRejection`에는 `REJECT` 발견만 담고 `WARN` 발견은 버린다(버전이 반려되므로).
- `WARN` 발견만 있으면 버전은 `PENDING`이고 암호문을 정상 저장한다. 버전에 **`scanWarnings`** `{rulesVersion, totalFindings, findings[≤50]}`가 붙는다. 형식은 `autoRejection`과 같고 `code`가 없다.
  - **게시자**에게 보인다: 확정 응답, 게시자의 스킬 상세(2026-12-10 사용자 결정). 게시자는 승인 전에 확인하고, 필요하면 취소(`withdraw`) 후 고쳐 다시 올린다.
  - **관리자**에게 보인다: 승인 대기 항목(`scanWarningCount`)과 스킬 상세의 버전(`scanWarnings`). 승인 화면은 규칙·파일·줄을 경고로 보여 준다. 승인·반려는 지금과 같다.
  - 소유자(게시자가 아닐 때)와 다른 사용자에게는 보이지 않는다. 승인된 뒤에도 사용자 API에는 나오지 않는다(관리자 화면에는 기록으로 남는다).
  - `scan_findings_json`에 담는다. 반려 출처(`reject_source`)가 없으면 경고다.
- **발견된 값은 여전히 어디에도 남기지 않는다.** 허용 목록 비교는 메모리에서만 한다.
- **검사 시간 상한**: 번들 하나의 검사가 **5초**를 넘으면 확정을 거부한다(`503 secret_scan_timeout`, 2026-12-10 사용자 결정). 버전을 만들지 않고 업로드 예약은 그대로라 같은 요청으로 다시 확정할 수 있다. 감사 로그 `skill.secret_scan_timeout`(결과 `FAILURE`, 규칙 버전만)을 남긴다. 검사는 비동기 실행기를 막지 않도록 별도 스레드에서 한다.

**API** (`/admin/api/secret-scan/*`, 태그 `admin-secret-scan`)

| 메서드·경로 | 권한 | 내용 |
|---|---|---|
| GET `/rules` | `SYSTEM_ADMIN`, `SKILL_ADMIN` | 전체 규칙(내장 먼저, 그다음 만든 순서), `rulesVersion`, `maxRules`. 페이지 나눔 없음(최대 100개) |
| POST `/rules` | `SYSTEM_ADMIN` + 최근 재인증 | 사용자 정의 규칙 추가 `{name, pattern, matchType?, caseInsensitive?, description?, action?, allow[], reason}` → `201` 규칙. 생략하면 `TEXT`, 대소문자 무시, `WARN` |
| PATCH `/rules/{id}` | `SYSTEM_ADMIN` + 최근 재인증 | `{version, reason, name?, pattern?, matchType?, caseInsensitive?, description?, action?, allow?}`. 보낸 필드만 바꾼다. 내장 규칙은 `action`·`allow`만 받는다. 바뀐 것이 없으면 `400 validation_error` |
| DELETE `/rules/{id}` | `SYSTEM_ADMIN` + 최근 재인증 | 본문 `{version, reason}` → `204`. 사용자 정의만(내장은 `422 builtin_rule_readonly`) |
| POST `/test` | `SYSTEM_ADMIN`, `SKILL_ADMIN` | `{pattern, matchType?, caseInsensitive?, allow?, sample, path?}` → `{matches: [{line, start, end, allowed}], truncated}`. 생략하면 `REGEX`, 대소문자 구분. 샘플 64 KiB, 결과 200건. 저장하지 않은 패턴도 시험한다. **샘플은 메모리에서만 쓰고 저장·감사·로그하지 않는다.** 응답은 위치만 주고 맞은 문자열은 주지 않는다(화면이 샘플에서 표시한다) |

- 대리 승인자와 그 밖의 역할은 `403 forbidden`. 재인증이 없거나 오래되면 `403 reauth_required`. 사유는 1~500자.
- **감사**(같은 트랜잭션, 변경 전후 값): `scan_rule.create`, `scan_rule.update`(이름·패턴·설명), `scan_rule.action_change`(켜기·끄기 포함, 2026-12-10 사용자 결정으로 `scan_rule.enable`은 두지 않는다), `scan_rule.allowlist_change`, `scan_rule.delete`. 한 요청이 여러 종류를 바꾸면 종류마다 한 줄씩 남긴다. 규칙 내용은 비밀이 아니므로 그대로 남긴다. 사유와 `rulesVersion`을 함께 남긴다.
- 규칙 변경이 보안 수준을 낮출 수 있으므로(규칙 끄기, 허용 목록 추가) 모든 변경을 감사 로그에서 확인할 수 있어야 한다.

**화면** (설정 > `필터 규칙`, 9.2)

- `SYSTEM_ADMIN`은 편집, `SKILL_ADMIN`은 조회만 한다(토글·버튼이 비활성).
- 화면은 두 목록이다. 내장 규칙 목록의 제목은 `기본 규칙`, 사용자 정의 규칙 목록의 제목은 `사용자 규칙`이다(2026-12-10 사용자 결정). 내장 규칙마다 한 줄이다. 줄마다 이름, 그 아래 설명, 오른쪽에 **`차단`·`경고` 분할 버튼과 켜기·끄기 토글**을 둔다(2026-12-10 사용자 결정). 토글을 끄면 `해제`(`OFF`)이고 분할 버튼은 비활성이 되며, 켰을 때 쓸 동작(내장 `차단`, 사용자 정의 `경고`)을 흐리게 보여 준다. 토글을 켜면 그 동작으로 돌아간다. 세 동작의 뜻은 규칙마다 붙이지 않고, 내장 규칙 목록 위 오른쪽(버튼 열 위)에 하나 있는 `? 필터 동작` 버튼을 누르면 아래로 열리는 설명 카드(제목 `필터 동작`)로 보여 준다. 다시 누르거나 Esc, 바깥을 누르면 닫힌다. 콘솔의 다른 설명도 같은 방식(`InfoTip`)을 쓴다.
- 사용자 정의 규칙도 한 줄씩 아래에 둔다(같은 버튼과 토글). 제목 줄 오른쪽의 `추가` 버튼(화면 낭독기 이름 `규칙 추가`)으로 이름, 입력 방식(`글자 그대로` 기본·`정규식`), 대소문자 무시(기본 켜짐), 패턴, 설명, 동작(기본 `경고`)을 넣는다. 수정·삭제가 있다. 내장 규칙에는 `예외 편집`만 있다.
- 추가 창에 "흔한 단어(`password=` 등)는 `경고`를 권합니다. 차단하면 설명서 예시도 반려됩니다"를 안내한다. `정규식 예시` 버튼은 실제 값이 있을 때만 잡는 비밀번호 대입문 정규식을 채운다(`(?i)password\s*[:=]\s*["']?[^\s"'$<]{6,}`: 빈 값, `${…}`, `<…>`는 제외).
- `예외 편집`(스킬 관리자에게는 `예외 보기`)을 누르면 그 규칙의 예외 목록(허용 목록: `값`·`경로`)을 펼쳐 고친다. 시험(샘플 붙여 넣기 → 맞은 줄·위치 표시)은 규칙마다 두지 않고 `규칙 추가`·`수정` 창에만 둔다. 관리자가 패턴을 직접 쓸 때 실수를 잡는 용도다(2026-12-10 사용자 결정).
- 모든 변경은 사유와 비밀번호 재인증을 받는 확인 창을 거친다. 서버가 확인하기 전에는 완료 문구를 보이지 않는다.
- 보안을 낮추는 변경(차단→경고, 차단·경고→해제)일 때는 "그 종류의 내용이 배포될 수 있다"는 경고를 확인 창에 보여 준다.
- `경고`가 붙은 승인 요청은 대리 승인자도 같은 경고를 보고 결정할 수 있다(관리자 장기 부재 대비, ADR-0009).
- 규칙 목록 위에 따로 안내 글을 두지 않는다(2026-12-10 사용자 결정). 페이지 머리말의 메뉴 설명만 둔다. `rulesVersion`과 적용 시점(저장한 뒤의 확정부터, 이미 올라간 버전은 다시 검사하지 않음)은 화면에 표시하지 않고, 감사 로그와 발견 기록에 남는다.

## 6. 통계: 다운로드 수와 순위

**집계 대상:** `GET .../content`가 `200`으로 끝난 전달. 파일 열람과 관리자의 콘솔 평문 열람은 넣지 않는다.

| 값 | 정의 |
|---|---|
| `downloadCount` | 누적 전달 횟수(같은 사용자의 반복 포함) |
| `installerCount` | 누적 고유 사용자 수 |
| `recentInstallerCount` | 최근 30일(UTC 날짜 기준) 고유 사용자 수 |
| `popularityRank` | 승인된 버전이 있는 모든 스킬 중 순위. `recentInstallerCount` 내림차순 → `installerCount` 내림차순 → `createdAt` 오름차순 → `id` |

- **소유자 본인의 내려받기는 집계하지 않는다**(ADR-0020). 시험 설치로 수치가 부풀지 않게 한다. 기여자는 집계한다.
- 순위는 조회할 때 계산한다(카탈로그가 작다). 공동 순위는 두지 않는다.
- 사용자별 내역은 감사 로그(`skill.download`)에서만 본다. 다른 사용자에게는 합계만 보인다.
- 저장: 일 단위 합계 테이블(8장). 집계와 감사 로그는 같은 트랜잭션이다(`CLAUDE.md`의 원자적 감사).
- 스킬이 폐기되면 목록에서 사라지며 집계는 보존 규칙에 따라 정리한다.
- 14장 Q3: 순위 기준을 고유 사용자 수로 한 이유는 같은 사람의 반복 내려받기로 순위가 흔들리지 않게 하기 위해서다.

## 7. 알림

**원칙:** 알림은 서버가 상태 변경과 **같은 트랜잭션**으로 쌓는 사용자별 기록이다. 전달 수단(지금은 폴링, 나중에 푸시)은 기록과 분리한다. 푸시를 붙여도 클라이언트가 읽는 `/notifications`는 바뀌지 않는다.

| `kind` | 받는 사람 | 시점 | 사유 표시 |
|---|---|---|---|
| `skill.version_approved` | 게시자 | 버전 승인 | |
| `skill.version_rejected` | 게시자 | 버전 반려 | 반려 사유 |
| `skill.version_blocked` | 게시자, 소유자 | 버전 차단 | 차단 사유 |
| `skill.contribution_approved` | 소유자 | 기여 버전 승인(승인 전에는 알리지 않는다. 3장) | |
| `skill.deletion_approved` | 소유자 | 폐기 요청 승인 | |
| `skill.deletion_rejected` | 소유자 | 폐기 요청 반려 | 반려 사유 |
| `skill.deleted_by_admin` | 소유자 | 관리자가 직접 폐기 | 사유 |
| `skill.owner_changed` | 이전·새 소유자 | 관리자의 소유자 변경 | |
| `admin.message` | 대상 사용자 | 관리자가 보낸 지시 | 후속 기능(아래) |

- **설치한 사용자에게는 알림을 쌓지 않는다.** 차단, 폐기, 새 버전은 설치자 수만큼 알림이 생기게 되므로 4.5의 상태 조회로 알린다.
- 제목과 본문은 서버가 만들며 **일반 텍스트**다. 클라이언트는 마크업으로 해석하지 않는다(`script-src 'self'`와 같은 원칙).
- 보존(ADR-0019, ADR-0036): 읽은 알림은 읽은 때부터, 읽지 않은 알림은 만든 때부터 설정한 기간(기본 30일·90일, 1~365일)이 지나면 삭제한다. 관리자의 자동 삭제 스위치와 결재 기록 보존 기간과 무관하게 항상 실행한다(알림은 처리 이력이 아니다). 한 번 돌 때 지운 건수가 1건 이상이면 감사 로그 `notification.auto_delete`(건수 포함)를 1건 남긴다.
- 받는 사람 세부(S4 확정):
  - 관리자가 본인이 게시자·소유자인 버전·스킬을 처리해도 예외 없이 알림을 쌓는다.
  - `skill.version_blocked`는 게시자와 소유자가 같으면 한 번만 쌓는다. 차단 해제는 알리지 않는다.
  - `skill.owner_changed`는 관리자의 소유자 변경에서 이전·새 소유자에게, 계정 정리의 자산 이전에서는 새 소유자에게만 스킬마다 쌓는다. 계정 정리로 스킬을 폐기할 때는 소유자가 지워지므로 알림이 없다.
  - `skill.deleted_by_admin`은 관리자 직접 폐기에만 쓴다. 폐기 요청 승인은 `skill.deletion_approved`다.
- 폴링 주기는 `session/status`와 같다(`nextCheckSeconds`, 약 60초). 목록은 배지가 늘었을 때와 알림 화면을 열 때만 가져온다.

**관리자 지시 전달(`admin.message`)은 후속 작업이다.** 이 문서는 받는 쪽(`kind`, 목록, 읽음)과 `kind` 자리만 정한다. 콘솔의 작성 화면(대상: 전체 또는 선택 사용자, 읽음 확인 열람 여부, 감사 항목)은 별도 설계로 정한다(14장 Q10).

## 8. 데이터 모델과 감사

마이그레이션은 `0014`부터 순서대로 추가한다. SQLite의 `CHECK` 변경은 `0005`처럼 테이블을 다시 만든다.

| 대상 | 변경 |
|---|---|
| `skills` | `contribution_policy TEXT NOT NULL DEFAULT 'owner_only' CHECK (... IN ('owner_only','open'))` |
| `skill_versions` | `base_version_id TEXT REFERENCES skill_versions(id)`, `version_number INTEGER`(승인할 때 그 스킬의 승인 버전 최댓값 + 1을 채운다. 반려·보존 삭제로 번호가 바뀌지 않는다), `reject_source TEXT`(`admin`·`system`), `scan_findings_json TEXT`(자동 반려 또는 경고(5.13)의 경로·줄·규칙 ID·`rulesVersion`. 값은 넣지 않는다). `published_by`는 이미 있다 |
| `skill_deletion_requests` (신규) | `id, skill_id, requested_by, reason, status, decided_by, decision_reason, created_at, decided_at, closed_at, version`. 스킬당 `PENDING` 하나만 허용하는 부분 유니크 인덱스 |
| `skill_shares` | **삭제**(마이그레이션 `0019`, ADR-0022). 링크의 생성·폐기 기록은 `audit_logs`에 남는다 |
| `skill_downloads` (신규) | `skill_id, version_id, user_id, day, count`, 기본 키 `(skill_id, version_id, user_id, day)` |
| `notifications` (신규) | `id, user_id, kind, title, body, ref_json, created_at, read_at`, `(user_id, created_at)` 인덱스 |
| `secret_scan_rules` (신규) | `id, name, kind('builtin','custom'), pattern, match_type('text','regex', S7 `0020`), case_insensitive(S7 `0020`), description, action('reject','warn','off'), allow_json, created_by, updated_by, created_at, updated_at, version`. 초기에는 내장 규칙만 시드한다. `rulesVersion`은 규칙 변경마다 올리는 카운터(`policies`)에 둔다 |
| `skill_review_history` | `action`에 `DELETE_REQUESTED`, `DELETE_REQUEST_REJECTED`, `DELETE_REQUEST_WITHDRAWN`, `AUTO_REJECTED` 추가(기존 `DELETED`는 승인 시 그대로 쓴다). 자동 반려는 처리자가 없으므로 처리자 열이 비어도 되게 하고 콘솔에는 `시스템`으로 표시한다 |

**감사 로그 행위(추가):** `skill.secret_scan_timeout`, `scan_rule.*`(5.13), `skill.policy_change`, `skill.delete_request`, `skill.delete_approve`, `skill.delete_reject`, `skill.delete_withdraw`, `skill.file_view`, `skill.version_auto_reject`, `skill.version_bulk_approve`(ADR-0025), `skill.delete_bulk_approve`(ADR-0028), `notification.auto_delete`. 기존 `skill.download`는 집계와 같은 트랜잭션이 된다.

- **이행(backfill):** `0014`가 기존 데이터를 채운다. 마이그레이션마다 업그레이드 시험을 둔다.
  - `version_number`: 이미 승인된(`ACTIVE`·`BLOCKED`) 버전에 스킬별로 `created_at`, `id` 순서로 1부터 번호를 매긴다. 반려·대기·취소 버전은 `NULL`로 둔다.
  - `skill_downloads`: **0에서 시작한다.** 기존 `audit_logs`의 `skill.download`로 채우지 않는다(소유자 본인 제외 규칙, ADR-0020과 일관되게 하고 이행을 단순하게 하기 위해서다). 출시 직후 순위는 비어 있다.
- 처리 이력에는 폐기 요청의 요청자·처리자·사유를 남긴다. 반려·취소된 폐기 요청은 반려된 버전과 같은 자동 삭제 스위치와 스킬 결재 보존 기간(기본 90일)으로, 처리 시각(`closed_at`)부터 계산해 요청과 그 처리 이력(`request_id`)을 함께 자동 삭제하고 감사 로그 `approval_history.auto_delete`(범위 `skill_deletion_request`)를 남긴다([ADR-0008](adr/0008-retention-and-decision-history-deletion.md)). `audit_logs`는 지우지 않는다.
- 폐기 승인 시 저장 규칙은 관리자의 직접 폐기와 같다(대기 버전 `WITHDRAWN`, 스킬 이름 해제).

## 9. 서버·콘솔 개발 범위

### 9.1 서버

| 영역 | 할 일 |
|---|---|
| 계약 | 5장의 신규·변경 API를 `utoipa`로 먼저 정의하고 `contract/openapi.json`을 다시 만들어 diff를 검토한다. 콘솔 TypeScript 타입을 다시 만든다 |
| 목록·상세 | 소유자·버전 번호·정책·통계·순위·`sort`. 승인 때 `version_number` 부여 |
| 등록 | 5.4의 정책·기준 버전·기여자 예약. `releaseNotes` 길이 제한(14장 Q1) |
| 기여 버전 권한 | 승인 전 버전의 접근·취소·반려 사유 열람·`ACTIVE` 검사를 소유자 기준에서 게시자 기준으로 바꾼다(3장). `mine=true`의 `latestRequest`도 같다 |
| 비밀 정보 검사 | 5.12. `finalize`에서 규칙 검사, 자동 반려의 이력·감사·알림, 암호문 즉시 삭제, 값을 남기지 않는 시험 |
| 파일 열람 | 5.5. 평문은 메모리에서만 다루고 `skill.file_view`를 남긴다 |
| 다운로드 | 5.6의 집계와 감사를 한 트랜잭션으로 묶는다 |
| 폐기 요청 | 5.8, 관리자 승인·반려, 대리 승인자 거부, 본인 승인 허용, 대기 버전 정리, 이력·감사·알림 |
| 상태 조회 | 5.9 |
| 알림 | 5.10, 이벤트별 생성(7장), 보존 삭제 작업 |
| 직접 삭제 | 소유자의 `DELETE /skills/{id}`를 제거한다. 관리자 직접 폐기(`DELETE /admin/api/skills/{id}`)는 유지한다 |
| 보존 | 폐기 요청·알림을 `retention.rs`의 정리 대상에 추가 |

### 9.2 콘솔(관리자)

| 화면 | 변경 |
|---|---|
| 스킬 목록·요약(관리자) | `GET /admin/api/skills?managed=true`는 승인된 버전(`ACTIVE`·`BLOCKED`)이 한 번이라도 있던 스킬만 보여 준다(삭제된 스킬 포함). 승인 대기나 전부 반려된 스킬은 스킬 결재와 처리 이력에서 본다(ADR-0039). 요약 `total`도 같은 기준이고 `approved`는 `ACTIVE` 버전이 하나라도 있는 스킬 수다 |
| 스킬 결재 | 요청 구분에 `폐기`를 더한다(`신규`·`변경`·`폐기`. `변경`은 이미 승인된 적이 있는 스킬에 올린 새 버전이다). 기본값 `전체`에는 폐기 요청도 함께 나온다(이슈 #61). 새 버전은 게시자가 소유자와 다르면 "소유자가 아닌 사용자의 버전"을 표시하고, 기준 버전이 최신 `ACTIVE`와 다르면 경고한다. 설명(`releaseNotes`)을 보여 준다. 폐기 요청은 사유를 보여 주고 승인·반려(사유 필수)한다. 대기 건수에 폐기 요청을 포함한다 |
| 스킬 | 기여 정책, 통계(다운로드 수·순위), 버전별 게시자를 보여 준다 |
| 처리 이력 | 처리 종류에 폐기 요청·반려·취소와 `자동 반려`를 추가한다. 자동 반려는 처리자가 `시스템`이며 사유에 규칙·파일·줄을 보여 준다(값은 없다) |
| 스킬 결재 | 자동 반려된 건은 대기열에 없고 처리 이력에서 확인한다. 목록에 따로 안내 글을 두지 않는다(2026-12-10 사용자 결정) |
| 설정 > 대리 승인 | 화면에 따로 안내 글을 두지 않는다(2026-12-10 사용자 결정). 대리 승인자가 폐기 요청을 처리할 수 없다는 규칙은 서버가 지킨다(`403`) |
| 설정 > 필터 규칙 | S7. 규칙마다 `차단`·`경고`·`해제` 선택, 사용자 정의 규칙 추가·수정·삭제, 예외 편집, 추가·수정 창의 시험(5.13). `SKILL_ADMIN`은 조회만 |
| 스킬 결재 | `경고`(`WARN`) 발견이 있는 대기 건에 경고 표시, 상세에 규칙·파일·줄(5.13) |
| 공유 링크 | S6에서 메뉴와 스킬 상세의 링크 영역을 없앴다(ADR-0022). 지난 링크 기록은 감사 로그에서 본다 |
| 알림 보내기 | 후속(7장) |

- 화면 규칙은 [design-console.md](design-console.md)를 따른다(토큰만 사용, 평문 렌더링, 실패만 상단에 알림).

### 9.3 권한

| 동작 | 허용 |
|---|---|
| 폐기 요청 승인·반려 | `SYSTEM_ADMIN`, `SKILL_ADMIN`. **대리 승인자는 거부**한다. 소유자가 관리자이면 본인 요청을 승인할 수 있다 |
| 기여 버전 승인·반려 | 기존과 같다(관리자, 스킬 승인 대리자) |
| 버전 차단·해제 | 관리자만(기존). 소유자는 정책을 `owner_only`로 바꿔 이후 기여를 막는다 |
| 필터 규칙 조회·시험 | `SYSTEM_ADMIN`, `SKILL_ADMIN`(5.13). 대리 승인자는 거부 |
| 필터 규칙 추가·변경·삭제 | `SYSTEM_ADMIN`만, 사유와 최근 재인증(5.13) |
| `경고`가 붙은 버전의 승인·반려 | 일반 버전과 같다(관리자, 스킬 승인 대리자) |

## 10. 클라이언트 개발 범위

이 장이 클라이언트 개발의 기준이다. 서버가 하지 않는 일은 모두 여기에 있다.

### 10.1 메뉴와 화면

**설정 > `Synapse Lab 스킬`(가제)** 한 메뉴에 세 영역을 둔다.

| 영역 | 내용 |
|---|---|
| 탐색 | 검색, 정렬(`recent`·`popular`·`name`), 목록(요약, 소유자, 버전, 다운로드 수, 순위), 상세(설명, 버전, 게시자, 기여 정책), 파일 열람, 설치 |
| 내 스킬 | 등록(새 스킬·새 버전·수정본 올리기), 상태(`PENDING`·`REJECTED` 사유), 요청 취소, 기여 정책 변경, 폐기 요청과 상태 |
| 설치된 스킬 | 설치 영수증 목록, 차단·삭제·새 버전 표시 |

- **상세 화면 구성:** 위쪽에 요약(매니페스트의 `description`)과 설명(최신 `ACTIVE` 버전), 소유자, 기여 정책, 다운로드 수·순위를 보여 주고, 아래에 버전 목록(번호, 게시자, 버전별 설명), 파일 열람, 설치 버튼을 둔다.
- 알림은 메뉴 배지와 알림 목록으로 보여 준다(10.7).
- 사용자가 링크를 만드는 화면은 두지 않는다(D-7).
- Orca의 공유 진입점(설정 > Share Skills, 사이드바 Artifacts, App Rail, CLI `skills share` 등)은 **포함하지 않는다**([content-sharing.md](content-sharing.md) 2장).

### 10.2 로컬 스킬 탐색과 번들 만들기

- Orca의 로컬 스킬 탐색(에이전트별 스킬 폴더 스캔)과 번들 생성·검증 코드를 재사용한다(MIT 고지 유지). 형식은 [architecture.md](architecture.md) 4.5와 같다.
- 번들은 **서버가 발급한 `skillId`·`versionId`로** 만든다. 예약(`POST /skills/uploads`)이 먼저다.
- 제한: 압축·전개 각 40 MiB, 파일 합계 32 MiB, 파일 하나 4 MiB, 파일 512개, 경로 깊이 16. 올리기 전에 같은 검사를 한다.
- **검토 화면**(올리기 전): 포함 파일, 스크립트, 실행 파일을 보여 준다. 비밀 정보 검사는 서버가 확정할 때 한다(5.12). 클라이언트는 올리기 전에 "키·토큰이 들어 있으면 자동 반려된다"는 안내만 보여 준다.

### 10.3 등록과 기여

1. 새 스킬: 4.2의 순서. 설명(선택)과 기여 허용 여부를 이 화면에서 받는다(기본 허용 안 함). 설명 입력창은 Orca의 출시 노트 입력창과 같은 모양이며 이름만 "설명"이다(여러 줄, 최대 4,000자, 일반 텍스트).
2. 새 버전(내 스킬): `skillId`로 예약한다. **설명 입력창에 최신 `ACTIVE` 버전의 설명을 기본값으로 채워** 두고 사용자가 고치게 한다. 비워 두면 새 버전에는 설명이 없고, 상세 화면 위쪽의 설명도 비게 되기 때문이다.
3. 기여(타인 스킬의 수정본): **설치 영수증에서 `versionId`를 읽어 `baseVersionId`로 보낸다.** 이름은 원래 스킬과 같아야 한다.
   - 설치 영수증에 출처가 서버가 아니거나 영수증이 없으면 `baseVersionId`를 보내지 않는다.
   - 설명 기본값은 2번과 같이 최신 `ACTIVE` 버전의 설명이다.
4. **확정 응답의 버전이 `REJECTED`이고 `autoRejection`이 있으면** 등록되지 않았음을 알리고 파일·줄·규칙을 보여 준 뒤 수정해서 다시 올리게 한다(값은 서버도 모르므로 보여 줄 수 없다). 대기 상태로 표시하지 않는다.
5. 멱등키(`Idempotency-Key`)를 쓰고, 응답을 잃으면 같은 키로 다시 보낸다. 예약은 30분 안에 전송·확정을 끝낸다. 만료되면 처음부터 다시 한다.
6. 자동 반려되지 않았다면 `승인 대기`로 보여 준다. 취소는 `withdraw`다. 응답에 `scanWarnings`가 있으면(5.13) 승인 대기와 함께 "비밀 정보로 보일 수 있는 내용"의 파일·줄·규칙을 경고로 보여 주고, 고치려면 취소 후 다시 올릴 수 있다고 안내한다.

### 10.4 오류 처리

| 응답 | 화면 동작 |
|---|---|
| 401·403 `account_revoked` 등 | [client-integration-auth.md](client-integration-auth.md) 8장 |
| 403 `skill_access_denied` | 스킬 메뉴를 닫고 캐시한 스킬 내용을 지운다. 로그아웃하지 않는다 |
| 403 `not_skill_owner` | "소유자가 수정본 등록을 허용하지 않았습니다" |
| 403 `version_blocked`, `version_not_approved` | 해당 버전을 쓸 수 없다고 알리고 목록을 새로 고친다 |
| 404 | 목록을 새로 고친다(그 사이 폐기·비공개) |
| 409 `skill_name_taken` | 다른 이름을 입력하게 한다 |
| 409 `skill_review_pending` | "이미 승인 대기 중인 버전이 있습니다" |
| 409 `skill_deletion_pending` | "폐기 요청이 처리될 때까지 새 버전을 올릴 수 없습니다" |
| 409 `deletion_request_pending` | 이미 요청했음을 알린다 |
| 확정 응답 `REJECTED` + `autoRejection` | "비밀 정보로 보이는 내용이 있어 등록되지 않았습니다"와 파일·줄·규칙, 수정 후 다시 올리기 |
| 확정 응답 `PENDING` + `scanWarnings` | 승인 대기와 함께 경고(파일·줄·규칙), 취소 후 다시 올리기 안내 |
| 503 `secret_scan_timeout` | "검사가 시간 안에 끝나지 않았습니다. 잠시 뒤 다시 확정하세요"(같은 업로드로 다시 시도) |
| 413, 415 | 파일 열람 불가 안내 |
| 422 | 입력을 고치게 한다 |
| 5xx, 연결 실패 | 로그아웃하지 않는다. 재시도를 안내한다 |

- 화면 문구는 `code`로 정한다. `message`(영어)는 바뀔 수 있다.

### 10.5 설치

- `GET .../content`로 내려받아 **헤더 `X-Skill-Archive-Sha256`과 아카이브를 대조하고, 매니페스트의 파일별 해시와 `bundleDigest`를 검증**한 뒤에만 설치한다. 실패하면 파일을 남기지 않는다.
- 설치 범위(사용자·프로젝트, 에이전트)와 방식은 클라이언트가 정한다(D-7). Orca의 설치 코드를 재사용하되 "링크 조회"와 "다운로드 주소 요청" 단계는 지금은 `GET /skills/{id}`와 `GET .../content` 호출로 바꾼다(어댑터). 관리자 서버가 설치 링크를 전달하는 방식은 후속 설계다(14장 Q19).
- **설치 영수증**(사용자별 로컬 저장): `skillId`, `versionId`, `archiveSha256`, `versionNumber`, 설치 시각, 설치 대상(에이전트·범위·경로), 수정 여부 판단에 쓸 파일 해시. 서버에는 경로를 보내지 않는다.
- **안전한 위치**[제안]: 기본은 저장소 밖의 사용자 단위 스킬 폴더다. 프로젝트 범위를 고르면 평문이 저장소에 들어가므로 경고하고 `.gitignore`에 자동으로 추가한다(14장 Q6).
- 평문을 로그, 크래시 보고, 분석 정보에 넣지 않는다.

### 10.6 상태 동기화 (4.5)

- 스킬 메뉴를 열 때, 로그인 직후, 약 10분마다 `POST /skills/status`를 보낸다. 항목은 설치 영수증이며 200건씩 나눈다.
- `versionStatus=BLOCKED` 또는 `skillState=DELETED`: 설치본을 에이전트가 읽는 위치에서 **제거**하고 사용자에게 이유를 알린다. 사용자가 수정한 사본(영수증의 파일 해시와 다름)은 삭제하지 않고 **사용 중지**한 뒤 확인을 받는다[제안, 14장 Q8].
- `skillState=DISABLED`: 설치본은 **그대로 둔다**. "비활성화"를 표시하고 새 버전을 권하지 않는다.
- `updateAvailable=true`: "새 버전"을 표시한다. 자동 설치는 하지 않는다.
- 오프라인이면 조회를 건너뛰고, 연결되면 곧바로 한다. 서버는 오프라인 사용 기간을 제한하지 않는다.

### 10.7 알림

- `POST /session/status`의 `unreadNotifications`를 60초마다 받아 배지로 보여 준다.
- 배지가 늘었거나 알림 화면을 열면 `GET /notifications`를 가져오고, 보여 준 알림은 `POST /notifications/read`로 읽음 처리한다.
- 제목과 본문은 **일반 텍스트**로만 표시한다. `ref`로 해당 스킬 화면으로 이동할 수 있다.
- 알림은 스킬 사용 권한이 꺼져 있어도 받는다.

### 10.8 Orca 코드를 연계 버전으로 바꿀 때의 점검 항목

[skill-sharing-api.md](skill-sharing-api.md) 6장의 C1~C11 가운데 이 기능에 해당하는 것:

| # | 점검 |
|---|---|
| C1 | API 호스트를 설치 때 제공한 서버 origin 하나로 제한한다 |
| C2, C3, C4 | 링크·다운로드 호스트의 하드코딩을 없앤다. 링크와 내려받기는 설치 때 제공한 서버 origin 하나만 쓴다(설치 링크는 14장 Q19) |
| C5, C6 | 스킬 API 요청에 Bearer를 붙이고, 스킬 API의 `401`도 토큰 갱신 절차를 탄다 |
| C7, C8 | 서버 주소는 관리형 설정으로 받고, 세션을 서버 origin에 묶는다 |
| C9 | 사설 CA를 신뢰한다 |
| C10 | `orca://` 대신 `Synapse Lab://`를 쓴다 |
| C11 | "로그인 없이 누구나 설치", "Orca 계정" 문구를 없앤다 |

### 10.9 클라이언트가 하지 않는 것

- 암호화·복호화, 키 보관(서버가 TLS로 평문을 준다)
- 공유 링크 발급·조회·폐기(서버에서 없앴다, ADR-0022)
- 서버의 승인 상태를 추측해 동작하는 것(서버 응답만 믿는다)
- 설치 범위나 경로를 서버에 보내는 것

## 11. 개발 단계

서버는 클라이언트가 없어도 **계약 테스트와 시뮬레이터**로 검증한다(`CLAUDE.md`). 각 단계는 계약 → 서버 → 콘솔 → 테스트 순서다.

| 단계 | 내용 | 검증 |
|---|---|---|
| S0 | 알림 기반(`notifications` 테이블, 생성 함수, 목록·읽음, `session/status`의 `unreadNotifications`). 이벤트 연결은 각 단계가 한다 | 계약 테스트 |
| S1 | 목록·상세 메타데이터, 통계 수집·순위·`sort`, 파일 열람, 일괄 상태 조회, `version_number`·`skill_downloads` 이행(8장) | 계약 테스트, 업그레이드 시험 |
| S2 | 기여 정책, `baseVersionId`, 게시자 표시, 승인 화면 변경, 기여 승인 알림 연결 | 계약 테스트, 콘솔 테스트 |
| S2b | 비밀 정보 검사(5.12): `finalize` 검사, 자동 반려의 이력·감사·알림, 암호문 즉시 삭제, `secret_scan_rules` 시드. 첫 배포 전에 반드시 포함한다 | 계약 테스트, 값이 남지 않는 시험 |
| S3 | 폐기 요청(서버·콘솔), 소유자 직접 삭제 제거, 폐기 승인·반려 알림 연결 | 계약 테스트, 콘솔 테스트 |
| S4 | 알림 나머지: 남은 이벤트 연결(7장), 보존 삭제 작업 | 계약 테스트 |
| S5 | 시뮬레이터에 스킬 흐름 시나리오 추가(등록·승인·설치·상태·폐기·알림) | `tools/linked-client-sim` |
| S6 | 공유 링크 기능 제거: 앱·관리자 API, 상세 응답의 `shares`, 콘솔 메뉴, `skill_shares` 테이블(마이그레이션 `0019`) | 계약 테스트, 업그레이드 시험, 콘솔 테스트(ADR-0022) |
| S7 | 비밀 정보 검사 규칙 관리(관리자 화면·API, 경고 등급, 허용 목록, 검사 시간 상한, 입력 방식 `TEXT`·`REGEX`, 5.13). 마이그레이션 `0020`(`match_type`, `case_insensitive` 열 추가)과 업그레이드 시험 | 계약 테스트, 콘솔 테스트 |
| C1 | 기반: 서버 origin·인증 재사용, Orca 공유 진입점 제거, 설치 어댑터 | 클라이언트 인수 시험 |
| C2 | 탐색·상세·파일 열람·설치·설치 영수증 | 〃 |
| C3 | 등록·기여·내 스킬 | 〃 |
| C4 | 상태 동기화, 알림 | 〃 |
| C5 | 폐기 요청, 기여 정책 변경 UI | 〃 |

클라이언트 단계는 해당 서버 단계의 계약이 확정된 뒤에 시작한다. ADR 5건(`accepted`): [0017](adr/0017-contribution-policy-and-publisher-based-visibility.md) 기여 정책과 게시자 기준 가시성, [0018](adr/0018-skill-deletion-by-request-and-approval.md) 폐기 요청, [0019](adr/0019-notification-inbox-with-polling.md) 알림함과 폴링, [0020](adr/0020-download-statistics-by-unique-user.md) 통계 정의, [0021](adr/0021-secret-scan-and-automatic-rejection.md) 비밀 정보 검사와 자동 반려. 승인 이력은 각 ADR의 상태를 본다(14장 Q11).

## 12. 인수 시험

### 12.1 서버 (시험 클라이언트로 확인, `TEST-*`로 등록한다)

1. 정책이 `owner_only`인 스킬에 기여자가 예약하면 `403 not_skill_owner`, `open`이면 통과해 `PENDING`이 되고 게시자가 기여자로 기록된다. 소유자는 바뀌지 않는다.
2. 대기 중인 버전이 있으면 소유자와 기여자 모두 `409 skill_review_pending`이다.
3. 정책을 `open`에서 `owner_only`로 바꿔도 대기 중인 타인 버전은 남아 있고 승인할 수 있다.
4. 승인 화면용 응답에서 `baseVersionId`가 최신 `ACTIVE`와 다르면 알 수 있다.
5. 폐기 요청은 소유자만 만들 수 있고, 대기 중에도 스킬이 쓰이며 새 버전 예약은 `409 skill_deletion_pending`이다.
6. 폐기 승인은 `SYSTEM_ADMIN`·`SKILL_ADMIN`만 가능하고 대리 승인자는 거부된다. 소유자인 관리자는 본인 요청을 승인할 수 있다.
7. 폐기 승인·반려·취소의 상태, 이력, 감사 로그, 알림이 한 트랜잭션으로 저장되고 하나라도 실패하면 모두 반영되지 않는다.
8. 소유자의 `DELETE /skills/{id}`는 더 이상 스킬을 삭제하지 못한다.
9. 내려받기는 집계와 감사가 함께 기록되고, 소유자 본인의 내려받기와 파일 열람은 집계되지 않는다. 집계 합계가 감사 로그의 `skill.download` 수(소유자 제외)와 일치한다.
10. 같은 사용자가 반복해서 내려받으면 `downloadCount`만 늘고 `installerCount`는 그대로다. `sort=popular` 순서가 `popularityRank`와 같다.
11. 파일 열람은 승인된 버전만 되고(승인 전·차단 버전은 내려받기와 같은 거부), 바이너리와 4 MiB 초과는 거부되며 `skill.file_view`가 남는다.
12. 일괄 상태 조회는 `BLOCKED`·`DELETED`·새 버전을 알려 주고, 승인된 적 없는 타인의 스킬은 `NOT_FOUND`이며 200건을 넘으면 거부된다.
13. 알림은 7장의 이벤트마다 대상에게만 생기고, 읽음 처리는 본인 것만 바꾸며, `session/status`의 `unreadNotifications`와 일치한다. 스킬 사용 권한이 꺼져 있어도 알림은 받는다.
14. 기여자의 승인 전 버전은 소유자를 포함한 다른 사용자에게 목록, 상세, 내용, 상태 조회, 알림 어느 경로로도 드러나지 않고, 승인되면 소유자에게 `skill.contribution_approved`가 생긴다. 기여자는 자기 버전을 취소하고 반려 사유를 볼 수 있다.
15. 비밀 패턴이 들어 있는 번들은 확정할 때 `REJECTED`(자동 반려)가 되고 `PENDING`이 되지 않는다. 승인 대기열·대기 건수에 나타나지 않고, 대기 슬롯을 막지 않아 같은 스킬에 바로 다시 올릴 수 있다.
16. 자동 반려의 상태, 처리 이력(`시스템` 자동 반려), 감사 로그(`skill.version_auto_reject`), 알림이 한 트랜잭션으로 저장되고, 발견된 값은 응답·이력·감사 로그·알림·서버 로그 어디에도 남지 않는다. 자동 반려된 버전의 암호문은 삭제되어 있다.
17. 패턴이 없는 번들은 `PENDING`이 되고, 패턴이 바이너리 파일에만 있는 번들은 검사되지 않으며(알려진 한계), 소유자 버전과 기여 버전은 같은 검사를 받는다.
18. 승인되지 않은 버전은 어떤 새 API(목록, 상세, 파일 열람, 상태 조회, 통계)로도 다른 사용자에게 드러나지 않는다.
19. (S7) 사용자 정의 규칙을 추가하면 이후 확정부터 적용되고 이미 올라간 버전은 다시 검사되지 않으며 `rulesVersion`이 올라간다.
20. (S7) 규칙의 동작이 `REJECT`면 자동 반려, `WARN`이면 `PENDING`과 `scanWarnings`(게시자의 확정 응답·상세, 관리자 승인 화면), `OFF`면 무시이고, 허용 목록(`VALUE`·`PATH`)에 일치하는 발견은 무시된다. 경고는 소유자(게시자가 아닐 때)와 다른 사용자에게 보이지 않는다.
21. (S7) 잘못된 패턴은 `422 invalid_pattern`이고, 규칙 변경은 `SYSTEM_ADMIN`만 사유·재인증과 함께 할 수 있으며 변경 전후 값이 감사 로그에 남는다. 대리 승인자와 `SKILL_ADMIN`의 변경은 거부된다. 내장 규칙의 이름·패턴·설명 변경과 삭제는 `422 builtin_rule_readonly`, 101번째 규칙은 `409 rule_limit_reached`다. `TEXT` 규칙은 특수 문자를 글자 그대로 찾고(`a.b`는 `axb`와 맞지 않음), 대소문자 무시 설정을 따른다.
22. (S7) 규칙 시험의 샘플과 맞은 문자열은 응답·감사 로그·서버 로그 어디에도 남지 않고, 응답은 위치만 준다. 검사가 5초를 넘으면 확정은 `503 secret_scan_timeout`이고 버전이 만들어지지 않으며 같은 업로드로 다시 확정할 수 있다.

### 12.2 클라이언트

1. 미승인·철회 계정은 스킬 메뉴에서 아무것도 보거나 설치하지 못한다([client-integration-auth.md](client-integration-auth.md) 11장 포함).
2. 등록 중 응답을 잃고 같은 키로 다시 보내도 버전은 하나다. 예약이 만료되면 처음부터 다시 한다.
3. 설치는 해시·매니페스트 검증에 실패하면 파일을 남기지 않는다.
4. 차단·폐기된 스킬은 상태 조회 뒤 설치 위치에서 사라지고, 수정한 사본은 삭제하지 않고 사용 중지한다.
5. 스킬 사용 권한을 끄면 스킬 메뉴가 닫히고 캐시한 내용이 지워지며 로그아웃되지 않는다. 알림은 계속 받는다.
6. 프로젝트 범위로 설치하면 경고가 나오고 `.gitignore`에 추가된다.
7. 알림 배지가 60초 안팎에 나타나고, 읽음 처리 후 사라진다.
8. 평문, 토큰이 로그와 크래시 보고에 남지 않는다.
9. 자동 반려된 등록은 "승인 대기"가 아니라 반려로 표시되고 파일·줄·규칙을 보여 주며, 고쳐서 다시 올릴 수 있다.

### 12.3 시뮬레이터 시나리오 (S5)

연계 클라이언트가 아직 없으므로 `tools/linked-client-sim`이 10장의 클라이언트 동작을 **실제 HTTP로** 흉내 내어 12.1의 흐름을 확인한다. 서버 API는 바꾸지 않는다. 계약 시험(`tests/contract`)이 서버 규칙을 세밀하게 확인하고, 시나리오는 클라이언트가 실제로 겪는 순서(예약→전송→확정, 응답 유실, 폴링)를 확인한다.

| ID | 12.1 / 12.2 | 흐름 |
|---|---|---|
| R01 | 12.1-13·18 | 등록과 승인: 예약·전송·확정 → `PENDING`. 다른 사용자에게는 목록·상세에 없다(404). 승인 → 목록에 소유자·`latestVersionNumber`. 게시자에게 `skill.version_approved`, `session/status`의 `unreadNotifications`가 1 → 읽음 처리 뒤 0 |
| R02 | 12.2-2 | 확정 응답을 잃고 같은 `Idempotency-Key`로 다시 보내도 버전은 하나다 |
| R03 | 12.1-9·10·11 | 설치: 파일 목록·파일 열람 → 내려받기 → `X-Skill-Archive-Sha256`과 매니페스트의 `packageId`·`versionId` 검증 → 메모리의 설치 영수증. 반복 내려받기는 `downloadCount`만 늘고 `installerCount`는 그대로, 소유자 내려받기는 집계하지 않는다 |
| R04 | 12.1-1·2·4·14 | 기여: `owner_only`이면 `403 not_skill_owner`, `open`이면 `PENDING`. 대기 중에는 소유자에게 목록·상세·상태 조회·알림 어디에도 보이지 않고 소유자의 예약은 `409 skill_review_pending`. 승인 → 소유자에게 `skill.contribution_approved`, 기여자에게 `skill.version_approved` |
| R05 | 12.1-15·17, 12.2-9 | 자동 반려: 비밀 패턴이 든 번들은 확정 응답이 `REJECTED`+`autoRejection`(파일·줄·규칙, 값 없음), 승인 대기열에 없고 알림이 오며, 고친 번들을 바로 다시 올리면 `PENDING` |
| R06 | 12.1-12, 4.5 | 상태 동기화: 설치 영수증으로 `POST /skills/status` → 새 버전 승인 뒤 `updateAvailable`, 차단 뒤 `BLOCKED`(게시자·소유자 알림), 폐기 뒤 `DELETED` |
| R07 | 12.1-5·6·8 | 폐기 요청: 대기 중에도 내려받기는 되고 새 버전은 `409 skill_deletion_pending`. 반려 → 소유자 알림(사유) → 다시 요청 → 관리자 승인(재인증) → 소유자 알림, 설치자 상태 조회 `DELETED`. 소유자의 `DELETE /skills/{id}`는 `405` |
| R08 | 12.1-13, 12.2-5 | 스킬 사용 권한을 꺼도 알림 목록·읽음·`unreadNotifications`는 그대로 되고 스킬 API만 `403 skill_access_denied` |

- 설치는 **메모리에서만** 검증하고 파일을 쓰지 않는다. 설치 위치는 클라이언트 사항으로 아직 정하지 않았다(14장 Q6).
- 관리자 쪽 동작(승인·반려·차단·폐기 결정)은 시뮬레이터의 관리자 API 도구로 한다.
- 결과는 `TESTS.md`의 `TEST-SIM-007`로 등록한다.

## 13. 기존 문서·기능과 달라지는 점

| 대상 | 달라지는 점 | 처리 |
|---|---|---|
| [content-sharing.md](content-sharing.md) 2장 | 메뉴가 `Synapse Lab 스킬` 한 곳으로 정해졌다 | 2장을 10.1로 대체함(2026-12-10) |
| 〃 3장 스킬 API | 신규·변경·제거(5장). 공유 링크는 폐기 예정 | 3장의 표를 5.1에 맞춰 바꿈(2026-12-10). 링크 항목은 S6에서 지움 |
| 〃 3장 "스킬 사용 권한" | `session/status`로 `skillAccess`를 알 수 있다고 적혀 있으나 서버 계약에는 없다. `GET /me`의 `skillAccess`나 `403`으로 안다 | 문장을 고침(2026-12-10) |
| [user-approval.md](user-approval.md) 9장 | 폐기 요청, 요청 구분, 처리 이력 종류 추가 | 9장 갱신함(2026-12-10) |
| ADR-0007 | 소유자의 직접 삭제가 요청·승인이 되고, 새 버전을 소유자만 올리던 규칙이 정책에 따라 완화된다 | ADR-0017, 0018로 보완(상태에 표기함) |
| ADR-0008 | 자동 반려된 버전의 암호문은 보존 기간 전에 즉시 삭제한다. 폐기 요청은 같은 보존 규칙을 따른다 | ADR-0021로 예외 표기함 |
| ADR-0009 | 대리 승인자는 폐기 요청을 처리하지 못한다 | ADR-0018로 표기함 |
| ADR-0011 | 결정 4가 `skillAccess`를 로그인·`session/status`로 안다고 적었으나 계약상 `GET /me`에만 있다 | 문장을 정정함 |
| 소유자의 `DELETE /skills/{id}` | 제거 | 제거하고 계약 테스트를 고침(S3) |
| 공유 링크 API·콘솔 `공유 링크` 메뉴·`shares` 응답 | 새 기능에서 쓰지 않는다 | S6에서 제거하고 `skill_shares` 테이블도 지움(ADR-0022, 2026-12-10) |
| `CLAUDE.md` | 권위 문서 목록에 이 문서를 넣는다 | 추가함. 두 문서를 정리한 뒤 "설계 문서가 우선" 안내를 지움(2026-12-10) |

## 14. 열린 결정

| # | 질문 | 추천 | 상태 |
|---|---|---|---|
| Q1 | "설명(선택)"은 Orca의 릴리스 노트와 같은 것인가, 스킬 단위의 별도 소개글인가 | Orca의 출시 노트 입력창과 같은 필드다(D-13). 서버 저장은 버전 단위로 두고, 클라이언트가 직전 설명을 기본값으로 채워 소개글처럼 유지한다(10.3) | **확정** |
| Q2 | 타인의 버전에 소유자 승인이 필요한가 | 불필요. 소유자에게는 승인된 뒤에 알린다(`skill.contribution_approved`) | **확정**(ADR-0017) |
| Q3 | 순위 기준 | 최근 30일 고유 설치 사용자 수(6장) | **확정**(ADR-0020) |
| Q4 | 소유자의 아이디와 이름을 다른 사용자에게 보여 줘도 되는가 | 보여 준다. 부서는 제외(D-14) | **확정** |
| Q5 | **비밀 정보 검사**를 넣을 것인가 | 넣는다. 발견되면 관리자 개입 없이 자동으로 반려하고 처리 이력·감사 로그·알림에 남긴다(D-15, 5.12) | **확정** |
| Q6 | 평문 설치의 기본 위치 | 저장소 밖 사용자 단위 폴더. 프로젝트 범위는 경고와 `.gitignore` 자동 추가 | 제안 |
| Q7 | `baseVersionId` 기록 | 예약할 때 받아 저장하고 승인 화면에서 경고만 한다 | **확정**(ADR-0017) |
| Q8 | 차단·폐기된 스킬을 사용자가 수정했다면 | 수정본은 삭제하지 않고 사용 중지하고 확인을 받는다 | 제안 |
| Q9 | 공유 링크 기능 제거 시점 | S6에서 완전히 제거한다. `skill_shares` 테이블은 마이그레이션으로 지우고, 링크 기록은 감사 로그로 확인한다 | **확정**(ADR-0022) |
| Q10 | 관리자 지시 전달의 대상(전체·선택), 읽음 확인 열람 범위 | 후속 설계 | 후속 |
| Q11 | ADR 작성 | 5건(기여 정책, 폐기 요청, 알림 폴링, 통계 정의, 비밀 정보 검사)을 작성하고 `accepted`로 승인했다 | **확정** |
| Q12 | 소유자 본인의 내려받기를 통계에서 제외하는가 | 제외한다 | **확정**(ADR-0020) |
| Q13 | 기여자의 승인 전 버전을 소유자가 볼 수 있는가 | 볼 수 없다. 소유자에게는 승인된 뒤에 알린다. 예외는 대기 버전이 있다는 사실만 알리는 `409 skill_review_pending` 하나다(D-16, 3장) | **확정** |
| Q14 | 비밀 정보 검사의 오탐을 어떻게 구제하는가 | 당분간은 게시자가 내용을 바꿔 다시 올린다. 관리자가 허용 목록·규칙을 조정하는 기능을 후속으로 한다(5.13, D-17) | **확정** |
| Q15 | 초기 규칙 세트 | 5.12의 목록(형식이 분명한 키·토큰·개인 키)만 자동 반려 대상으로 하고 `password=` 대입문과 사내 주소·IP는 제외한다(D-17) | **확정** |
| Q16 | 내장 규칙의 패턴을 관리자가 수정할 수 있는가 | 수정하지 않는다. 켜기·끄기, 동작, 허용 목록만 바꾸고 패턴을 바꾸려면 사용자 정의 규칙을 새로 만든다(콘솔의 `복제` 버튼은 2026-12-10에 뺐다) | **확정**(ADR-0021) |
| Q17 | 규칙을 바꿀 수 있는 사람과 조건 | `SYSTEM_ADMIN`만, 사유와 최근 재인증 필요. `SKILL_ADMIN`은 조회만 | **확정**(ADR-0021) |
| Q18 | 규칙을 바꾸면 이미 올라간 버전을 다시 검사하는가 | 하지 않는다. 이후 게시 확정부터 적용한다 | **확정**(ADR-0021) |
| Q19 | 설치 링크 | Synapse Lab에서 고른 스킬을 설치할 때 관리자 서버가 설치 링크를 전달해 설치한다(2026-12-10 사용자 결정). 사용자가 만드는 공유 링크(ADR-0022로 제거)와는 별개이며, 발급 주체·수명·감사·승인 규칙은 후속 설계에서 정한다 | 방향 확정, 세부 후속 |

## 15. 참고

- [content-sharing.md](content-sharing.md): 기존 스킬 API와 암호화, 승인 규칙
- [user-approval.md](user-approval.md): 사용자 승인, 관리 기능, 대리 승인(9장)
- [client-integration-auth.md](client-integration-auth.md): 가입·로그인·세션
- [architecture.md](architecture.md) 4.5: Orca 번들 형식
- [skill-sharing-api.md](skill-sharing-api.md): 로컬 버전 분석(연동 대상 아님)
- ADR: [0007](adr/0007-skill-share-approval-and-scope.md), [0008](adr/0008-retention-and-decision-history-deletion.md), [0009](adr/0009-deputy-approvers.md), [0011](adr/0011-plaintext-delivery-and-skill-access-permission.md), 새 결정 [0017](adr/0017-contribution-policy-and-publisher-based-visibility.md)~[0021](adr/0021-secret-scan-and-automatic-rejection.md)
