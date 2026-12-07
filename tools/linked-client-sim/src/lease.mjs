// 사용 허가증(lease) 검증. docs/client-integration-auth.md 9장의 순서를 따른다.
import crypto from "node:crypto";

const STD_B64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/;

function decodeStrict(text) {
  if (typeof text !== "string" || !STD_B64.test(text)) return null;
  return Buffer.from(text, "base64");
}

/**
 * @param lease  {payloadB64, signatureB64}
 * @param opts   config {serverId, kid, publicKey}, userId, deviceId, nowMs,
 *               lastServerTimeMs(선택), checkExpiry(기본 true), skipBinding(서명만 확인)
 * @returns {{ok:true, payload, expired:boolean}|{ok:false, reason:string}}
 */
export function verifyLease(lease, opts) {
  const { config, userId, deviceId, nowMs, lastServerTimeMs = 0, checkExpiry = true, skipBinding = false } = opts;
  if (!lease || typeof lease !== "object") return { ok: false, reason: "malformed" };
  const raw = decodeStrict(lease.payloadB64);
  const sig = decodeStrict(lease.signatureB64);
  if (!raw || !sig || sig.length !== 64) return { ok: false, reason: "malformed" };

  const pub = decodeStrict(config.publicKey);
  if (!pub || pub.length !== 32) return { ok: false, reason: "bad_config" };
  let signed = false;
  try {
    const key = crypto.createPublicKey({
      key: { kty: "OKP", crv: "Ed25519", x: pub.toString("base64url") },
      format: "jwk",
    });
    signed = crypto.verify(null, raw, key, sig); // 풀어낸 바이트 그대로 확인한다. 다시 직렬화하지 않는다.
  } catch {
    return { ok: false, reason: "bad_signature" };
  }
  if (!signed) return { ok: false, reason: "bad_signature" };

  let payload;
  try { payload = JSON.parse(raw.toString("utf8")); } catch { return { ok: false, reason: "malformed" }; }
  if (skipBinding) return { ok: true, payload, expired: false };

  if (payload.v !== 1) return { ok: false, reason: "version" };
  if (payload.kid !== config.kid) return { ok: false, reason: "kid_mismatch" };
  if (payload.serverId !== config.serverId) return { ok: false, reason: "server_mismatch" };
  if (payload.userId !== userId) return { ok: false, reason: "user_mismatch" };
  if (payload.deviceId !== deviceId) return { ok: false, reason: "device_mismatch" };

  const expired = !(payload.expiresAt * 1000 > nowMs);
  if (checkExpiry && expired) return { ok: false, reason: "expired" };
  // 마지막으로 확인한 서버 시각보다 PC 시계가 이전이면 온라인 확인을 요구한다(허용 오차 5초).
  if (lastServerTimeMs && nowMs < lastServerTimeMs - 5000) return { ok: false, reason: "clock_rollback" };
  return { ok: true, payload, expired };
}
