// 시뮬레이터 서버: 브라우저 화면을 제공하고, 화면의 동작을 LinkedClient를 거쳐 관리자 서버로 중계한다.
// 토큰은 이 프로세스의 메모리에만 있고 화면에는 가려진 값만 간다. 127.0.0.1에만 바인딩한다.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { LinkedClient } from "./client.mjs";
import { SkillClient } from "./skill-client.mjs";
import { Transport, TraceLog, newFaults } from "./transport.mjs";
import { maskDeep } from "./util.mjs";
import { TOOL_DIR } from "./admin-server.mjs";
import { AdminApi } from "./admin-api.mjs";
import { DUMMY_PASSWORD, DUMMY_PREFIX, DummySeeder, MENUS } from "./dummy.mjs";

const PUBLIC_DIR = path.join(TOOL_DIR, "public");
const STATIC = {
  "/": ["index.html", "text/html; charset=utf-8"],
  "/app.js": ["app.js", "text/javascript; charset=utf-8"],
  "/format.mjs": ["format.mjs", "text/javascript; charset=utf-8"],
  "/password.mjs": ["password.mjs", "text/javascript; charset=utf-8"],
  "/style.css": ["style.css", "text/css; charset=utf-8"],
};
const SECURITY_HEADERS = {
  "Content-Security-Policy": "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  "X-Content-Type-Options": "nosniff",
  "Cache-Control": "no-store",
};

/** 화면에 줄 응답. 본문의 토큰·비밀번호는 가린다. */
function publicResult(res) {
  return {
    status: res.status, code: res.code, details: maskDeep(res.details), net: Boolean(res.net),
    retryAfter: res.retryAfter ?? null, next: res.next ?? null,
    body: res.json ? maskDeep(res.json) : (res.text ?? "").slice(0, 500),
    json: Boolean(res.json),
  };
}

