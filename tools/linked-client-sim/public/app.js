// 시뮬레이터 화면. 서버가 준 값은 모두 textContent로만 그린다.
import { formatRequest, formatResponse, statusText } from "/format.mjs";
import { containsLoginId, generatePassword, PASSWORD_POLICY } from "/password.mjs";

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => [...root.querySelectorAll(sel)];

async function api(name, body, method = "POST") {
  const res = await fetch(`/sim/${name}`, {
    method, headers: { "X-Sim": "1", "Content-Type": "application/json" },
    body: method === "GET" ? undefined : JSON.stringify(body ?? {}),
  });
  const data = await res.json();
  if (!res.ok) throw new Error(data.error ?? `HTTP ${res.status}`);
  return data;
}

function text(tag, value, className) {
  const node = document.createElement(tag);
  node.textContent = value ?? "";
  if (className) node.className = className;
  return node;
}

let current = null; // 마지막 /sim/state
let form = null; // 마지막 signup-settings 응답
let traceAfter = 0;
let selectedTrace = null;
const traceRows = new Map();

// ---- 탭 ------------------------------------------------------------------
function selectTab(name) {
  for (const b of $$("#tabs button")) b.setAttribute("aria-selected", String(b.dataset.tab === name));
  for (const p of $$(".tabpane")) p.hidden = p.dataset.pane !== name;
}
$("#tabs").addEventListener("click", (e) => { const b = e.target.closest("button[data-tab]"); if (b) selectTab(b.dataset.tab); });

// ---- 결과 표시 -------------------------------------------------------------
function showResult(label, r) {
  const box = $("#result");
  box.replaceChildren();
  const cls = r.status === 0 ? "s0" : `s${String(r.status)[0]}`;
  const head = text("div", `${label}  →  ${r.status === 0 ? "연결 실패" : r.status}${r.code ? "  " + r.code : ""}`, `line ${cls}`);
  box.append(head);
  if (r.details) box.append(text("pre", `details: ${JSON.stringify(r.details)}`, "mono"));
  if (r.retryAfter) box.append(text("div", `Retry-After: ${r.retryAfter}초`, "muted"));
  const body = typeof r.body === "string" ? r.body : JSON.stringify(r.body, null, 2);
  if (body) box.append(text("pre", body, "mono"));
}

async function run(label, name, body, button) {
  if (button) button.disabled = true;
  try {
    const { result, state } = await api(name, body);
    current = state;
    showResult(label, result);
    render();
    return result;
  } catch (err) {
    showResult(label, { status: 0, code: "sim_error", body: err.message });
  } finally {
    if (button) button.disabled = false;
    pollTrace();
  }
}

// ---- 상태 그리기 ------------------------------------------------------------
const PHASE = { loggedOut: ["로그아웃", ""], passwordChange: ["비밀번호 변경 필요", "warn"], registerDevice: ["이 PC 등록 필요", "warn"], deviceMismatch: ["등록된 PC가 아님", "bad"], active: ["로그인됨", "ok"], revoked: ["승인 철회됨", "bad"] };

function fmtTime(ms) { return ms ? new Date(ms).toLocaleString("ko-KR", { hour12: false }) : "-"; }

