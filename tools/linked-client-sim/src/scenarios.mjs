// 시나리오 실행기. docs/client-integration-auth.md 13장의 인수 시험과 알려진 서버 결함(12장)을 확인한다.
// 각 시나리오는 새 사용자를 만들어 쓰므로 순서와 무관하게 실행된다.
import { LinkedClient } from "./client.mjs";
import { verifyLease } from "./lease.mjs";
import { Transport, TraceLog, newFaults } from "./transport.mjs";
import { randomSuffix } from "./util.mjs";

const PASSWORD = "Sunrise-Harbor-42";

class Check extends Error {}

export function createContext({ admin, adminApi }) {
  const trace = new TraceLog();
  const ctx = {
    admin, adminApi, trace,
    form: null,
    newClient(label = "client", { clock } = {}) {
      const faults = newFaults();
      const transport = new Transport({ origin: admin.origin, trace, faults, who: label });
      const client = new LinkedClient({ config: admin.lease, transport, clock, label, deviceName: `Simulator ${label}` });
      client.faults = faults;
      return client;
    },
    async loadForm() { return (ctx.form ??= (await ctx.newClient("form").signupForm()).json); },
    async signupValues(over = {}) {
      const form = await ctx.loadForm();
      return {
        loginId: `u${randomSuffix()}.sim`, password: PASSWORD, name: "시험 사용자",
        departmentId: form.departments[0].id, purpose: "연동 시험에 사용합니다",
        termsVersion: form.termsVersion, ...over,
      };
    },
    /** 가입하고(선택: 승인하고) 로그인한 클라이언트를 돌려준다. */
    async provision({ approve = true, login = true, label = "client" } = {}) {
      const client = ctx.newClient(label);
      const values = await ctx.signupValues();
      expect(await client.signup(values), 202, null, "가입");
      if (approve) expect(await adminApi.act(values.loginId, "approve"), 200, null, "승인");
      if (approve && login) expect(await client.login(values.loginId, PASSWORD), 200, null, "로그인");
      return { client, loginId: values.loginId, values };
    },
    /** 이 사용자의 세션을 모두 만료시킨다(임시 DB에서만). */
    expireAccessTokens(loginId) {
      admin.sqlite(`update app_sessions set expires_at='1' where revoked_at is null and user_id=(select id from users where login_id='${loginId}')`);
    },
    refreshCalls: (afterId) => trace.count((e) => e.path === "/v1/adehone/auth/refresh", afterId),
  };
  return ctx;
}

export function expect(res, status, code, what = "응답") {
  const got = `${res.status}${res.code ? " " + res.code : ""}`;
  if (res.status !== status || (code && res.code !== code)) {
    throw new Check(`${what}: ${status}${code ? " " + code : ""} 기대, 실제 ${got}`);
  }
}
const ok = (cond, msg) => { if (!cond) throw new Check(msg); };

