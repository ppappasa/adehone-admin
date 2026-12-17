-- Default privacy and usage terms (issue #104, ADR-0048).
--
-- Version `2026-12-17-v1` takes the place of the one-line terms the server started with, only
-- while those are still in force and untouched. Terms an administrator wrote are left alone, and
-- so is a database that already uses the name. Built-in terms that nobody agreed to are removed,
-- so a new installation starts with the default terms as `seq` 1; agreed ones are retired.

CREATE TEMP TABLE builtin_terms AS
SELECT t.id,
       EXISTS (SELECT 1 FROM user_consents c WHERE c.terms_version = t.version) AS agreed
FROM terms_versions t
WHERE t.published_at IS NOT NULL
  AND t.retired_at IS NULL
  AND t.created_by IS NULL
  AND t.version = '2026-12-v1'
  AND t.text = '사내 개발 도구 사용 및 보안 정책 준수에 동의합니다.'
  AND NOT EXISTS (
      SELECT 1 FROM terms_versions WHERE version = '2026-12-17-v1' COLLATE NOCASE
  );

DELETE FROM terms_versions WHERE id IN (SELECT id FROM builtin_terms WHERE agreed = 0);

UPDATE terms_versions
SET retired_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    revision = revision + 1
WHERE id IN (SELECT id FROM builtin_terms WHERE agreed = 1);

INSERT INTO terms_versions
    (id, version, text, seq, revision, created_by, created_at, updated_at, published_at, retired_at)
SELECT
    'terms_' || lower(hex(randomblob(16))),
    '2026-12-17-v1',
    'Synapse Lab 이용 안내 및 개인정보 수집·이용 동의

1. 이용 수칙
- 제공되는 스킬·아티팩트 등 콘텐츠는 업무 목적으로만 사용합니다.
- 승인 없이 콘텐츠를 복제, 재배포하거나 외부로 반출하지 않습니다.
- 계정은 본인만 사용하고 비밀번호를 공유하지 않습니다.
- 등록하는 콘텐츠에 비밀번호, 인증 키, 개인정보를 넣지 않습니다.
- 수칙을 지키지 않으면 이용이 제한될 수 있습니다.

2. 개인정보 수집·이용
- 필수: 아이디, 비밀번호, 이름, 사용 목적
- 선택: 부서, 이메일, 전화번호, 소속 그룹
- 이용 중 생성: 동의·승인 이력, 로그인 기록, 스킬 등록·내려받기 기록, 감사 로그
- 이용 목적: 가입 심사, 계정 관리, 접근 통제, 보안 감사, 이용 현황 집계, 연락. 이메일·전화번호는 환경이 지원하면 2단계 본인인증에 사용할 예정입니다.
- 보유 기간: 계정 삭제 시까지입니다. 삭제하면 아이디, 이름, 부서, 연락처, 사용 목적, 비밀번호 정보를 지우고, 보안 감사에 필요한 기록은 남깁니다. 반려되거나 처리되지 않은 신청은 정해진 기간(기본 90일)이 지나면 삭제합니다.
- 동의를 거부할 수 있으나, 필수 항목에 동의하지 않으면 가입할 수 없습니다. 선택 항목은 입력하지 않아도 가입할 수 있습니다.',
    (SELECT COALESCE(MAX(seq), 0) + 1 FROM terms_versions),
    1,
    NULL,
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
    NULL
FROM builtin_terms;

DROP TABLE builtin_terms;
