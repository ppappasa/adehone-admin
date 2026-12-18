// 시나리오 실행기. docs/client-integration-auth.md 11장의 인수 시험, 알려진 서버 결함(10장), 스킬 흐름(skill-scenarios.mjs)을 확인한다.
// 각 시나리오는 새 사용자를 만들어 쓰므로 순서와 무관하게 실행된다.
import { LinkedClient } from "./client.mjs";
import { Transport, TraceLog, newFaults } from "./transport.mjs";
import { randomSuffix, sleep } from "./util.mjs";
import { DUMMY_PASSWORD, DummySeeder } from "./dummy.mjs";
import { Check, expect, ok } from "./checks.mjs";
import { skillScenarios } from "./skill-scenarios.mjs";

export { expect };

const PASSWORD = "Sunrise-Harbor-42";

export function createContext({ admin, adminApi }) {
  const trace = new TraceLog();
  const ctx = {
    admin, adminApi, trace,
    form: null,
    newClient(label = "client", { clock } = {}) {
      const faults = newFaults();
      const transport = new Transport({ origin: admin.origin, trace, faults, who: label });
      // 시나리오의 클라이언트는 "이 PC를 등록합니다" 창에서 곧바로 등록하는 사용자처럼 움직인다.
      const client = new LinkedClient({ transport, clock, label, autoRegisterDevice: true });
      client.faults = faults;
      return client;
    },
    async loadForm() { return (ctx.form ??= (await ctx.newClient("form").signupSettings()).json); },
    async signupValues(over = {}) {
      const form = await ctx.loadForm();
      return {
        loginId: `u${randomSuffix()}.sim`, password: PASSWORD, name: "시험 사용자",
        department: "연동시험팀", email: "sim.user@example.com", phone: "010-1234-5678",
        purpose: "연동 시험에 사용합니다",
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
    refreshCalls: (afterId) => trace.count((e) => e.path === "/v1/synapse-lab/auth/refresh", afterId),
  };
  return ctx;
}


/** S17의 본문: 기기 등록이 선택인 동안(관리자가 끈 때)의 설정 화면 흐름. */
async function runOptionalDeviceScenario(ctx) {
  const { client, loginId } = await ctx.provision();
  const dev = (r) => r.json ?? {};
  const state0 = await client.twoFactorDevice();
  expect(state0, 200, null, "등록 전 상태");
  ok(dev(state0).enabled === true && dev(state0).registered === false, `등록 전 상태가 다름: ${JSON.stringify(dev(state0))}`);

  // 등록: 현재 비밀번호를 다시 받고(틀리면 로그인 잠금 횟수에 든다), 서버는 ID를 해시로만 둔다.
  expect(await client.registerTwoFactorDevice("시험 PC", "wrong-password-x"), 401, "invalid_credentials", "틀린 비밀번호로 등록");
  expect(await client.registerTwoFactorDevice("시험 PC", PASSWORD), 201, null, "등록");
  expect(await client.registerTwoFactorDevice("시험 PC", PASSWORD), 200, null, "같은 ID 다시 등록(멱등)");
  const detail = await ctx.adminApi.userDetail(loginId);
  ok(detail?.twoFactorDevice?.name === "시험 PC", "관리자 상세에 등록 기기가 안 보임");
  ok(!JSON.stringify(detail).includes(client.deviceId), "관리자 응답에 기기 ID가 들어 있음");
  ok(dev(await client.twoFactorDevice()).registered === true, "등록 뒤 상태가 registered가 아님");

  // 다른 PC(다른 ID)는 비밀번호가 맞아도 거절하고, 해제는 등록한 ID로만 한다.
  const other = ctx.newClient("other-pc");
  expect(await other.login(loginId, PASSWORD), 200, null, "다른 PC 로그인");
  expect(await other.registerTwoFactorDevice("다른 PC", PASSWORD), 409, "two_factor_device_exists", "다른 ID 등록");
  expect(await other.releaseTwoFactorDevice(), 403, "two_factor_device_mismatch", "다른 ID 해제");

  // 기다리는 요청이 없으면 목록이 비고, 알려 주는 개수도 0이다. 없는 요청 승인은 404다.
  const list = await client.twoFactorChallenges();
  expect(list, 200, null, "대기 목록");
  ok((dev(list).challenges ?? []).length === 0, "기다리는 요청이 없는데 목록이 비어 있지 않음");
  const status = await client.sessionStatus();
  ok(status.json?.pendingTwoFactor === 0, `session/status의 pendingTwoFactor가 0이 아님: ${status.json?.pendingTwoFactor}`);
  expect(await client.approveTwoFactor("tfc_missing", "0000"), 404, "two_factor_challenge_not_found", "없는 요청 승인");

  // 관리자가 초기화하면 새 PC가 등록할 수 있다.
  const bare = await ctx.adminApi.resetTwoFactorDevice(loginId, "");
  ok(bare.status === 400, `사유 없는 초기화: 400 기대, 실제 ${bare.status}`);
  expect(await ctx.adminApi.resetTwoFactorDevice(loginId, "PC를 바꿨습니다"), 204, null, "관리자 초기화");
  // 초기화는 이 계정의 앱 세션을 모두 끝낸다(ADR-0050).
  const cut = await client.sessionStatus();
  ok(cut.status === 401 && client.state.phase === "loggedOut", `초기화 뒤에도 세션이 남음(${cut.status})`);
  expect(await other.login(loginId, PASSWORD), 200, null, "초기화 뒤 다시 로그인");
  expect(await other.registerTwoFactorDevice("다른 PC", PASSWORD), 201, null, "초기화 뒤 새 PC 등록");
  expect(await other.releaseTwoFactorDevice(), 204, null, "등록한 ID로 해제(세션도 끝남)");
  expect(await client.login(loginId, PASSWORD), 200, null, "해제 뒤 다시 로그인");
  expect(await client.registerTwoFactorDevice("시험 PC", PASSWORD), 201, null, "해제 뒤 다시 등록");

  // 끄면 새 등록은 막히고 상태가 알려 주며, 기기는 남는다. 다시 켜면 그대로 쓴다.
  const noReason = await ctx.adminApi.setTwoFactor(false, "");
  ok(noReason.status === 400 && noReason.json?.code === "validation_error", `사유 없이 끄기: 400 validation_error 기대, 실제 ${noReason.status} ${noReason.json?.code ?? ""}`);
  expect(await ctx.adminApi.setTwoFactor(false, "시험"), 200, null, "끄기");
  try {
    ok(dev(await client.twoFactorDevice()).enabled === false, "꺼진 뒤 상태가 enabled=false가 아님");
    expect(await other.login(loginId, PASSWORD), 200, null, "다른 PC 로그인");
    expect(await other.registerTwoFactorDevice("다른 PC", PASSWORD), 403, "two_factor_disabled", "꺼진 동안 등록");
  } finally {
    expect(await ctx.adminApi.setTwoFactor(true), 200, null, "켜기");
  }
  const back = await client.twoFactorDevice();
  ok(dev(back).enabled === true && dev(back).registered === true, "다시 켠 뒤 기기가 남아 있지 않음");
  return "등록(비밀번호 재확인·멱등) → 다른 ID 409 → 해제 403 → 빈 목록·0건 → 초기화 → 새 PC 등록·해제 → 끄기(기기 유지)·켜기";
}

// 시나리오 한 건: {id, spec, title, known?, run(ctx) → 메모 문자열}. known이 있으면 실패해도 "알려진 결함"으로 본다.
export const scenarios = [
  {
    id: "S01", spec: "11-1", title: "승인 전에는 토큰이 없고 대기·반려·재신청이 이어진다",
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
      r = await client.resubmit({ loginId, currentPassword: PASSWORD, name: values.name, department: "플랫폼개발팀", email: "sim.user@corp.example.com", phone: "+82 10-9876-5432", purpose: "재신청합니다. 부서를 확인했습니다", termsVersion: form.termsVersion });
      expect(r, 202, null, "재신청");
      expect(await client.login(loginId, PASSWORD), 403, "account_pending", "재신청 뒤 대기");
      expect(await ctx.adminApi.act(loginId, "approve"), 200, null, "승인");
      expect(await client.login(loginId, PASSWORD), 200, null, "승인 뒤 로그인");
      ok(client.state.phase === "active", "승인 뒤 로그인 상태가 아님");
      return "대기 403, 반려 403+사유, 재신청 202, 승인 뒤 200";
    },
  },
  {
    id: "S02", spec: "11-2", title: "가입 응답을 잃고 다시 제출해도 신청은 하나다",
    async run(ctx) {
      const client = ctx.newClient();
      const values = await ctx.signupValues();
      client.faults.rules.push({ kind: "drop", match: "/v1/synapse-lab/signups", remaining: 1 });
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
    id: "S03", spec: "11-3", title: "임시 비밀번호로 로그인하면 강제 변경을 거쳐 들어간다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      const reset = await ctx.adminApi.resetPassword(loginId);
      expect(reset, 200, null, "비밀번호 초기화");
      const temp = reset.json.temporaryPassword;
      const other = ctx.newClient("pc-2");
      other.deviceId = client.ensureDeviceId(); // 같은 PC의 다른 창: 기기 확인(ADR-0050)을 같은 ID로 통과한다
      expect(await other.login(loginId, PASSWORD), 401, "invalid_credentials", "초기화 뒤 기존 비밀번호");
      const r = await other.login(loginId, temp);
      expect(r, 403, "password_change_required", "임시 비밀번호 로그인");
      ok(other.state.phase === "passwordChange" && !other.state.session, "변경 전에 세션이 생김");
      expect(await other.changePassword("bad-bad-bad-bad", "Meadow-Lantern-77"), 401, "invalid_credentials", "틀린 현재 비밀번호");
      ok(other.state.phase === "passwordChange", "invalid_credentials로 변경 단계가 풀림");
      expect(await other.changePassword(temp, "Meadow-Lantern-77"), 200, null, "강제 변경");
      ok(other.state.phase === "active", "변경 뒤 작업 화면에 못 들어감");
      const stale = await client.me();
      ok(stale.status === 401 || stale.status === 403, "초기화 전 세션이 살아 있음");
      return "403 password_change_required → 변경 200 → active, 이전 세션 종료";
    },
  },
  {
    id: "S04", spec: "11-4", title: "액세스 토큰이 만료되어도 로그아웃하지 않고 갱신한다",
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
    id: "S05", spec: "11-5", title: "여러 요청이 동시에 만료를 만나도 갱신은 한 번이다",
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
    id: "S06", spec: "11-6", title: "갱신 응답을 잃고 60초 안에 다시 보내도 세션이 유지된다",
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
    id: "S07", spec: "11-7", title: "철회하면 클라이언트가 잠기고 재승인 뒤에는 다시 로그인해야 한다",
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
        ok(p.client.state.phase === "revoked" && !p.client.state.session, "세션이 남음");
        expect(await p.client.login(p.loginId, PASSWORD), 403, "account_revoked", "철회 뒤 로그인");
      }
      expect(await ctx.adminApi.act(a.loginId, "reinstate"), 200, null, "재승인");
      expect(await a.client.login(a.loginId, PASSWORD), 200, null, "재승인 뒤 로그인");
      ok(a.client.state.phase === "active", "재로그인 뒤 로그인 상태가 아님");
      return "me()와 status() 두 경로 모두 revoked로 잠김, 재승인 뒤 새 로그인";
    },
  },
  {
    id: "S10", spec: "11-8", title: "로그아웃과 사용자 전환 뒤 이전 사용자의 세션이 남지 않는다",
    async run(ctx) {
      const a = await ctx.provision({ label: "shared-pc" });
      const b = await ctx.provision({ approve: true, login: false, label: "unused" });
      const oldRefresh = a.client.state.session.refreshToken;
      expect(await a.client.logout(), 204, null, "로그아웃");
      ok(a.client.state.phase === "loggedOut" && !a.client.state.session, "로그아웃 뒤 상태가 남음");
      const stale = await ctx.newClient("probe").call("POST", "/v1/synapse-lab/auth/refresh", { body: { refreshToken: oldRefresh } });
      expect(stale, 401, "session_revoked", "로그아웃한 refresh 토큰");
      expect(await a.client.login(b.loginId, PASSWORD), 200, null, "다른 사용자 로그인");
      ok(a.client.state.loginId === b.loginId, "이전 사용자가 남음");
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
      // 서버는 가입 시도를 접속 주소별(10분 5회)·아이디별(1시간 5회)로 세므로(이슈 #97), 검증 오류를 여러 번
      // 시험하려면 시도마다 다른 PC와 다른 아이디를 쓴다. 중복 아이디(409) 시험만 같은 아이디를 두 번 쓴다.
      let n = 0;
      const fresh = (over = {}) => {
        const loginId = `${v.loginId}${(n++).toString(36)}`;
        const values = Object.fromEntries(Object.entries(over).map(([k, val]) => [k, typeof val === "function" ? val(loginId) : val]));
        return ctx.newClient().signup({ ...v, loginId, ...values });
      };
      let r = await c.signup({ ...v, loginId: "1ab" });
      expect(r, 400, "validation_error", "아이디 형식"); ok(r.details?.field === "loginId", "details.field가 loginId가 아님");
      expect(await fresh({ password: "short" }), 400, "validation_error", "짧은 비밀번호");
      expect(await fresh({ password: (id) => `xx-${id}-2026` }), 400, "validation_error", "비밀번호에 아이디 포함");
      expect(await fresh({ purpose: "짧음" }), 400, "validation_error", "짧은 사용 목적");
      r = await fresh({ department: "부".repeat(101) });
      expect(r, 400, "validation_error", "100자를 넘는 부서명"); ok(r.details?.field === "department", "details.field가 department가 아님");
      // 이메일·전화번호는 선택, 사용 목적은 필수(ADR-0043). 빠지거나 비우면 연락처는 없는 것으로 받고, 적으면 형식을 검사한다.
      const { email: _e, phone: _p, ...bare } = v;
      expect(await ctx.newClient().signup({ ...bare, loginId: `${v.loginId}a` }), 202, null, "연락처 없는 가입");
      expect(await ctx.newClient().signup({ ...v, loginId: `${v.loginId}b`, email: "  ", phone: "" }), 202, null, "연락처가 빈 가입");
      const { purpose: _u, ...noPurpose } = v;
      expect(await c.signup(noPurpose), 422, "invalid_body", "사용 목적 누락");
      for (const [field, bad, what] of [["email", "sim.user", "@ 없는 이메일"], ["email", "sim@corp", "최상위 도메인 없는 이메일"], ["phone", "12-34", "숫자 7자리 미만 전화번호"], ["phone", "010.1234.5678", "점이 들어간 전화번호"]]) {
        r = await fresh({ [field]: bad });
        expect(r, 400, "validation_error", what); ok(r.details?.field === field, `details.field가 ${field}가 아님`);
      }
      expect(await fresh({ termsVersion: "old" }), 400, "terms_version_mismatch", "이전 약관");
      expect(await ctx.newClient().signup(v), 202, null, "정상 가입");
      expect(await ctx.newClient().signup({ ...v, name: "다른 이름" }), 409, "login_id_unavailable", "중복 아이디");
      // 읽을 수 없는 본문도 {code, message}로 답하고 보낸 값을 되풀이하지 않는다(ADR-0026).
      const garbage = await c.call("POST", "/v1/synapse-lab/signups", { raw: `{"phone":"01098765432"` });
      expect(garbage, 400, "malformed_json", "깨진 JSON");
      ok(!JSON.stringify(garbage.json).includes("01098765432"), "깨진 JSON 오류에 보낸 값이 들어 있음");
      const wrongType = await c.call("POST", "/v1/synapse-lab/signups", { raw: "{}", headers: { "Content-Type": "text/plain" } });
      expect(wrongType, 415, "unsupported_media_type", "Content-Type 오류");
      return "validation_error(field, 이메일·전화번호 포함), 이메일·전화번호 없이도 202·사용 목적 누락 422(ADR-0043), terms_version_mismatch, 409, 깨진 JSON 400 malformed_json, 415 unsupported_media_type";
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
        ok((await c.signupSettings()).json.signupEnabled === false, "signup-settings가 중지를 알리지 않음");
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
    id: "S14", spec: "6.2", title: "로그인 상태에서 비밀번호를 바꾸면 다른 로그인 세션이 끝난다",
    async run(ctx) {
      const { client: a, loginId } = await ctx.provision({ label: "pc-1" });
      const b = ctx.newClient("pc-2");
      b.deviceId = a.ensureDeviceId(); // 같은 PC의 다른 창
      expect(await b.login(loginId, PASSWORD), 200, null, "두 번째 로그인");
      expect(await a.changePassword(PASSWORD, "Meadow-Lantern-77"), 200, null, "비밀번호 변경");
      ok(a.state.phase === "active", "변경한 쪽이 로그인 상태를 잃음");
      await b.me();
      ok(b.state.phase === "loggedOut", `다른 세션 상태 ${b.state.phase}`);
      const oldPw = ctx.newClient("old-pw");
      oldPw.deviceId = a.ensureDeviceId();
      expect(await oldPw.login(loginId, PASSWORD), 401, "invalid_credentials", "이전 비밀번호");
      return "변경한 쪽은 새 세션, 다른 세션은 8장 절차로 로그인 화면";
    },
  },

  {
    id: "S15", spec: "7.3", title: "스킬 사용 권한을 끄면 스킬 API만 막히고 로그아웃되지 않으며 켜면 곧바로 복구된다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      expect(await client.authed("GET", "/v1/synapse-lab/skills"), 200, null, "기본 상태의 스킬 목록");
      ok((await client.me()).json.skillAccess === true, "/me의 skillAccess가 true가 아님");

      const bad = await ctx.adminApi.setSkillAccess(loginId, false);
      ok(bad.status === 400 && bad.json?.code === "validation_error", `사유 없이 끄기: 400 validation_error 기대, 실제 ${bad.status} ${bad.json?.code ?? ""}`);
      expect(await ctx.adminApi.setSkillAccess(loginId, false, "스킬 반출 의심"), 200, null, "끄기");

      for (const [method, path] of [["GET", "/v1/synapse-lab/skills"], ["GET", "/v1/synapse-lab/skills/none"], ["POST", "/v1/synapse-lab/skills/status"]]) {
        expect(await client.authed(method, path), 403, "skill_access_denied", `${method} ${path}`);
      }
      ok(client.state.phase === "active", "skill_access_denied로 로그아웃됨");
      const me = await client.me();
      expect(me, 200, null, "/me");
      ok(me.json.skillAccess === false, "/me가 skillAccess=false를 알리지 않음");
      expect(await client.authed("GET", "/v1/synapse-lab/artifacts"), 200, null, "아티팩트 목록");
      expect(await client.sessionStatus(), 200, null, "session/status");

      expect(await ctx.adminApi.setSkillAccess(loginId, true), 200, null, "켜기");
      expect(await client.authed("GET", "/v1/synapse-lab/skills"), 200, null, "켠 뒤의 스킬 목록");
      ok((await client.me()).json.skillAccess === true, "켠 뒤 /me의 skillAccess가 true가 아님");
      return "끄기 → 스킬 API 403 skill_access_denied, 세션·아티팩트 유지, /me로 확인 → 켜기 → 복구";
    },
  },

  {
    id: "S16", spec: "6", title: "계정 폐기 신청은 승인 전까지 계정을 그대로 쓰고, 취소·반려 뒤 다시 신청할 수 있으며, 승인되면 세션이 끝난다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision();
      expect(await client.deletionRequest(), 200, null, "신청 전 조회");
      ok(!(await client.deletionRequest()).json.request, "신청 전에 신청이 있음");
      expect(await client.requestDeletion("  "), 400, "validation_error", "사유 없는 신청");

      const first = await client.requestDeletion("프로젝트가 끝났습니다");
      expect(first, 201, null, "신청");
      expect(await client.requestDeletion("한 번 더"), 409, "deletion_request_pending", "중복 신청");
      expect(await client.me(), 200, null, "대기 중 /me");
      ok((await ctx.adminApi.userDeletionQueue()).some((i) => i.id === first.json.request.id && i.loginId === loginId), "결재 대기열에 신청이 없음");
      expect(await client.withdrawDeletion(), 204, null, "취소");
      ok((await client.deletionRequest()).json.request?.status === "WITHDRAWN", "취소한 신청이 WITHDRAWN이 아님");

      const second = await client.requestDeletion("다시 신청합니다");
      expect(second, 201, null, "재신청");
      const bare = await ctx.adminApi.decideUserDeletion(second.json.request.id, "reject");
      ok(bare.status === 400 && bare.json?.code === "validation_error", `사유 없는 반려: 400 validation_error 기대, 실제 ${bare.status} ${bare.json?.code ?? ""}`);
      expect(await ctx.adminApi.decideUserDeletion(second.json.request.id, "reject", "인수인계 뒤 다시 신청하세요"), 204, null, "반려");
      const rejected = (await client.deletionRequest()).json.request;
      ok(rejected?.status === "REJECTED" && rejected.decisionReason === "인수인계 뒤 다시 신청하세요", "반려 사유가 신청자에게 보이지 않음");
      const notices = (await client.authed("GET", "/v1/synapse-lab/notifications")).json?.items ?? [];
      ok(notices.some((n) => n.kind === "user.deletion_rejected"), "반려 알림이 없음");

      const third = await client.requestDeletion("인수인계를 마쳤습니다");
      expect(third, 201, null, "세 번째 신청");
      expect(await ctx.adminApi.decideUserDeletion(third.json.request.id, "approve"), 204, null, "승인");
      await client.me();
      ok(client.state.phase === "loggedOut", `승인 뒤에도 세션이 남음(${client.state.phase})`);
      expect(await ctx.newClient("after").login(loginId, "Sunrise-Harbor-42"), 401, "invalid_credentials", "삭제된 계정 로그인");
      return "신청 → 중복 409 → 취소 → 재신청 → 반려(알림) → 신청 → 승인 → 세션 종료·로그인 불가";
    },
  },

  {
    id: "S17", spec: "7.7", title: "2차 인증 기기는 계정당 한 대만 등록하고, 비밀번호를 다시 받으며, 관리자가 끄거나 초기화할 수 있다",
    async run(ctx) {
      // 기기 등록이 필수인 동안에는 설정에서 등록하는 길이 닫혀 있다(ADR-0050). 이 시나리오는 선택일 때의 길을 본다.
      expect(await ctx.adminApi.setDeviceRequired(false, "설정에서 등록하는 길 시험"), 200, null, "기기 등록 필수 끄기");
      try {
        return await runOptionalDeviceScenario(ctx);
      } finally {
        expect(await ctx.adminApi.setDeviceRequired(true), 200, null, "기기 등록 필수 켜기");
      }
    },
  },

  {
    id: "S18", spec: "7.7", title: "기기 등록이 필수이면 로그인은 등록 창을 거치고, 다른 PC는 로그인·갱신이 거절되며, 기기 초기화는 관리자가 결정한다",
    async run(ctx) {
      const { client, loginId, values } = await ctx.provision({ login: false });
      client.autoRegisterDevice = false;
      // 처음 로그인: 기기가 없으니 등록 창을 거친다. 틀린 토큰은 거절하고, 임시 토큰으로는 등록만 된다.
      const first = await client.login(loginId, PASSWORD);
      expect(first, 403, "device_registration_required", "기기 없이 로그인");
      ok(first.next === "registerDevice" && client.state.phase === "registerDevice", "등록 창으로 넘어가지 않음");
      ok(client.state.session === null, "등록 전에 세션이 있음");
      const stale = client.state.registrationToken;
      client.state.registrationToken = "not-a-token";
      expect(await client.registerThisPc("시험 PC"), 401, "invalid_registration_token", "틀린 토큰으로 등록");
      client.state = { ...client.state, phase: "registerDevice", loginId, registrationToken: stale };
      expect(await client.registerThisPc("시험 PC"), 201, null, "등록과 로그인");
      expect(await client.me(), 200, null, "등록한 PC의 호출");
      const detail = await ctx.adminApi.userDetail(loginId);
      ok(detail?.twoFactorDevice?.name === "시험 PC", "관리자 상세에 등록 기기가 안 보임");
      ok(!JSON.stringify(detail).includes(client.deviceId), "관리자 응답에 기기 ID가 들어 있음");

      // 다른 PC: 비밀번호가 맞아도 device_mismatch이고, 등록한 PC 이름이 보인다.
      const other = ctx.newClient("other-pc");
      other.autoRegisterDevice = false;
      const mismatch = await other.login(loginId, PASSWORD);
      expect(mismatch, 403, "device_mismatch", "다른 PC 로그인");
      ok(mismatch.details?.deviceName === "시험 PC" && mismatch.next === "deviceMismatch", `device_mismatch 안내가 다름: ${JSON.stringify(mismatch.details)}`);
      ok(other.state.session === null, "다른 PC에 세션이 있음");

      // 다른 PC로 복사된 갱신 토큰은 거절하고, 주인의 세션은 그대로 쓴다(토큰을 돌리지 않는다).
      const copied = client.state.session.refreshToken;
      const stolen = await other.call("POST", "/v1/synapse-lab/auth/refresh", { body: { refreshToken: copied, deviceId: other.ensureDeviceId() } });
      expect(stolen, 403, "device_mismatch", "다른 PC의 갱신");
      ok(!stolen.details, "갱신 거절에 토큰이 따라옴");
      ctx.expireAccessTokens(loginId);
      expect(await client.me(), 200, null, "주인의 갱신과 호출");

      // 요청: 사유가 있어야 하고, 한 번에 하나만 대기한다.
      expect(await other.requestDeviceReset("  "), 400, "validation_error", "사유 없는 요청");
      await other.login(loginId, PASSWORD);
      expect(await other.requestDeviceReset("기존 PC를 분실했습니다"), 202, null, "초기화 요청");
      // 등록된 PC의 알림함에 접수가 오고(사유·요청 PC는 없다), 그 PC만 철회할 수 있다. 철회 뒤 다시 요청한다.
      const inbox = (await client.authed("GET", "/v1/synapse-lab/notifications")).json?.items ?? [];
      const note = inbox.find((n) => n.kind === "device.reset_requested");
      ok(note && note.ref?.type === "device_reset", `등록된 PC에 접수 알림이 없음: ${JSON.stringify(inbox)}`);
      ok(!note.body.includes("기존 PC를 분실했습니다"), "알림에 요청 사유가 들어 있음");
      const waiting = await client.twoFactorDevice();
      ok(waiting.json?.resetRequest?.id === note.ref.requestId, `기기 상태에 대기 요청이 없음: ${JSON.stringify(waiting.json)}`);
      expect(await client.withdrawDeviceReset(other.ensureDeviceId()), 403, "two_factor_device_mismatch", "다른 PC의 철회");
      expect(await client.withdrawDeviceReset(), 204, null, "등록된 PC의 철회");
      expect(await client.withdrawDeviceReset(), 409, "device_reset_request_closed", "대기 없는 철회");
      ok(await ctx.adminApi.deviceResetRequest(loginId) === null, "철회한 요청이 결재함에 남음");
      expect(await client.me(), 200, null, "철회해도 등록된 PC의 세션은 그대로");
      await other.login(loginId, PASSWORD);
      expect(await other.requestDeviceReset("기존 PC를 분실했습니다"), 202, null, "철회 뒤 다시 요청");
      const again = await other.login(loginId, PASSWORD);
      ok(again.details?.resetRequest?.status === "PENDING", `대기 중 안내가 없음: ${JSON.stringify(again.details)}`);
      expect(await other.requestDeviceReset("다시"), 409, "device_reset_request_pending", "대기 중 다시 요청");

      // 관리자: 반려하면 사유가 다른 PC에 보이고, 다시 요청해 승인하면 기기와 세션이 지워진다.
      const first1 = await ctx.adminApi.deviceResetRequest(loginId);
      ok(first1?.reason === "기존 PC를 분실했습니다" && first1.deviceName === "시험 PC", `결재 항목이 다름: ${JSON.stringify(first1)}`);
      const noWhy = await ctx.adminApi.decideDeviceReset(loginId, "reject", "");
      ok(noWhy.status === 400 && noWhy.json?.code === "validation_error", `사유 없는 반려: 400 기대, 실제 ${noWhy.status}`);
      expect(await ctx.adminApi.decideDeviceReset(loginId, "reject", "전화로 확인되지 않았습니다"), 204, null, "반려");
      const rejected = await other.login(loginId, PASSWORD);
      ok(rejected.details?.resetRequest?.status === "REJECTED" && rejected.details.resetRequest.reason === "전화로 확인되지 않았습니다", `반려 사유가 안 보임: ${JSON.stringify(rejected.details)}`);
      expect(await other.requestDeviceReset("다시 부탁드립니다"), 202, null, "반려 뒤 다시 요청");
      expect(await ctx.adminApi.decideDeviceReset(loginId, "approve"), 204, null, "승인(재인증)");
      const ended = await client.sessionStatus();
      ok(ended.status === 401 && client.state.phase === "loggedOut", `승인 뒤에도 기존 PC의 세션이 남음(${ended.status})`);
      expect(await other.login(loginId, PASSWORD), 403, "device_registration_required", "승인 뒤 다른 PC 로그인");
      expect(await other.registerThisPc("새 PC"), 201, null, "새 PC 등록");
      expect(await other.me(), 200, null, "새 PC의 호출");
      // 이전 PC는 이제 다른 PC다.
      expect(await client.login(loginId, PASSWORD), 403, "device_mismatch", "이전 PC 로그인");
      return "등록 창 → 다른 PC mismatch·갱신 거절(주인은 계속) → 요청 → 등록된 PC 알림·철회 → 재요청·대기 중 409 → 반려(사유) → 재요청·승인 → 세션 종료·새 PC 등록";
    },
  },

  {
    id: "S19", spec: "7.7", title: "임시 비밀번호는 기기를 등록하지 못하고, 기기 확인은 시스템 관리자가 사유를 남기고 끄고 켠다",
    async run(ctx) {
      const { client, loginId } = await ctx.provision({ login: false });
      client.autoRegisterDevice = false;
      const issued = await ctx.adminApi.resetPassword(loginId);
      expect(issued, 200, null, "임시 비밀번호 발급");
      const temp = issued.json.temporaryPassword;
      const fresh = client; // 새로 가입한 PC: 아직 기기가 없다
      expect(await fresh.login(loginId, temp), 403, "password_change_required", "임시 비밀번호 로그인");
      // 변경은 세션을 주지 않는다: 새 비밀번호로 다시 로그인해야 기기 확인을 거친다.
      const changed = await fresh.changePassword(temp, "Harbor-Sunrise-77");
      ok(changed.status === 204 && fresh.state.session === null, `기기 필수인데 변경이 세션을 줌(${changed.status})`);
      expect(await fresh.login(loginId, "Harbor-Sunrise-77"), 403, "device_registration_required", "변경 뒤 로그인");
      expect(await fresh.registerThisPc("시험 PC"), 201, null, "변경 뒤 등록");

      // 끄기: 사유가 필요하다. 꺼지면 ID 없이도 로그인하고, 켜면 다시 400이다.
      const noReason = await ctx.adminApi.setDeviceRequired(false, "");
      ok(noReason.status === 400 && noReason.json?.code === "validation_error", `사유 없이 끄기: 400 기대, 실제 ${noReason.status}`);
      expect(await ctx.adminApi.setDeviceRequired(false, "클라이언트가 아직 기기 ID를 보내지 못함"), 200, null, "끄기");
      try {
        const bare = await fresh.call("POST", "/v1/synapse-lab/auth/login", { body: { loginId, password: "Harbor-Sunrise-77" } });
        expect(bare, 200, null, "끈 동안 ID 없는 로그인");
        const state = await fresh.twoFactorDevice();
        ok(state.json?.required === false && state.json?.registered === true, `끈 동안 기기 상태가 다름: ${JSON.stringify(state.json)}`);
      } finally {
        expect(await ctx.adminApi.setDeviceRequired(true), 200, null, "켜기");
      }
      const missing = await fresh.call("POST", "/v1/synapse-lab/auth/login", { body: { loginId, password: "Harbor-Sunrise-77" } });
      expect(missing, 400, "validation_error", "켠 뒤 ID 없는 로그인");
      return "임시 비밀번호 → 변경(204, 세션 없음) → 기기 등록 → 끄기(사유 필수)·ID 없는 로그인 → 켜기·400";
    },
  },
  {
    id: "S20", spec: "11", title: "가입은 접속 주소별로 제한되고, 있는 아이디도 같은 답이며, 다른 PC는 영향이 없다 (이슈 #97)",
    async run(ctx) {
      const pc = ctx.newClient();
      const v = await ctx.signupValues();
      // 접속 주소(이 PC)당 10분에 5회. 아이디는 시도마다 다르게 해 주소 한도만 센다.
      for (let i = 0; i < 5; i += 1) expect(await pc.signup({ ...v, loginId: `${v.loginId}${i}` }), 202, null, `가입 ${i + 1}회`);
      const limited = await pc.signup({ ...v, loginId: `${v.loginId}x` });
      expect(limited, 429, "too_many_attempts", "여섯 번째 가입");
      const wait = Number(limited.retryAfter);
      ok(wait >= 1 && wait <= 600, `Retry-After가 1~600초가 아님: ${limited.retryAfter}`);
      ok(limited.details?.retryAfterSeconds === wait, "details.retryAfterSeconds가 Retry-After와 다름");
      // 아이디가 있든 없든 같은 답이다: 이미 가입된 아이디도 같은 429를 받는다.
      const taken = await pc.signup({ ...v, loginId: `${v.loginId}0` });
      expect(taken, 429, "too_many_attempts", "있는 아이디도 같은 429");
      // 다른 PC는 영향이 없다.
      expect(await ctx.newClient().signup({ ...v, loginId: `${v.loginId}y` }), 202, null, "다른 PC의 가입");
      return `5회 202 → 6회 429(Retry-After ${wait}초, 있는 아이디도 같은 답) → 다른 PC는 202`;
    },
  },

  {
    id: "S21", spec: "7.7", title: "비밀번호·아이디 찾기는 앱 숫자 승인으로 끝나고, 모르는 입력도 같은 모양이며, 결과는 한 번만 보인다 (이슈 #83)",
    async run(ctx) {
      // 이름이 하나뿐이어야 아이디 찾기가 진짜 요청을 만든다.
      const client = ctx.newClient("앱");
      const values = await ctx.signupValues({ name: `찾기${randomSuffix()}` });
      expect(await client.signup(values), 202, null, "가입");
      expect(await ctx.adminApi.act(values.loginId, "approve"), 200, null, "승인");
      expect(await client.login(values.loginId, PASSWORD), 200, null, "로그인(기기 등록)");
      const { loginId, name, department } = values;
      const page = ctx.newClient("찾기 페이지"); // 로그인 없는 웹 페이지(다른 PC 주소)
      const shape = (res) => JSON.stringify(Object.keys(res.json?.challenge ?? {}).sort());
      const fourDigits = (res) => /^\d{4}$/.test(res.json?.challenge?.code ?? "");
      const recoveryList = async (purpose) => (await client.twoFactorChallenges()).json.challenges.filter((c) => c.purpose === purpose);

      // 아이디 찾기: 없는 이름은 가짜 요청이지만 모양이 같고, 확인하면 만료될 때까지 "기다림"이다.
      const ghostId = await page.recoveryLoginId("이름이 없는 사람");
      expect(ghostId, 202, null, "없는 이름");
      const realId = await page.recoveryLoginId(name, department);
      expect(realId, 202, null, "있는 이름");
      ok(shape(ghostId) === shape(realId) && fourDigits(ghostId) && fourDigits(realId), "진짜와 가짜의 모양이 다름");
      expect(await page.confirmRecoveryLoginId(ghostId.json.challenge), 409, "two_factor_pending", "가짜 요청 확인");
      const idWaiting = await recoveryList("login_id_recovery");
      ok(idWaiting.length === 1 && idWaiting[0].id === realId.json.challenge.id, "앱 대기 목록에 아이디 찾기 요청이 하나가 아님");
      expect(await page.confirmRecoveryLoginId(realId.json.challenge), 409, "two_factor_pending", "승인 전 확인");
      expect(await client.approveTwoFactor(realId.json.challenge.id, realId.json.challenge.code), 200, null, "앱 승인(아이디)");
      const idDone = await page.confirmRecoveryLoginId(realId.json.challenge);
      expect(idDone, 200, null, "승인 뒤 확인(아이디)");
      ok(idDone.json.loginId === loginId && idDone.headers["cache-control"] === "no-store", "아이디나 no-store가 아님");
      expect(await page.confirmRecoveryLoginId(realId.json.challenge), 409, "two_factor_expired", "두 번째 확인(아이디)");

      // 비밀번호 찾기: 아이디와 이름이 맞아야 하고, 승인되면 임시 비밀번호가 한 번 보인다.
      // 같은 계정의 새 요청은 30초 뒤에야 진짜가 되므로(안 그러면 가짜), 임시 DB의 앞선 요청 시각을 당긴다.
      ctx.admin.sqlite(`update two_factor_challenges set created_at=created_at-60 where user_id=(select id from users where login_id='${loginId}')`);
      const ghostPw = await page.recoveryPassword(`ghost${randomSuffix()}.sim`, "없는 사람");
      expect(ghostPw, 202, null, "없는 아이디");
      const realPw = await page.recoveryPassword(loginId, name);
      expect(realPw, 202, null, "있는 계정");
      ok(shape(ghostPw) === shape(realPw) && fourDigits(realPw), "진짜와 가짜의 모양이 다름(비밀번호)");
      await sleep(2100); // 앱은 대기 목록을 2초에 한 번만 읽을 수 있다
      const pwWaiting = await recoveryList("password_recovery");
      ok(pwWaiting.length === 1 && pwWaiting[0].id === realPw.json.challenge.id, `앱 대기 목록에 비밀번호 찾기 요청이 하나가 아님: ${JSON.stringify(pwWaiting)}`);
      ok(!Object.keys(pwWaiting[0]).includes("code") && !JSON.stringify(pwWaiting[0].summary).includes("code"), "앱 목록에 숫자가 보임");
      expect(await client.approveTwoFactor(realPw.json.challenge.id, realPw.json.challenge.code), 200, null, "앱 승인(비밀번호)");
      const done = await page.confirmRecoveryPassword(realPw.json.challenge);
      expect(done, 200, null, "승인 뒤 확인(비밀번호)");
      ok(typeof done.json.temporaryPassword === "string" && done.json.temporaryPassword.length > 0 && done.headers["cache-control"] === "no-store", "임시 비밀번호나 no-store가 아님");
      expect(await page.confirmRecoveryPassword(realPw.json.challenge), 409, "two_factor_expired", "두 번째 확인(비밀번호)");

      // 앱 세션은 끝났고, 옛 비밀번호는 안 되며, 임시 비밀번호는 변경을 요구한다.
      const temp = ctx.newClient("임시 비밀번호");
      temp.autoRegisterDevice = false;
      expect(await temp.login(loginId, done.json.temporaryPassword), 403, "password_change_required", "임시 비밀번호 로그인");
      expect(await ctx.newClient("옛 비밀번호").login(loginId, PASSWORD), 401, "invalid_credentials", "옛 비밀번호");
      return "아이디: 가짜·진짜 같은 모양 → 승인 → 한 번 → expired / 비밀번호: 승인 → 임시 비밀번호 한 번 → 변경 강제";
    },
  },

  {
    id: "S22", spec: "7.7", title: "로그인 없이 관리자에게 찾기를 요청하면 맞든 아니든 같은 답이고, 승인하면 임시 비밀번호·아이디가 승인자에게 한 번 보인다 (ADR-0044 결정 6)",
    async run(ctx) {
      const user = ctx.newClient("사용자");
      const values = await ctx.signupValues({ name: `중개${randomSuffix()}` });
      expect(await user.signup(values), 202, null, "가입");
      expect(await ctx.adminApi.act(values.loginId, "approve"), 200, null, "승인");
      const { loginId, name, department } = values;
      const page = ctx.newClient("찾기 페이지"); // 로그인 없는 웹 페이지(다른 PC 주소)

      // 맞는 요청과 모르는 요청은 모양까지 같은 202다. 접수는 응답 뒤에 이뤄지고, 모르는 쪽은 아무것도 만들지 않는다.
      const ghost = await page.adminRequestPassword(`ghost${randomSuffix()}.sim`, "없는 사람");
      const real = await page.adminRequestPassword(loginId, name);
      expect(ghost, 202, null, "없는 아이디");
      expect(real, 202, null, "있는 계정");
      ok(JSON.stringify(ghost.json) === JSON.stringify(real.json) && real.json?.received === true, "진짜와 가짜의 답이 다름");
      const asked = await ctx.adminApi.recoveryRequest(loginId);
      ok(asked?.kind === "PASSWORD" && asked.loginId === loginId, "승인 대기열에 비밀번호 찾기 요청이 없음");

      // 같은 계정에 요청은 하나다: 아이디 찾기를 또 보내도 대기열은 그대로다.
      expect(await ctx.newClient("찾기 페이지 2").adminRequestLoginId(name), 202, null, "열린 요청이 있는 계정의 아이디 요청");
      const queue = (await ctx.adminApi.request("GET", "/users/recovery-requests")).json;
      ok(queue.items.filter((i) => i.loginId === loginId).length === 1 && queue.items[0].kind === "PASSWORD", "한 계정에 요청이 둘 이상이거나 종류가 바뀜");

      // 승인: 임시 비밀번호가 승인자에게 한 번 보이고, 옛 비밀번호는 안 되며 임시 비밀번호는 변경을 요구한다.
      const approved = await ctx.adminApi.decideRecovery(loginId, "approve");
      expect(approved, 200, null, "승인(비밀번호)");
      ok(typeof approved.json.temporaryPassword === "string" && approved.json.temporaryPassword.length > 0, "임시 비밀번호가 없음");
      const temp = ctx.newClient("임시 비밀번호");
      temp.autoRegisterDevice = false;
      expect(await temp.login(loginId, approved.json.temporaryPassword), 403, "password_change_required", "임시 비밀번호 로그인");
      expect(await ctx.newClient("옛 비밀번호").login(loginId, PASSWORD), 401, "invalid_credentials", "옛 비밀번호");
      ok((await ctx.adminApi.recoveryRequest(loginId, { wait: false })) === null, "처리한 요청이 대기열에 남음");

      // 아이디 찾기: 승인자에게 아이디가 보이고 계정은 바뀌지 않는다. 반려는 사유가 필요하다.
      expect(await ctx.newClient("찾기 페이지 3").adminRequestLoginId(name, department), 202, null, "아이디 요청");
      const rejectedNoReason = await ctx.adminApi.decideRecovery(loginId, "reject");
      ok(rejectedNoReason.status === 400 && rejectedNoReason.json?.code === "validation_error", `사유 없는 반려: 400 기대, 실제 ${rejectedNoReason.status}`);
      const idDone = await ctx.adminApi.decideRecovery(loginId, "approve");
      expect(idDone, 200, null, "승인(아이디)");
      ok(idDone.json.kind === "LOGIN_ID" && idDone.json.loginId === loginId && !("temporaryPassword" in idDone.json), "아이디 승인 응답이 다름");
      return "모르는 입력과 맞는 입력이 같은 202 → 대기열에 하나 → 승인: 임시 비밀번호 한 번·변경 강제·옛 비밀번호 거부 → 아이디 승인(반려는 사유 필수)";
    },
  },

  {
    id: "T01", spec: "도구", title: "더미 데이터는 메뉴(8개)마다 생성한 내용 그대로 실제 API로 한 건씩 들어가고, 앞선 데이터가 없으면 생성을 거절한다",
    async run(ctx) {
      const seeder = new DummySeeder({ origin: ctx.admin.origin, adminApi: ctx.adminApi });
      const make = async (menu, options) => { const g = await seeder.generate(menu); return { g, sent: await seeder.send(menu, g.draft, options) }; };
      let refused = null;
      try { await seeder.generate("deletion-request"); } catch (err) { refused = err.message; }
      ok(refused === null || /폐기를 요청할 수 있는/.test(refused), `폐기 요청 생성 거절 문구가 다름: ${refused}`);

      const pending = await make("signup");
      const pendingUser = await ctx.adminApi.findUser(pending.g.draft.loginId);
      ok(pendingUser?.status === "PENDING" && pendingUser.name === pending.g.draft.name && (pendingUser.department ?? null) === pending.g.draft.department, "가입 신청이 생성한 내용과 다르거나 승인 대기가 아님");
      const rejected = await make("signup", { outcome: "rejected" });
      ok((await ctx.adminApi.findUser(rejected.g.draft.loginId))?.status === "REJECTED", "반려된 가입 신청이 아님");
      const active = await make("user");
      const dummyPc = ctx.newClient("dummy");
      dummyPc.deviceId = seeder.deviceIdFor(active.g.draft.loginId);
      expect(await dummyPc.login(active.g.draft.loginId, DUMMY_PASSWORD), 200, null, "승인된 더미 사용자 로그인");

      const request = await make("skill-request");
      const queue = (await ctx.adminApi.request("GET", "/approvals/skills")).json?.items ?? [];
      const queued = queue.find((i) => i.skillName === request.g.draft.bundleName);
      ok(queued && queued.ownerLoginId === request.g.draft.owner && queued.hasScripts === Boolean(request.g.draft.script), "스킬 승인 목록의 요청이 생성한 내용과 다름");
      const skill = await make("skill");
      const found = (await ctx.adminApi.request("GET", `/skills?q=${encodeURIComponent(skill.g.draft.bundleName)}`)).json?.items ?? [];
      ok(found[0]?.approvedVersionCount === 1, "공유 승인된 스킬이 아님");

      // 기여 버전은 소유자가 아닌 더미 사용자가 있어야 만든다.
      refused = null;
      try { await seeder.generate("contribution"); } catch (err) { refused = err.message; }
      ok(/소유자가 아닌/.test(refused ?? ""), `기여 버전 생성 거절 문구가 다름: ${refused}`);
      await make("user");
      const contribution = await make("contribution");
      const contributed = (await ctx.adminApi.skillQueue()).find((i) => i.versionId === contribution.sent.versionId);
      ok(contributed?.isContribution && contributed.publisherLoginId === contribution.g.draft.owner && contributed.baseVersionId === contribution.g.draft.baseVersionId, "기여 버전이 승인 대기열에 생성한 내용대로 없음");

      const rejectedSkill = await make("auto-reject");
      ok(!(await ctx.adminApi.skillQueue()).some((i) => i.versionId === rejectedSkill.sent.versionId), "자동 반려된 더미 스킬이 승인 대기열에 있음");
      const rejectedVersion = (await ctx.adminApi.skillDetail(rejectedSkill.sent.skillId)).versions.find((v) => v.id === rejectedSkill.sent.versionId);
      ok(rejectedVersion?.status === "REJECTED" && rejectedVersion.autoRejection?.findings?.[0]?.path === "skills/" + rejectedSkill.g.draft.skillName + "/scripts/run.sh", "자동 반려 버전의 상태·발견 위치가 다름");

      const deletion = await make("deletion-request");
      const asked = (await ctx.adminApi.deletionQueue()).find((i) => i.id === deletion.sent.requestId);
      ok(asked?.reason === deletion.g.draft.reason && asked.skillId === deletion.g.draft.skillId, "폐기 요청이 대기열에 생성한 내용대로 없음");

      const leaving = await make("user-deletion");
      const waiting = (await ctx.adminApi.userDeletionQueue()).find((i) => i.id === leaving.sent.requestId);
      ok(waiting?.reason === leaving.g.draft.reason && waiting.loginId === leaving.g.draft.loginId, "계정 폐기 신청이 대기열에 생성한 내용대로 없음");
      return "사용자 승인(대기·반려), 사용자, 스킬 승인, 스킬, 기여 버전, 자동 반려, 폐기 요청, 계정 폐기 신청 각 1건이 생성 내용대로 들어감";
    },
  },

  // ---- 스킬 흐름(docs/skill-registry-design.md 12.3) ------------------------------------------
  ...skillScenarios,

  // ---- 서버 결함(10장 1·2번)의 회귀 확인. 2026-12-10에 고쳐져 일반 시나리오가 되었다 --------------
  {
    id: "K1", spec: "10-1", title: "같은 refresh 토큰으로 동시에 갱신해도 받은 토큰은 모두 쓸 수 있다",
    async run(ctx) {
      let dead = 0, total = 0;
      for (let round = 0; round < 3; round++) {
        const { client } = await ctx.provision({ label: `race-${round}` });
        const raw = ctx.newClient("race-raw");
        const token = client.state.session.refreshToken;
        const many = await Promise.all(Array.from({ length: 6 }, () => raw.call("POST", "/v1/synapse-lab/auth/refresh", { body: { refreshToken: token } })));
        for (const m of many.filter((x) => x.status === 200)) {
          total += 1;
          const me = await raw.call("GET", "/v1/synapse-lab/me", { bearer: m.json.session.accessToken });
          if (me.status !== 200) dead += 1;
        }
      }
      ok(dead === 0, `200 응답 ${total}건 중 쓸 수 없는 토큰 ${dead}건`);
      return `200 응답 ${total}건 모두 사용 가능`;
    },
  },
  {
    id: "K2", spec: "10-2", title: "로그인 상태의 비밀번호 변경도 현재 비밀번호 오입력 횟수를 센다",
    async run(ctx) {
      const { client } = await ctx.provision();
      const codes = [];
      for (let i = 0; i < 8; i++) codes.push((await client.changePassword("wrong-current-pw", "Whatever-Pass-99")).code);
      ok(codes.includes("too_many_attempts"), `8회 오입력이 모두 ${[...new Set(codes)].join(",")}이고 잠기지 않음`);
      ok(codes.indexOf("too_many_attempts") === 5, `잠금이 6번째 시도가 아니라 ${codes.indexOf("too_many_attempts") + 1}번째에 걸림`);
      ok(client.state.phase === "active", "잠금으로 로그아웃됨(잠금은 세션을 끝내지 않는다)");
      return "오입력 누적 뒤 429";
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