// 시나리오 한 건: {id, spec, title, known?, run(ctx) → 메모 문자열}. known이 있으면 실패해도 "알려진 결함"으로 본다.
export const scenarios = [
  {
    id: "S01", spec: "13-1", title: "승인 전에는 토큰이 없고 대기·반려·재신청이 이어진다",
    async run(ctx) {
      const { client, loginId, values } = await ctx.provision({ approve: false });
      let r = await client.login(loginId, PASSWORD);
      expect(r, 403, "account_pending", "승인 전 로그인");
      ok(!client.state.session && !r.json?.session, "승인 전에 토큰이 발급됨");
      r = await client.login(loginId, "wrong-password-x");
      expect(r, 401, "invalid_credentials", "틀린 비밀번호(상태 비노출)");
      expect(await ctx.adminApi.act(loginId, "reject", { reason: "부서 확인 필요" }), 200, null, "반려");
      r = await client.login(loginId, PASSWORD);
      expect(r, 403, "account_rejected", "반려 로그인");
      ok(r.details?.reason === "부서 확인 필요", "반려 사유가 details.reason에 없음");
      const form = await ctx.loadForm();
      r = await client.resubmit({ loginId, currentPassword: PASSWORD, name: values.name, departmentId: form.departments[0].id, purpose: "재신청합니다. 부서를 확인했습니다", termsVersion: form.termsVersion });
      expect(r, 202, null, "재신청");
      expect(await client.login(loginId, PASSWORD), 403, "account_pending", "재신청 뒤 대기");
      expect(await ctx.adminApi.act(loginId, "approve"), 200, null, "승인");
      expect(await client.login(loginId, PASSWORD), 200, null, "승인 뒤 로그인");
      ok(client.gate().allowed, "승인 뒤 게이트가 열리지 않음");
      return "대기 403, 반려 403+사유, 재신청 202, 승인 뒤 200";
    },
  },
  {
    id: "S02", spec: "13-2", title: "가입 응답을 잃고 다시 제출해도 신청은 하나다",
    async run(ctx) {
      const client = ctx.newClient();
      const values = await ctx.signupValues();
      client.faults.rules.push({ kind: "drop", match: "/v1/adehone/signups", remaining: 1 });
      const first = await client.signup(values);
      ok(first.net, "응답 유실이 주입되지 않음");
      const second = await client.signup(values); // 같은 본문: 같은 Idempotency-Key
      expect(second, 202, null, "재제출");
      const count = await ctx.adminApi.countUsers(values.loginId);
      ok(count === 1, `신청이 ${count}건`);
      return "유실 후 재제출 202, 신청 1건";
    },
  },
  {
    id: "S03", spec: "13-3", title: "임시 비밀번호로 로그인하면 강제 변경을 거쳐 들어간다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      const reset = await ctx.adminApi.resetPassword(loginId);
      expect(reset, 200, null, "비밀번호 초기화");
      const temp = reset.json.temporaryPassword;
      const other = ctx.newClient("device-2");
      expect(await other.login(loginId, PASSWORD), 401, "invalid_credentials", "초기화 뒤 기존 비밀번호");
      const r = await other.login(loginId, temp);
      expect(r, 403, "password_change_required", "임시 비밀번호 로그인");
      ok(other.state.phase === "passwordChange" && !other.state.session, "변경 전에 세션이 생김");
      expect(await other.changePassword("bad-bad-bad-bad", "Meadow-Lantern-77"), 401, "invalid_credentials", "틀린 현재 비밀번호");
      ok(other.state.phase === "passwordChange", "invalid_credentials로 변경 단계가 풀림");
      expect(await other.changePassword(temp, "Meadow-Lantern-77"), 200, null, "강제 변경");
      ok(other.state.phase === "active" && other.gate().allowed, "변경 뒤 작업 화면에 못 들어감");
      const stale = await client.me();
      ok(stale.status === 401 || stale.status === 403, "초기화 전 세션이 살아 있음");
      return "403 password_change_required → 변경 200 → active, 이전 세션 종료";
    },
  },
  {
    id: "S04", spec: "13-4", title: "액세스 토큰이 만료되어도 로그아웃하지 않고 갱신한다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      const before = client.state.session.accessToken;
      const mark = ctx.trace.lastId;
      ctx.expireAccessTokens(loginId);
      client.state.session.expiresAt = client.clock() + 10 * 60_000; // 클라이언트는 만료를 모르는 상황(미리 갱신하지 않음)
      expect(await client.me(), 200, null, "만료 뒤 /me");
      ok(client.state.phase === "active", "로그아웃됨");
      ok(client.state.session.accessToken !== before, "토큰이 바뀌지 않음");
      ok(ctx.refreshCalls(mark) === 1, `갱신 호출 ${ctx.refreshCalls(mark)}회`);
      return "401 session_revoked → refresh 1회 → 재시도 200, active 유지";
    },
  },
  {
    id: "S05", spec: "13-5", title: "여러 요청이 동시에 만료를 만나도 갱신은 한 번이다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      const mark = ctx.trace.lastId;
      ctx.expireAccessTokens(loginId);
      client.state.session.expiresAt = client.clock() + 10 * 60_000;
      const results = await Promise.all(Array.from({ length: 8 }, () => client.me()));
      ok(results.every((r) => r.status === 200), `실패한 요청이 있음: ${results.map((r) => r.status).join(",")}`);
      const refreshes = ctx.refreshCalls(mark);
      ok(refreshes === 1, `갱신 호출 ${refreshes}회`);
      return "8건 동시 요청 모두 200, 갱신 1회";
    },
  },
  {
    id: "S06", spec: "13-6", title: "갱신 응답을 잃고 60초 안에 다시 보내도 세션이 유지된다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      const mark = ctx.trace.lastId;
      ctx.expireAccessTokens(loginId);
      client.state.session.expiresAt = client.clock() + 10 * 60_000;
      client.faults.rules.push({ kind: "drop", match: "/auth/refresh", remaining: 1 });
      expect(await client.me(), 200, null, "응답 유실 뒤 /me");
      ok(client.state.phase === "active", "세션이 끊김");
      ok(ctx.refreshCalls(mark) === 2, `갱신 호출 ${ctx.refreshCalls(mark)}회(유실 1 + 재전송 1 기대)`);
      expect(await client.me(), 200, null, "새 토큰으로 /me");
      return "유실된 갱신을 같은 토큰으로 재전송 → 같은 후속 토큰, 세션 유지";
    },
  },
  {
    id: "S07", spec: "13-7", title: "철회하면 클라이언트가 잠기고 재승인 뒤에는 다시 로그인해야 한다",
    async run(ctx) {
      const a = await ctx.provision({ label: "via-api" });
      const b = await ctx.provision({ label: "via-status" });
      for (const p of [a, b]) expect(await ctx.adminApi.act(p.loginId, "revoke", { reason: "참여 종료" }), 200, null, "철회");
      // a: 보호된 API를 부르면 401 → 갱신 401 → status 403(8장 절차)로 철회를 알게 된다
      await a.client.me();
      ok(a.client.state.phase === "revoked", `8장 절차 뒤 상태 ${a.client.state.phase}`);
      // b: 주기 점검(session/status)이 403 account_revoked
      expect(await b.client.sessionStatus(), 403, "account_revoked", "session/status");
      for (const p of [a, b]) {
        ok(p.client.state.phase === "revoked" && !p.client.state.session && !p.client.state.lease, "세션·허가증이 남음");
        ok(!p.client.gate().allowed, "철회 뒤 게이트가 열려 있음");
        expect(await p.client.login(p.loginId, PASSWORD), 403, "account_revoked", "철회 뒤 로그인");
      }
      expect(await ctx.adminApi.act(a.loginId, "reinstate"), 200, null, "재승인");
      expect(await a.client.login(a.loginId, PASSWORD), 200, null, "재승인 뒤 로그인");
      ok(a.client.gate().allowed, "재로그인 뒤 게이트가 닫혀 있음");
      return "me()와 status() 두 경로 모두 revoked로 잠김, 재승인 뒤 새 로그인";
    },
  },
  {
    id: "S08", spec: "13-8", title: "서버가 끊기면 허가증이 유효한 동안만 쓰고, 시계를 되돌려도 연장되지 않는다",
    async run(ctx) {
      let skewMs = 0;
      const client = ctx.newClient("offline-client", { clock: () => Date.now() + skewMs });
      const values = await ctx.signupValues();
      expect(await client.signup(values), 202, null, "가입");
      expect(await ctx.adminApi.act(values.loginId, "approve"), 200, null, "승인");
      expect(await client.login(values.loginId, PASSWORD), 200, null, "로그인");
      client.faults.offline = true;
      const st = await client.sessionStatus();
      ok(st.status === 0, "오프라인이 주입되지 않음");
      ok(client.state.phase === "active", "연결 실패로 로그아웃됨");
      let gate = client.gate();
      ok(gate.allowed && gate.mode === "offline", `오프라인 허용 안 됨: ${JSON.stringify(gate)}`);
      skewMs = 25 * 3600_000; // 허가증 유효 시간(기본 24시간)을 넘김
      gate = client.gate();
      ok(!gate.allowed && gate.reason === "lease_expired", `만료 뒤에도 허용됨: ${JSON.stringify(gate)}`);
      skewMs = -30 * 60_000; // 마지막 서버 시각보다 PC 시계를 뒤로 돌림
      gate = client.gate();
      ok(!gate.allowed && gate.reason === "lease_clock_rollback", `시계를 되돌리자 허용됨: ${JSON.stringify(gate)}`);
      skewMs = 0;
      client.faults.offline = false;
      expect(await client.sessionStatus(), 200, null, "복구 뒤 status");
      ok(client.gate().mode === "online", "복구 뒤 온라인으로 돌아오지 않음");
      return "오프라인 허용 → 만료 시 차단 → 시계 되돌림 차단 → 복구";
    },
  },
  {
    id: "S09", spec: "13-9", title: "서명·serverId·kid·사용자·기기가 다른 허가증을 거부한다",
    async run(ctx) {
      const a = await ctx.provision({ label: "a" });
      const b = await ctx.provision({ label: "b" });
      const lease = a.client.state.lease;
      const base = { config: ctx.admin.lease, userId: a.client.state.user.id, deviceId: a.client.state.deviceId, nowMs: Date.now() };
      ok(verifyLease(lease, base).ok, "정상 허가증이 거부됨");
      const cases = [
        ["서명 변조", { ...lease, signatureB64: (lease.signatureB64[0] === "A" ? "B" : "A") + lease.signatureB64.slice(1) }, base, "bad_signature"],
        ["payload 변조", { ...lease, payloadB64: Buffer.from(Buffer.from(lease.payloadB64, "base64").toString().replace('"v":1', '"v":2')).toString("base64") }, base, "bad_signature"],
        ["serverId 다름", lease, { ...base, config: { ...base.config, serverId: "srv_other" } }, "server_mismatch"],
        ["kid 다름", lease, { ...base, config: { ...base.config, kid: "lk_other" } }, "kid_mismatch"],
        ["다른 사용자의 허가증", b.client.state.lease, base, "user_mismatch"],
        ["다른 기기", lease, { ...base, deviceId: "dev_other" }, "device_mismatch"],
        ["만료", lease, { ...base, nowMs: Date.now() + 25 * 3600_000 }, "expired"],
        ["형식 오류", { payloadB64: "!!", signatureB64: "!!" }, base, "malformed"],
      ];
      for (const [name, l, opts, reason] of cases) {
        const r = verifyLease(l, opts);
        ok(!r.ok && r.reason === reason, `${name}: ${reason} 기대, 실제 ${JSON.stringify(r)}`);
      }
      // 서버가 보낸 허가증이 변조되면 로그인 자체를 취소해야 한다
      const c = ctx.newClient("tampered");
      c.faults.tamperLease = true;
      const r = await c.login(a.loginId, PASSWORD);
      ok(r.code === "lease_invalid" && c.state.phase === "loggedOut", "변조된 허가증으로 로그인됨");
      return `${cases.length}가지 변조 거부, 변조 응답은 로그인 취소`;
    },
  },
  {
    id: "S10", spec: "13-10", title: "로그아웃과 사용자 전환 뒤 이전 사용자의 세션이 남지 않는다",
    async run(ctx) {
      const a = await ctx.provision({ label: "shared-pc" });
      const b = await ctx.provision({ approve: true, login: false, label: "unused" });
      const oldRefresh = a.client.state.session.refreshToken;
      expect(await a.client.logout(), 204, null, "로그아웃");
      ok(a.client.state.phase === "loggedOut" && !a.client.state.session && !a.client.state.lease, "로그아웃 뒤 상태가 남음");
      const stale = await ctx.newClient("probe").call("POST", "/v1/adehone/auth/refresh", { body: { refreshToken: oldRefresh } });
      expect(stale, 401, "session_revoked", "로그아웃한 refresh 토큰");
      expect(await a.client.login(b.loginId, PASSWORD), 200, null, "다른 사용자 로그인");
      ok(a.client.state.user.loginId === b.loginId, "이전 사용자가 남음");
      // 서버를 거치지 않는 로그아웃: 호출이 실패해도 로컬 정보는 지운다
      a.client.faults.offline = true;
      await a.client.logout();
      ok(a.client.state.phase === "loggedOut" && !a.client.state.session, "오프라인 로그아웃 뒤 상태가 남음");
      return "로그아웃 204, 이전 refresh 401, 전환 시 이전 사용자 없음, 오프라인 로그아웃도 로컬 삭제";
    },
  },
  {
    id: "S11", spec: "6.1", title: "연속 5회 실패하면 잠기고 맞는 비밀번호도 429다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision({ login: false });
      let last;
      for (let i = 0; i < 5; i++) last = await client.login(loginId, "wrong-password-x");
      ok(last.status === 429 || last.status === 401, `5회째 응답 ${last.status}`);
      const locked = await client.login(loginId, PASSWORD);
      expect(locked, 429, "too_many_attempts", "잠금 중 올바른 비밀번호");
      ok(Number(locked.details?.retryAfterSeconds) > 0, "retryAfterSeconds가 없음");
      expect(await ctx.adminApi.unlock(loginId), 200, null, "잠금 해제");
      expect(await client.login(loginId, PASSWORD), 200, null, "해제 뒤 로그인");
      return `잠금 429(retryAfterSeconds=${locked.details.retryAfterSeconds}), 관리자 해제 뒤 200`;
    },
  },
  {
    id: "S12", spec: "5.2", title: "가입 입력 검증 오류가 코드별로 구분된다",
    async run(ctx) {
      const c = ctx.newClient();
      const v = await ctx.signupValues();
      let r = await c.signup({ ...v, loginId: "1ab" });
      expect(r, 400, "validation_error", "아이디 형식"); ok(r.details?.field === "loginId", "details.field가 loginId가 아님");
      expect(await c.signup({ ...v, password: "short" }), 400, "validation_error", "짧은 비밀번호");
      expect(await c.signup({ ...v, password: `xx-${v.loginId}-2026` }), 400, "validation_error", "비밀번호에 아이디 포함");
      expect(await c.signup({ ...v, purpose: "짧음" }), 400, "validation_error", "짧은 사용 목적");
      expect(await c.signup({ ...v, departmentId: "dep_none" }), 400, "invalid_department", "없는 부서");
      expect(await c.signup({ ...v, termsVersion: "old" }), 400, "terms_version_mismatch", "이전 약관");
      expect(await c.signup(v), 202, null, "정상 가입");
      expect(await c.signup({ ...v, name: "다른 이름" }), 409, "login_id_unavailable", "중복 아이디");
      const garbage = await c.call("POST", "/v1/adehone/signups", { raw: "{" });
      ok(garbage.status === 400 && !garbage.json, `깨진 JSON: ${garbage.status}, 일반 텍스트 오류 기대`);
      const wrongType = await c.call("POST", "/v1/adehone/signups", { raw: "{}", headers: { "Content-Type": "text/plain" } });
      ok(wrongType.status === 415, `Content-Type 오류: ${wrongType.status}`);
      return "validation_error(field), invalid_department, terms_version_mismatch, 409, 일반 텍스트 400/415 구분";
    },
  },
  {
    id: "S13", spec: "5.1", title: "가입 접수를 중지하면 새 가입은 막히고 로그인은 영향이 없다",
    async run(ctx) {
      const { client } = await ctx.provision();
      const c = ctx.newClient();
      const values = await ctx.signupValues();
      expect(await ctx.adminApi.updateSettings({ signupEnabled: false }), 200, null, "접수 중지");
      try {
        ok((await c.signupForm()).json.signupEnabled === false, "signup-form이 중지를 알리지 않음");
        expect(await c.signup(values), 403, "signup_disabled", "중지 중 가입");
        expect(await client.me(), 200, null, "기존 사용자 요청");
      } finally {
        await ctx.adminApi.updateSettings({ signupEnabled: true });
      }
      expect(await c.signup(values), 202, null, "재개 뒤 가입");
      return "signupEnabled=false, 403 signup_disabled, 기존 세션 영향 없음";
    },
  },
  {
    id: "S14", spec: "6.2", title: "로그인 상태에서 비밀번호를 바꾸면 다른 기기의 세션이 끝난다",
    async run(ctx) {
      const { client: a, loginId } = await ctx.provision({ label: "pc-1" });
      const b = ctx.newClient("pc-2");
      expect(await b.login(loginId, PASSWORD), 200, null, "두 번째 기기 로그인");
      expect(await a.changePassword(PASSWORD, "Meadow-Lantern-77"), 200, null, "비밀번호 변경");
      ok(a.state.phase === "active" && a.gate().allowed, "변경한 기기가 로그인 상태를 잃음");
      await b.me();
      ok(b.state.phase === "loggedOut", `다른 기기 상태 ${b.state.phase}`);
      expect(await ctx.newClient("old-pw").login(loginId, PASSWORD), 401, "invalid_credentials", "이전 비밀번호");
      return "변경한 기기는 새 세션, 다른 기기는 8장 절차로 로그인 화면";
    },
  },

  {
    id: "S15", spec: "7.3", title: "스킬 사용 권한을 끄면 스킬 API만 막히고 로그아웃되지 않으며 켜면 곧바로 복구된다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      ok(client.state.user.skillAccess === true, "로그인 응답의 skillAccess가 true가 아님");
      expect(await client.authed("GET", "/v1/adehone/skills"), 200, null, "기본 상태의 스킬 목록");

      const bad = await ctx.adminApi.setSkillAccess(loginId, false);
      ok(bad.status === 400 && bad.json?.code === "validation_error", `사유 없이 끄기: 400 validation_error 기대, 실제 ${bad.status} ${bad.json?.code ?? ""}`);
      expect(await ctx.adminApi.setSkillAccess(loginId, false, "스킬 반출 의심"), 200, null, "끄기");

      for (const [method, path] of [["GET", "/v1/adehone/skills"], ["GET", "/v1/adehone/skills/none"], ["GET", "/v1/adehone/skill-shares/none"]]) {
        expect(await client.authed(method, path), 403, "skill_access_denied", `${method} ${path}`);
      }
      ok(client.state.phase === "active" && client.gate().allowed, "skill_access_denied로 로그아웃되거나 게이트가 닫힘");
      expect(await client.me(), 200, null, "/me");
      expect(await client.authed("GET", "/v1/adehone/artifacts"), 200, null, "아티팩트 목록");

      const status = await client.sessionStatus();
      expect(status, 200, null, "session/status");
      ok(status.json.user.skillAccess === false && client.state.user.skillAccess === false, "session/status가 skillAccess=false를 알리지 않음");

      expect(await ctx.adminApi.setSkillAccess(loginId, true), 200, null, "켜기");
      expect(await client.authed("GET", "/v1/adehone/skills"), 200, null, "켠 뒤의 스킬 목록");
      ok((await client.sessionStatus()).json.user.skillAccess === true, "켠 뒤 session/status의 skillAccess가 true가 아님");
      return "끄기 → 스킬 API 403 skill_access_denied, 세션·게이트·아티팩트 유지, status로 통지 → 켜기 → 복구";
    },
  },

  // ---- 서버의 알려진 결함(12장). 고쳐지면 통과로 바뀐다 ----------------------------------------
  {
    id: "K1", spec: "12-1", known: "결함 #1", title: "같은 refresh 토큰으로 동시에 갱신해도 받은 토큰은 모두 쓸 수 있다",
    async run(ctx) {
      let dead = 0, total = 0;
      for (let round = 0; round < 3; round++) {
        const { client } = await ctx.provision({ label: `race-${round}` });
        const raw = ctx.newClient("race-raw");
        const token = client.state.session.refreshToken;
        const many = await Promise.all(Array.from({ length: 6 }, () => raw.call("POST", "/v1/adehone/auth/refresh", { body: { refreshToken: token } })));
        for (const m of many.filter((x) => x.status === 200)) {
          total += 1;
          const me = await raw.call("GET", "/v1/adehone/me", { bearer: m.json.session.accessToken });
          if (me.status !== 200) dead += 1;
        }
      }
      ok(dead === 0, `200 응답 ${total}건 중 쓸 수 없는 토큰 ${dead}건`);
      return `200 응답 ${total}건 모두 사용 가능`;
    },
  },
  {
    id: "K2", spec: "12-2", known: "결함 #2", title: "로그인 상태의 비밀번호 변경도 현재 비밀번호 오입력 횟수를 센다",
    async run(ctx) {
      const { client } = await ctx.provision();
      const codes = [];
      for (let i = 0; i < 8; i++) codes.push((await client.changePassword("wrong-current-pw", "Whatever-Pass-99")).code);
      ok(codes.includes("too_many_attempts"), `8회 오입력이 모두 ${[...new Set(codes)].join(",")}이고 잠기지 않음`);
      return "오입력 누적 뒤 429";
    },
  },
  {
    id: "K4", spec: "12-4", known: "결함 #4", title: "재신청도 없는 부서를 400 invalid_department로 거부한다",
    async run(ctx) {
      const { client, loginId, values } = await ctx.provision({ approve: false });
      expect(await ctx.adminApi.act(loginId, "reject", { reason: "시험" }), 200, null, "반려");
      const form = await ctx.loadForm();
      const r = await client.resubmit({ loginId, currentPassword: PASSWORD, name: values.name, departmentId: "dep_none", purpose: "재신청합니다. 부서를 바꿉니다", termsVersion: form.termsVersion });
      expect(r, 400, "invalid_department", "없는 부서로 재신청");
      return "400 invalid_department";
    },
  },
];

/** @returns {Promise<{id,spec,title,status:"pass"|"fail"|"known"|"fixed",detail:string,ms:number}[]>} */
export async function runScenarios(ctx, { only = null, onResult = () => {}, strictKnown = false } = {}) {
  const results = [];
  for (const sc of scenarios) {
    if (only && !only.includes(sc.id)) continue;
    const started = Date.now();
    let status, detail;
    try {
      detail = await sc.run(ctx);
      status = sc.known ? "fixed" : "pass";
    } catch (err) {
      detail = err instanceof Check ? err.message : `예외: ${err.stack ?? err}`;
      status = sc.known && err instanceof Check && !strictKnown ? "known" : "fail";
    }
    const result = { id: sc.id, spec: sc.spec, title: sc.title, known: sc.known ?? null, status, detail, ms: Date.now() - started };
    results.push(result);
    onResult(result);
  }
  return results;
}