function render() {
  if (!current) return;
  const c = current.client;
  const [label, cls] = PHASE[c.phase] ?? [c.phase, ""];
  const phase = $("#phase"); phase.textContent = label; phase.className = `badge ${cls}`;

  const target = $("#target"); target.replaceChildren();
  const add = (k, v, href) => { target.append(text("dt", k)); const dd = document.createElement("dd"); if (href) { const a = text("a", v); a.href = href; a.target = "_blank"; a.rel = "noreferrer"; dd.append(a); } else dd.textContent = v; target.append(dd); };
  add("관리자 서버", current.target.origin);
  if (current.target.consoleUrl) add("콘솔", `${current.target.consoleUrl} (${current.target.adminLoginId})`, current.target.consoleUrl);

  renderDummy();
  clearOwnedSkillsIfUserChanged();

  $("#change-form").hidden = c.phase !== "passwordChange";
  $("#register-form").hidden = c.phase !== "registerDevice";
  $("#mismatch-form").hidden = c.phase !== "deviceMismatch";
  $("#login-form").hidden = ["passwordChange", "registerDevice", "deviceMismatch"].includes(c.phase);
  if (c.phase === "deviceMismatch" && c.mismatch) {
    const m = c.mismatch, rr = m.resetRequest;
    const lines = [`등록된 PC: ${m.deviceName ?? "-"}${m.registeredAt ? ` (${m.registeredAt})` : ""}.`];
    if (rr?.status === "PENDING") lines.push("기기 초기화 요청이 관리자 결재를 기다리고 있습니다.");
    if (rr?.status === "REJECTED") lines.push(`지난 요청이 반려되었습니다: ${rr.reason ?? "-"}`);
    $("#mismatch-info").textContent = lines.join(" ");
  }

  const facts = $("#facts"); facts.replaceChildren();
  const fact = (k, v) => { facts.append(text("dt", k), text("dd", v)); };
  fact("사용자", c.loginId ?? "-");
  fact("액세스 토큰", c.session ? `${c.session.accessTokenLength}자 · 만료 ${fmtTime(c.session.expiresAt)}` : "-");
  fact("서버 연결", c.online ? "정상" : "끊김");
  fact("PC 시계", `${fmtTime(Date.now() + current.clockOffsetSec * 1000)} (${current.clockOffsetSec >= 0 ? "+" : ""}${current.clockOffsetSec}초)`);
  fact("2차 인증 기기 ID", c.hasDeviceId ? "이 PC에 있음(화면에 보이지 않음)" : "없음");
  if (c.notice) fact("안내", c.notice);

  const ev = $("#events"); ev.replaceChildren();
  for (const e of c.events.slice().reverse()) ev.append(text("li", `${new Date(e.t).toLocaleTimeString("ko-KR", { hour12: false })}  ${e.text}`));

  const f = current.faults;
  setIfIdle("#f-offline", "checked", f.offline); setIfIdle("#f-delay", "value", f.delayMs);
  const rules = $("#rules"); rules.replaceChildren();
  if (!f.rules.length) rules.append(text("li", "주입 대기 중인 규칙 없음", "muted"));
  for (const r of f.rules) rules.append(text("li", `${r.kind === "drop" ? "응답 유실" : "503 응답"} · 경로에 "${r.match}" 포함 · ${r.remaining}회 남음`));
  $("#clock-info").textContent = "액세스 토큰 만료 판단(만료 1분 전 갱신)에 쓰는 클라이언트 시계입니다. 서버 시각은 바뀌지 않습니다.";
  setIfIdle("#clock-sec", "value", current.clockOffsetSec);
  setIfIdle("#loop-enabled", "checked", current.loop.enabled); setIfIdle("#loop-interval", "value", current.loop.intervalSec);
}

function setIfIdle(sel, prop, value) { const el = $(sel); if (document.activeElement !== el) el[prop] = value; }

// ---- 가입 양식 -------------------------------------------------------------
async function loadForm() {
  const { result, state } = await api("signup-settings");
  current = state; showResult("GET signup-settings", result);
  if (result.status !== 200) return;
  form = result.body;
  $("#signup-closed").hidden = form.signupEnabled;
  $("#terms-text").textContent = form.termsText;
  $("#terms-version").textContent = form.termsVersion;
  applyPasswordMode();
  render();
}

$("#reload-form").addEventListener("click", loadForm);

// ---- 가입 비밀번호: 규칙 검사 켜기·끄기 ------------------------------------------
// 서버는 비밀번호 규칙을 항상 검사한다. 검사를 끄면(기본) 규칙에 맞는 값을 시뮬레이터가 대신 입력하고,
// 그 값을 글자로 보여 준다. 켜면 직접 입력하며 규칙에 어긋나면 서버의 거절을 그대로 본다.
const signupPw = () => [$("#signup-form [name=password]"), $("#signup-form [name=password2]")];

function fillGeneratedPassword() {
  const value = generatePassword(PASSWORD_POLICY, $("#signup-form [name=loginId]").value);
  for (const input of signupPw()) input.value = value;
}

function applyPasswordMode() {
  const manual = $("#pw-validate").checked;
  const policy = PASSWORD_POLICY;
  const rules = `길이 ${policy.minLength}~${policy.maxLength}자${policy.forbidLoginId ? ", 아이디 포함 금지" : ""}`;
  for (const input of signupPw()) { input.readOnly = !manual; input.type = manual ? "password" : "text"; }
  $("#pw-regen").hidden = manual;
  $("#pw-mode-note").textContent = manual
    ? `직접 입력한 비밀번호를 서버가 규칙(${rules})대로 검사합니다. 어긋나면 서버가 400으로 거절하는 것을 볼 수 있습니다.`
    : `검사를 끄면 서버 규칙(${rules})에 맞는 비밀번호를 자동으로 입력합니다. 서버는 규칙 검사를 끌 수 없어 입력한 값 대신 이 값을 보내며, 로그인할 때 이 값을 직접 입력합니다. 가입한 뒤에도 다음 가입 전까지 이 칸에 남아 있습니다.`;
  if (manual) { for (const input of signupPw()) input.value = ""; } else fillGeneratedPassword();
}

