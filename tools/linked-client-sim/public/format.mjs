// 요청 로그 한 건을 "보낸 요청"과 "받은 응답"의 원문 모양으로 만든다. 브라우저 화면과 단위 시험이 함께 쓴다.
// 헤더 이름과 JSON 키는 실제 HTTP 그대로(영문)이다. 한글은 화면 제목과 안내에만 쓴다.

export function prettyBody(value) {
  if (value === null || value === undefined || value === "") return "";
  return typeof value === "string" ? value : JSON.stringify(value, null, 2);
}

function headerLines(headers) {
  return Object.entries(headers ?? {}).map(([name, value]) => `${name}: ${value}`);
}

/** @param {object} entry /sim/trace의 한 항목 */
export function formatRequest(entry) {
  // 예전 형식의 항목(reqHeaders 없음)도 보여 줄 수 있게 auth에서 되살린다.
  const headers = entry.reqHeaders ?? (entry.auth ? { Authorization: entry.auth } : {});
  const head = [`${entry.method} ${entry.path}`, ...headerLines(headers)].join("\n");
  const body = prettyBody(entry.req);
  return body ? `${head}\n\n${body}` : head;
}

/** 응답 없이 끝난 요청(연결 실패)과 응답을 받고도 잃은 요청(유실)을 구분한다. */
export function formatResponse(entry) {
  const received = typeof entry.status === "number";
  const lost = !received && entry.res !== null && entry.res !== undefined;
  if (!received && !lost) return "(no response)";
  const status = received ? entry.status : parseInt(entry.status, 10);
  const head = [`HTTP ${status}`, ...headerLines(entry.resHeaders)].join("\n");
  const body = prettyBody(entry.res);
  const text = body ? `${head}\n\n${body}` : head;
  return lost ? `# the server sent this, but the client never received it\n${text}` : text;
}

export function statusText(entry) {
  if (typeof entry.status === "number") return `${entry.status}${entry.code ? " " + entry.code : ""}`;
  return String(entry.status);
}
