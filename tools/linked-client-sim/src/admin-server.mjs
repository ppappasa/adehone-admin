// 시험용 관리자 서버를 임시 폴더에 만들어 띄운다. 운영·시연 데이터는 건드리지 않는다.
import { spawn, execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sleep } from "./util.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
export const TOOL_DIR = path.resolve(here, "..");
export const REPO_DIR = path.resolve(TOOL_DIR, "..", "..");

export function defaultBinary() {
  return process.env.ADEHONE_ADMIN_BIN ?? path.join(REPO_DIR, "target", "debug", "adehone-admin");
}

async function reachable(origin) {
  try { await fetch(`${origin}/v1/adehone/signup-form`, { signal: AbortSignal.timeout(1000) }); return true; } catch { return false; }
}

/**
 * @param {{bin?:string, port?:number, dir?:string, fresh?:boolean}} options
 * 같은 폴더를 다시 쓰려면 fresh:false. 기본은 폴더를 비우고 새로 만든다.
 */
export async function startTempAdmin({ bin = defaultBinary(), port = 18095, dir, fresh = true } = {}) {
  if (!fs.existsSync(bin)) {
    throw new Error(`관리자 서버 실행 파일이 없습니다: ${bin}\n  cargo build -p adehone-api --bin adehone-admin  (또는 ADEHONE_ADMIN_BIN 지정)`);
  }
  const origin = `http://127.0.0.1:${port}`;
  if (await reachable(origin)) throw new Error(`포트 ${port}를 이미 쓰는 서버가 있습니다. 다른 포트를 지정하세요(--admin-port).`);

  dir ??= path.join(TOOL_DIR, ".sim-data", `admin-${port}`);
  const statePath = path.join(dir, "state.json");
  const files = { db: path.join(dir, "admin.sqlite"), blobs: path.join(dir, "blobs"), key: path.join(dir, "master.key") };
  const env = {
    ...process.env,
    ADEHONE_DATABASE_URL: `sqlite://${files.db}`,
    ADEHONE_BLOB_DIR: files.blobs,
    ADEHONE_MASTER_KEY_FILE: files.key,
    ADEHONE_BIND: `127.0.0.1:${port}`,
  };
  const run = (args, input) => execFileSync(bin, args, { env, input, encoding: "utf8", stdio: ["pipe", "pipe", "pipe"] });

  let state;
  if (!fresh && fs.existsSync(statePath)) {
    state = JSON.parse(fs.readFileSync(statePath, "utf8"));
  } else {
    fs.rmSync(dir, { recursive: true, force: true });
    fs.mkdirSync(files.blobs, { recursive: true, mode: 0o700 });
    run(["init"]);
    const lease = JSON.parse(run(["show-lease-public-key"]));
    const adminPassword = `Sim-${crypto.randomBytes(12).toString("base64url")}-9a`; // 이 서버에서만 쓰는 임시 값
    run(["bootstrap-admin", "sysadmin", "관리자", "-", "Engineering"], adminPassword);
    state = { lease, adminLoginId: "sysadmin", adminPassword };
    fs.writeFileSync(statePath, JSON.stringify(state, null, 2), { mode: 0o600 });
  }

  const logPath = path.join(dir, "server.log");
  const log = fs.openSync(logPath, "a");
  const child = spawn(bin, [], { env, stdio: ["ignore", log, log] });
  let exited = false;
  child.on("exit", () => { exited = true; });

  for (let i = 0; i < 100; i++) {
    if (exited) throw new Error(`관리자 서버가 바로 종료되었습니다. 로그: ${logPath}`);
    if (await reachable(origin)) break;
    if (i === 99) { child.kill(); throw new Error(`관리자 서버가 응답하지 않습니다. 로그: ${logPath}`); }
    await sleep(150);
  }

  return {
    origin, port, dir, logPath, dbPath: files.db,
    lease: state.lease, adminLoginId: state.adminLoginId, adminPassword: state.adminPassword,
    consoleUrl: `${origin}/console/`,
    /** 시험용 DB를 직접 고친다(토큰 만료·잠금 만료를 흉내 낼 때). 이 임시 DB에서만 쓴다. */
    sqlite: (sql) => execFileSync("sqlite3", ["-cmd", ".timeout 5000", files.db, sql], { encoding: "utf8" }).trim(),
    async stop() {
      if (exited) return;
      child.kill("SIGTERM");
      for (let i = 0; i < 40 && !exited; i++) await sleep(50);
      if (!exited) child.kill("SIGKILL");
    },
  };
}
