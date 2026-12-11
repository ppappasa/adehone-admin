import { test } from "node:test";
import assert from "node:assert/strict";
import zlib from "node:zlib";
import { DummySeeder, MENUS, DUMMY_PASSWORD, DUMMY_PREFIX } from "../src/dummy.mjs";
import { buildBundle } from "../src/bundle.mjs";
import { containsLoginId, PASSWORD_POLICY } from "../public/password.mjs";

const noFetch = () => { throw new Error("생성 단계에서 서버를 부르면 안 됨"); };

test("메뉴는 콘솔 메뉴 네 개와 스킬 승인 화면용 세 개, 사용자 결재 화면용 한 개이고, 사용자 메뉴의 생성은 서버에 아무것도 보내지 않는다", async () => {
  assert.deepEqual(MENUS.map((m) => m.label), ["사용자 승인", "스킬 승인", "사용자", "스킬", "기여 버전", "자동 반려", "폐기 요청", "계정 폐기 신청"]);
  const seeder = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: { request: noFetch, act: noFetch } });
  const signup = await seeder.generate("signup");
  assert.ok(signup.draft.loginId.startsWith(DUMMY_PREFIX));
  assert.ok(signup.draft.rejectReason, "사용자 승인은 반려 사유도 미리 만든다");
  assert.deepEqual(signup.preview.map((r) => r.label), ["아이디", "비밀번호", "이름", "부서", "이메일", "전화번호", "사용 목적", "반려 사유"]);
  // 연락처는 필수이고 서버 규칙(ADR-0026)을 지키는 값이다.
  assert.equal(signup.draft.email, `${signup.draft.loginId}@example.com`);
  assert.match(signup.draft.phone, /^010-\d{4}-\d{4}$/);
  const user = await seeder.generate("user");
  assert.equal(user.draft.rejectReason, undefined);
});

test("앞선 데이터가 필요한 메뉴는 설명에 먼저 만들 메뉴를 적는다", () => {
  const needs = { "skill-request": ["사용자"], skill: ["사용자"], contribution: ["사용자", "스킬"], "auto-reject": ["사용자"], "deletion-request": ["스킬"], "user-deletion": ["사용자"] };
  for (const m of MENUS) {
    for (const menu of needs[m.id] ?? []) assert.match(m.description, new RegExp(`먼저 .*'${menu}'`), `${m.label}: '${menu}'를 먼저 만들라는 안내가 없음`);
    if (!needs[m.id]) assert.doesNotMatch(m.description, /먼저/, `${m.label}: 필요 없는 선행 안내`);
  }
  assert.match(MENUS.find((m) => m.id === "contribution").description, /2명 이상/);
});

test("승인된 더미 사용자나 스킬이 없으면 스킬·기여·자동 반려·폐기 요청 생성을 거절한다", async () => {
  const empty = { request: async () => ({ status: 200, json: { items: [] } }) };
  const seeder = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: empty });
  await assert.rejects(seeder.generate("skill-request"), /'사용자' 메뉴/);
  await assert.rejects(seeder.generate("skill"), /'사용자' 메뉴/);
  await assert.rejects(seeder.generate("contribution"), /'스킬' 메뉴/);
  await assert.rejects(seeder.generate("auto-reject"), /'사용자' 메뉴/);
  await assert.rejects(seeder.generate("deletion-request"), /'스킬' 메뉴/);
});

const OWNER = { id: "usr_1", loginId: `${DUMMY_PREFIX}owner`, skillAccess: true, locked: false };
const OTHER = { id: "usr_2", loginId: `${DUMMY_PREFIX}other`, skillAccess: true, locked: false };
const SKILL = {
  id: "pkg_1", name: `${DUMMY_PREFIX}code-review-ab12`, ownerId: "usr_1", ownerLoginId: OWNER.loginId,
  approvedVersionCount: 1, blockedVersionCount: 0, pendingVersionCount: 0, pendingDeletionRequestId: null, contributionPolicy: "owner_only",
};
function fakeAdmin({ users, skills, detail = { versions: [{ id: "ver_1", status: "ACTIVE", versionNumber: 1 }] } }) {
  return {
    request: async (_m, path) => ({
      status: 200,
      json: path.startsWith("/users") ? { items: users } : path.startsWith("/skills?") ? { items: skills } : detail,
    }),
  };
}

