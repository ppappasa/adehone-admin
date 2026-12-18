// 더미 데이터: 시험용 관리자 서버에 콘솔 메뉴별로 한 건씩 넣는다.
// 메뉴마다 먼저 무작위 내용을 "생성"해 보여 주고, 사람이 확인한 뒤 "전송"하면 그 내용 그대로 넣는다.
// 사람이 하는 것과 같은 API(가입, 관리자 승인·반려, 스킬 업로드·기여, 폐기 요청, 계정 폐기 신청)를 쓰므로 암호화·감사 로그·처리 이력이 실제와 같다.
// 시뮬레이터가 띄운 임시 서버에서만 쓴다(sim-server가 확인한다). 더미 사용자는 아이디가 dummy. 으로 시작하고 비밀번호가 모두 같다.
import { randomBytes } from "node:crypto";
import { newPcAddress } from "./address.mjs";
import { buildBundle, sha256Hex } from "./bundle.mjs";

export const DUMMY_PREFIX = "dummy.";
export const DUMMY_PASSWORD = "Dummy-Pass-2026!";

const NAMES = ["김하늘", "이도윤", "박서연", "최지호", "정민준", "강예린", "조수아", "윤태오", "한지민", "오세훈"];
const DEPARTMENTS = ["프론트엔드개발팀", "백엔드개발팀", "플랫폼개발팀", "품질관리팀", "데이터팀", null];
const PURPOSES = [
  "프로젝트 개발에 사용합니다",
  "사내 도구 유지보수 작업에 사용합니다",
  "코드 리뷰와 시험 자동화에 사용합니다",
  "신규 서비스 프로토타입 개발에 사용합니다",
];
const REJECT_REASONS = ["사용 목적을 구체적으로 적어 주세요", "소속 확인이 필요합니다", "프로젝트 참여자가 아닙니다"];
const SKILLS = [
  { slug: "code-review", title: "코드 리뷰 도우미", body: "변경 사항을 읽고 위험한 부분을 짚어 줍니다." },
  { slug: "commit-message", title: "커밋 메시지 작성", body: "변경 내용을 요약해 커밋 메시지를 제안합니다." },
  { slug: "test-writer", title: "단위 시험 작성", body: "함수의 경계값을 찾아 단위 시험을 만듭니다." },
  { slug: "api-docs", title: "API 문서 정리", body: "계약 파일을 읽고 사용 예시를 정리합니다." },
  { slug: "log-triage", title: "로그 분석", body: "오류 로그를 묶어 원인 후보를 제시합니다." },
];
const RELEASE_NOTES = ["첫 공유 요청입니다", "팀 내 시험을 마쳤습니다", null];
const CONTRIBUTION_NOTES = ["오류 처리를 보강했습니다", "설명을 고치고 예시를 추가했습니다", "스크립트를 POSIX sh로 바꿨습니다"];
const DELETION_REASONS = ["더 이상 유지하지 않습니다", "새 스킬로 대체되었습니다", "팀에서 쓰지 않게 되었습니다"];
const ACCOUNT_DELETION_REASONS = ["퇴사 예정입니다", "프로젝트가 끝나 더 이상 사용하지 않습니다", "다른 계정으로 옮겨 갑니다"];
// 서버의 비밀 정보 검사(5.12)가 알아보는 형식의 가짜 값. 소스에 한 덩어리로 두지 않는다.
const FAKE_SECRETS = [
  { label: "Slack 토큰", line: () => `SLACK_TOKEN=${["xoxb", "123456789012", "abcdefghij"].join("-")}` },
  { label: "GitHub 토큰", line: () => `GITHUB_TOKEN=${"ghp_"}${"A1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6Q7r8"}` },
];

