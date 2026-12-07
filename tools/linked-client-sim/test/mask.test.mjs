import test from "node:test";
import assert from "node:assert/strict";
import { maskDeep, maskBearer } from "../src/util.mjs";

test("토큰과 비밀번호는 가려지고 원본은 바뀌지 않는다", () => {
  const original = { password: "p@ss", session: { accessToken: "abc", refreshToken: "def", expiresAt: 1 }, details: { changeToken: "ct" }, name: "제인" };
  const masked = maskDeep(original);
  assert.deepEqual(masked, { password: "***", session: { accessToken: "***", refreshToken: "***", expiresAt: 1 }, details: { changeToken: "***" }, name: "제인" });
  assert.equal(original.session.accessToken, "abc");
});

test("긴 문자열은 줄이고 Authorization은 앞 4자만 남긴다", () => {
  assert.match(maskDeep({ payloadB64: "x".repeat(300) }).payloadB64, /…\(300 chars\)$/);
  assert.equal(maskBearer("Bearer abcdefghijkl"), "Bearer abcd…(12 chars)");
  assert.equal(maskBearer(undefined), null);
});
