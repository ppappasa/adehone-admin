import { test } from "node:test";
import assert from "node:assert/strict";
import zlib from "node:zlib";
import { DummySeeder, MENUS, DUMMY_PASSWORD, DUMMY_PREFIX } from "../src/dummy.mjs";
import { buildBundle } from "../src/bundle.mjs";
import { containsLoginId, PASSWORD_POLICY } from "../public/password.mjs";

const noFetch = () => { throw new Error("생성 단계에서 서버를 부르면 안 됨"); };

test("메뉴는 콘솔과 같은 다섯 개이고, 사용자 메뉴의 생성은 서버에 아무것도 보내지 않는다", async () => {
  assert.deepEqual(MENUS.map((m) => m.label), ["사용자 승인", "스킬 승인", "사용자", "스킬", "공유 링크"]);
  const seeder = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: { request: noFetch, act: noFetch } });
  const signup = await seeder.generate("signup");
  assert.ok(signup.draft.loginId.startsWith(DUMMY_PREFIX));
  assert.ok(signup.draft.rejectReason, "사용자 승인은 반려 사유도 미리 만든다");
  assert.deepEqual(signup.preview.map((r) => r.label), ["아이디", "비밀번호", "이름", "부서", "사용 목적", "반려 사유"]);
  const user = await seeder.generate("user");
  assert.equal(user.draft.rejectReason, undefined);
});

test("승인된 더미 사용자나 스킬이 없으면 스킬·공유 링크 생성을 거절한다", async () => {
  const empty = { request: async () => ({ status: 200, json: { items: [] } }) };
  const seeder = new DummySeeder({ origin: "http://127.0.0.1:1", adminApi: empty });
  await assert.rejects(seeder.generate("skill-request"), /'사용자' 메뉴/);
  await assert.rejects(seeder.generate("skill"), /'사용자' 메뉴/);
  await assert.rejects(seeder.generate("share"), /'스킬' 메뉴/);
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
