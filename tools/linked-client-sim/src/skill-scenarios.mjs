// 스킬 흐름 시나리오(docs/skill-registry-design.md 12.3). 클라이언트가 실제로 겪는 순서대로 HTTP로 확인한다.
// 서버 규칙의 세밀한 확인은 계약 시험(tests/contract)이 맡는다. 각 시나리오는 새 사용자와 새 스킬 이름을 쓴다.
import { expect, ok } from "./checks.mjs";
import { SkillClient } from "./skill-client.mjs";
import { randomSuffix } from "./util.mjs";

const skillName = (id) => `sim.${id.toLowerCase()}-${randomSuffix(5)}`;
// 서버의 비밀 정보 검사(5.12)가 알아보는 형식. 시험용 가짜 값이며 소스에 한 덩어리로 두지 않는다.
const FAKE_SECRET = ["xoxb", "123456789012", "abcdefghij"].join("-");

/** 로그인한 사용자와 그 사용자의 스킬 클라이언트. */
async function person(ctx, label) {
  const p = await ctx.provision({ label });
  return { ...p, skills: new SkillClient(p.client) };
}

/** 올리고 확정까지 성공해야 한다. 확정 응답(SkillVersionDto)과 예약을 돌려준다. */
async function published(who, options, what = "등록") {
  const out = await who.skills.publish(options);
  expect(out.res, out.step === "reserve" ? 201 : out.step === "upload" ? 204 : 200, null, `${what}(${out.step})`);
  return { version: out.res.json, reservation: out.reservation, archive: out.archive, finalizeKey: out.finalizeKey };
}

/** 올리고 관리자가 승인한다. */
async function approved(ctx, who, options, what = "등록") {
  const p = await published(who, options, what);
  ok(p.version.status === "PENDING", `${what}: 확정 뒤 상태가 ${p.version.status}`);
  expect(await ctx.adminApi.versionAction(p.reservation.skillId, p.version.id, "approve"), 200, null, `${what} 승인`);
  return { skillId: p.reservation.skillId, versionId: p.version.id };
}

async function notices(who) {
  const res = await who.skills.notifications();
  expect(res, 200, null, "알림 목록");
  return res.json.items;
}

const ofKind = (items, kind) => items.filter((n) => n.kind === kind);
const refersTo = (n, skillId, versionId) => n.ref?.skillId === skillId && (versionId === undefined || n.ref?.versionId === versionId);

