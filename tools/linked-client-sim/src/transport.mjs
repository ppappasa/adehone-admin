// 관리자 서버로 가는 HTTP 통로. 요청 기록(trace)과 장애 주입을 여기서 처리한다.
import { maskBearer, maskDeep } from "./util.mjs";

export class NetworkError extends Error {
  constructor(message, injected = false) {
    super(message);
    this.injected = injected;
  }
}

/** 요청 기록. 최근 500건만 유지한다. 토큰과 비밀번호는 가려서 저장한다. */
export class TraceLog {
  #seq = 0;
  entries = [];
  add(entry) {
    const full = { id: ++this.#seq, t: Date.now(), ...entry };
    this.entries.push(full);
    if (this.entries.length > 500) this.entries.shift();
    return full;
  }
  since(id) { return this.entries.filter((e) => e.id > id); }
  get lastId() { return this.#seq; }
  count(predicate, afterId = 0) { return this.entries.filter((e) => e.id > afterId && predicate(e)).length; }
}

/**
 * 장애 주입 설정. 화면과 시나리오가 같은 객체를 바꾼다.
 *  offline: 모든 요청이 연결 실패
 *  delayMs: 요청 전 지연
 *  tamperLease: 응답의 허가증 서명을 깨뜨림
 *  rules: [{kind:"drop"|"5xx", match:"/auth/refresh", remaining:1}]
 *    drop = 서버는 처리했지만 응답이 유실됨, 5xx = 서버에 보내지 않고 503
 */
export function newFaults() {
  return { offline: false, delayMs: 0, tamperLease: false, rules: [] };
}

function takeRule(faults, kind, path) {
  const rule = faults.rules.find((r) => r.kind === kind && r.remaining > 0 && path.includes(r.match));
  if (rule) rule.remaining -= 1;
  faults.rules = faults.rules.filter((r) => r.remaining > 0);
  return rule;
}

// 응답 헤더는 클라이언트가 판단에 쓰는 것만 남긴다.
const SHOWN_RESPONSE_HEADERS = ["content-type", "retry-after"];
function pickHeaders(headers = {}) {
  const out = {};
  for (const name of SHOWN_RESPONSE_HEADERS) if (headers[name] !== undefined) out[name] = headers[name];
  return out;
}

function flipSignature(lease) {
  const sig = lease.signatureB64;
  return { ...lease, signatureB64: (sig[0] === "A" ? "B" : "A") + sig.slice(1) };
}

export class Transport {
  /** @param {{origin:string, trace:TraceLog, faults?:object, who?:string}} options */
  constructor({ origin, trace, faults = newFaults(), who = "client", timeoutMs = 10000 }) {
    this.origin = origin.replace(/\/+$/, "");
    this.trace = trace;
    this.faults = faults;
    this.who = who;
    this.timeoutMs = timeoutMs;
  }

  /** @returns {{status:number, headers:object, text:string, json:any}} 연결 실패는 NetworkError */
  async send({ method, path, headers = {}, body, raw }) {
    const started = performance.now();
    const note = [];
    // 실제로 보낼 헤더와 본문. 장애 주입으로 보내지 못한 요청도 같은 모양으로 기록한다.
    const h = { ...headers };
    let payload = raw;
    if (body !== undefined) { payload = JSON.stringify(body); h["Content-Type"] ??= "application/json"; }
    else if (raw !== undefined) h["Content-Type"] ??= "application/json";
    const reqHeaders = Object.fromEntries(Object.entries(h).map(([k, v]) => [k, k.toLowerCase() === "authorization" ? maskBearer(v) : v]));
    const record = (status, res) => this.trace.add({
      who: this.who, method, path,
      auth: maskBearer(headers.Authorization),
      reqHeaders,
      resHeaders: res ? pickHeaders(res.headers) : null,
      status, code: res?.json?.code ?? null,
      ms: Math.round(performance.now() - started),
      note: note.join(", ") || null,
      req: body !== undefined ? maskDeep(body) : raw !== undefined ? String(raw).slice(0, 200) : null,
      res: res ? (res.json ? maskDeep(res.json) : res.text.slice(0, 300)) : null,
    });

    if (this.faults.offline) {
      note.push("장애 주입: 오프라인");
      record("연결 실패", null);
      throw new NetworkError("연결 실패(주입)", true);
    }
    if (this.faults.delayMs > 0) { note.push(`지연 ${this.faults.delayMs}ms`); await new Promise((r) => setTimeout(r, this.faults.delayMs)); }
    if (takeRule(this.faults, "5xx", path)) {
      note.push("장애 주입: 503 응답");
      const res = { status: 503, headers: {}, text: '{"code":"fault_injected","message":"injected"}', json: { code: "fault_injected", message: "injected" } };
      record(503, res);
      return res;
    }

    let response, text;
    try {
      response = await fetch(this.origin + path, {
        method, headers: h, body: payload, redirect: "manual", // 리다이렉트를 따라가지 않는다(규격 1장)
        signal: AbortSignal.timeout(this.timeoutMs),
      });
      text = await response.text();
    } catch (err) {
      record("연결 실패", null);
      throw new NetworkError(`연결 실패: ${err.cause?.code ?? err.message}`);
    }

    let json;
    try { json = JSON.parse(text); } catch { /* 일반 텍스트 오류(규격 2장)는 json 없이 돌려준다 */ }
    const res = { status: response.status, headers: Object.fromEntries(response.headers), text, json };

    if (takeRule(this.faults, "drop", path)) {
      note.push("장애 주입: 응답 유실(서버는 처리함)");
      record(`${res.status} → 유실`, res);
      throw new NetworkError("응답 유실(주입)", true);
    }
    if (this.faults.tamperLease && res.json?.lease?.signatureB64) {
      note.push("장애 주입: 허가증 서명 변조");
      res.json = { ...res.json, lease: flipSignature(res.json.lease) };
    }
    record(res.status, res);
    return res;
  }
}
