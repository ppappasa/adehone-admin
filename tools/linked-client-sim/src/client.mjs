// 연계 버전 클라이언트의 메인 프로세스 역할. docs/client-integration-auth.md의 규칙을 구현한다.
//  - 토큰은 이 객체의 메모리에만 둔다(화면에 주지 않는다).
//  - 갱신은 한 번에 하나만 보낸다(7.2), 401 처리는 8장 절차를 따른다.
//  - 모든 메서드는 {status, code, details, json, net} 형태의 결과를 돌려준다. status 0은 연결 실패다.
import crypto from "node:crypto";
import { NetworkError } from "./transport.mjs";
import { sleep } from "./util.mjs";

const REFRESH_LEAD_MS = 60_000; // 만료 약 1분 전에 갱신(7.2의 6번)
const REFRESH_RETRY_WINDOW_MS = 60_000; // 응답을 잃으면 60초 안에 같은 토큰으로 재전송(7.2의 3번)

export class LinkedClient {
  /**
   * @param {{transport:object, clock?:()=>number, label?:string}} options
   */
  constructor({ transport, clock = () => Date.now(), label = "client" }) {
    this.transport = transport;
    this.clock = clock;
    this.label = label;
    this.state = this.#emptyState();
    this.signupAttempt = null; // {bodyJson, key}: 응답을 잃은 제출을 같은 키로 다시 보내기 위해 둔다
    this.events = []; // 클라이언트가 한 판단(로그아웃, 철회 처리 등)의 기록
    this.online = true;
    this.nextCheckSeconds = 60;
    this._refreshing = null;
  }