export const skillScenarios = [
  {
    id: "R01", spec: "12.1-13·18", title: "등록한 스킬은 승인 전에는 다른 사용자에게 보이지 않고, 승인되면 목록에 나타나며 게시자에게 알림이 온다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const other = await person(ctx, "other");
      const name = skillName(this.id);
      const p = await published(owner, { name, releaseNotes: "첫 등록" });
      ok(p.version.status === "PENDING", `확정 뒤 상태가 ${p.version.status}`);
      const { skillId } = p.reservation;

      const hidden = await other.skills.list({ q: name });
      expect(hidden, 200, null, "다른 사용자의 목록");
      ok(hidden.json.items.length === 0, "승인 전 스킬이 다른 사용자 목록에 보임");
      expect(await other.skills.detail(skillId), 404, null, "승인 전 다른 사용자의 상세");
      const mine = await owner.skills.list({ mine: true, q: name });
      ok(mine.json?.items?.[0]?.latestRequest?.status === "PENDING", "내 스킬에 승인 대기가 보이지 않음");
      ok(await owner.skills.unreadCount() === 0, "승인 전에 알림이 있음");

      expect(await ctx.adminApi.versionAction(skillId, p.version.id, "approve"), 200, null, "승인");
      const shown = await other.skills.list({ q: name });
      const item = shown.json?.items?.[0];
      ok(item?.id === skillId, "승인 뒤 다른 사용자 목록에 없음");
      ok(item.owner?.loginId === owner.loginId && item.latestVersionNumber === 1, "목록의 소유자·버전 번호가 다름");

      ok(await owner.skills.unreadCount() === 1, "session/status의 unreadNotifications가 1이 아님");
      const [n] = await notices(owner);
      ok(n?.kind === "skill.version_approved" && refersTo(n, skillId, p.version.id), "승인 알림이 없거나 참조가 다름");
      expect(await owner.skills.markRead([n.id]), 204, null, "읽음 처리");
      ok(await owner.skills.unreadCount() === 0, "읽음 처리 뒤에도 배지가 남음");
      return "PENDING → 다른 사용자에게 404·목록 없음 → 승인 → 목록(소유자·v1), 알림 배지 1 → 읽음 0";
    },
  },
  {
    id: "R02", spec: "12.2-2", title: "확정 응답을 잃고 같은 Idempotency-Key로 다시 보내도 버전은 하나다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const name = skillName(this.id);
      owner.client.faults.rules.push({ kind: "drop", match: "/finalize", remaining: 1 });
      const first = await owner.skills.publish({ name });
      ok(first.step === "finalize" && first.res.net, "확정 응답 유실이 주입되지 않음");
      const again = await owner.skills.finalize(first.reservation.uploadId, first.archive, {}, first.finalizeKey);
      expect(again, 200, null, "같은 키로 다시 확정");
      ok(again.json.id === first.reservation.versionId && again.json.status === "PENDING", "다시 보낸 확정이 다른 버전이거나 대기가 아님");
      const detail = await owner.skills.detail(first.reservation.skillId);
      expect(detail, 200, null, "내 스킬 상세");
      ok(detail.json.versions.length === 1, `버전이 ${detail.json.versions.length}개`);
      const queued = (await ctx.adminApi.skillQueue()).filter((i) => i.skillId === first.reservation.skillId);
      ok(queued.length === 1, `승인 대기열에 ${queued.length}건`);
      return "확정 응답 유실 → 같은 키 재전송 200, 버전 1개, 대기열 1건";
    },
  },
  {
    id: "R03", spec: "12.1-9·10·11", title: "설치는 파일을 열람한 뒤 내려받아 해시와 매니페스트로 검증하고, 통계는 설치한 사람 기준으로 센다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const user = await person(ctx, "installer");
      const { skillId, versionId } = await approved(ctx, owner, { name: skillName(this.id), script: "#!/bin/sh\necho installed\n" });

      const files = await user.skills.files(skillId, versionId);
      expect(files, 200, null, "파일 목록");
      const paths = files.json.skills.flatMap((s) => s.files.map((f) => f.path));
      ok(paths.includes("skills/sim-skill/SKILL.md") && paths.includes("skills/sim-skill/scripts/run.sh"), `파일 목록이 다름: ${paths.join(", ")}`);
      const text = await user.skills.fileContent(skillId, versionId, "skills/sim-skill/scripts/run.sh");
      expect(text, 200, null, "파일 열람");
      ok(text.text.includes("echo installed"), "열람한 파일 내용이 다름");

      const first = await user.skills.install(skillId, versionId);
      ok(first.ok, `설치 실패: ${first.reason}`);
      const second = await user.skills.install(skillId, versionId);
      ok(second.ok, `다시 설치 실패: ${second.reason}`);
      let stats = (await user.skills.detail(skillId)).json.stats;
      ok(stats.downloadCount === 2 && stats.installerCount === 1, `반복 내려받기 통계가 다름: ${JSON.stringify(stats)}`);
      expect(await owner.skills.download(skillId, versionId), 200, null, "소유자 내려받기");
      expect(await owner.skills.fileContent(skillId, versionId, "skills/sim-skill/SKILL.md"), 200, null, "소유자 파일 열람");
      stats = (await user.skills.detail(skillId)).json.stats;
      ok(stats.downloadCount === 2 && stats.installerCount === 1, `소유자 내려받기가 집계됨: ${JSON.stringify(stats)}`);
      ok(user.skills.receipts.get(skillId)?.versionId === versionId, "설치 영수증이 없음");
      return "파일 목록·열람 → 내려받기 2회(해시·매니페스트 검증) → downloadCount 2, installerCount 1, 소유자 제외";
    },
  },
  {
    id: "R04", spec: "12.1-1·2·4·14", title: "기여 버전은 정책이 open일 때만 올라가고, 승인 전에는 소유자에게도 보이지 않으며 승인되면 두 사람에게 알림이 온다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const contributor = await person(ctx, "contributor");
      const name = skillName(this.id);
      const base = await approved(ctx, owner, { name });
      const installed = await contributor.skills.install(base.skillId, base.versionId);
      ok(installed.ok, `기여자 설치 실패: ${installed.reason}`);
      const baseVersionId = contributor.skills.receipts.get(base.skillId).versionId;

      const closed = await contributor.skills.publish({ name, skillId: base.skillId, baseVersionId });
      expect(closed.res, 403, "not_skill_owner", "owner_only 스킬에 기여");
      expect(await owner.skills.setPolicy(base.skillId, "open"), 200, null, "정책 open");
      const c = await published(contributor, { name, skillId: base.skillId, baseVersionId }, "기여");
      ok(c.version.status === "PENDING", `기여 버전 상태가 ${c.version.status}`);

      const ownerDetail = (await owner.skills.detail(base.skillId)).json;
      ok(!ownerDetail.versions.some((v) => v.id === c.version.id), "승인 전 기여 버전이 소유자 상세에 보임");
      const ownerList = (await owner.skills.list({ q: name })).json.items[0];
      ok(ownerList.latestVersionId === base.versionId, "승인 전 기여 버전이 목록의 최신 버전이 됨");
      const st = (await owner.skills.status([{ skillId: base.skillId, versionId: base.versionId }])).json.items[0];
      ok(st.updateAvailable === false, "승인 전 기여 버전이 상태 조회에 새 버전으로 보임");
      ok(!(await notices(owner)).some((n) => n.ref?.versionId === c.version.id), "승인 전 기여 버전 알림이 소유자에게 감");
      const blocked = await owner.skills.publish({ name, skillId: base.skillId });
      expect(blocked.res, 409, "skill_review_pending", "기여 대기 중 소유자 새 버전");

      const queued = (await ctx.adminApi.skillQueue()).find((i) => i.versionId === c.version.id);
      ok(queued?.isContribution === true && queued.baseVersionId === base.versionId, "승인 대기열의 기여 표시·기준 버전이 다름");
      expect(await ctx.adminApi.versionAction(base.skillId, c.version.id, "approve"), 200, null, "기여 승인");
      ok(ofKind(await notices(owner), "skill.contribution_approved").some((n) => refersTo(n, base.skillId, c.version.id)), "소유자에게 기여 승인 알림이 없음");
      ok(ofKind(await notices(contributor), "skill.version_approved").some((n) => refersTo(n, base.skillId, c.version.id)), "기여자에게 승인 알림이 없음");
      const after = (await owner.skills.status([{ skillId: base.skillId, versionId: base.versionId }])).json.items[0];
      ok(after.updateAvailable && after.latestVersionId === c.version.id, "승인 뒤 새 버전 표시가 없음");
      return "owner_only 403 → open → 기여 PENDING(소유자에게 비공개, 소유자 409) → 승인 → 소유자·기여자 알림, 새 버전 표시";
    },
  },
  {
    id: "R05", spec: "12.1-15·17, 12.2-9", title: "비밀 정보가 든 번들은 자동 반려되어 대기열에 없고, 고친 번들은 바로 다시 올릴 수 있다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const name = skillName(this.id);
      const bad = await published(owner, { name, script: `#!/bin/sh\nTOKEN=${FAKE_SECRET}\n` }, "비밀 포함 등록");
      ok(bad.version.status === "REJECTED", `자동 반려가 아님: ${bad.version.status}`);
      const finding = bad.version.autoRejection?.findings?.[0];
      ok(finding?.path === "skills/sim-skill/scripts/run.sh" && finding.line === 2 && finding.ruleId, `발견 위치가 다름: ${JSON.stringify(bad.version.autoRejection)}`);
      ok(!JSON.stringify(bad.version).includes(FAKE_SECRET), "확정 응답에 발견된 값이 들어 있음");
      ok(!(await ctx.adminApi.skillQueue()).some((i) => i.skillId === bad.reservation.skillId), "자동 반려된 버전이 승인 대기열에 있음");
      const [n] = ofKind(await notices(owner), "skill.version_rejected");
      ok(n && refersTo(n, bad.reservation.skillId, bad.version.id), "자동 반려 알림이 없음");
      ok(!n.body.includes(FAKE_SECRET) && !n.title.includes(FAKE_SECRET), "알림에 발견된 값이 들어 있음");

      const fixed = await published(owner, { name, skillId: bad.reservation.skillId, script: "#!/bin/sh\nTOKEN=\"$SLACK_TOKEN\"\n" }, "고친 번들");
      ok(fixed.version.status === "PENDING", `고친 번들이 대기가 아님: ${fixed.version.status}`);
      return `자동 반려(${finding.ruleId}, ${finding.path}:${finding.line}, 값 없음) → 대기열 없음·알림 → 고친 번들 바로 PENDING`;
    },
  },
  {
    id: "R06", spec: "12.1-12, 4.5", title: "설치 영수증으로 상태를 조회하면 새 버전, 차단, 폐기를 알 수 있다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const user = await person(ctx, "installer");
      const name = skillName(this.id);
      const v1 = await approved(ctx, owner, { name });
      ok((await user.skills.install(v1.skillId, v1.versionId)).ok, "설치 실패");
      const status = async () => {
        const res = await user.skills.status();
        expect(res, 200, null, "상태 조회");
        return res.json.items[0];
      };
      let st = await status();
      ok(st.skillState === "ACTIVE" && st.versionStatus === "ACTIVE" && !st.updateAvailable, `처음 상태가 다름: ${JSON.stringify(st)}`);

      const v2 = await approved(ctx, owner, { name, skillId: v1.skillId }, "새 버전");
      st = await status();
      ok(st.updateAvailable && st.latestVersionId === v2.versionId && st.latestVersionNumber === 2, `새 버전 표시가 다름: ${JSON.stringify(st)}`);

      expect(await ctx.adminApi.versionAction(v1.skillId, v1.versionId, "block", "취약한 의존성"), 200, null, "차단");
      st = await status();
      ok(st.versionStatus === "BLOCKED", `차단 뒤 상태가 ${st.versionStatus}`);
      const blocked = ofKind(await notices(owner), "skill.version_blocked");
      ok(blocked.length === 1 && blocked[0].body.includes("취약한 의존성"), "게시자 겸 소유자에게 차단 알림이 한 번 오지 않음");

      expect(await ctx.adminApi.deleteSkill(v1.skillId, "운영 정책 위반"), 204, null, "관리자 직접 폐기");
      st = await status();
      ok(st.skillState === "DELETED", `폐기 뒤 상태가 ${st.skillState}`);
      const [gone] = ofKind(await notices(owner), "skill.deleted_by_admin");
      ok(gone?.body.includes("운영 정책 위반"), "소유자에게 폐기 알림(사유)이 없음");
      return "ACTIVE → 새 버전 updateAvailable(v2) → 차단 BLOCKED(알림 1건) → 관리자 폐기 DELETED(알림)";
    },
  },
  {
    id: "R07", spec: "12.1-5·6·8", title: "폐기 요청은 대기 중에도 스킬을 쓰게 두고 새 버전만 막으며, 반려·재요청·승인을 거쳐 설치자에게 폐기로 보인다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      const user = await person(ctx, "installer");
      const name = skillName(this.id);
      const { skillId, versionId } = await approved(ctx, owner, { name });
      ok((await user.skills.install(skillId, versionId)).ok, "설치 실패");

      expect(await owner.client.authed("DELETE", `/v1/synapse-lab/skills/${skillId}`), 405, null, "소유자 직접 삭제");
      expect(await user.skills.requestDeletion(skillId, "남의 스킬"), 403, "not_skill_owner", "소유자가 아닌 폐기 요청");
      const asked = await owner.skills.requestDeletion(skillId, "더 이상 유지하지 않습니다");
      expect(asked, 201, null, "폐기 요청");
      expect(await owner.skills.requestDeletion(skillId, "다시"), 409, "deletion_request_pending", "두 번째 폐기 요청");
      expect(await user.skills.download(skillId, versionId), 200, null, "대기 중 내려받기");
      expect((await owner.skills.publish({ name, skillId })).res, 409, "skill_deletion_pending", "대기 중 새 버전");

      expect(await ctx.adminApi.decideDeletion(skillId, asked.json.request.id, "reject", "아직 쓰는 팀이 있습니다"), 204, null, "폐기 반려");
      const [rejected] = ofKind(await notices(owner), "skill.deletion_rejected");
      ok(rejected?.body.includes("아직 쓰는 팀이 있습니다"), "반려 알림(사유)이 없음");
      ok((await owner.skills.detail(skillId)).json.deletionRequest?.status === "REJECTED", "상세의 폐기 요청이 반려로 보이지 않음");

      const again = await owner.skills.requestDeletion(skillId, "다시 요청합니다");
      expect(again, 201, null, "다시 폐기 요청");
      expect(await owner.skills.withdrawDeletion(skillId, again.json.request.id), 204, null, "폐기 요청 취소");
      const last = await owner.skills.requestDeletion(skillId, "정말로 정리합니다");
      expect(last, 201, null, "세 번째 폐기 요청");
      expect(await ctx.adminApi.decideDeletion(skillId, last.json.request.id, "approve"), 204, null, "폐기 승인");

      ok(ofKind(await notices(owner), "skill.deletion_approved").length === 1, "승인 알림이 없음");
      const st = (await user.skills.status()).json.items[0];
      ok(st.skillState === "DELETED", `설치자 상태 조회가 ${st.skillState}`);
      expect(await user.skills.download(skillId, versionId), 404, null, "폐기 뒤 내려받기");
      return "직접 삭제 405 → 요청(중복 409, 사용 가능, 새 버전 409) → 반려(알림) → 재요청·취소 → 승인(알림) → 설치자 DELETED";
    },
  },
  {
    id: "R08", spec: "12.1-13, 12.2-5", title: "스킬 사용 권한을 꺼도 알림은 그대로 받고 스킬 API만 막힌다",
    async run(ctx) {
      const owner = await person(ctx, "owner");
      await approved(ctx, owner, { name: skillName(this.id) });
      ok(await owner.skills.unreadCount() === 1, "승인 알림 배지가 1이 아님");
      expect(await ctx.adminApi.setSkillAccess(owner.loginId, false, "시험용 차단"), 200, null, "스킬 사용 권한 끄기");
      try {
        expect(await owner.skills.list(), 403, "skill_access_denied", "권한이 꺼진 스킬 목록");
        expect(await owner.skills.status([]), 403, "skill_access_denied", "권한이 꺼진 상태 조회");
        ok(owner.client.state.phase === "active", "skill_access_denied로 로그아웃됨");
        ok((await notices(owner)).length === 1, "권한이 꺼지면 알림 목록이 달라짐");
        ok(await owner.skills.unreadCount() === 1, "권한이 꺼지면 배지가 달라짐");
        expect(await owner.skills.markRead("all"), 204, null, "모두 읽음");
        ok(await owner.skills.unreadCount() === 0, "읽음 처리 뒤에도 배지가 남음");
      } finally {
        await ctx.adminApi.setSkillAccess(owner.loginId, true);
      }
      return "권한 끔 → 스킬 API 403, 세션 유지, 알림 목록·배지·읽음 그대로";
    },
  },
];
