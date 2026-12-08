// 더미 데이터: 시험용 관리자 서버에 콘솔 메뉴별로 한 건씩 넣는다.
// 메뉴마다 먼저 무작위 내용을 "생성"해 보여 주고, 사람이 확인한 뒤 "전송"하면 그 내용 그대로 넣는다.
// 사람이 하는 것과 같은 API(가입, 관리자 승인·반려, 스킬 업로드, 공유 링크)를 쓰므로 암호화·감사 로그·처리 이력이 실제와 같다.
// 시뮬레이터가 띄운 임시 서버에서만 쓴다(sim-server가 확인한다). 더미 사용자는 아이디가 dummy. 으로 시작하고 비밀번호가 모두 같다.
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

/** 콘솔 메뉴와 같은 이름의 더미 데이터 메뉴. */
export const MENUS = [
  { id: "signup", label: "사용자 승인", description: "가입 신청을 넣습니다. 승인 대기로 두거나, 넣은 뒤 바로 반려할 수 있습니다." },
  { id: "skill-request", label: "스킬 승인", description: "승인된 더미 사용자가 스킬을 올려 공유를 요청합니다(승인 대기)." },
  { id: "user", label: "사용자", description: "가입 신청을 넣고 관리자가 승인한 사용자를 만듭니다." },
  { id: "skill", label: "스킬", description: "승인된 더미 사용자가 스킬을 올리고 관리자가 공유를 승인합니다." },
  { id: "share", label: "공유 링크", description: "공유 승인된 더미 스킬에 소유자가 공유 링크를 만듭니다." },
];

const pick = (list, random) => list[Math.floor(random() * list.length)];
const suffix = (random, n = 4) => Array.from({ length: n }, () => "abcdefghjkmnpqrstuvwxyz23456789"[Math.floor(random() * 31)]).join("");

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
      case "share": {
        const { sharable } = await this.#survey();
        if (!sharable.length) throw new Error("공유 승인된 더미 스킬이 없습니다. 먼저 '스킬' 메뉴에서 만드세요");
        const skill = pick(sharable, this.random);
        const draft = { skillId: skill.id, skillName: skill.name, owner: skill.ownerLoginId, expiresInHours: pick([null, 24, 168], this.random) };
        return { menu, draft, preview: sharePreview(draft) };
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
        const skillId = await this.#upload(draft, approve);
        const state = approve ? "공유 승인됨" : "승인 대기";
        return { menu, label, skillId, skillName: draft.bundleName, summary: `${draft.bundleName} (소유자 ${draft.owner}${draft.script ? ", 실행 스크립트 포함" : ""}), ${state}` };
      }
      case "share": {
        const token = await this.#login(draft.owner);
        const r = await this.#expect(this.#app("POST", `/v1/adehone/skills/${draft.skillId}/shares`, { token, body: { expiresInHours: draft.expiresInHours } }), 201, "공유 링크 생성");
        return { menu, label, shareId: r.json.id, skillName: draft.skillName, summary: `${draft.skillName}의 공유 링크 (${expiryText(draft.expiresInHours)})` };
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
    return {
      loginId: `${DUMMY_PREFIX}${suffix(this.random, 5)}`,
      name: pick(NAMES, this.random),
      department: pick(DEPARTMENTS, this.random),
      purpose: pick(PURPOSES, this.random),
    };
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
    const settings = await this.#app("GET", "/v1/adehone/signup-settings");
    if (!settings.json?.signupEnabled) throw new Error("가입 접수가 중지되어 있어 가입 신청을 넣을 수 없습니다");
    const body = {
      loginId: draft.loginId, password: DUMMY_PASSWORD, name: draft.name, purpose: draft.purpose,
      termsVersion: settings.json.termsVersion, ...(draft.department ? { department: draft.department } : {}),
    };
    await this.#expect(this.#app("POST", "/v1/adehone/signups", { body }), 202, "가입 신청");
  }

  async #login(loginId) {
    const r = await this.#expect(this.#app("POST", "/v1/adehone/auth/login", { body: { loginId, password: DUMMY_PASSWORD } }), 200, `${loginId} 로그인`);
    return r.json.session.accessToken;
  }

  async #upload(draft, approve) {
    const token = await this.#login(draft.owner);
    const reserved = await this.#expect(this.#app("POST", "/v1/adehone/skills/uploads", { token, body: { name: draft.bundleName } }), 201, "업로드 예약");
    const { uploadId, skillId, versionId } = reserved.json;
    const files = [{ path: "SKILL.md", data: draft.skillMd }];
    if (draft.script) files.push({ path: "scripts/run.sh", data: draft.script, executable: true });
    const archive = buildBundle({
      skillId, versionId, bundleName: draft.bundleName, description: draft.description,
      skills: [{ id: `sk_${draft.skillName.replace(/-/g, "_")}`, name: draft.skillName, description: draft.description, files }],
    });
    await this.#expect(this.#app("PUT", `/v1/adehone/skills/uploads/${uploadId}/content`, { token, raw: archive }), 204, "번들 업로드");
    await this.#expect(this.#app("POST", `/v1/adehone/skills/uploads/${uploadId}/finalize`, {
      token, body: { archiveSha256: sha256Hex(archive), compressedBytes: archive.length, ...(draft.releaseNotes ? { releaseNotes: draft.releaseNotes } : {}) },
    }), 200, "업로드 완료");
    if (approve) {
      const detail = await this.#adminOk("GET", `/skills/${skillId}`, "스킬 상세");
      const version = detail.versions.find((v) => v.id === versionId);
      await this.#expect(this.admin.request("POST", `/skills/${skillId}/versions/${versionId}/approve`, { version: version.version }), 200, "공유 승인");
    }
    return skillId;
  }

  async #app(method, path, { token, body, raw } = {}) {
    const headers = {};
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
const expiryText = (hours) => (!hours ? "만료 없음" : hours % 24 === 0 && hours > 24 ? `${hours / 24}일 뒤 만료` : `${hours}시간 뒤 만료`);

function personPreview(d) {
  return [
    { label: "아이디", value: d.loginId, mono: true },
    { label: "비밀번호", value: DUMMY_PASSWORD, mono: true },
    { label: "이름", value: d.name },
    { label: "부서", value: d.department ?? "(비움)" },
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

function sharePreview(d) {
  return [
    { label: "스킬", value: d.skillName, mono: true },
    { label: "만드는 사람", value: `${d.owner} (소유자)`, mono: true },
    { label: "만료", value: expiryText(d.expiresInHours) },
  ];
}
