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

  async settings() { return (await this.request("GET", "/settings")).json; }
  async updateSettings(patch) { return this.request("PUT", "/settings", { ...(await this.settings()), ...patch }); }
}