$("#pw-validate").addEventListener("change", applyPasswordMode);
$("#pw-regen").addEventListener("click", fillGeneratedPassword);

function showLoginPassword(visible) {
  $("#login-show").checked = visible;
  $("#login-form [name=password]").type = visible ? "text" : "password";
}
$("#login-show").addEventListener("change", (e) => showLoginPassword(e.target.checked));

$("#signup-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  if (!$("#pw-validate").checked && containsLoginId(String(f.get("password")), String(f.get("loginId")))) fillGeneratedPassword(); // 아이디를 나중에 입력해 겹친 경우
  if ($("#signup-form [name=password]").value !== $("#signup-form [name=password2]").value) return showResult("가입", { status: 0, code: "client_check", body: "비밀번호 확인이 다릅니다(화면에서만 비교하며 서버로 보내지 않습니다)" });
  if (!f.get("terms")) return showResult("가입", { status: 0, code: "client_check", body: "약관 동의가 필요합니다" });
  const body = {
    loginId: f.get("loginId"), password: $("#signup-form [name=password]").value, name: f.get("name"),
    email: f.get("email"), phone: f.get("phone"), // 필수 항목: 서버가 앞뒤 공백을 지우고 형식을 검사한다
    purpose: f.get("purpose"), termsVersion: form?.termsVersion ?? "",
  };
  const department = String(f.get("department") ?? "").trim();
  if (department) body.department = department; // 선택 항목: 비워 두면 보내지 않는다
  const r = await run("POST signups", "signup", body, e.submitter);
  if (r?.status === 202) {
    // 비밀번호는 채우지 않는다. 사용자가 직접 입력한다. 자동 입력한 값은 가입 탭에 그대로 남겨 보고 옮겨 적게 한다.
    $("#login-form [name=loginId]").value = body.loginId;
    $("#login-form [name=password]").value = "";
    showLoginPassword(false);
    selectTab("login");
  }
});

// ---- 로그인 ----------------------------------------------------------------
$("#login-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST auth/login", "login", { loginId: f.get("loginId"), password: f.get("password") }, e.submitter);
  const resub = $("#resubmit-form");
  if (r?.code === "account_rejected") {
    resub.hidden = false;
    $("#reject-reason").textContent = `반려 사유: ${r.details?.reason ?? "(없음)"}`;
    resub.loginId.value = f.get("loginId"); resub.currentPassword.value = f.get("password");
    if (!resub.name.value) resub.name.value = "시험 사용자";
    // 재신청도 연락처를 다시 보낸다. 가입 화면에 적은 값을 기본으로 채운다.
    if (!resub.email.value) resub.email.value = $("#signup-form [name=email]").value;
    if (!resub.phone.value) resub.phone.value = $("#signup-form [name=phone]").value;
    if (!resub.purpose.value) resub.purpose.value = "사유를 확인하고 다시 신청합니다";
  } else if (r?.status === 200) { resub.hidden = true; selectTab("session"); }
});

$("#change-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST auth/password", "password", { currentPassword: f.get("currentPassword"), newPassword: f.get("newPassword") }, e.submitter);
  if (r?.status === 200) { e.target.reset(); selectTab("session"); }
});

$("#register-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST auth/device", "register-pc", { deviceName: f.get("deviceName") }, e.submitter);
  if (r?.status === 200 || r?.status === 201) selectTab("session");
});
$("#register-cancel").addEventListener("click", (e) => run("취소", "reset-login", {}, e.currentTarget));
$("#mismatch-cancel").addEventListener("click", (e) => run("닫기", "reset-login", {}, e.currentTarget));
$("#mismatch-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST auth/device/reset-request", "device-reset-request", { reason: f.get("reason") }, e.submitter);
  if (r?.status === 202) e.target.reset();
});

