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
  constructor({ transport, clock = () => Date.now(), label = "client", autoRegisterDevice = false }) {
    this.transport = transport;
    this.clock = clock;
    this.label = label;
    this.state = this.#emptyState();
    this.signupAttempt = null; // {bodyJson, key}: 응답을 잃은 제출을 같은 키로 다시 보내기 위해 둔다
    this.events = []; // 클라이언트가 한 판단(로그아웃, 철회 처리 등)의 기록
    this.online = true;
    this.nextCheckSeconds = 60;
    this._refreshing = null;
    this.deviceId = null; // 기기 ID(ADR-0049, ADR-0050). 이 PC의 비밀이라 로그아웃해도 남기고 화면에 주지 않는다.
    // true면 "이 PC를 등록합니다" 창에서 곧바로 등록하는 사용자처럼 동작한다(시나리오용). 화면의 클라이언트는 끈다.
    this.autoRegisterDevice = autoRegisterDevice;
  }

  #emptyState() {
    return { phase: "loggedOut", session: null, loginId: null, changeToken: null, registrationToken: null, mismatch: null, notice: null };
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

  // ---- 비밀번호·아이디 찾기(웹 페이지가 하는 일; 앱 숫자 확인, 이슈 #83) -----------------

  recoveryPassword(loginId, name) { return this.call("POST", "/v1/synapse-lab/recovery/password", { body: { loginId, name } }); }
  recoveryLoginId(name, department = null) { return this.call("POST", "/v1/synapse-lab/recovery/login-id", { body: department ? { name, department } : { name } }); }
  /** 관리자에게 도움을 요청한다(ADR-0044 결정 6). 맞는 계정이 있든 없든 같은 202다. */
  adminRequestPassword(loginId, name) { return this.call("POST", "/v1/synapse-lab/recovery/password/admin-request", { body: { loginId, name } }); }
  adminRequestLoginId(name, department = null) { return this.call("POST", "/v1/synapse-lab/recovery/login-id/admin-request", { body: department ? { name, department } : { name } }); }
  /** `challenge`는 위 두 호출 응답의 `json.challenge`다. */
  confirmRecoveryPassword(challenge) { return this.call("POST", "/v1/synapse-lab/recovery/password/confirm", { body: { challengeId: challenge.id, secret: challenge.secret } }); }
  confirmRecoveryLoginId(challenge) { return this.call("POST", "/v1/synapse-lab/recovery/login-id/confirm", { body: { challengeId: challenge.id, secret: challenge.secret } }); }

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
    // 기기 ID를 함께 보낸다(ADR-0050). 서버가 기기 확인을 끈 동안에는 무시한다.
    const res = await this.call("POST", "/v1/synapse-lab/auth/login", { body: { loginId, password, deviceId: this.ensureDeviceId() } });
    if (res.status === 200) return this.#adopt(res, loginId);
    if (res.status === 403 && res.code === "password_change_required") {
      this.state = { ...this.#emptyState(), phase: "passwordChange", loginId, changeToken: res.details?.changeToken ?? null };
      this.#event("임시 비밀번호: 비밀번호 변경이 필요합니다");
      return { ...res, next: "changePassword" };
    }
    if (res.status === 403 && res.code === "device_registration_required") {
      this.state = { ...this.#emptyState(), phase: "registerDevice", loginId, registrationToken: res.details?.registrationToken ?? null };
      this.#event("기기 등록 필요: 이 PC를 등록하는 창을 띄웁니다");
      if (this.autoRegisterDevice) return this.#asSignIn(await this.registerThisPc(`${this.label} PC`));
      return { ...res, next: "registerDevice" };
    }
    if (res.status === 403 && res.code === "device_mismatch") {
      this.state = { ...this.#emptyState(), phase: "deviceMismatch", loginId, registrationToken: res.details?.registrationToken ?? null, mismatch: { deviceName: res.details?.deviceName ?? null, registeredAt: res.details?.registeredAt ?? null, resetRequest: res.details?.resetRequest ?? null } };
      this.#event("다른 PC가 등록된 계정입니다");
      return { ...res, next: "deviceMismatch" };
    }
    if (res.status === 403 && res.code === "account_revoked") this.state.notice = "승인이 철회된 계정입니다";
    return res;
  }

  /** 등록 창에서 이 PC를 등록하면 곧바로 로그인된다(201, 같은 ID를 다시 보내면 200). */
  async registerThisPc(deviceName) {
    const token = this.state.registrationToken;
    const loginId = this.state.loginId;
    const res = await this.call("POST", "/v1/synapse-lab/auth/device", { body: { registrationToken: token, deviceId: this.ensureDeviceId(), deviceName } });
    if (res.status === 200 || res.status === 201) return this.#adopt(res, loginId);
    if (res.status === 401 && res.code === "invalid_registration_token") { this.state = this.#emptyState(); this.#event("등록 토큰이 거부되어 로그인부터 다시 합니다"); }
    return res;
  }

  /** "기존 PC를 쓸 수 없음": 관리자에게 기기 초기화를 요청한다. 토큰은 한 번만 쓴다. */
  async requestDeviceReset(reason) {
    const res = await this.call("POST", "/v1/synapse-lab/auth/device/reset-request", { body: { registrationToken: this.state.registrationToken, reason } });
    if (res.status === 202 || (res.status === 401 && res.code === "invalid_registration_token")) { this.state = { ...this.#emptyState(), loginId: this.state.loginId }; }
    return res;
  }

  /** 자동 등록 모드에서 로그인 결과를 시나리오가 기대하는 200으로 맞춘다. */
  #asSignIn(res) { return res.status === 201 ? { ...res, status: 200 } : res; }

  /** 강제 변경(changeToken)이면 changeToken으로, 아니면 현재 액세스 토큰으로 보낸다(6.2). */
  async changePassword(currentPassword, newPassword) {
    const body = { currentPassword, newPassword };
    if (this.state.phase === "passwordChange") {
      const loginId = this.state.loginId;
      const res = await this.call("POST", "/v1/synapse-lab/auth/password", { body, bearer: this.state.changeToken });
      if (res.status === 200) return this.#adopt(res, loginId);
      if (res.status === 204) {
        // 기기 등록이 필수인 동안에는 세션을 주지 않는다. 새 비밀번호로 다시 로그인하면 기기 확인을 거친다(ADR-0050).
        this.state = { ...this.#emptyState(), notice: "비밀번호를 바꿨습니다. 다시 로그인하세요" };
        this.#event("비밀번호 변경 완료: 다시 로그인합니다");
        if (this.autoRegisterDevice) return this.login(loginId, newPassword);
        return { ...res, next: "login" };
      }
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
      res = await this.call("POST", "/v1/synapse-lab/auth/refresh", { body: { refreshToken: stale.refreshToken, deviceId: this.ensureDeviceId() } });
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
    // 이 PC가 등록된 기기가 아니거나 기기가 지워졌다. 서버는 토큰을 돌리지 않는다. 로그인부터 다시 한다(ADR-0050).
    if (res.status === 403 && (res.code === "device_mismatch" || res.code === "device_registration_required")) return { ok: false, outcome: "device_rejected", res };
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
      if (!pre.ok && pre.outcome === "device_rejected") return this.#onDeviceRejected(pre.res);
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
      if (r.outcome === "device_rejected") return this.#onDeviceRejected(r.res);
      return this.#afterRefreshRejected(method, path, body, used, res);
    }
    if (res.status === 403 && res.code === "account_revoked") this.#onRevoked();
    return res;
  }

  #onDeviceRejected(res) {
    this.#endSession("기기 확인이 거절되어 로그인 화면으로 돌아갑니다");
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

  // ---- 2차 인증 기기(ADR-0049) -------------------------------------------------
  // 기기 ID는 클라이언트가 만든 무작위 32바이트(URL-safe base64, 43자)다. 서버는 해시만 저장하고,
  // 같은 계정에 다른 ID를 등록하면 409로 거절한다. 규격 7.7.

  /** 이 PC의 기기 ID. 없으면 만든다(실제 클라이언트는 OS 보안 저장소에 둔다). */
  ensureDeviceId() { return (this.deviceId ??= crypto.randomBytes(32).toString("base64url")); }

  twoFactorDevice() { return this.authed("GET", "/v1/synapse-lab/two-factor/device"); }

  /**
   * 기기 등록이 필수가 아닌 동안(관리자가 끈 때) 설정에서 현재 비밀번호를 다시 받아 이 PC를 등록한다.
   * 필수인 동안에는 로그인 창에서 등록한다(registerThisPc). 같은 ID로 다시 보내면 200이다.
   */
  registerTwoFactorDevice(deviceName, currentPassword) {
    return this.authed("POST", "/v1/synapse-lab/two-factor/device", { deviceId: this.ensureDeviceId(), deviceName, currentPassword });
  }

  /** 등록한 기기 ID로 해제한다. 성공하면 이 PC의 ID는 버린다. */
  async releaseTwoFactorDevice() {
    const res = await this.authed("POST", "/v1/synapse-lab/two-factor/device/release", { deviceId: this.ensureDeviceId() });
    if (res.status === 204) { this.deviceId = null; this.#endSession("기기를 해제했습니다. 서버가 이 계정의 세션을 모두 끝냈습니다"); }
    return res;
  }

  /**
   * 등록된 기기가 자기 계정에 접수된 기기 초기화 요청을 철회한다("내가 요청하지 않았다").
   * 등록된 기기의 ID를 보내야 하므로 비밀번호만 아는 쪽은 할 수 없다. 규격 7.7.
   */
  withdrawDeviceReset(deviceId = this.ensureDeviceId()) {
    return this.authed("POST", "/v1/synapse-lab/two-factor/device/reset-request/withdraw", { deviceId });
  }

  twoFactorChallenges() { return this.authed("GET", "/v1/synapse-lab/two-factor/challenges"); }

  /** 웹에 보이는 4자리 숫자를 입력해 승인한다. 앞자리 0도 글자 그대로 보낸다. */
  approveTwoFactor(challengeId, code) {
    return this.authed("POST", `/v1/synapse-lab/two-factor/challenges/${encodeURIComponent(challengeId)}/approve`, { deviceId: this.ensureDeviceId(), code: String(code) });
  }

  denyTwoFactor(challengeId) {
    return this.authed("POST", `/v1/synapse-lab/two-factor/challenges/${encodeURIComponent(challengeId)}/deny`, { deviceId: this.ensureDeviceId() });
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
      hasRegistrationToken: Boolean(s.registrationToken),
      mismatch: s.mismatch,
      session: s.session ? { accessTokenLength: s.session.accessToken.length, expiresAt: s.session.expiresAt } : null,
      online: this.online,
      hasDeviceId: Boolean(this.deviceId),
      nextCheckSeconds: this.nextCheckSeconds,
      events: this.events.slice(-12),
    };
  }

  /** 등록 창이나 "등록된 PC가 아님" 화면을 닫고 로그인 화면으로 돌아간다. 기기 ID는 그대로 둔다. */
  cancelSignIn() {
    this.state = this.#emptyState();
    this.#event("로그인 화면으로 돌아갔습니다");
  }

  reset() {
    this.state = this.#emptyState();
    this.signupAttempt = null;
    this.deviceId = null; // 다시 설치한 PC처럼 기기 ID도 잃는다
    this.#event("클라이언트 초기화");
  }
}
