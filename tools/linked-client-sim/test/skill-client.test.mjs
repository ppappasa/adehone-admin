import { test } from "node:test";
import assert from "node:assert/strict";
import { readManifest, sha256Hex } from "../src/bundle.mjs";
import { SkillClient, skillBundle } from "../src/skill-client.mjs";

/** 내려받기 응답만 흉내 내는 LinkedClient. */
function fakeClient(bytes, header) {
  return { authed: async () => ({ status: 200, bytes, headers: { "x-skill-archive-sha256": header } }) };
}

test("시험용 번들은 예약한 ID를 매니페스트에 담고 다시 읽을 수 있다", () => {
  const archive = skillBundle({ skillId: "pkg_1", versionId: "ver_1", name: "sim.r01-abcde", script: "#!/bin/sh\n" });
  const manifest = readManifest(archive);
  assert.equal(manifest.packageId, "pkg_1");
  assert.equal(manifest.versionId, "ver_1");
  assert.equal(manifest.bundleName, "sim.r01-abcde");
  assert.deepEqual(manifest.skills[0].files.map((f) => f.path), ["SKILL.md", "scripts/run.sh"]);
});

test("설치는 해시와 매니페스트가 맞을 때만 영수증을 남긴다", async () => {
  const archive = skillBundle({ skillId: "pkg_1", versionId: "ver_1", name: "sim.x" });
  const good = new SkillClient(fakeClient(archive, sha256Hex(archive)));
  const installed = await good.install("pkg_1", "ver_1");
  assert.ok(installed.ok);
  assert.deepEqual(good.receipts.get("pkg_1"), { skillId: "pkg_1", versionId: "ver_1", archiveSha256: sha256Hex(archive), bundleName: "sim.x" });

  const badHash = new SkillClient(fakeClient(archive, "0".repeat(64)));
  assert.match((await badHash.install("pkg_1", "ver_1")).reason, /해시/);
  assert.equal(badHash.receipts.size, 0);

  const otherVersion = new SkillClient(fakeClient(archive, sha256Hex(archive)));
  assert.match((await otherVersion.install("pkg_1", "ver_2")).reason, /매니페스트/);
  assert.equal(otherVersion.receipts.size, 0);

  const broken = Buffer.from("not a gzip");
  const garbage = new SkillClient(fakeClient(broken, sha256Hex(broken)));
  assert.match((await garbage.install("pkg_1", "ver_1")).reason, /매니페스트/);
  assert.equal(garbage.receipts.size, 0);
});

/** 보낸 요청을 기록하고 정해 둔 응답을 차례로 돌려주는 LinkedClient. */
function scriptedClient(responses) {
  const calls = [];
  return { calls, authed: async (method, path) => { calls.push(`${method} ${path}`); return responses.shift(); } };
}

const summary = (id, loginId) => ({ id, name: `sim.${id}`, owner: { id: `u_${loginId}`, loginId, name: loginId } });

test("폐기를 요청할 스킬 목록은 다음 쪽까지 읽고, 버전만 올린 남의 스킬은 뺀다", async () => {
  const fake = scriptedClient([
    { status: 200, json: { items: [summary("a", "me"), summary("b", "other")], nextCursor: "c1" } },
    { status: 200, json: { items: [summary("c", "me")], nextCursor: null } },
  ]);
  const { owned, contributed } = await new SkillClient(fake).ownedSkills("me");
  assert.deepEqual(owned.map((s) => s.id), ["a", "c"]);
  assert.equal(contributed, 1);
  assert.deepEqual(fake.calls, ["GET /v1/synapse-lab/skills?mine=true", "GET /v1/synapse-lab/skills?mine=true&cursor=c1"]);

  const failed = scriptedClient([{ status: 403, code: "skill_access_denied" }]);
  const denied = await new SkillClient(failed).ownedSkills("me");
  assert.equal(denied.res.code, "skill_access_denied");
  assert.deepEqual(denied.owned, []);
});

test("폐기 요청 취소는 상세에서 대기 중인 요청을 찾을 때만 보낸다", async () => {
  const pending = scriptedClient([
    { status: 200, json: { id: "pkg_1", deletionRequest: { id: "sdr_1", status: "PENDING" } } },
    { status: 204 },
  ]);
  assert.equal((await new SkillClient(pending).withdrawPendingDeletion("pkg_1")).status, 204);
  assert.deepEqual(pending.calls, ["GET /v1/synapse-lab/skills/pkg_1", "DELETE /v1/synapse-lab/skills/pkg_1/deletion-requests/sdr_1"]);

  for (const deletionRequest of [null, { id: "sdr_2", status: "REJECTED" }]) {
    const none = scriptedClient([{ status: 200, json: { id: "pkg_1", deletionRequest } }]);
    assert.equal((await new SkillClient(none).withdrawPendingDeletion("pkg_1")).code, "no_pending_request");
    assert.equal(none.calls.length, 1);
  }

  const notOwner = scriptedClient([{ status: 404, code: "not_found" }]);
  assert.equal((await new SkillClient(notOwner).withdrawPendingDeletion("pkg_1")).status, 404);
});