$("#resubmit-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  if (!form) await loadForm();
  const body = {
    loginId: f.get("loginId"), currentPassword: f.get("currentPassword"), name: f.get("name"),
    email: f.get("email"), phone: f.get("phone"),
    purpose: f.get("purpose"), termsVersion: form?.termsVersion ?? "",
  };
  const department = String(f.get("department") ?? "").trim();
  if (department) body.department = department;
  if (f.get("newPassword")) body.newPassword = f.get("newPassword");
  const r = await run("POST signups/resubmit", "resubmit", body, e.submitter);
  if (r?.status === 202) e.target.hidden = true;
});

// ---- 더미 데이터 -------------------------------------------------------------
// 메뉴마다 "생성"으로 내용을 만들어 보여 주고, "전송"을 눌러야 보낸다. 보낼 내용은 시뮬레이터 서버가 보관한다.
let dummyMenu = "signup";
const dummyAdded = [];

function renderDummy() {
  const dummy = current?.dummy;
  $("#dummy-off").hidden = Boolean(dummy);
  $("#dummy-on").hidden = !dummy;
  if (!dummy) return;
  const nav = $("#dummy-menus");
  if (!nav.childElementCount) {
    for (const m of dummy.menus) {
      const b = text("button", m.label); b.type = "button"; b.dataset.menu = m.id;
      b.addEventListener("click", () => { dummyMenu = m.id; renderDummy(); });
      nav.append(b);
    }
  }
  for (const b of $$("button", nav)) b.setAttribute("aria-pressed", String(b.dataset.menu === dummyMenu));
  const menu = dummy.menus.find((m) => m.id === dummyMenu);
  $("#dummy-desc").textContent = menu.description;
  $("#dummy-outcome-wrap").hidden = dummyMenu !== "signup";
  const generated = dummy.drafts[dummyMenu];
  $("#dummy-send").disabled = !generated;
  $("#dummy-empty").hidden = Boolean(generated);
  const list = $("#dummy-draft"); list.replaceChildren();
  for (const row of generated?.preview ?? []) {
    if (row.label === "반려 사유" && $("#dummy-outcome").value !== "rejected") continue; // 반려로 보낼 때만 쓴다
    list.append(text("dt", row.label), text("dd", row.value, row.mono ? "mono" : ""));
  }
  $("#dummy-account").textContent = `더미 사용자는 아이디가 ${dummy.prefix}으로 시작하고 비밀번호가 모두 ${dummy.userPassword}입니다.`;
}

async function dummyCall(name, label, button) {
  for (const b of [$("#dummy-generate"), $("#dummy-send")]) b.disabled = true;
  try {
    const data = await api(name, { menu: dummyMenu, outcome: $("#dummy-outcome").value });
    current = data.state;
    showResult(label, data.result);
    if (data.sent) {
      dummyAdded.unshift(`${new Date().toLocaleTimeString("ko-KR", { hour12: false })}  [${data.sent.label}] ${data.sent.summary}`);
      $("#dummy-list").replaceChildren(...dummyAdded.map((line) => text("li", line)));
    }
  } catch (err) {
    showResult(label, { status: 0, code: "sim_error", body: err.message });
  } finally {
    $("#dummy-generate").disabled = false;
    render();
    button?.focus();
  }
}

$("#dummy-generate").addEventListener("click", (e) => dummyCall("dummy-generate", "더미 데이터 생성", e.currentTarget));
$("#dummy-send").addEventListener("click", (e) => dummyCall("dummy-send", "더미 데이터 전송", e.currentTarget));
$("#dummy-outcome").addEventListener("change", renderDummy);

// ---- 세션 ------------------------------------------------------------------
const LABELS = {
  status: "POST session/status", me: "GET me", refresh: "POST auth/refresh", logout: "POST auth/logout", reset: "초기화",
  "deletion-get": "GET me/deletion-request", "deletion-withdraw": "DELETE me/deletion-request",
  "2fa-device": "GET two-factor/device", "2fa-release": "POST two-factor/device/release", "2fa-reset-withdraw": "POST two-factor/device/reset-request/withdraw", "2fa-challenges": "GET two-factor/challenges",
};
for (const b of $$("button[data-act]")) {
  b.addEventListener("click", async () => {
    const r = await run(LABELS[b.dataset.act], b.dataset.act, {}, b);
    if (b.dataset.act === "2fa-device" && r?.status === 200 && typeof r.body?.required === "boolean") {
      $("#twofactor-required").textContent = r.body.required
        ? "기기 등록 필수: 켜짐. 로그인할 때 등록된 PC가 아니면 거절됩니다(등록 창은 로그인 탭)."
        : "기기 등록 필수: 꺼짐. 기기 없이도 로그인하고, 등록은 아래 양식으로 합니다.";
    }
  });
}