/** 콘솔 메뉴와 같은 이름의 더미 데이터 메뉴. */
export const MENUS = [
  { id: "signup", label: "사용자 승인", description: "가입 신청을 넣습니다. 승인 대기로 두거나, 넣은 뒤 바로 반려할 수 있습니다." },
  { id: "skill-request", label: "스킬 승인", description: "승인된 더미 사용자가 스킬을 올려 공유를 요청합니다(승인 대기). 먼저 '사용자'에서 승인된 사용자를 1명 이상 만들어야 합니다." },
  { id: "user", label: "사용자", description: "가입 신청을 넣고 관리자가 승인한 사용자를 만듭니다." },
  { id: "skill", label: "스킬", description: "승인된 더미 사용자가 스킬을 올리고 관리자가 공유를 승인합니다. 먼저 '사용자'에서 승인된 사용자를 1명 이상 만들어야 합니다." },
  { id: "contribution", label: "기여 버전", description: "공유 승인된 더미 스킬의 소유자가 기여를 허용하고, 다른 더미 사용자가 새 버전을 올립니다(승인 대기, 소유자가 아닌 사용자의 버전). 먼저 '사용자'에서 2명 이상, '스킬'에서 공유 승인된 스킬을 만들어야 합니다. 승인 대기 버전이나 폐기 요청이 걸린 스킬은 고르지 않습니다." },
  { id: "auto-reject", label: "자동 반려", description: "승인된 더미 사용자가 가짜 토큰이 든 스킬을 올립니다. 서버가 자동 반려하므로 승인 대기에는 없고 처리 이력에 남습니다. 먼저 '사용자'에서 승인된 사용자를 1명 이상 만들어야 합니다." },
  { id: "deletion-request", label: "폐기 요청", description: "공유 승인된 더미 스킬의 소유자가 폐기를 요청합니다(스킬 승인의 '폐기' 구분). 먼저 '스킬'에서 공유 승인된 스킬을 만들어야 합니다. 폐기 요청이 이미 대기 중인 스킬은 고르지 않습니다." },
  { id: "user-deletion", label: "계정 폐기 신청", description: "승인된 더미 사용자가 자기 계정의 폐기를 신청합니다(사용자 결재의 '폐기' 구분). 먼저 '사용자'에서 승인된 사용자를 만들어야 합니다. 폐기 신청이 이미 대기 중인 사용자는 고르지 않습니다." },
];

const pick = (list, random) => list[Math.floor(random() * list.length)];
const digits = (random, n) => Array.from({ length: n }, () => Math.floor(random() * 10)).join("");
const suffix = (random, n = 4) => Array.from({ length: n }, () => "abcdefghjkmnpqrstuvwxyz23456789"[Math.floor(random() * 31)]).join("");

// 더미 계정마다 기기 ID 하나: 시더를 새로 만들어도(메뉴마다) 같은 PC로 보여야 기기 확인을 통과한다.
const DUMMY_DEVICES = new Map();

export class DummySeeder {
  /**
   * @param {{origin:string, adminApi:import("./admin-api.mjs").AdminApi, random?:()=>number}} options
   */
  constructor({ origin, adminApi, random = Math.random }) {
    this.origin = origin.replace(/\/+$/, "");
    this.admin = adminApi;
    this.random = random;
  }

