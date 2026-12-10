// 시나리오가 함께 쓰는 확인 도구. Check는 "기대와 다름"(시나리오 실패)이고, 그 밖의 예외는 도구 오류다.
export class Check extends Error {}

export function expect(res, status, code, what = "응답") {
  const got = `${res.status}${res.code ? " " + res.code : ""}`;
  if (res.status !== status || (code && res.code !== code)) {
    throw new Check(`${what}: ${status}${code ? " " + code : ""} 기대, 실제 ${got}`);
  }
}

export const ok = (cond, msg) => { if (!cond) throw new Check(msg); };
