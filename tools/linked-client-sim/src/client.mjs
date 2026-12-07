// 연계 버전 클라이언트의 메인 프로세스 역할. docs/client-integration-auth.md의 규칙을 구현한다.
//  - 토큰은 이 객체의 메모리에만 둔다(화면에 주지 않는다).
//  - 갱신은 한 번에 하나만 보낸다(7.2), 401 처리는 8장 절차를 따른다.
//  - 모든 메서드는 {status, code, details, json, net} 형태의 결과를 돌려준다. status 0은 연결 실패다.
import crypto from "node:crypto";
import { verifyLease } from "./lease.mjs";
import { NetworkError } from "./transport.mjs";
import { b64, sleep } from "./util.mjs";

const REFRESH_LEAD_MS = 60_000; // 만료 약 1분 전에 갱신(7.2의 6번)
const REFRESH_RETRY_WINDOW_MS = 60_000; // 응답을 잃으면 60초 안에 같은 토큰으로 재전송(7.2의 3번)

function newDevice(name, appVersion) {
  const { publicKey } = crypto.generateKeyPairSync("x25519"); // 개인키는 이 도구에서 쓰지 않는다
  const x = publicKey.export({ format: "jwk" }).x;
  return { name, os: "macOS (simulator)", appVersion, publicKey: b64(Buffer.from(x, "base64url")) };
}

export class LinkedClient {
  /**
   * @param {{config:{serverId:string,kid:string,publicKey:string}, transport:object,
   *          clock?:()=>number, appVersion?:string, deviceName?:string, label?:string}} options
   */
  constructor({ config, transport, clock = () => Date.now(), appVersion = "1.0.0", deviceName = "Linked Client Simulator", label = "client" }) {
    this.config = { ...config };
    this.transport = transport;
    this.clock = clock;
    this.appVersion = appVersion;
    this.label = label;
    this.device = newDevice(deviceName, appVersion);
    this.state = this.#emptyState();
    this.signupAttempt = null; // {bodyJson, key}: 응답을 잃은 제출을 같은 키로 다시 보내기 위해 둔다
    this.events = []; // 클라이언트가 한 판단(로그아웃, 철회 처리 등)의 기록
    this.online = true;
    this.nextCheckSeconds = 60;
    this.lastServerTimeMs = 0;
    this._refreshing = null;
  }

