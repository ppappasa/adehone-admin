import test from "node:test";
import assert from "node:assert/strict";
import { maskDeep, maskBearer, maskEmail, maskPhone } from "../src/util.mjs";

test("토큰과 비밀번호는 가려지고 원본은 바뀌지 않는다", () => {
  const original = { password: "p@ss", session: { accessToken: "abc", refreshToken: "def", expiresAt: 1 }, details: { changeToken: "ct" }, name: "제인" };
  const masked = maskDeep(original);
  assert.deepEqual(masked, { password: "***", session: { accessToken: "***", refreshToken: "***", expiresAt: 1 }, details: { changeToken: "***" }, name: "제인" });
  assert.equal(original.session.accessToken, "abc");
});

test("이메일과 전화번호는 서버 콘솔과 같은 규칙으로 일부만 남긴다", () => {
  const original = { loginId: "jane", email: "jane.doe@corp.example.com", phone: "+82 10-1234-5678", me: { email: "a@b.co", phone: "010-1234-5678" } };
  assert.deepEqual(maskDeep(original), {
    loginId: "jane", email: "j***@corp.example.com", phone: "+** **-****-5678", me: { email: "a***@b.co", phone: "***-****-5678" },
  });
  assert.equal(original.email, "jane.doe@corp.example.com");
  assert.equal(maskEmail("홍길동@회사.한국"), "홍***@회사.한국");
  assert.equal(maskEmail("broken"), "***");
  assert.equal(maskPhone("1234567"), "***4567");
  // 형식 오류 시험처럼 숫자로 보낸 값도 가린다.
  assert.equal(maskDeep({ phone: 1012345678 }).phone, "******5678");
});

test("긴 문자열은 줄이고 Authorization은 앞 4자만 남긴다", () => {
  assert.match(maskDeep({ payloadB64: "x".repeat(300) }).payloadB64, /…\(300 chars\)$/);
  assert.equal(maskBearer("Bearer abcdefghijkl"), "Bearer abcd…(12 chars)");
  assert.equal(maskBearer(undefined), null);
});

test("2차 인증의 기기 ID와 숫자는 로그에 남지 않는다", () => {
  const body = { deviceId: "a".repeat(43), registrationToken: "t".repeat(40), code: "0427", deviceName: "시험 PC", currentPassword: "pw" };
  assert.deepEqual(maskDeep(body), { deviceId: "***", registrationToken: "***", code: "***", deviceName: "시험 PC", currentPassword: "***" });
});
