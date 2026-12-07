import test from "node:test";
import assert from "node:assert/strict";
import { verifyLease } from "../src/lease.mjs";

// docs/client-integration-auth.md 1장·9장의 시험용 값
const config = { serverId: "srv_n11E32xSOPXziM9UkY1S0Q", kid: "lk_5FtlYrxxfFwDIKglt79G_w", publicKey: "kzHTjolu9kcPMBpJVgXWFepoA06HSFDhY4GdnbYdNyk=" };
const lease = {
  payloadB64: "eyJ2IjoxLCJraWQiOiJsa181RnRsWXJ4eGZGd0RJS2dsdDc5R193IiwidXNlcklkIjoidXNyX3RGZ1pQbjZwMllLb1VHWTR3SUNLNWciLCJkZXZpY2VJZCI6ImRldl9LeXE4eHJEWVluYlhhQ29RQXZrd1BnIiwic2VydmVySWQiOiJzcnZfbjExRTMyeFNPUFh6aU05VWtZMVMwUSIsImlzc3VlZEF0IjoxNzk2Mzc1NjQ0LCJleHBpcmVzQXQiOjE3OTY0NjIwNDR9",
  signatureB64: "jgldHwjRdikNBJTz8nWBM/DDqI2LD5Dq718ixcYATtL0xDdJbhmLUmvTXdG6dbT93jX/RP9axDwPB8H/KvFUDg==",
};
const bound = { config, userId: "usr_tFgZPn6p2YKoUGY4wICK5g", deviceId: "dev_Kyq8xrDYYnbXaCoQAvkwPg" };
const issued = 1796375644_000;

test("문서의 시험값은 서명이 검증된다", () => {
  assert.equal(verifyLease(lease, { ...bound, nowMs: issued + 1000 }).ok, true);
  assert.equal(verifyLease(lease, { config, skipBinding: true, nowMs: 0 }).ok, true);
});

test("만료 시각 이후에는 거부하되, 만료를 보지 않으면 통과한다", () => {
  const late = 1796462044_000 + 1;
  assert.equal(verifyLease(lease, { ...bound, nowMs: late }).reason, "expired");
  const r = verifyLease(lease, { ...bound, nowMs: late, checkExpiry: false });
  assert.equal(r.ok, true); assert.equal(r.expired, true);
});

test("서명·대상·설정이 다르면 이유별로 거부한다", () => {
  const now = issued + 1000;
  const flipped = { ...lease, signatureB64: "B" + lease.signatureB64.slice(1) };
  assert.equal(verifyLease(flipped, { ...bound, nowMs: now }).reason, "bad_signature");
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, config: { ...config, serverId: "srv_x" } }).reason, "server_mismatch");
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, config: { ...config, kid: "lk_x" } }).reason, "kid_mismatch");
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, userId: "usr_x" }).reason, "user_mismatch");
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, deviceId: "dev_x" }).reason, "device_mismatch");
  assert.equal(verifyLease({ payloadB64: "!!", signatureB64: "!!" }, { ...bound, nowMs: now }).reason, "malformed");
  assert.equal(verifyLease(null, { ...bound, nowMs: now }).reason, "malformed");
});

test("마지막 서버 시각보다 PC 시계가 이전이면 거부한다(5초 오차 허용)", () => {
  const now = issued + 1000;
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, lastServerTimeMs: now + 60_000 }).reason, "clock_rollback");
  assert.equal(verifyLease(lease, { ...bound, nowMs: now, lastServerTimeMs: now + 3000 }).ok, true);
});
