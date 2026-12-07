import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { commandOf, instanceFile, isSimProcess, readInstance, status, stop, writeInstance } from "../src/instance.mjs";

const freePort = () => new Promise((resolve) => { const s = net.createServer().listen(0, "127.0.0.1", () => { const { port } = s.address(); s.close(() => resolve(port)); }); });
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), "sim-instance-"));
const sleepProcess = () => spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: "ignore" });
const exited = (child) => new Promise((resolve) => child.once("exit", resolve));

test("시뮬레이터의 up 명령줄만 알아본다", () => {
  assert.ok(isSimProcess("node bin/sim.mjs up"));
  assert.ok(isSimProcess("node tools/linked-client-sim/bin/sim.mjs up --admin-port 18097 --sim-port 18091"));
  assert.ok(isSimProcess("/usr/local/bin/node /Users/x/repo/tools/linked-client-sim/bin/sim.mjs up --keep"));
  for (const other of ["node bin/sim.mjs scenarios", "node bin/sim.mjs sim --admin-origin x", "node other/sim.mjs up", "vim bin/sim.mjs", "sleep 100", "", null]) assert.ok(!isSimProcess(other), String(other));
});

test("실행 중인 시험판이 없으면 아무것도 끄지 않는다", async () => {
  const dir = tmp(), port = await freePort();
  assert.equal((await status(port, dir)).state, "stopped");
  assert.equal((await stop(port, { dir })).result, "not-running");
});

test("실행 기록의 프로세스가 이미 없으면 기록만 정리한다", async () => {
  const dir = tmp(), port = await freePort();
  const child = sleepProcess(); const pid = child.pid;
  child.kill(); await exited(child);
  writeInstance({ pid, simPort: port, adminPort: 1, startedAt: "x" }, dir);
  assert.equal((await status(port, dir)).state, "stale");
  const r = await stop(port, { dir });
  assert.equal(r.result, "not-running");
  assert.equal(readInstance(port, dir), null);
});

test("pid가 시뮬레이터가 아니면 끄지 않는다(pid 재사용 방어)", async () => {
  const dir = tmp(), port = await freePort();
  const child = sleepProcess();
  try {
    writeInstance({ pid: child.pid, simPort: port, adminPort: 1, startedAt: "x" }, dir);
    assert.ok(commandOf(child.pid));
    const r = await stop(port, { dir });
    assert.equal(r.result, "refused");
    assert.ok(commandOf(child.pid), "다른 프로세스는 살아 있어야 한다");
    assert.ok(!fs.existsSync(instanceFile(port, dir)));
  } finally { child.kill(); await exited(child); }
});

test("기록 없이 포트가 열려 있으면 끄지 않고 알려 준다", async () => {
  const dir = tmp();
  const server = http.createServer((req, res) => res.end("ok"));
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const port = server.address().port;
  try {
    const r = await stop(port, { dir });
    assert.equal(r.result, "unmanaged");
    assert.match(r.detail, /lsof -nP -t -iTCP:\d+ -sTCP:LISTEN/);
    assert.equal((await status(port, dir)).state, "unmanaged");
  } finally { server.closeAllConnections(); await new Promise((r) => server.close(r)); }
});