test("기여 버전은 소유자가 아닌 더미 사용자를 기여자로, 최신 승인 버전을 기준으로 고른다", async () => {
  const lonely = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER], skills: [SKILL] }) });
  await assert.rejects(lonely.generate("contribution"), /소유자가 아닌/);
  const busy = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER, OTHER], skills: [{ ...SKILL, pendingVersionCount: 1 }] }) });
  await assert.rejects(busy.generate("contribution"), /기여할 수 있는/);
  const g = await new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER, OTHER], skills: [SKILL] }) }).generate("contribution");
  assert.equal(g.draft.owner, OTHER.loginId, "기여자는 올리는 사람");
  assert.equal(g.draft.skillOwner, OWNER.loginId);
  assert.equal(g.draft.bundleName, SKILL.name, "이름은 원래 스킬과 같다");
  assert.equal(g.draft.baseVersionId, "ver_1");
  assert.ok(g.preview.some((r) => r.label === "소유자" && r.value.includes("기여 허용으로 바꿈")));
});

test("자동 반려 더미는 서버 내장 규칙에 걸리는 가짜 토큰을 스크립트 2번째 줄에 넣는다", async () => {
  const g = await new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER], skills: [] }) }).generate("auto-reject");
  const line = g.draft.script.split("\n")[1];
  // 0017_secret_scan.sql의 slack_token, github_token 규칙과 같은 형식
  assert.match(line, /xox[baprs]-[0-9A-Za-z-]{10,}|\bgh[pous]_[A-Za-z0-9]{36,}/);
  assert.ok(g.preview.some((r) => r.label === "들어 있는 가짜 비밀"));
});

test("폐기 요청은 이미 폐기 요청이 대기 중인 스킬을 고르지 않는다", async () => {
  const pending = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER], skills: [{ ...SKILL, pendingDeletionRequestId: "sdr_1" }] }) });
  await assert.rejects(pending.generate("deletion-request"), /폐기를 요청할 수 있는/);
  const g = await new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: fakeAdmin({ users: [OWNER], skills: [SKILL] }) }).generate("deletion-request");
  assert.equal(g.draft.owner, OWNER.loginId);
  assert.ok(g.draft.reason);
});

test("스킬 생성은 승인된 더미 사용자를 소유자로 고르고 보낼 파일 내용을 미리 보여 준다", async () => {
  const owners = { items: [{ id: "usr_1", loginId: `${DUMMY_PREFIX}abcde`, skillAccess: true, locked: false }] };
  const admin = { request: async (_m, path) => ({ status: 200, json: path.startsWith("/users") ? owners : { items: [] } }) };
  const g = await new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: admin }).generate("skill");
  assert.equal(g.draft.owner, `${DUMMY_PREFIX}abcde`);
  assert.match(g.draft.skillMd, new RegExp(`name: ${g.draft.skillName}`));
  assert.ok(g.preview.some((r) => r.label === "SKILL.md" && r.value === g.draft.skillMd));
});

test("더미 사용자 비밀번호는 서버 규칙을 지킨다", () => {
  assert.ok(DUMMY_PASSWORD.length >= PASSWORD_POLICY.minLength && DUMMY_PASSWORD.length <= PASSWORD_POLICY.maxLength);
  assert.ok(!containsLoginId(DUMMY_PASSWORD, `${DUMMY_PREFIX}abcde`));
});

test("번들은 예약한 값과 정해진 순서의 항목을 담는다", () => {
  const archive = buildBundle({
    skillId: "pkg_1", versionId: "ver_1", bundleName: "dummy.code-review-ab12", description: "코드 리뷰",
    skills: [{ id: "sk_a", name: "code-review", description: "코드 리뷰", files: [
      { path: "scripts/run.sh", data: "#!/bin/sh\n", executable: true },
      { path: "SKILL.md", data: "---\nname: code-review\ndescription: 코드 리뷰\n---\n" },
    ] }],
  });
  const tar = zlib.gunzipSync(archive);
  const names = [];
  for (let off = 0; off + 512 <= tar.length; ) {
    const name = tar.subarray(off, off + 100).toString("utf8").replace(/\0.*$/s, "");
    if (!name) break;
    const size = parseInt(tar.subarray(off + 124, off + 135).toString("ascii"), 8);
    names.push(name);
    if (name.endsWith("manifest.json")) {
      const manifest = JSON.parse(tar.subarray(off + 512, off + 512 + size).toString("utf8"));
      assert.equal(manifest.packageId, "pkg_1");
      assert.equal(manifest.versionId, "ver_1");
      assert.equal(manifest.bundleName, "dummy.code-review-ab12");
      assert.deepEqual(manifest.skills[0].files.map((f) => f.path), ["SKILL.md", "scripts/run.sh"]);
    }
    off += 512 + Math.ceil(size / 512) * 512;
  }
  assert.deepEqual(names, ["plugin.json", "dev.orca.skill-sharing/manifest.json", "skills/code-review/SKILL.md", "skills/code-review/scripts/run.sh"]);
});
