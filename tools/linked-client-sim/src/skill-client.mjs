// 연계 클라이언트의 "Synapse Lab 스킬" 메뉴 동작(docs/skill-registry-design.md 4장, 10장)을 흉내 낸다.
// 로그인한 LinkedClient 위에서 돌며, 갱신·401/403 절차는 LinkedClient가 처리한다.
//  - 등록: 예약 → 발급받은 ID로 번들 생성 → 전송 → 확정. 예약과 확정은 Idempotency-Key를 쓴다(10.3).
//  - 설치: 내려받은 평문을 해시와 매니페스트로 검증하고 설치 영수증을 메모리에만 둔다.
//    설치 위치는 아직 정하지 않았으므로(14장 Q6) 파일을 쓰지 않는다.
import crypto from "node:crypto";
import { buildBundle, readManifest, sha256Hex } from "./bundle.mjs";

const SKILLS = "/v1/synapse-lab/skills";

/** 시험용 번들 한 개(스킬 하나, SKILL.md와 선택적 실행 스크립트). */
export function skillBundle({ skillId, versionId, name, script = null, note = "" }) {
  const slug = "sim-skill";
  const files = [{ path: "SKILL.md", data: `---\nname: ${slug}\ndescription: 시뮬레이터 스킬\n---\n# 시뮬레이터 스킬\n\n${note}\n` }];
  if (script) files.push({ path: "scripts/run.sh", data: script, executable: true });
  return buildBundle({
    skillId, versionId, bundleName: name, description: "시뮬레이터가 만든 스킬",
    skills: [{ id: "sk_sim_skill", name: slug, description: "시뮬레이터 스킬", files }],
  });
}

export class SkillClient {
  /** @param {import("./client.mjs").LinkedClient} client */
  constructor(client) {
    this.client = client;
    this.receipts = new Map(); // skillId → {skillId, versionId, archiveSha256, bundleName}
  }

  // ---- 등록과 기여(4.2, 4.3) ------------------------------------------------

  /** @param {{name:string, skillId?:string, baseVersionId?:string, contributionPolicy?:"owner_only"|"open"}} body */
  reserve(body, key = crypto.randomUUID()) {
    return this.client.authed("POST", `${SKILLS}/uploads`, body, { headers: { "Idempotency-Key": key } });
  }

  upload(uploadId, archive) {
    return this.client.authed("PUT", `${SKILLS}/uploads/${uploadId}/content`, undefined, { raw: archive });
  }

  finalize(uploadId, archive, { releaseNotes } = {}, key = crypto.randomUUID()) {
    const body = { archiveSha256: sha256Hex(archive), compressedBytes: archive.length, ...(releaseNotes ? { releaseNotes } : {}) };
    return this.client.authed("POST", `${SKILLS}/uploads/${uploadId}/finalize`, body, { headers: { "Idempotency-Key": key } });
  }

  /**
   * 예약부터 확정까지. 실패하면 그 단계의 응답을 돌려준다.
   * @returns {Promise<{step:"reserve"|"upload"|"finalize", res:object, reservation?:object, archive?:Buffer, finalizeKey?:string}>}
   */
  async publish({ name, skillId, baseVersionId, contributionPolicy, script = null, note = "", releaseNotes } = {}) {
    const reserved = await this.reserve({ name, ...(skillId ? { skillId } : {}), ...(baseVersionId ? { baseVersionId } : {}), ...(contributionPolicy ? { contributionPolicy } : {}) });
    if (reserved.status !== 201) return { step: "reserve", res: reserved };
    const reservation = reserved.json;
    const archive = skillBundle({ skillId: reservation.skillId, versionId: reservation.versionId, name, script, note });
    const sent = await this.upload(reservation.uploadId, archive);
    if (sent.status !== 204) return { step: "upload", res: sent, reservation, archive };
    const finalizeKey = crypto.randomUUID();
    const done = await this.finalize(reservation.uploadId, archive, { releaseNotes }, finalizeKey);
    return { step: "finalize", res: done, reservation, archive, finalizeKey };
  }

  setPolicy(skillId, contributionPolicy) {
    return this.client.authed("PATCH", `${SKILLS}/${skillId}/policy`, { contributionPolicy });
  }

  withdrawVersion(skillId, versionId) {
    return this.client.authed("POST", `${SKILLS}/${skillId}/versions/${versionId}/withdraw`);
  }

  // ---- 탐색과 설치(4.4) -----------------------------------------------------

  list({ q, sort, mine, cursor } = {}) {
    const params = new URLSearchParams();
    if (q) params.set("q", q);
    if (sort) params.set("sort", sort);
    if (mine) params.set("mine", "true");
    if (cursor) params.set("cursor", cursor);
    const query = params.toString();
    return this.client.authed("GET", `${SKILLS}${query ? `?${query}` : ""}`);
  }

