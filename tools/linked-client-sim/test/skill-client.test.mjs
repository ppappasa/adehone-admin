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