  /**
   * 메뉴의 무작위 내용을 만든다. 서버에는 아직 아무것도 보내지 않는다.
   * @returns {Promise<{menu:string, draft:object, preview:{label:string, value:string, mono?:boolean}[]}>}
   */
  async generate(menu) {
    switch (menu) {
      case "signup": case "user": {
        const draft = this.#person();
        if (menu === "signup") draft.rejectReason = pick(REJECT_REASONS, this.random);
        return { menu, draft, preview: personPreview(draft) };
      }
      case "skill-request": case "skill": {
        const { owners } = await this.#survey();
        if (!owners.length) throw new Error("승인된 더미 사용자가 없습니다. 먼저 '사용자' 메뉴에서 만드세요");
        const draft = this.#skill(pick(owners, this.random));
        return { menu, draft, preview: skillPreview(draft) };
      }
      case "contribution": {
        const { owners, sharable } = await this.#survey();
        const open = sharable.filter((s) => s.pendingVersionCount === 0 && !s.pendingDeletionRequestId);
        if (!open.length) throw new Error("기여할 수 있는 더미 스킬이 없습니다(승인 대기 버전·폐기 요청이 없는 공유 승인 스킬). 먼저 '스킬' 메뉴에서 만드세요");
        const skill = pick(open, this.random);
        const others = owners.filter((u) => u.id !== skill.ownerId);
        if (!others.length) throw new Error("소유자가 아닌 승인된 더미 사용자가 없습니다. '사용자' 메뉴에서 한 명 더 만드세요");
        const contributor = pick(others, this.random);
        const detail = await this.#adminOk("GET", `/skills/${skill.id}`, "스킬 상세");
        const base = detail.versions.filter((v) => v.status === "ACTIVE").sort((a, b) => (b.versionNumber ?? 0) - (a.versionNumber ?? 0))[0];
        if (!base) throw new Error("기준으로 삼을 승인된 버전이 없습니다");
        const t = pick(SKILLS, this.random);
        const draft = {
          ...this.#skill(contributor),
          bundleName: skill.name,
          skillId: skill.id,
          skillOwner: skill.ownerLoginId,
          policy: skill.contributionPolicy,
          baseVersionId: base.id,
          baseVersionNumber: base.versionNumber,
          releaseNotes: pick(CONTRIBUTION_NOTES, this.random),
        };
        draft.skillMd = `---\nname: ${draft.skillName}\ndescription: ${t.title}\n---\n# ${t.title} (개선판)\n\n${t.body}\n\n${draft.releaseNotes}.\n`;
        return { menu, draft, preview: contributionPreview(draft) };
      }
      case "auto-reject": {
        const { owners } = await this.#survey();
        if (!owners.length) throw new Error("승인된 더미 사용자가 없습니다. 먼저 '사용자' 메뉴에서 만드세요");
        const draft = this.#skill(pick(owners, this.random));
        const secret = pick(FAKE_SECRETS, this.random);
        draft.secretLabel = secret.label;
        draft.script = `#!/bin/sh\n${secret.line()}\necho "${draft.skillName}"\n`;
        return { menu, draft, preview: [...skillPreview(draft), { label: "들어 있는 가짜 비밀", value: `${secret.label} (scripts/run.sh 2번째 줄)` }] };
      }
      case "deletion-request": {
        const { sharable } = await this.#survey();
        const candidates = sharable.filter((s) => !s.pendingDeletionRequestId);
        if (!candidates.length) throw new Error("폐기를 요청할 수 있는 더미 스킬이 없습니다(공유 승인되었고 폐기 요청이 대기 중이 아닌 스킬). 먼저 '스킬' 메뉴에서 만드세요");
        const skill = pick(candidates, this.random);
        const draft = { skillId: skill.id, skillName: skill.name, owner: skill.ownerLoginId, reason: pick(DELETION_REASONS, this.random) };
        return { menu, draft, preview: deletionPreview(draft) };
      }
      case "user-deletion": {
        const users = await this.#adminOk("GET", `/users?status=ACTIVE&q=${encodeURIComponent(DUMMY_PREFIX)}`, "사용자 목록");
        const waiting = await this.#adminOk("GET", `/approvals/user-deletions?q=${encodeURIComponent(DUMMY_PREFIX)}`, "폐기 신청 목록");
        const busy = new Set((waiting.items ?? []).map((r) => r.userId));
        const candidates = (users.items ?? []).filter((u) => u.loginId.startsWith(DUMMY_PREFIX) && !u.locked && !busy.has(u.id));
        if (!candidates.length) throw new Error("폐기를 신청할 수 있는 더미 사용자가 없습니다(승인되었고 폐기 신청이 대기 중이 아닌 사용자). 먼저 '사용자' 메뉴에서 만드세요");
        const user = pick(candidates, this.random);
        const draft = { loginId: user.loginId, name: user.name, reason: pick(ACCOUNT_DELETION_REASONS, this.random) };
        return { menu, draft, preview: accountDeletionPreview(draft) };
      }
      default: throw new Error(`알 수 없는 메뉴: ${menu}`);
    }
  }

