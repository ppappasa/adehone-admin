// 시험용 관리자 서버를 조작하는 도구(승인·반려·철회·설정). 클라이언트 흐름과 별개로 쓴다.
export class AdminApi {
  constructor(origin, loginId, password) {
    this.origin = origin.replace(/\/+$/, "");
    this.loginId = loginId;
    this.password = password;
    this.cookie = null;
    this.csrf = null;
  }

  async login() {
    const res = await fetch(`${this.origin}/admin/api/auth/login`, {
      method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ loginId: this.loginId, password: this.password }),
    });
    if (!res.ok) throw new Error(`관리자 로그인 실패: ${res.status}`);
    this.cookie = res.headers.get("set-cookie").split(";")[0];
    this.csrf = (await res.json()).csrfToken;
  }

  async request(method, path, body, retried = false) {
    if (!this.cookie) await this.login();
    const headers = { Cookie: this.cookie };
    if (body !== undefined) headers["Content-Type"] = "application/json";
    if (method !== "GET") headers["X-CSRF-Token"] = this.csrf;
    const res = await fetch(`${this.origin}/admin/api${path}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
    if (res.status === 401 && !retried) { this.cookie = null; return this.request(method, path, body, true); } // 관리자 쿠키는 30분 뒤 만료된다
    const text = await res.text();
    let json; try { json = JSON.parse(text); } catch { /* 본문 없음 */ }
    return { status: res.status, json, text };
  }

  async findUser(loginId) {
    const res = await this.request("GET", `/users?q=${encodeURIComponent(loginId)}`);
    return res.json?.items?.find((u) => u.loginId === loginId) ?? null;
  }

  async countUsers(loginId) {
    const res = await this.request("GET", `/users?q=${encodeURIComponent(loginId)}`);
    return res.json?.items?.filter((u) => u.loginId === loginId).length ?? 0;
  }

  /** approve, reject, revoke, reinstate 등 version이 필요한 상태 전환 */
  async act(loginId, what, body = {}) {
    const user = await this.findUser(loginId);
    if (!user) throw new Error(`사용자 없음: ${loginId}`);
    return this.request("POST", `/users/${user.id}/${what}`, { version: user.version, ...body });
  }

  async resetPassword(loginId) {
    const user = await this.findUser(loginId);
    return this.request("POST", `/users/${user.id}/password-reset`, {});
  }

  /** 스킬 사용 권한을 끄거나 켠다. 끌 때는 사유가 필요하다. */
  async setSkillAccess(loginId, allowed, reason) {
    const user = await this.findUser(loginId);
    if (!user) throw new Error(`사용자 없음: ${loginId}`);
    return this.request("POST", `/users/${user.id}/skill-access`, {
      version: user.version,
      allowed,
      ...(reason ? { reason } : {}),
    });
  }

  async unlock(loginId) {
    const user = await this.findUser(loginId);
    return this.request("POST", `/users/${user.id}/unlock`, {});
  }

  /** 최근 재인증(5분)이 필요한 동작 앞에 부른다. */
  reauth() { return this.request("POST", "/auth/reauth", { password: this.password }); }

  // ---- 스킬(docs/skill-registry-design.md 9.2) -------------------------------

  async skillDetail(skillId) { return (await this.request("GET", `/skills/${skillId}`)).json; }

  async #versionLock(skillId, versionId) {
    const detail = await this.skillDetail(skillId);
    const version = detail?.versions?.find((v) => v.id === versionId);
    if (!version) throw new Error(`스킬 버전 없음: ${skillId}/${versionId}`);
    return version.version;
  }

  /** approve, reject(사유), block(사유), unblock */
  async versionAction(skillId, versionId, what, reason) {
    const version = await this.#versionLock(skillId, versionId);
    return this.request("POST", `/skills/${skillId}/versions/${versionId}/${what}`, { version, ...(reason ? { reason } : {}) });
  }

  /** 관리자 직접 폐기(재인증, 사유 필수). */
  async deleteSkill(skillId, reason) {
    const re = await this.reauth();
    if (re.status !== 204) return re;
    const detail = await this.skillDetail(skillId);
    return this.request("DELETE", `/skills/${skillId}`, { version: detail.skill.version, reason });
  }

  async skillQueue() { return (await this.request("GET", "/approvals/skills")).json?.items ?? []; }

  async deletionQueue() { return (await this.request("GET", "/approvals/skill-deletions")).json?.items ?? []; }

  /** 폐기 요청 승인(재인증 필요, 사유 선택) 또는 반려(사유 필수). */
  async decideDeletion(skillId, requestId, what, reason) {
    const item = (await this.deletionQueue()).find((i) => i.id === requestId);
    if (!item) throw new Error(`대기 중인 폐기 요청 없음: ${requestId}`);
    if (what === "approve") {
      const re = await this.reauth();
      if (re.status !== 204) return re;
    }
    return this.request("POST", `/skills/${skillId}/deletion-requests/${requestId}/${what}`, { version: item.version, ...(reason ? { reason } : {}) });
  }

  async userDeletionQueue() { return (await this.request("GET", "/approvals/user-deletions")).json?.items ?? []; }

  /** 계정 폐기 신청 승인(재인증 필요, 소유물은 폐기) 또는 반려(사유 필수). ADR-0027. */
  async decideUserDeletion(requestId, what, reason) {
    const item = (await this.userDeletionQueue()).find((i) => i.id === requestId);
    if (!item) throw new Error(`대기 중인 계정 폐기 신청 없음: ${requestId}`);
    const path = `/users/${item.userId}/deletion-requests/${requestId}/${what}`;
    if (what === "approve") {
      const re = await this.reauth();
      if (re.status !== 204) return re;
      return this.request("POST", path, { version: item.version, assetDisposition: "dispose", ...(reason ? { reason } : {}) });
    }
    return this.request("POST", path, { version: item.version, ...(reason ? { reason } : {}) });
  }

  /** 2차 인증 방법 설정(ADR-0049). 끌 때는 사유와 최근 재인증이 필요하다. */
  async twoFactorSettings() { return (await this.request("GET", "/settings/two-factor")).json; }
  async setTwoFactor(enabled, reason) {
    const re = await this.reauth();
    if (re.status !== 204) return re;
    const current = await this.twoFactorSettings();
    return this.request("PUT", "/settings/two-factor", {
      version: current.version,
      methods: current.methods.map((m) => ({ method: m.method, enabled })),
      ...(reason ? { reason } : {}),
    });
  }

  /** 기기 등록 필수(ADR-0050 결정 9)를 켜거나 끈다. 끌 때는 사유와 최근 재인증이 필요하다. */
  async setDeviceRequired(required, reason) {
    const re = await this.reauth();
    if (re.status !== 204) return re;
    const current = await this.twoFactorSettings();
    return this.request("PUT", "/settings/two-factor", {
      version: current.version,
      methods: current.methods.map((m) => ({ method: m.method, enabled: m.enabled })),
      deviceRequired: required,
      ...(reason !== undefined && reason !== null ? { reason } : {}),
    });
  }

  /** 대기 중인 기기 초기화 요청 중 이 계정의 것. */
  async deviceResetRequest(loginId) {
    const res = await this.request("GET", `/users/device-reset-requests?q=${encodeURIComponent(loginId)}`);
    return res.json?.items?.find((i) => i.loginId === loginId) ?? null;
  }

  /** approve(최근 재인증) 또는 reject(사유 필수). */
  async decideDeviceReset(loginId, what, reason) {
    const item = await this.deviceResetRequest(loginId);
    if (!item) throw new Error(`대기 중인 기기 초기화 요청 없음: ${loginId}`);
    if (what === "approve") {
      const re = await this.reauth();
      if (re.status !== 204) return re;
    }
    return this.request("POST", `/users/device-reset-requests/${item.id}/${what}`, { version: item.version, ...(reason !== undefined ? { reason } : {}) });
  }

  /** 대기 중인 찾기 요청(관리자 중개) 중 이 계정의 것. 접수는 응답 뒤에 이뤄지므로 잠깐 기다린다. */
  async recoveryRequest(loginId, { wait = true } = {}) {
    for (let i = 0; i < (wait ? 40 : 1); i += 1) {
      const res = await this.request("GET", `/users/recovery-requests?q=${encodeURIComponent(loginId)}`);
      const item = res.json?.items?.find((x) => x.loginId === loginId) ?? null;
      if (item) return item;
      await new Promise((resolve) => setTimeout(resolve, 50));
    }
    return null;
  }

  /** approve(최근 재인증, 임시 비밀번호나 아이디가 응답에 한 번 담긴다) 또는 reject(사유 필수). */
  async decideRecovery(loginId, what, reason) {
    const item = await this.recoveryRequest(loginId);
    if (!item) throw new Error(`대기 중인 찾기 요청 없음: ${loginId}`);
    if (what === "approve") {
      const re = await this.reauth();
      if (re.status !== 204) return re;
    }
    return this.request("POST", `/users/recovery-requests/${item.id}/${what}`, { version: item.version, ...(reason !== undefined ? { reason } : {}) });
  }

  /** 계정의 등록 기기를 지운다(사유 필수, 최근 재인증). */
  async resetTwoFactorDevice(loginId, reason) {
    const user = await this.findUser(loginId);
    if (!user) throw new Error(`사용자 없음: ${loginId}`);
    const re = await this.reauth();
    if (re.status !== 204) return re;
    return this.request("POST", `/users/${user.id}/two-factor/reset`, { reason });
  }

  async userDetail(loginId) {
    const user = await this.findUser(loginId);
    return user ? (await this.request("GET", `/users/${user.id}`)).json : null;
  }

  async settings() { return (await this.request("GET", "/settings")).json; }
  async updateSettings(patch) { return this.request("PUT", "/settings", { ...(await this.settings()), ...patch }); }
}