export async function startSimServer({ origin, port = 18090, statusIntervalSec, admin = null }) {
  const trace = new TraceLog();
  const faults = newFaults();
  let clockOffsetMs = 0;
  const transport = new Transport({ origin, trace, faults, who: "client" });
  const client = new LinkedClient({ transport, clock: () => Date.now() + clockOffsetMs });
  const skills = new SkillClient(client);
  const loop = { enabled: true, intervalSec: statusIntervalSec ?? null, lastAt: Date.now() };
  let statusRunning = false;
  // 더미 데이터는 이 도구가 띄운 임시 관리자 서버(up)에만 넣는다. 이미 떠 있는 서버에 연결한 sim에서는 쓰지 않는다.
  const seeder = admin ? new DummySeeder({ origin, adminApi: new AdminApi(origin, admin.adminLoginId, admin.adminPassword) }) : null;
  let seeding = false;
  const drafts = {}; // 메뉴별로 마지막에 생성해 보여 준 내용. 전송은 이 내용 그대로 보낸다.

  // 주기 점검(7.3): 서버가 알려 준 nextCheckSeconds마다 session/status를 호출한다.
  const timer = setInterval(async () => {
    if (!loop.enabled || statusRunning || client.state.phase !== "active") return;
    const every = (loop.intervalSec ?? client.nextCheckSeconds) * 1000;
    if (Date.now() - loop.lastAt < every) return;
    statusRunning = true; loop.lastAt = Date.now();
    try { await client.sessionStatus(); } finally { statusRunning = false; }
  }, 1000);
  timer.unref();

  const actions = {
    "signup-settings": () => client.signupSettings(),
    signup: (b) => client.signup(b),
    resubmit: (b) => client.resubmit(b),
    login: (b) => {
      const loginId = String(b.loginId ?? "");
      // 더미 계정은 시더가 이미 이 PC로 기기를 등록해 두었다. 화면에서는 같은 PC로 로그인하게 한다.
      if (seeder && loginId.startsWith(DUMMY_PREFIX)) client.deviceId = seeder.deviceIdFor(loginId);
      return client.login(loginId, String(b.password ?? ""));
    },
    // 기기 등록 필수(ADR-0050): 로그인이 등록 창이나 "등록된 PC가 아님" 화면으로 이어졌을 때 쓴다.
    "register-pc": (b) => client.registerThisPc(String(b.deviceName ?? "")),
    "device-reset-request": (b) => client.requestDeviceReset(String(b.reason ?? "")),
    "reset-login": async () => { client.cancelSignIn(); return { status: 200, code: "cancelled", json: null, text: "로그인 화면으로 돌아갔습니다" }; },
    password: (b) => client.changePassword(String(b.currentPassword ?? ""), String(b.newPassword ?? "")),
    status: () => client.sessionStatus(),
    me: () => client.me(),
    "deletion-get": () => client.deletionRequest(),
    "deletion-request": (b) => client.requestDeletion(String(b.reason ?? "")),
    "deletion-withdraw": () => client.withdrawDeletion(),
    // 2차 인증 기기(ADR-0049). 기기 ID는 이 서버의 메모리에만 있고 응답·로그에 나오지 않는다.
    "2fa-device": () => client.twoFactorDevice(),
    "2fa-register": (b) => client.registerTwoFactorDevice(String(b.deviceName ?? ""), String(b.currentPassword ?? "")),
    "2fa-release": () => client.releaseTwoFactorDevice(),
    "2fa-reset-withdraw": () => client.withdrawDeviceReset(),
    "2fa-challenges": () => client.twoFactorChallenges(),
    "2fa-approve": (b) => client.approveTwoFactor(String(b.challengeId ?? ""), String(b.code ?? "")),
    "2fa-deny": (b) => client.denyTwoFactor(String(b.challengeId ?? "")),
    // 스킬 폐기 요청(ADR-0018): 화면은 로그인한 사용자가 소유한 스킬만 고르게 한다. 남의 스킬은 원시 요청으로 403을 확인한다.
    "skills-owned": async () => {
      const { res, owned, contributed } = await skills.ownedSkills(client.state.loginId);
      if (res.status !== 200) return res;
      const items = owned.map((s) => ({ id: s.id, name: s.name, latestVersionNumber: s.latestVersionNumber ?? null, visibility: s.visibility }));
      return { status: 200, code: "owned_skills", json: { items, contributedOnly: contributed } };
    },
    "skill-deletion-get": (b) => skills.detail(skillIdOf(b)),
    "skill-deletion-request": (b) => skills.requestDeletion(skillIdOf(b), String(b.reason ?? "")),
    "skill-deletion-withdraw": (b) => skills.withdrawPendingDeletion(skillIdOf(b)),
    refresh: async () => { const r = await client.refresh(); return r.res ?? { status: r.ok ? 200 : 0, code: r.outcome, json: null, text: r.outcome }; },
    logout: () => client.logout(),
    reset: async () => { client.reset(); return { status: 200, code: "reset", json: null, text: "클라이언트를 초기화했습니다" }; },
    // 임의 요청: /v1/synapse-lab/ 아래만 허용한다. auth=true면 현재 액세스 토큰을 붙인다(갱신 절차 없이 그대로 보냄).
    raw: (b) => {
      if (typeof b.path !== "string" || !b.path.startsWith("/v1/synapse-lab/")) throw new HttpError(400, "path는 /v1/synapse-lab/ 로 시작해야 합니다");
      if (!["GET", "POST", "PUT", "DELETE"].includes(b.method)) throw new HttpError(400, "method가 올바르지 않습니다");
      const bearer = b.auth ? client.state.session?.accessToken : undefined;
      return client.call(b.method, b.path, { body: b.body, bearer, raw: b.rawBody });
    },
  };

  function state() {
    return {
      client: client.snapshot(),
      faults: { offline: faults.offline, delayMs: faults.delayMs, rules: faults.rules },
      clockOffsetSec: Math.round(clockOffsetMs / 1000),
      loop: { enabled: loop.enabled, intervalSec: loop.intervalSec ?? client.nextCheckSeconds, overridden: loop.intervalSec !== null },
      target: { origin, consoleUrl: admin?.consoleUrl ?? null, adminLoginId: admin?.adminLoginId ?? null },
      dummy: seeder ? { prefix: DUMMY_PREFIX, userPassword: DUMMY_PASSWORD, menus: MENUS, drafts } : null,
      traceLastId: trace.lastId,
    };
  }

  function applySettings(kind, b) {
    if (kind === "faults") {
      if (typeof b.offline === "boolean") faults.offline = b.offline;
      if (b.delayMs !== undefined) faults.delayMs = Math.min(Math.max(Number(b.delayMs) || 0, 0), 30_000);
      if (b.addRule) {
        const { kind: k, match, remaining } = b.addRule;
        if (!["drop", "5xx"].includes(k) || typeof match !== "string" || !match.startsWith("/")) throw new HttpError(400, "규칙이 올바르지 않습니다");
        faults.rules.push({ kind: k, match, remaining: Math.min(Math.max(Number(remaining) || 1, 1), 20) });
      }
      if (b.clearRules) faults.rules = [];
    } else if (kind === "clock") {
      clockOffsetMs = Math.min(Math.max(Number(b.offsetSec) || 0, -30 * 86400), 30 * 86400) * 1000;
    } else if (kind === "loop") {
      if (typeof b.enabled === "boolean") loop.enabled = b.enabled;
      if (b.intervalSec !== undefined) loop.intervalSec = b.intervalSec === null ? null : Math.min(Math.max(Number(b.intervalSec) || 1, 1), 3600);
    } else throw new HttpError(404, "알 수 없는 설정");
  }

  // 더미 데이터: 생성은 내용만 만들어 보여 주고, 전송은 마지막에 생성한 내용을 그대로 보낸다.
  async function dummy(name, b) {
    if (!seeder) throw new HttpError(409, "더미 데이터는 up으로 띄운 시험용 관리자 서버에만 넣을 수 있습니다");
    const menu = MENUS.find((m) => m.id === b.menu);
    if (!menu) throw new HttpError(400, "알 수 없는 메뉴");
    if (seeding) throw new HttpError(409, "더미 데이터를 처리하는 중입니다");
    seeding = true;
    try {
      if (name === "dummy-generate") {
        const generated = await seeder.generate(menu.id);
        drafts[menu.id] = generated;
        return { result: { status: 200, code: "dummy_generated", body: `${menu.label}: 내용을 만들었습니다. 확인한 뒤 전송하세요`, json: false }, state: state() };
      }
      const generated = drafts[menu.id];
      if (!generated) throw new HttpError(409, "먼저 생성하세요");
      const outcome = b.outcome === "rejected" ? "rejected" : "pending";
      const sent = await seeder.send(menu.id, generated.draft, { outcome });
      delete drafts[menu.id];
      return { result: { status: 200, code: "dummy_sent", body: sent, json: true }, sent, state: state() };
    } catch (err) {
      if (err instanceof HttpError) throw err;
      if (name === "dummy-generate") delete drafts[menu.id]; // 실패한 생성 앞의 내용을 보낼 내용으로 남기지 않는다
      return { result: { status: 0, code: "dummy_failed", body: err.message, json: false }, state: state() };
    } finally { seeding = false; }
  }

  const server = http.createServer(async (req, res) => {
    try { await handle(req, res); } catch (err) {
      const status = err instanceof HttpError ? err.status : 500;
      if (status === 500) console.error("시뮬레이터 오류:", err);
      sendJson(res, status, { error: err instanceof HttpError ? err.message : "내부 오류" });
    }
  });

  async function handle(req, res) {
    const allowedHosts = [`127.0.0.1:${port}`, `localhost:${port}`];
    if (!allowedHosts.includes(req.headers.host ?? "")) throw new HttpError(403, "허용되지 않은 Host");
    const url = new URL(req.url, `http://${req.headers.host}`);

    if (req.method === "GET" && STATIC[url.pathname]) {
      const [file, type] = STATIC[url.pathname];
      res.writeHead(200, { "Content-Type": type, ...SECURITY_HEADERS });
      res.end(fs.readFileSync(path.join(PUBLIC_DIR, file)));
      return;
    }
    if (!url.pathname.startsWith("/sim/")) throw new HttpError(404, "없는 경로");
    if (req.headers["x-sim"] !== "1") throw new HttpError(403, "X-Sim 헤더가 필요합니다"); // 다른 사이트의 요청을 막는다

    const name = url.pathname.slice("/sim/".length);
    if (req.method === "GET" && name === "state") return sendJson(res, 200, state());
    if (req.method === "GET" && name === "trace") return sendJson(res, 200, { entries: trace.since(Number(url.searchParams.get("after")) || 0) });
    if (req.method !== "POST") throw new HttpError(405, "허용되지 않은 메서드");

    const body = await readJson(req);
    if (["faults", "clock", "loop"].includes(name)) { applySettings(name, body); return sendJson(res, 200, { state: state() }); }
    if (name === "trace-clear") { trace.entries.length = 0; return sendJson(res, 200, { state: state() }); }
    if (name === "dummy-generate" || name === "dummy-send") return sendJson(res, 200, await dummy(name, body));
    const action = actions[name];
    if (!action) throw new HttpError(404, "알 수 없는 동작");
    const result = await action(body);
    loop.lastAt = Date.now();
    return sendJson(res, 200, { result: publicResult(result), state: state() });
  }

  await new Promise((resolve, reject) => { server.once("error", reject); server.listen(port, "127.0.0.1", resolve); });
  return {
    url: `http://127.0.0.1:${port}/`, client, faults, trace,
    stop: () => new Promise((resolve) => { clearInterval(timer); server.closeAllConnections?.(); server.close(() => resolve()); }),
  };
}

/** 화면이 보낸 스킬 ID. 경로에 그대로 들어가므로 ID 모양만 받는다. */
function skillIdOf(b) {
  if (typeof b.skillId !== "string" || !/^[A-Za-z0-9_-]{1,100}$/.test(b.skillId)) throw new HttpError(400, "스킬을 고르세요");
  return b.skillId;
}

class HttpError extends Error { constructor(status, message) { super(message); this.status = status; } }

function sendJson(res, status, value) {
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", ...SECURITY_HEADERS });
  res.end(JSON.stringify(value));
}

async function readJson(req) {
  const chunks = []; let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > 64 * 1024) throw new HttpError(413, "본문이 너무 큽니다");
    chunks.push(chunk);
  }
  if (!size) return {};
  try { return JSON.parse(Buffer.concat(chunks).toString("utf8")); } catch { throw new HttpError(400, "JSON 형식이 아닙니다"); }
}