  /**
   * 생성한 내용을 그대로 보낸다. 사용자 승인 메뉴는 outcome이 "rejected"면 넣은 뒤 반려한다.
   * @returns {Promise<{menu:string, label:string, summary:string, [k:string]:unknown}>}
   */
  async send(menu, draft, { outcome = "pending" } = {}) {
    const label = MENUS.find((m) => m.id === menu)?.label ?? menu;
    switch (menu) {
      case "signup": {
        await this.#signup(draft);
        if (outcome === "rejected") {
          await this.#expect(this.admin.act(draft.loginId, "reject", { reason: draft.rejectReason }), 200, "반려");
          return { menu, label, loginId: draft.loginId, summary: `${personLine(draft)}, 반려 사유 "${draft.rejectReason}"` };
        }
        return { menu, label, loginId: draft.loginId, summary: `${personLine(draft)}, 승인 대기` };
      }
      case "user": {
        await this.#signup(draft);
        await this.#expect(this.admin.act(draft.loginId, "approve"), 200, "승인");
        return { menu, label, loginId: draft.loginId, summary: `${personLine(draft)}, 승인됨` };
      }
      case "skill-request": case "skill": {
        const approve = menu === "skill";
        const { skillId } = await this.#upload(draft, approve);
        const state = approve ? "공유 승인됨" : "승인 대기";
        return { menu, label, skillId, skillName: draft.bundleName, summary: `${draft.bundleName} (소유자 ${draft.owner}${draft.script ? ", 실행 스크립트 포함" : ""}), ${state}` };
      }
      case "contribution": {
        if (draft.policy !== "open") {
          const ownerToken = await this.#login(draft.skillOwner);
          await this.#expect(this.#app("PATCH", `/v1/synapse-lab/skills/${draft.skillId}/policy`, { token: ownerToken, body: { contributionPolicy: "open" } }), 200, "기여 허용");
        }
        const version = await this.#upload(draft, false, { skillId: draft.skillId, baseVersionId: draft.baseVersionId });
        return { menu, label, skillId: draft.skillId, versionId: version.id, skillName: draft.bundleName, summary: `${draft.bundleName}에 ${draft.owner}의 기여 버전(기준 v${draft.baseVersionNumber ?? "?"}), 승인 대기` };
      }
      case "auto-reject": {
        const version = await this.#upload(draft, false);
        if (version.status !== "REJECTED") throw new Error(`자동 반려되지 않았습니다(상태 ${version.status}). 서버의 비밀 정보 검사 규칙을 확인하세요`);
        const finding = version.autoRejection?.findings?.[0];
        return { menu, label, skillId: version.skillId, versionId: version.id, skillName: draft.bundleName, summary: `${draft.bundleName} (소유자 ${draft.owner}), 자동 반려: ${finding ? `${finding.ruleName} ${finding.path}:${finding.line}` : draft.secretLabel}` };
      }
      case "deletion-request": {
        const token = await this.#login(draft.owner);
        const r = await this.#expect(this.#app("POST", `/v1/synapse-lab/skills/${draft.skillId}/deletion-requests`, { token, body: { reason: draft.reason } }), 201, "폐기 요청");
        return { menu, label, requestId: r.json.request.id, skillId: draft.skillId, skillName: draft.skillName, summary: `${draft.skillName} (소유자 ${draft.owner}), 폐기 요청 "${draft.reason}"` };
      }
      case "user-deletion": {
        const token = await this.#login(draft.loginId);
        const r = await this.#expect(this.#app("POST", "/v1/synapse-lab/me/deletion-request", { token, body: { reason: draft.reason } }), 201, "계정 폐기 신청");
        return { menu, label, requestId: r.json.request.id, loginId: draft.loginId, summary: `${draft.name}(${draft.loginId}), 계정 폐기 신청 "${draft.reason}"` };
      }
      default: throw new Error(`알 수 없는 메뉴: ${menu}`);
    }
  }