$("#deletion-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST me/deletion-request", "deletion-request", { reason: f.get("reason") }, e.submitter);
  if (r?.status === 201) e.target.reset();
});

// ---- 2차 인증 기기(ADR-0049) ---------------------------------------------------
$("#twofactor-register-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST two-factor/device", "2fa-register", { deviceName: f.get("deviceName"), currentPassword: f.get("currentPassword") }, e.submitter);
  if (r?.status === 201 || r?.status === 200) e.target.elements.currentPassword.value = "";
});
$("#twofactor-approve-form").addEventListener("submit", (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  run("POST two-factor/challenges/{id}/approve", "2fa-approve", { challengeId: f.get("challengeId"), code: f.get("code") }, e.submitter);
});
$("#twofactor-deny").addEventListener("click", (e) => {
  const id = $("#twofactor-approve-form").elements.challengeId.value.trim();
  if (id) run("POST two-factor/challenges/{id}/deny", "2fa-deny", { challengeId: id }, e.currentTarget);
});

// ---- 스킬 폐기 요청(ADR-0018) -------------------------------------------------
// 고를 수 있는 스킬은 로그인한 사용자가 소유한 것뿐이다. 서버가 준 이름은 textContent로만 그린다.
let ownedFor = null; // 목록을 불러온 사용자. 사용자가 바뀌면 목록을 비운다.

function fillOwnedSkills(items, contributedOnly) {
  const select = $("#skill-select");
  const keep = select.value;
  const placeholder = text("option", items.length ? "스킬을 고르세요" : "소유한 스킬이 없습니다");
  placeholder.value = "";
  select.replaceChildren(placeholder, ...items.map((s) => {
    const option = text("option", `${s.name}${s.latestVersionNumber ? ` · v${s.latestVersionNumber}` : " · 승인된 버전 없음"}`);
    option.value = s.id;
    return option;
  }));
  if (items.some((s) => s.id === keep)) select.value = keep;
  $("#skills-note").textContent = `${ownedFor}이(가) 소유한 스킬 ${items.length}개${contributedOnly ? ` (버전만 올린 남의 스킬 ${contributedOnly}개는 뺐습니다)` : ""}`;
}

function clearOwnedSkillsIfUserChanged() {
  if (ownedFor === null || ownedFor === current?.client.loginId) return;
  ownedFor = null;
  const placeholder = text("option", "먼저 내 스킬을 불러오세요"); placeholder.value = "";
  $("#skill-select").replaceChildren(placeholder);
  $("#skills-note").textContent = "사용자가 바뀌었습니다. 내 스킬을 다시 불러오세요.";
}

$("#skills-load").addEventListener("click", async (e) => {
  const r = await run("GET skills?mine=true (소유한 스킬)", "skills-owned", {}, e.currentTarget);
  if (r?.status !== 200 || typeof r.body !== "object") return;
  ownedFor = current.client.loginId;
  fillOwnedSkills(r.body.items, r.body.contributedOnly);
});

function chosenSkill() {
  const skillId = $("#skill-select").value;
  if (!skillId) showResult("스킬 폐기 요청", { status: 0, code: "sim_error", body: "먼저 내 스킬을 불러와 스킬을 고르세요" });
  return skillId;
}

$("#skill-deletion-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST skills/{id}/deletion-requests", "skill-deletion-request", { skillId: f.get("skillId"), reason: f.get("reason") }, e.submitter);
  if (r?.status === 201) e.target.elements.reason.value = "";
});
$("#skill-deletion-get").addEventListener("click", (e) => {
  const skillId = chosenSkill();
  if (skillId) run("GET skills/{id} (deletionRequest)", "skill-deletion-get", { skillId }, e.currentTarget);
});
$("#skill-deletion-withdraw").addEventListener("click", (e) => {
  const skillId = chosenSkill();
  if (skillId) run("DELETE skills/{id}/deletion-requests/{requestId}", "skill-deletion-withdraw", { skillId }, e.currentTarget);
});

$("#pw-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const r = await run("POST auth/password", "password", { currentPassword: f.get("currentPassword"), newPassword: f.get("newPassword") }, e.submitter);
  if (r?.status === 200) e.target.reset();
});