  #emptyState() {
    return { phase: "loggedOut", session: null, user: null, deviceId: null, lease: null, changeToken: null, notice: null };
  }

  #event(text) {
    this.events.push({ t: this.clock(), text });
    if (this.events.length > 100) this.events.shift();
  }

  // ---- 낮은 수준 호출 -------------------------------------------------------

  async call(method, path, { body, bearer, headers = {}, raw } = {}) {
    const h = { ...headers };
    if (bearer) h.Authorization = `Bearer ${bearer}`;
    try {
      const res = await this.transport.send({ method, path, headers: h, body, raw });
      this.#noteServerTime(res);
      if (res.status < 500) this.online = true;
      return { status: res.status, code: res.json?.code ?? null, details: res.json?.details ?? null, json: res.json, text: res.text, retryAfter: res.headers["retry-after"] ?? null, net: false };
    } catch (err) {
      if (!(err instanceof NetworkError)) throw err;
      this.online = false;
      return { status: 0, code: "network_error", details: null, json: null, text: err.message, net: true, injected: err.injected };
    }
  }

  #noteServerTime(res) {
    const date = res.headers?.date ? Date.parse(res.headers.date) : NaN;
    if (!Number.isNaN(date)) this.lastServerTimeMs = Math.max(this.lastServerTimeMs, date);
  }

  // ---- 가입 -----------------------------------------------------------------

  signupForm() { return this.call("GET", "/v1/adehone/signup-form"); }

  /** 같은 본문을 다시 제출하면(응답 유실 등) 같은 Idempotency-Key를 쓴다(5.2). */
  async signup(values) {
    const bodyJson = JSON.stringify(values);
    if (this.signupAttempt?.bodyJson !== bodyJson) this.signupAttempt = { bodyJson, key: crypto.randomUUID() };
    const res = await this.call("POST", "/v1/adehone/signups", { body: values, headers: { "Idempotency-Key": this.signupAttempt.key } });
    if (res.status > 0 && res.status < 500) this.signupAttempt = null; // 서버가 확정한 응답이면 키를 버린다
    return res;
  }

  resubmit(values) { return this.call("POST", "/v1/adehone/signups/resubmit", { body: values }); }

  // ---- 로그인과 비밀번호 -----------------------------------------------------

  async login(loginId, password) {
    const res = await this.call("POST", "/v1/adehone/auth/login", { body: { loginId, password, device: this.device } });
    if (res.status === 200) return this.#adopt(res);
    if (res.status === 403 && res.code === "password_change_required") {
      this.state = { ...this.#emptyState(), phase: "passwordChange", changeToken: res.details?.changeToken ?? null };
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
      const res = await this.call("POST", "/v1/adehone/auth/password", { body, bearer: this.state.changeToken });
      if (res.status === 200) return this.#adopt(res);
      if (res.code === "invalid_change_token") { this.state = this.#emptyState(); this.#event("변경 토큰이 거부되어 로그인부터 다시 합니다"); }
      return res; // invalid_credentials는 세션 종료가 아니다
    }
    const res = await this.authed("POST", "/v1/adehone/auth/password", body);
    if (res.status === 200) return this.#adopt(res);
    return res;
  }

  /** 로그인·비밀번호 변경 응답을 받아들인다. 허가증이 맞지 않으면 세션을 만들지 않는다. */
  async #adopt(res) {
    const { session, user, deviceId, lease } = res.json;
    // 만료는 보지 않는다. 유효 시간이 0이면 허가증이 발급 즉시 만료되어도 온라인 로그인은 성공해야 한다.
    const checked = verifyLease(lease, { config: this.config, userId: user.id, deviceId, nowMs: this.clock(), checkExpiry: false });
    if (!checked.ok) {
      this.#event(`허가증 검증 실패(${checked.reason}): 로그인을 취소합니다`);
      await this.call("POST", "/v1/adehone/auth/logout", { bearer: session.accessToken, body: { refreshToken: session.refreshToken } });
      this.state = this.#emptyState();
      return { ...res, status: 0, code: "lease_invalid", details: { reason: checked.reason }, json: null, net: false };
    }
    this.lastServerTimeMs = Math.max(this.lastServerTimeMs, checked.payload.issuedAt * 1000);
    this.state = { phase: "active", session, user, deviceId, lease, changeToken: null, notice: null };
    this.#event(`로그인: ${user.loginId} (${deviceId})`);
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
      res = await this.call("POST", "/v1/adehone/auth/refresh", { body: { refreshToken: stale.refreshToken } });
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
   * 만료 약 1분 전이면 먼저 갱신한다.
   */
  async authed(method, path, body) {
    if (!this.state.session) return { status: 0, code: "not_logged_in", net: false, json: null, text: "로그인 상태가 아닙니다" };
    if (this.state.session.expiresAt - this.clock() < REFRESH_LEAD_MS) {
      const pre = await this.refresh();
      if (!pre.ok && pre.outcome === "rejected") return this.#afterRefreshRejected(method, path, body, this.state.session?.accessToken);
    }
    const used = this.state.session?.accessToken;
    if (!used) return { status: 0, code: "not_logged_in", net: false, json: null, text: "로그인 상태가 아닙니다" };
    let res = await this.#send(method, path, body, used);

    if (res.status === 401 && res.code === "session_revoked") {
      if (this.state.session && this.state.session.accessToken !== used) {
        return this.#send(method, path, body, this.state.session.accessToken); // 다른 호출이 이미 갱신했다
      }
      const r = await this.refresh();
      if (r.ok) return this.#send(method, path, body, this.state.session.accessToken);
      if (r.outcome === "unreachable") return { ...res, offline: true }; // 로그아웃하지 않는다
      return this.#afterRefreshRejected(method, path, body, used, res);
    }
    if (res.status === 403 && res.code === "account_revoked") this.#onRevoked();
    return res;
  }

  /** 갱신이 401이면 갖고 있던 액세스 토큰으로 session/status를 한 번 부른다(8장). */
  async #afterRefreshRejected(method, path, body, usedToken, original) {
    const st = await this.call("POST", "/v1/adehone/session/status", { body: { appVersion: this.appVersion }, bearer: usedToken });
    if (st.status === 403 && st.code === "account_revoked") { this.#onRevoked(); return st; }
    if (st.status === 200) return original ?? st; // 세션은 살아 있다. 호출한 쪽이 판단하게 둔다
    if (st.status === 401) { this.#endSession("세션이 종료되어 로그인 화면으로 돌아갑니다"); return st; }
    return st; // 5xx, 연결 실패
  }

  #send(method, path, body, token) {
    const value = typeof body === "function" ? body(this.state) : body;
    return this.call(method, path, { body: value, bearer: token });
  }

  async sessionStatus() {
    const res = await this.authed("POST", "/v1/adehone/session/status", { appVersion: this.appVersion });
    if (res.status === 200) {
      const { user, lease, nextCheckSeconds } = res.json;
      const checked = verifyLease(lease, { config: this.config, userId: user.id, deviceId: this.state.deviceId, nowMs: this.clock(), checkExpiry: false });
      if (checked.ok) {
        this.state.user = user;
        this.state.lease = lease;
        this.lastServerTimeMs = Math.max(this.lastServerTimeMs, checked.payload.issuedAt * 1000);
      } else {
        this.#event(`session/status의 허가증이 거부됨(${checked.reason}): 기존 허가증을 유지합니다`);
      }
      if (nextCheckSeconds) this.nextCheckSeconds = nextCheckSeconds;
    }
    return res;
  }

  me() { return this.authed("GET", "/v1/adehone/me"); }

  async logout() {
    // 서버 호출이 실패해도 로컬 정보는 지운다(7.5)
    const res = await this.authed("POST", "/v1/adehone/auth/logout", (s) => ({ refreshToken: s.session?.refreshToken }));
    this.#endSession("로그아웃");
    return res;
  }

  // ---- 판단 -----------------------------------------------------------------

  #onRevoked() {
    this.state = { ...this.#emptyState(), phase: "revoked", notice: "승인이 철회되었습니다" };
    this.#event("승인 철회: 세션·허가증을 지우고 콘텐츠 키와 평문을 삭제합니다(이 도구에는 콘텐츠 키가 없음)");
  }

  #endSession(why) {
    this.state = this.#emptyState();
    this.#event(why);
  }

  /** 기능 실행 가능 여부. 온라인이면 허용, 오프라인이면 허가증이 유효한 동안만 허용한다(9장). */
  gate() {
    if (this.state.phase !== "active") return { allowed: false, mode: "locked", reason: this.state.phase };
    const checked = verifyLease(this.state.lease, {
      config: this.config, userId: this.state.user.id, deviceId: this.state.deviceId,
      nowMs: this.clock(), lastServerTimeMs: this.lastServerTimeMs,
    });
    // 온라인이면 만료·시계 문제는 온라인 확인으로 해소된다(곧 허가증을 갱신한다). 서명과 대상이 틀리면 온라인이어도 막는다.
    if (this.online && (checked.ok || checked.reason === "expired" || checked.reason === "clock_rollback")) {
      return { allowed: true, mode: "online", reason: null };
    }
    if (!checked.ok) return { allowed: false, mode: "locked", reason: `lease_${checked.reason}` };
    return { allowed: true, mode: "offline", reason: null, leaseRemainingSec: Math.max(0, checked.payload.expiresAt - Math.floor(this.clock() / 1000)) };
  }

  /** 화면에 줄 수 있는 요약. 토큰은 들어 있지 않다. */
  snapshot() {
    const s = this.state;
    const lease = s.lease ? verifyLease(s.lease, { config: this.config, userId: s.user?.id, deviceId: s.deviceId, nowMs: this.clock(), checkExpiry: false, skipBinding: false }) : null;
    return {
      label: this.label,
      phase: s.phase,
      notice: s.notice,
      user: s.user,
      deviceId: s.deviceId,
      devicePublicKey: this.device.publicKey,
      hasChangeToken: Boolean(s.changeToken),
      session: s.session ? { accessTokenLength: s.session.accessToken.length, expiresAt: s.session.expiresAt } : null,
      lease: lease?.ok ? { ...lease.payload, valid: true, expired: lease.expired } : lease ? { valid: false, reason: lease.reason } : null,
      online: this.online,
      nextCheckSeconds: this.nextCheckSeconds,
      lastServerTimeMs: this.lastServerTimeMs || null,
      gate: this.gate(),
      events: this.events.slice(-12),
      config: { serverId: this.config.serverId, kid: this.config.kid },
    };
  }

  reset() {
    this.state = this.#emptyState();
    this.signupAttempt = null;
    this.device = newDevice(this.device.name, this.appVersion);
    this.#event("클라이언트 초기화(새 기기 키)");
  }
}
