// 공통 도구: 비밀값 가리기, 대기, base64.
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const SECRET_KEYS = new Set([
  "password", "currentPassword", "newPassword", "temporaryPassword",
  "accessToken", "refreshToken", "changeToken", "csrfToken", "signatureB64",
  // 2차 인증(ADR-0049): 기기 ID는 이 PC의 비밀이고, 숫자는 웹에서 방금 본 일회용 값이다.
  "deviceId", "registrationToken", "code",
]);

// 개인정보(ADR-0026): 서버 콘솔과 같은 규칙으로 일부만 남긴다. 요청 로그와 실행 기록에 그대로 남기지 않는다.
export function maskEmail(email) {
  const at = email.indexOf("@");
  return at < 0 ? "***" : `${[...email.slice(0, at)].slice(0, 1).join("")}***${email.slice(at)}`;
}

export function maskPhone(phone) {
  const digits = (phone.match(/\d/g) ?? []).length;
  let seen = 0;
  return phone.replace(/\d/g, (d) => (++seen + 4 <= digits ? "*" : d));
}

const PERSONAL_KEYS = { email: maskEmail, phone: maskPhone };

/** 로그와 화면에 내보내기 전에 비밀값과 연락처를 가리고 긴 문자열을 줄인다. 원본은 바꾸지 않는다. */
export function maskDeep(value, depth = 0) {
  if (depth > 6) return "…";
  if (Array.isArray(value)) return value.slice(0, 50).map((v) => maskDeep(v, depth + 1));
  if (value && typeof value === "object") {
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      if (typeof v === "string" && SECRET_KEYS.has(k)) out[k] = "***";
      // 형식 오류 시험처럼 숫자로 보낸 값도 가린다.
      else if ((typeof v === "string" || typeof v === "number") && PERSONAL_KEYS[k]) out[k] = PERSONAL_KEYS[k](String(v));
      else out[k] = maskDeep(v, depth + 1);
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
