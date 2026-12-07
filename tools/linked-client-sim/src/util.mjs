// 공통 도구: 비밀값 가리기, 대기, base64.
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const SECRET_KEYS = new Set([
  "password", "currentPassword", "newPassword", "temporaryPassword",
  "accessToken", "refreshToken", "changeToken", "csrfToken", "signatureB64",
]);

/** 로그와 화면에 내보내기 전에 비밀값을 가리고 긴 문자열을 줄인다. 원본은 바꾸지 않는다. */
export function maskDeep(value, depth = 0) {
  if (depth > 6) return "…";
  if (Array.isArray(value)) return value.slice(0, 50).map((v) => maskDeep(v, depth + 1));
  if (value && typeof value === "object") {
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      out[k] = SECRET_KEYS.has(k) && typeof v === "string" ? "***" : maskDeep(v, depth + 1);
    }
    return out;
  }
  if (typeof value === "string" && value.length > 160) return value.slice(0, 48) + `…(${value.length} chars)`;
  return value;
}

export function maskBearer(header) {
  if (!header) return null;
  const token = header.replace(/^Bearer\s+/i, "");
  return `Bearer ${token.slice(0, 4)}…(${token.length} chars)`;
}

export const b64 = (buf) => Buffer.from(buf).toString("base64");
export const randomSuffix = (n = 6) =>
  Array.from({ length: n }, () => "abcdefghijkmnpqrstuvwxyz23456789"[Math.floor(Math.random() * 32)]).join("");
