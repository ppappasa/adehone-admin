// `up`으로 띄운 시험판의 실행 정보(pid 등)를 파일로 남기고, 상태 확인과 종료를 맡는다.
// 종료는 파일에 적힌 pid가 정말 시뮬레이터(`sim.mjs up`)일 때만 한다. 이름으로 프로세스를 찾아 끄지 않는다.
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { TOOL_DIR } from "./admin-server.mjs";
import { sleep } from "./util.mjs";

export const DEFAULT_DIR = path.join(TOOL_DIR, ".sim-data");
export const instanceFile = (simPort, dir = DEFAULT_DIR) => path.join(dir, `up-${simPort}.json`);

export function writeInstance(info, dir = DEFAULT_DIR) {
  fs.mkdirSync(dir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(instanceFile(info.simPort, dir), JSON.stringify(info, null, 2), { mode: 0o600 });
}

export function readInstance(simPort, dir = DEFAULT_DIR) {
  try { return JSON.parse(fs.readFileSync(instanceFile(simPort, dir), "utf8")); } catch { return null; }
}

export function removeInstance(simPort, dir = DEFAULT_DIR) {
  fs.rmSync(instanceFile(simPort, dir), { force: true });
}

/** pid의 명령줄. 없는 프로세스면 null. */
export function commandOf(pid) {
  try { return execFileSync("ps", ["-o", "command=", "-p", String(pid)], { encoding: "utf8" }).trim() || null; } catch { return null; }
}

/** `node …/bin/sim.mjs up …` 모양인지 본다. pid가 다른 프로세스에 다시 쓰였을 때 잘못 끄지 않기 위한 확인이다. */
export function isSimProcess(command) {
  return typeof command === "string" && /(^|\s)\S*bin\/sim\.mjs\s+up(\s|$)/.test(command);
}

async function reachable(url) {
  try { await fetch(url, { signal: AbortSignal.timeout(1000) }); return true; } catch { return false; }
}

export async function status(simPort, dir = DEFAULT_DIR) {
  const info = readInstance(simPort, dir);
  const command = info ? commandOf(info.pid) : null;
  const managed = Boolean(info) && isSimProcess(command);
  const simUp = await reachable(`http://127.0.0.1:${simPort}/`);
  const adminUp = info ? await reachable(`http://127.0.0.1:${info.adminPort}/readyz`) : false;
  let state;
  if (managed) state = "running";
  else if (simUp) state = "unmanaged"; // 떠 있지만 이 도구가 띄운 기록이 없다(예전 실행 등)
  else state = info ? "stale" : "stopped";
  return { state, simPort, adminPort: info?.adminPort ?? null, pid: managed ? info.pid : null, startedAt: info?.startedAt ?? null, simUp, adminUp };
}

/**
 * @returns {Promise<{result:"stopped"|"not-running"|"refused"|"unmanaged"|"timeout", pid?:number, detail:string}>}
 */
export async function stop(simPort, { dir = DEFAULT_DIR, timeoutMs = 10_000 } = {}) {
  const info = readInstance(simPort, dir);
  if (!info) {
    if (await reachable(`http://127.0.0.1:${simPort}/`)) {
      return { result: "unmanaged", detail: `포트 ${simPort}에서 무언가 실행 중이지만 이 도구가 띄운 기록이 없어 끄지 않았습니다. 프로세스 번호를 확인해 직접 종료하세요: lsof -nP -t -iTCP:${simPort} -sTCP:LISTEN` };
    }
    return { result: "not-running", detail: "실행 중인 시험판이 없습니다." };
  }
  const command = commandOf(info.pid);
  if (!command) {
    removeInstance(simPort, dir);
    return { result: "not-running", detail: "이미 종료되어 있었습니다(남은 실행 기록을 지웠습니다)." };
  }
  if (!isSimProcess(command)) {
    removeInstance(simPort, dir);
    return { result: "refused", pid: info.pid, detail: `실행 기록의 pid ${info.pid}는 시뮬레이터가 아니어서 끄지 않았습니다(다른 프로세스가 같은 번호를 쓰고 있습니다). 실행 기록만 지웠습니다.` };
  }
  process.kill(info.pid, "SIGTERM"); // 시뮬레이터가 종료 처리에서 시험용 관리자 서버도 함께 끈다
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline && commandOf(info.pid)) await sleep(100);
  if (commandOf(info.pid)) return { result: "timeout", pid: info.pid, detail: `종료 요청을 보냈지만 ${timeoutMs / 1000}초 안에 끝나지 않았습니다. pid ${info.pid}를 확인하세요.` };
  removeInstance(simPort, dir);
  return { result: "stopped", pid: info.pid, detail: `시험판을 종료했습니다(pid ${info.pid}).` };
}
