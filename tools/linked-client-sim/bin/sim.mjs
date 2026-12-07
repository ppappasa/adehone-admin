#!/usr/bin/env node
// 연계 클라이언트 시뮬레이터 CLI. 사용법은 README.md 참고.
import fs from "node:fs";
import { AdminApi } from "../src/admin-api.mjs";
import { startTempAdmin } from "../src/admin-server.mjs";
import { removeInstance, status, stop, writeInstance } from "../src/instance.mjs";

const HELP = `사용법: node bin/sim.mjs <명령> [옵션]

  up         시험용 관리자 서버(임시 폴더)와 시뮬레이터 화면을 함께 띄운다
  sim        이미 떠 있는 관리자 서버에 시뮬레이터 화면만 연결한다
  scenarios  시험용 관리자 서버를 새로 띄워 13장 인수 시험을 자동 실행한다
  status     up으로 띄운 시험판이 실행 중인지 본다
  stop       up으로 띄운 시험판을 종료한다 (이 도구가 띄운 것만 끈다)

옵션
  --admin-port <n>       시험용 관리자 서버 포트 (기본 up 18095, scenarios 18096)
  --sim-port <n>         시뮬레이터 화면 포트 (기본 18090). status·stop도 이 포트의 시험판을 본다
  --admin-bin <경로>     adehone-admin 실행 파일 (기본 target/debug/adehone-admin 또는 ADEHONE_ADMIN_BIN)
  --keep                 up: 이전 시험 데이터를 지우지 않고 이어서 쓴다
  --admin-origin <url>   sim: 연결할 관리자 서버 origin
  --lease-key-file <f>   sim: show-lease-public-key 출력(JSON)
  --status-interval <초> 주기 점검 간격을 바꾼다 (기본 서버의 nextCheckSeconds=60)
  --only S01,S05         scenarios: 일부만 실행
  --strict-known         scenarios: 알려진 결함도 실패로 본다
  --json                 scenarios, status: 결과를 JSON으로 출력
`;

function parse(argv) {
  const [cmd, ...rest] = argv;
  const opts = {};
  for (let i = 0; i < rest.length; i++) {
    const a = rest[i];
    if (!a.startsWith("--")) throw new Error(`알 수 없는 인자: ${a}`);
    const key = a.slice(2);
    if (["keep", "strict-known", "json"].includes(key)) opts[key] = true;
    else opts[key] = rest[++i];
  }
  return { cmd, opts };
}

let cleanup = [];
async function shutdown(code = 0) {
  for (const fn of cleanup.reverse()) { try { await fn(); } catch { /* 종료 중 오류는 무시 */ } }
  process.exit(code);
}
process.on("SIGINT", () => shutdown(0));
process.on("SIGTERM", () => shutdown(0));

async function main() {
  const argv = process.argv.slice(2);
  const { cmd, opts } = ["--help", "-h", "help"].includes(argv[0]) ? { cmd: argv[0], opts: {} } : parse(argv);
  const num = (v, d) => (v === undefined ? d : Number(v));

  if (cmd === "up") {
    const { startSimServer } = await import("../src/sim-server.mjs");
    const admin = await startTempAdmin({ bin: opts["admin-bin"], port: num(opts["admin-port"], 18095), fresh: !opts.keep });
    cleanup.push(() => admin.stop());
    const sim = await startSimServer({ origin: admin.origin, config: admin.lease, port: num(opts["sim-port"], 18090), statusIntervalSec: num(opts["status-interval"]), admin });
    cleanup.push(() => sim.stop());
    const simPort = num(opts["sim-port"], 18090);
    writeInstance({ pid: process.pid, simPort, adminPort: admin.port, startedAt: new Date().toISOString() });
    cleanup.push(() => removeInstance(simPort));
    console.log(`
시험용 관리자 서버   ${admin.origin}    (데이터: ${admin.dir})
관리자 콘솔          ${admin.consoleUrl}
  아이디 ${admin.adminLoginId}
  비밀번호 ${admin.adminPassword}     ← 이 임시 서버에서만 쓰는 값
시뮬레이터 화면      ${sim.url}

가입은 시뮬레이터에서 하고, 승인·반려는 관리자 콘솔에서 합니다. 종료: Ctrl+C`);
    return;
  }

  if (cmd === "sim") {
    const { startSimServer } = await import("../src/sim-server.mjs");
    if (!opts["admin-origin"] || !opts["lease-key-file"]) throw new Error("--admin-origin 과 --lease-key-file 이 필요합니다");
    const config = JSON.parse(fs.readFileSync(opts["lease-key-file"], "utf8"));
    const sim = await startSimServer({ origin: opts["admin-origin"], config, port: num(opts["sim-port"], 18090), statusIntervalSec: num(opts["status-interval"]) });
    cleanup.push(() => sim.stop());
    console.log(`시뮬레이터 화면 ${sim.url}  →  ${opts["admin-origin"]}  (종료: Ctrl+C)`);
    return;
  }

  if (cmd === "status") {
    const s = await status(num(opts["sim-port"], 18090));
    if (opts.json) console.log(JSON.stringify(s, null, 2));
    else if (s.state === "running") console.log(`실행 중: pid ${s.pid}, 시뮬레이터 http://127.0.0.1:${s.simPort}/, 관리자 서버 http://127.0.0.1:${s.adminPort} (${s.adminUp ? "응답함" : "응답 없음"}), 시작 ${s.startedAt}`);
    else if (s.state === "unmanaged") console.log(`포트 ${s.simPort}에서 무언가 실행 중이지만 이 도구가 띄운 기록이 없습니다(예전 실행일 수 있습니다). stop으로는 끌 수 없습니다.`);
    else if (s.state === "stale") console.log("실행 기록은 있지만 프로세스가 없습니다. stop을 실행하면 기록을 정리합니다.");
    else console.log("실행 중인 시험판이 없습니다.");
    return;
  }

  if (cmd === "stop") {
    const r = await stop(num(opts["sim-port"], 18090));
    console.log(r.detail);
    process.exitCode = ["stopped", "not-running"].includes(r.result) ? 0 : 1;
    return;
  }

  if (cmd === "scenarios") {
    const { createContext, runScenarios } = await import("../src/scenarios.mjs");
    const admin = await startTempAdmin({ bin: opts["admin-bin"], port: num(opts["admin-port"], 18096), fresh: true });
    cleanup.push(() => admin.stop());
    const ctx = createContext({ admin, adminApi: new AdminApi(admin.origin, admin.adminLoginId, admin.adminPassword) });
    const label = { pass: "통과", fail: "실패", known: "알려진 결함", fixed: "통과(결함 해소)" };
    const results = await runScenarios(ctx, {
      only: opts.only ? opts.only.split(",") : null,
      strictKnown: Boolean(opts["strict-known"]),
      onResult: (r) => { if (!opts.json) console.log(`${r.id.padEnd(4)} ${label[r.status].padEnd(10)} [${r.spec}] ${r.title}\n       ${r.detail}  (${r.ms}ms)`); },
    });
    if (opts.json) console.log(JSON.stringify(results, null, 2));
    const count = (s) => results.filter((r) => r.status === s).length;
    console.error(`\n통과 ${count("pass") + count("fixed")} / 알려진 결함 ${count("known")} / 실패 ${count("fail")}`);
    await shutdown(count("fail") > 0 ? 1 : 0);
    return;
  }

  console.log(HELP);
  process.exitCode = !cmd || ["--help", "-h", "help"].includes(cmd) ? 0 : 1;
}

main().catch(async (err) => { console.error(`오류: ${err.message}`); await shutdown(1); });