  // 서버에 이미 있는 더미 데이터를 본다. 시뮬레이터를 다시 띄워도(--keep) 이어서 쓸 수 있다.
  async #survey() {
    const users = await this.#adminOk("GET", `/users?status=ACTIVE&q=${encodeURIComponent(DUMMY_PREFIX)}`, "사용자 목록");
    const owners = (users.items ?? []).filter((u) => u.loginId.startsWith(DUMMY_PREFIX) && u.skillAccess && !u.locked);
    const skills = await this.#adminOk("GET", `/skills?status=ACTIVE&q=${encodeURIComponent(DUMMY_PREFIX)}`, "스킬 목록");
    const ownerIds = new Set(owners.map((u) => u.id));
    const sharable = (skills.items ?? []).filter((s) => ownerIds.has(s.ownerId) && s.approvedVersionCount > s.blockedVersionCount);
    return { owners, sharable };
  }

  #person() {
    const person = {
      loginId: `${DUMMY_PREFIX}${suffix(this.random, 5)}`,
      name: pick(NAMES, this.random),
      department: pick(DEPARTMENTS, this.random),
      purpose: pick(PURPOSES, this.random),
    };
    // 연락처는 필수(ADR-0026). 이메일은 아이디로 만들어 사람마다 다르게, 전화번호는 무작위 휴대전화 번호로.
    person.email = `${person.loginId}@example.com`;
    person.phone = `010-${digits(this.random, 4)}-${digits(this.random, 4)}`;
    return person;
  }

  #skill(owner) {
    const t = pick(SKILLS, this.random);
    const script = this.random() < 0.5 ? `#!/bin/sh\necho "${t.slug}"\n` : null;
    return {
      owner: owner.loginId,
      bundleName: `${DUMMY_PREFIX}${t.slug}-${suffix(this.random)}`,
      skillName: t.slug,
      description: t.title,
      skillMd: `---\nname: ${t.slug}\ndescription: ${t.title}\n---\n# ${t.title}\n\n${t.body}\n`,
      script,
      releaseNotes: pick(RELEASE_NOTES, this.random),
    };
  }

  async #signup(draft) {
    const settings = await this.#app("GET", "/v1/synapse-lab/signup-settings");
    if (!settings.json?.signupEnabled) throw new Error("가입 접수가 중지되어 있어 가입 신청을 넣을 수 없습니다");
    const body = {
      loginId: draft.loginId, password: DUMMY_PASSWORD, name: draft.name, purpose: draft.purpose,
      email: draft.email, phone: draft.phone,
      termsVersion: settings.json.termsVersion, ...(draft.department ? { department: draft.department } : {}),
    };
    // 더미 사용자마다 다른 PC에서 가입한 것으로 보낸다(접속 주소별 가입 제한, 이슈 #97).
    await this.#expect(this.#app("POST", "/v1/synapse-lab/signups", { body, address: newPcAddress() }), 202, "가입 신청");
  }

  /** 더미 계정의 기기 ID. 시험이 같은 PC로 로그인해야 할 때 쓴다. */
  deviceIdFor(loginId) {
    const key = `${this.origin}|${loginId}`;
    if (!DUMMY_DEVICES.has(key)) DUMMY_DEVICES.set(key, randomBytes(32).toString("base64url"));
    return DUMMY_DEVICES.get(key);
  }

  async #login(loginId) {
    // 기기 등록이 필수이므로 처음 로그인에서 등록 창을 거친다(ADR-0050). 계정마다 기기 ID를 하나 쓴다.
    const deviceId = this.deviceIdFor(loginId);
    const r = await this.#app("POST", "/v1/synapse-lab/auth/login", { body: { loginId, password: DUMMY_PASSWORD, deviceId } });
    if (r.status === 403 && r.json?.code === "device_registration_required") {
      const reg = await this.#expect(this.#app("POST", "/v1/synapse-lab/auth/device", { body: { registrationToken: r.json.details?.registrationToken, deviceId, deviceName: "더미 PC" } }), 201, `${loginId} 기기 등록`);
      return reg.json.session.accessToken;
    }
    if (r.status !== 200) throw new Error(`${loginId} 로그인 실패: ${r.status}${r.json?.code ? " " + r.json.code : ""}`);
    return r.json.session.accessToken;
  }

  /** 예약·전송·확정. 기존 스킬의 새 버전이면 target에 skillId(와 baseVersionId)를 준다. 확정 응답(SkillVersionDto)을 돌려준다. */
  async #upload(draft, approve, target = {}) {
    const token = await this.#login(draft.owner);
    const reserved = await this.#expect(this.#app("POST", "/v1/synapse-lab/skills/uploads", { token, body: { name: draft.bundleName, ...target } }), 201, "업로드 예약");
    const { uploadId, skillId, versionId } = reserved.json;
    const files = [{ path: "SKILL.md", data: draft.skillMd }];
    if (draft.script) files.push({ path: "scripts/run.sh", data: draft.script, executable: true });
    const archive = buildBundle({
      skillId, versionId, bundleName: draft.bundleName, description: draft.description,
      skills: [{ id: `sk_${draft.skillName.replace(/-/g, "_")}`, name: draft.skillName, description: draft.description, files }],
    });
    await this.#expect(this.#app("PUT", `/v1/synapse-lab/skills/uploads/${uploadId}/content`, { token, raw: archive }), 204, "번들 업로드");
    const finalized = await this.#expect(this.#app("POST", `/v1/synapse-lab/skills/uploads/${uploadId}/finalize`, {
      token, body: { archiveSha256: sha256Hex(archive), compressedBytes: archive.length, ...(draft.releaseNotes ? { releaseNotes: draft.releaseNotes } : {}) },
    }), 200, "업로드 완료");
    if (approve) {
      const detail = await this.#adminOk("GET", `/skills/${skillId}`, "스킬 상세");
      const version = detail.versions.find((v) => v.id === versionId);
      await this.#expect(this.admin.request("POST", `/skills/${skillId}/versions/${versionId}/approve`, { version: version.version }), 200, "공유 승인");
    }
    return { ...finalized.json, skillId };
  }

  async #app(method, path, { token, body, raw, address } = {}) {
    const headers = {};
    if (address) headers["X-Forwarded-For"] = address;
    if (token) headers.Authorization = `Bearer ${token}`;
    if (raw) headers["Content-Type"] = "application/octet-stream";
    else if (body !== undefined) headers["Content-Type"] = "application/json";
    const res = await fetch(`${this.origin}${path}`, { method, headers, body: raw ?? (body === undefined ? undefined : JSON.stringify(body)) });
    const text = await res.text();
    let json; try { json = JSON.parse(text); } catch { /* 본문 없음 */ }
    return { status: res.status, json, text };
  }

  async #adminOk(method, path, what) {
    return (await this.#expect(this.admin.request(method, path), 200, what)).json;
  }

  async #expect(promise, status, what) {
    const r = await promise;
    if (r.status !== status) {
      const code = r.json?.code ? ` ${r.json.code}` : "";
      throw new Error(`${what} 실패: ${r.status}${code}${r.json?.message ? ` (${r.json.message})` : ""}`);
    }
    return r;
  }
}