  #emptyState() {
    return { phase: "loggedOut", session: null, loginId: null, changeToken: null, notice: null };
  }

  #event(text) {
    this.events.push({ t: this.clock(), text });
    if (this.events.length > 100) this.events.shift();
  }

  // ---- 낮은 수준 호출 -------------------------------------------------------

  async call(method, path, { body, bearer, headers = {}, raw, binary } = {}) {
    const h = { ...headers };
    if (bearer) h.Authorization = `Bearer ${bearer}`;
    try {
      const res = await this.transport.send({ method, path, headers: h, body, raw, binary });
      if (res.status < 500) this.online = true;
      return { status: res.status, code: res.json?.code ?? null, details: res.json?.details ?? null, json: res.json, text: res.text, bytes: res.bytes ?? null, headers: res.headers, retryAfter: res.headers["retry-after"] ?? null, net: false };
    } catch (err) {
      if (!(err instanceof NetworkError)) throw err;
      this.online = false;
      return { status: 0, code: "network_error", details: null, json: null, text: err.message, net: true, injected: err.injected };
    }
  }

  // ---- 가입 -----------------------------------------------------------------

  signupSettings() { return this.call("GET", "/v1/synapse-lab/signup-settings"); }

  /** 같은 본문을 다시 제출하면(응답 유실 등) 같은 Idempotency-Key를 쓴다(5.2). */
  async signup(values) {
    const bodyJson = JSON.stringify(values);
    if (this.signupAttempt?.bodyJson !== bodyJson) this.signupAttempt = { bodyJson, key: crypto.randomUUID() };
    const res = await this.call("POST", "/v1/synapse-lab/signups", { body: values, headers: { "Idempotency-Key": this.signupAttempt.key } });
    if (res.status > 0 && res.status < 500) this.signupAttempt = null; // 서버가 확정한 응답이면 키를 버린다
    return res;
  }

  resubmit(values) { return this.call("POST", "/v1/synapse-lab/signups/resubmit", { body: values }); }

  // ---- 로그인과 비밀번호 -----------------------------------------------------

  async login(loginId, password) {
    const res = await this.call("POST", "/v1/synapse-lab/auth/login", { body: { loginId, password } });
    if (res.status === 200) return this.#adopt(res, loginId);
    if (res.status === 403 && res.code === "password_change_required") {
      this.state = { ...this.#emptyState(), phase: "passwordChange", loginId, changeToken: res.details?.changeToken ?? null };
      this.#event("임시 비밀번호: 비밀번호 변경이 필요합니다");
      return { ...res, next: "changePassword" };
    }
    if (res.status === 403 && res.code === "account_revoked") this.state.notice = "승인이 철회된 계정입니다";
    return res;
  }

  /** 강제 변경(changeToken)이면 changeToken으로, 아니면 현재 액세스 토큰으로 보낸다(6.2). */
  async changePassword(currentPassword, newPassword) {
    const body = { currentPassword, newPassword };
    if (this.state.phase === "passwordChange") {
      const res = await this.call("POST", "/v1/synapse-lab/auth/password", { body, bearer: this.state.changeToken });
      if (res.status === 200) return this.#adopt(res, this.state.loginId);
      if (res.code === "invalid_change_token") { this.state = this.#emptyState(); this.#event("변경 토큰이 거부되어 로그인부터 다시 합니다"); }
      return res; // invalid_credentials는 세션 종료가 아니다
    }
    const res = await this.authed("POST", "/v1/synapse-lab/auth/password", body);
    if (res.status === 200) return this.#adopt(res, this.state.loginId);
    return res;
  }

  /** 로그인·비밀번호 변경 응답을 받아들인다. */
  #adopt(res, loginId) {
    this.state = { phase: "active", session: res.json.session, loginId, changeToken: null, notice: null };
    this.#event(`로그인: ${loginId}`);
    return res;
  }

  // ---- 세션 -----------------------------------------------------------------

  /** 갱신은 프로세스를 통틀어 한 번에 하나만 보낸다. 기다리던 호출은 같은 결과를 쓴다. */
  refresh() {
    this._refreshing ??= this.#doRefresh().finally(() => { this._refreshing = null; });
    return this._refreshing;
  }

  async #doRefresh() {
    const stale = this.state.session;
    if (!stale) return { ok: false, outcome: "no_session" };
    const started = this.clock();
    let res;
    for (let attempt = 0; attempt < 3; attempt++) {
      res = await this.call("POST", "/v1/synapse-lab/auth/refresh", { body: { refreshToken: stale.refreshToken } });
      // 응답을 잃었으면 60초 안에 같은 토큰으로 다시 보낸다. 서버가 같은 후속 토큰을 돌려준다.
      if (res.status === 0 && this.clock() - started < REFRESH_RETRY_WINDOW_MS) { await sleep(150); continue; }
      break;
    }
    if (res.status === 200) {
      this.state.session = res.json.session; // 새 쌍을 저장한 뒤에야 이전 값이 사라진다
      this.#event("토큰 갱신");
      return { ok: true, outcome: "refreshed" };
    }
    if (res.status === 401) return { ok: false, outcome: "rejected", res };
    return { ok: false, outcome: "unreachable", res }; // 5xx, 연결 실패: 로그아웃하지 않는다
  }

  /**
   * 보호된 요청(8장). body는 값이거나 (state)=>값(갱신 뒤 refreshToken을 다시 읽어야 할 때).
   * 만료 약 1분 전이면 먼저 갱신한다. options: {headers, raw, binary}(스킬 업로드·내려받기).
   */
  async authed(method, path, body, options = {}) {
    if (!this.state.session) return { status: 0, code: "not_logged_in", net: false, json: null, text: "로그인 상태가 아닙니다" };
    if (this.state.session.expiresAt - this.clock() < REFRESH_LEAD_MS) {
      const pre = await this.refresh();
      if (!pre.ok && pre.outcome === "rejected") return this.#afterRefreshRejected(method, path, body, this.state.session?.accessToken);
    }
    const used = this.state.session?.accessToken;
    if (!used) return { status: 0, code: "not_logged_in", net: false, json: null, text: "로그인 상태가 아닙니다" };
    let res = await this.#send(method, path, body, used, options);

    if (res.status === 401 && res.code === "session_revoked") {
      if (this.state.session && this.state.session.accessToken !== used) {
        return this.#send(method, path, body, this.state.session.accessToken, options); // 다른 호출이 이미 갱신했다
      }
      const r = await this.refresh();
      if (r.ok) return this.#send(method, path, body, this.state.session.accessToken, options);
      if (r.outcome === "unreachable") return { ...res, offline: true }; // 로그아웃하지 않는다
      return this.#afterRefreshRejected(method, path, body, used, res);
    }
    if (res.status === 403 && res.code === "account_revoked") this.#onRevoked();
    return res;
  }

  /** 갱신이 401이면 갖고 있던 액세스 토큰으로 session/status를 한 번 부른다(8장). */
  async #afterRefreshRejected(method, path, body, usedToken, original) {
    const st = await this.call("POST", "/v1/synapse-lab/session/status", { bearer: usedToken });
    if (st.status === 403 && st.code === "account_revoked") { this.#onRevoked(); return st; }
    if (st.status === 200) return original ?? st; // 세션은 살아 있다. 호출한 쪽이 판단하게 둔다
    if (st.status === 401) { this.#endSession("세션이 종료되어 로그인 화면으로 돌아갑니다"); return st; }
    return st; // 5xx, 연결 실패
  }

  #send(method, path, body, token, { headers, raw, binary } = {}) {
    const value = typeof body === "function" ? body(this.state) : body;
    return this.call(method, path, { body: value, bearer: token, headers, raw, binary });
  }

  async sessionStatus() {
    const res = await this.authed("POST", "/v1/synapse-lab/session/status");
    if (res.status === 200 && res.json.nextCheckSeconds) this.nextCheckSeconds = res.json.nextCheckSeconds;
    return res;
  }

  me() { return this.authed("GET", "/v1/synapse-lab/me"); }

  // ---- 계정 폐기 신청(ADR-0027) -----------------------------------------------
  // 신청해도 승인 전까지 계정을 그대로 쓴다. 승인되면 계정이 삭제되어 다음 호출이나 상태 확인에서 세션이 끝난다.

  deletionRequest() { return this.authed("GET", "/v1/synapse-lab/me/deletion-request"); }

  requestDeletion(reason) {
    return this.authed("POST", "/v1/synapse-lab/me/deletion-request", { reason });
  }

  /** 가장 최근 신청을 조회해 대기 중이면 취소한다. */
  async withdrawDeletion() {
    const latest = await this.deletionRequest();
    const request = latest.status === 200 ? latest.json?.request : null;
    if (!request) return latest.status === 200 ? { ...latest, code: "no_request", text: "폐기 신청이 없습니다" } : latest;
    return this.authed("DELETE", `/v1/synapse-lab/me/deletion-request/${encodeURIComponent(request.id)}`);
  }

  async logout() {
    // 서버 호출이 실패해도 로컬 정보는 지운다(7.5)
    const res = await this.authed("POST", "/v1/synapse-lab/auth/logout", (s) => ({ refreshToken: s.session?.refreshToken }));
    this.#endSession("로그아웃");
    return res;
  }

  // ---- 판단 -----------------------------------------------------------------

  #onRevoked() {
    this.state = { ...this.#emptyState(), phase: "revoked", notice: "승인이 철회되었습니다" };
    this.#event("승인 철회: 세션을 지우고 캐시한 스킬·아티팩트 내용을 삭제합니다(이 도구는 캐시하지 않음)");
  }

  #endSession(why) {
    this.state = this.#emptyState();
    this.#event(why);
  }

  /** 화면에 줄 수 있는 요약. 토큰은 들어 있지 않다. */
  snapshot() {
    const s = this.state;
    return {
      label: this.label,
      phase: s.phase,
      notice: s.notice,
      loginId: s.loginId,
      hasChangeToken: Boolean(s.changeToken),
      session: s.session ? { accessTokenLength: s.session.accessToken.length, expiresAt: s.session.expiresAt } : null,
      online: this.online,
      nextCheckSeconds: this.nextCheckSeconds,
      events: this.events.slice(-12),
    };
  }

  reset() {
    this.state = this.#emptyState();
    this.signupAttempt = null;
    this.#event("클라이언트 초기화");
  }
}