$("#loop-apply").addEventListener("click", async () => {
  const { state } = await api("loop", { enabled: $("#loop-enabled").checked, intervalSec: Number($("#loop-interval").value) });
  current = state; render();
});

// ---- 장애·시계·설정 ----------------------------------------------------------
async function setting(name, body) { const { state } = await api(name, body); current = state; render(); }
$("#f-apply").addEventListener("click", () => setting("faults", { offline: $("#f-offline").checked, delayMs: Number($("#f-delay").value) || 0 }));
$("#rule-form").addEventListener("submit", (e) => { e.preventDefault(); const f = new FormData(e.target); setting("faults", { addRule: { kind: f.get("kind"), match: f.get("match"), remaining: Number(f.get("remaining")) } }); });
$("#rule-clear").addEventListener("click", () => setting("faults", { clearRules: true }));
for (const b of $$("button[data-clock]")) b.addEventListener("click", () => setting("clock", { offsetSec: Number(b.dataset.clock) }));
$("#clock-apply").addEventListener("click", () => setting("clock", { offsetSec: Number($("#clock-sec").value) || 0 }));

// ---- 원시 요청 ----------------------------------------------------------------
$("#raw-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const f = new FormData(e.target);
  const payload = { method: f.get("method"), path: f.get("path"), auth: Boolean(f.get("auth")) };
  const bodyText = String(f.get("body") ?? "").trim();
  if (bodyText) { try { payload.body = JSON.parse(bodyText); } catch { payload.rawBody = bodyText; } } // 깨진 JSON도 그대로 보낼 수 있다
  run(`${payload.method} ${payload.path.replace("/v1/synapse-lab", "")}`, "raw", payload, e.submitter);
});

// ---- 요청 로그 ---------------------------------------------------------------
function statusClass(s) { return typeof s === "number" ? `s${String(s)[0]}` : "s0"; }

// 선택한 요청을 보낸 요청과 받은 응답으로 나눠 보여 준다.
function showExchange(entry) {
  $("#detail-empty").hidden = true;
  $("#detail").hidden = false;
  $("#detail-req").textContent = formatRequest(entry);
  $("#req-meta").textContent = `#${entry.id} · ${new Date(entry.t).toLocaleTimeString("ko-KR", { hour12: false })}${entry.who === "client" ? "" : " · " + entry.who}`;
  $("#detail-res").textContent = formatResponse(entry);
  const meta = $("#res-meta");
  meta.textContent = `${statusText(entry)} · ${entry.ms} ms`;
  meta.className = statusClass(entry.status);
  const note = $("#detail-note");
  note.hidden = !entry.note;
  note.textContent = entry.note ?? "";
}

function resetExchange() {
  $("#detail").hidden = true;
  $("#detail-empty").hidden = false;
}

function addTraceRow(entry) {
  const tr = document.createElement("tr");
  tr.append(text("td", entry.id), text("td", new Date(entry.t).toLocaleTimeString("ko-KR", { hour12: false })), text("td", `${entry.who === "client" ? "" : entry.who + " "}${entry.method} ${entry.path.replace("/v1/synapse-lab", "")}`), text("td", entry.status, statusClass(entry.status)), text("td", entry.code ?? ""), text("td", entry.ms));
  tr.addEventListener("click", () => {
    for (const r of traceRows.values()) r.row.classList.remove("sel");
    tr.classList.add("sel"); selectedTrace = entry.id;
    showExchange(entry);
  });
  traceRows.set(entry.id, { row: tr });
  const tbody = $("#trace tbody");
  tbody.prepend(tr);
  while (tbody.children.length > 300) tbody.lastChild.remove();
}

async function pollTrace() {
  try {
    const { entries } = await api("trace?after=" + traceAfter, null, "GET");
    for (const e of entries) { addTraceRow(e); traceAfter = e.id; }
  } catch { /* 서버가 내려갔을 수 있다 */ }
}

$("#trace-clear").addEventListener("click", async () => { await api("trace-clear"); $("#trace tbody").replaceChildren(); traceRows.clear(); resetExchange(); });

async function poll() {
  try { current = await api("state", null, "GET"); render(); } catch { /* 다음 주기에 다시 시도 */ }
  await pollTrace();
}

(async () => { await poll(); await loadForm(); setInterval(poll, 1500); })();