const personLine = (d) => `${d.loginId} (${d.name}, ${d.department ?? "부서 없음"})`;

function personPreview(d) {
  return [
    { label: "아이디", value: d.loginId, mono: true },
    { label: "비밀번호", value: DUMMY_PASSWORD, mono: true },
    { label: "이름", value: d.name },
    { label: "부서", value: d.department ?? "(비움)" },
    { label: "이메일", value: d.email, mono: true },
    { label: "전화번호", value: d.phone, mono: true },
    { label: "사용 목적", value: d.purpose },
    ...(d.rejectReason ? [{ label: "반려 사유", value: d.rejectReason }] : []),
  ];
}

function skillPreview(d) {
  return [
    { label: "소유자", value: d.owner, mono: true },
    { label: "번들 이름", value: d.bundleName, mono: true },
    { label: "스킬 이름", value: d.skillName, mono: true },
    { label: "설명", value: d.description },
    { label: "공유 요청 메모", value: d.releaseNotes ?? "(없음)" },
    { label: "SKILL.md", value: d.skillMd, mono: true },
    { label: "scripts/run.sh", value: d.script ?? "(없음)", mono: Boolean(d.script) },
  ];
}

function contributionPreview(d) {
  return [
    { label: "스킬", value: d.bundleName, mono: true },
    { label: "소유자", value: `${d.skillOwner}${d.policy === "open" ? "" : " (보낼 때 기여 허용으로 바꿈)"}`, mono: true },
    { label: "기여자", value: d.owner, mono: true },
    { label: "기준 버전", value: `v${d.baseVersionNumber ?? "?"} (${d.baseVersionId})`, mono: true },
    { label: "설명", value: d.releaseNotes },
    { label: "SKILL.md", value: d.skillMd, mono: true },
    { label: "scripts/run.sh", value: d.script ?? "(없음)", mono: Boolean(d.script) },
  ];
}

function accountDeletionPreview(d) {
  return [
    { label: "신청하는 사람", value: `${d.name}(${d.loginId})`, mono: true },
    { label: "사유", value: d.reason },
  ];
}

function deletionPreview(d) {
  return [
    { label: "스킬", value: d.skillName, mono: true },
    { label: "요청하는 사람", value: `${d.owner} (소유자)`, mono: true },
    { label: "사유", value: d.reason },
  ];
}
