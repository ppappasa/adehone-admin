import test from "node:test";
import assert from "node:assert/strict";
import { generatePassword, containsLoginId } from "../public/password.mjs";

const POLICY = { minLength: 10, maxLength: 128, forbidLoginId: true };

test("만든 비밀번호는 서버 규칙(길이, 아이디 미포함)을 지킨다", () => {
  for (let i = 0; i < 300; i++) {
    const loginId = ["jane.doe", "sim-", "demo", "lab-x", ""][i % 5];
    const password = generatePassword(POLICY, loginId);
    assert.ok(password.length >= 10 && password.length <= 128, password);
    assert.ok(!containsLoginId(password, loginId), `${password} contains ${loginId}`);
    assert.match(password, /[A-Z]/); assert.match(password, /[a-z]/); assert.match(password, /[0-9]/);
  }
});

test("아이디가 접두어와 겹쳐도 아이디를 포함하지 않는 값을 고른다", () => {
  const forced = (() => { let n = 0; return (k) => (n++ % 2 === 0 ? 0 : n % k); })(); // 첫 접두어 "Sim"을 자주 고르게 한다
  for (let i = 0; i < 100; i++) assert.ok(!containsLoginId(generatePassword(POLICY, "sim-", forced), "sim-"));
});

test("정책의 길이 범위를 따른다", () => {
  assert.ok(generatePassword({ minLength: 24, maxLength: 128 }).length >= 24);
  assert.ok(generatePassword({ minLength: 10, maxLength: 12 }).length <= 12);
});

test("매번 다른 값이 나온다", () => {
  assert.equal(new Set(Array.from({ length: 50 }, () => generatePassword(POLICY))).size, 50);
});
