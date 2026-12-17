import test from "node:test";
import assert from "node:assert/strict";
import { formatRequest, formatResponse, statusText } from "../public/format.mjs";

const signup = {
  id: 7, t: 0, who: "client", method: "POST", path: "/v1/synapse-lab/signups",
  reqHeaders: { "Idempotency-Key": "k-1", "Content-Type": "application/json" },
  req: { loginId: "jane.doe", password: "***", termsVersion: "2026-12-v1" },
  status: 202, code: null, ms: 12, note: null,
  resHeaders: { "content-type": "application/json" }, res: { status: "PENDING" },
};

test("보낸 요청과 받은 응답이 각각 요청줄·헤더·본문으로 나뉜다", () => {
  const req = formatRequest(signup);
  assert.match(req, /^POST \/v1\/synapse-lab\/signups\nIdempotency-Key: k-1\nContent-Type: application\/json\n\n\{/);
  assert.match(req, /"loginId": "jane\.doe"/);
  assert.doesNotMatch(req, /PENDING|HTTP 202/); // 응답 내용이 섞이지 않는다
  const res = formatResponse(signup);
  assert.match(res, /^HTTP 202\ncontent-type: application\/json\n\n\{\n {2}"status": "PENDING"\n\}$/);
  assert.doesNotMatch(res, /loginId|Idempotency-Key/); // 요청 내용이 섞이지 않는다
});

test("키와 머리글은 모두 영문이다(한글은 화면 제목에만 쓴다)", () => {
  const out = formatRequest({ ...signup, auth: "Bearer abcd…(12 chars)", reqHeaders: { Authorization: "Bearer abcd…(12 chars)" } }) + formatResponse(signup);
  assert.doesNotMatch(out, /[가-힣]/);
  for (const key of ["요청", "상태", "응답", "비고"]) assert.ok(!out.includes(key));
});

test("본문이 없는 요청, 연결 실패, 응답 유실을 구분한다", () => {
  assert.equal(formatRequest({ method: "GET", path: "/v1/synapse-lab/me", reqHeaders: { Authorization: "Bearer abcd…(43 chars)" }, req: null }), "GET /v1/synapse-lab/me\nAuthorization: Bearer abcd…(43 chars)");
  assert.equal(formatResponse({ status: "연결 실패", res: null }), "(no response)");
  const lost = formatResponse({ status: "202 → 유실", res: { status: "PENDING" }, resHeaders: {} });
  assert.match(lost, /^# the server sent this, but the client never received it\nHTTP 202\n\n\{/);
  assert.equal(statusText({ status: "연결 실패" }), "연결 실패");
  assert.equal(statusText({ status: 429, code: "too_many_attempts" }), "429 too_many_attempts");
});

test("예전 형식의 항목(reqHeaders 없음)도 보여 준다", () => {
  assert.equal(formatRequest({ method: "POST", path: "/x", auth: "Bearer abcd…(5 chars)", req: "{" }), "POST /x\nAuthorization: Bearer abcd…(5 chars)\n\n{");
  assert.equal(formatRequest({ method: "GET", path: "/x", auth: null }), "GET /x");
});