  detail(skillId) { return this.client.authed("GET", `${SKILLS}/${skillId}`); }

  files(skillId, versionId) { return this.client.authed("GET", `${SKILLS}/${skillId}/versions/${versionId}/files`); }

  fileContent(skillId, versionId, path) {
    return this.client.authed("GET", `${SKILLS}/${skillId}/versions/${versionId}/files/content?path=${encodeURIComponent(path)}`);
  }

  download(skillId, versionId) {
    return this.client.authed("GET", `${SKILLS}/${skillId}/versions/${versionId}/content`, undefined, { binary: true });
  }

  /**
   * 내려받아 검증하고 설치 영수증을 남긴다. 검증에 실패하면 영수증을 남기지 않는다(12.2-3).
   * @returns {Promise<{ok:boolean, res:object, reason?:string, receipt?:object}>}
   */
  async install(skillId, versionId) {
    const res = await this.download(skillId, versionId);
    if (res.status !== 200 || !res.bytes) return { ok: false, res, reason: `내려받기 ${res.status}${res.code ? " " + res.code : ""}` };
    const declared = res.headers["x-skill-archive-sha256"];
    const actual = sha256Hex(res.bytes);
    if (declared !== actual) return { ok: false, res, reason: "X-Skill-Archive-Sha256과 내려받은 내용의 해시가 다름" };
    let manifest;
    try { manifest = readManifest(res.bytes); } catch { manifest = null; }
    if (!manifest) return { ok: false, res, reason: "매니페스트를 읽을 수 없음" };
    if (manifest.packageId !== skillId || manifest.versionId !== versionId) return { ok: false, res, reason: "매니페스트의 packageId·versionId가 요청과 다름" };
    const receipt = { skillId, versionId, archiveSha256: actual, bundleName: manifest.bundleName };
    this.receipts.set(skillId, receipt);
    return { ok: true, res, receipt };
  }

  // ---- 상태 동기화(4.5) ------------------------------------------------------

  status(items = [...this.receipts.values()].map(({ skillId, versionId }) => ({ skillId, versionId }))) {
    return this.client.authed("POST", `${SKILLS}/status`, { items });
  }

  // ---- 폐기 요청(4.6) --------------------------------------------------------

  requestDeletion(skillId, reason) {
    return this.client.authed("POST", `${SKILLS}/${skillId}/deletion-requests`, { reason });
  }

  withdrawDeletion(skillId, requestId) {
    return this.client.authed("DELETE", `${SKILLS}/${skillId}/deletion-requests/${requestId}`);
  }

  /**
   * 폐기를 요청할 수 있는 스킬, 즉 loginId가 소유한 스킬만 모은다(ADR-0018: 소유자만 요청).
   * `mine=true`는 버전을 올리기만 한 남의 스킬(기여)도 돌려주므로 소유자로 거른다. 다음 쪽이 있으면 이어서 읽는다.
   * @returns {Promise<{res:object, owned:object[], contributed:number}>} 실패하면 res가 그 응답이다.
   */
  async ownedSkills(loginId, maxPages = 20) {
    const items = [];
    let cursor; let res;
    for (let page = 0; page < maxPages; page++) {
      res = await this.list({ mine: true, cursor });
      if (res.status !== 200) return { res, owned: [], contributed: 0 };
      items.push(...(res.json?.items ?? []));
      cursor = res.json?.nextCursor;
      if (!cursor) break;
    }
    const owned = items.filter((s) => s.owner?.loginId === loginId);
    return { res, owned, contributed: items.length - owned.length };
  }

  /** 상세의 폐기 요청을 보고 대기 중이면 취소한다. 대기 중인 요청이 없으면 상세 응답에 그 사실을 담아 돌려준다. */
  async withdrawPendingDeletion(skillId) {
    const detail = await this.detail(skillId);
    if (detail.status !== 200) return detail;
    const request = detail.json?.deletionRequest;
    if (request?.status !== "PENDING") return { ...detail, code: "no_pending_request", text: "대기 중인 폐기 요청이 없습니다" };
    return this.withdrawDeletion(skillId, encodeURIComponent(request.id));
  }

  // ---- 알림(4.7) -------------------------------------------------------------

  notifications({ unread = false } = {}) {
    return this.client.authed("GET", `/v1/synapse-lab/notifications${unread ? "?unread=true" : ""}`);
  }

  markRead(ids) {
    return this.client.authed("POST", "/v1/synapse-lab/notifications/read", ids === "all" ? { all: true } : { ids });
  }

  /** session/status의 배지 수(unreadNotifications). */
  async unreadCount() {
    const res = await this.client.sessionStatus();
    return res.status === 200 ? res.json.unreadNotifications : null;
  }
}
