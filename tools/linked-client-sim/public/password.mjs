// 가입 시험용 비밀번호를 만든다. 연동 규격(docs/client-integration-auth.md 5.2)에 고정된 서버 규칙에 맞게 만들며,
// 브라우저 화면과 단위 시험이 함께 쓴다. 서버는 규칙을 내려 주지 않는다(ADR-0015).
// 서버는 비밀번호 규칙 검사를 끌 수 없으므로, 규칙 검사를 해제한 시험에서는 사람이 규칙을 맞추는 대신 이 값을 입력한다.

/** 연동 규격에 고정된 비밀번호 규칙. */
export const PASSWORD_POLICY = Object.freeze({ minLength: 10, maxLength: 128, forbidLoginId: true });

const PREFIXES = ["Sim", "Lab", "Test", "Demo"];
const LETTERS = "abcdefghjkmnpqrstuvwxyz"; // 헷갈리는 글자(i, l, o)는 뺀다
const DIGITS = "23456789";

function defaultRandom(n) {
  const buf = new Uint32Array(1);
  globalThis.crypto.getRandomValues(buf);
  return buf[0] % n;
}

/** 서버 규칙: 길이 범위, 아이디 포함 금지(대소문자 무시). */
export function containsLoginId(password, loginId) {
  const id = String(loginId ?? "").trim().toLowerCase();
  return id.length > 0 && password.toLowerCase().includes(id);
}

/**
 * @param {{minLength?:number, maxLength?:number}} policy 비밀번호 규칙(기본은 PASSWORD_POLICY)
 * @param {string} loginId 입력 중인 아이디(비밀번호에 들어가면 안 된다)
 * @param {(n:number)=>number} random 시험에서 바꿔 끼운다
 */
export function generatePassword(policy = PASSWORD_POLICY, loginId = "", random = defaultRandom) {
  const min = Number(policy.minLength) || 10;
  const max = Number(policy.maxLength) || 128;
  for (let attempt = 0; attempt < 50; attempt++) {
    const prefix = PREFIXES[(random(PREFIXES.length) + attempt) % PREFIXES.length]; // 아이디와 겹치면 다음 시도에서 접두어를 바꾼다
    const bodyLength = Math.min(Math.max(12, min - prefix.length - 1), Math.max(max - prefix.length - 1, 1));
    const chars = Array.from({ length: bodyLength }, () => LETTERS[random(LETTERS.length)]);
    chars[chars.length - 1] = DIGITS[random(DIGITS.length)]; // 숫자가 하나는 들어가게 한다
    const password = `${prefix}-${chars.join("")}`;
    if (password.length >= min && password.length <= max && !containsLoginId(password, loginId)) return password;
  }
  throw new Error("규칙에 맞는 비밀번호를 만들지 못했습니다(아이디나 정책을 확인하세요)");
}
