import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SignupApi } from "./signup/api";
import { RecoveryPage } from "./signup/RecoveryPage";
import { SignupPage, checkValues } from "./signup/SignupPage";
import { json } from "./testing/json";

afterEach(() => {
  cleanup();
  window.localStorage.clear();
  window.history.replaceState(null, "", "/");
});

const SETTINGS = {
  signupEnabled: true,
  termsVersion: "2026-12-v1",
  termsText: "<b>약관</b> 본문\n둘째 줄",
  links: null,
};

type Handler = (url: string, init: RequestInit) => Response | Promise<Response>;

function page(
  handlers: Record<string, Handler>,
  language: "ko" | "en" = "ko",
  path: "/signup" | "/signup/resubmit" = "/signup"
) {
  // The form is picked by the path the server served the page at (ADR-0044).
  window.history.replaceState(null, "", path);
  const calls: { url: string; init: RequestInit }[] = [];
  const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
    const url = String(input);
    calls.push({ url, init: init ?? {} });
    const handler = handlers[`${init?.method ?? "GET"} ${url}`];
    if (!handler) throw new Error(`unexpected request ${init?.method} ${url}`);
    return handler(url, init ?? {});
  });
  render(<SignupPage api={new SignupApi(fetchImpl)} language={language} />);
  return calls;
}

const GET_SETTINGS = "GET /v1/synapse-lab/signup-settings";
const POST_SIGNUP = "POST /v1/synapse-lab/signups";
const POST_RESUBMIT = "POST /v1/synapse-lab/signups/resubmit";

function type(label: string | RegExp, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

function fillNew() {
  type("아이디", "jane.doe");
  type("비밀번호", "StrongPass!2026");
  type("비밀번호 확인", "StrongPass!2026");
  type("이름", "제인");
  type("부서 (선택)", "프론트엔드개발팀");
  type("이메일 (선택)", "jane.doe@corp.example.com");
  type("전화번호 (선택)", "010-1234-5678");
  type("사용 목적", "프로젝트 개발에 사용합니다");
  fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
}

describe("Signup web page (issue #78, ADR-0035)", () => {
  it("shows the terms as plain text and keeps the button off until they are agreed to", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    const terms = await screen.findByTestId("terms-text");
    expect(terms.textContent).toBe("<b>약관</b> 본문\n둘째 줄");
    expect(terms.querySelector("b")).toBeNull();
    expect(screen.getByText("개인정보·이용 약관 (2026-12-v1)")).toBeTruthy();
    const submit = screen.getByRole("button", { name: "가입 신청" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    // The terms alone do not switch the button on: the required boxes must be filled as well.
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    expect(submit.disabled).toBe(true);
  });

  it("switches the button on only when every required box and the terms are done", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    const submit = screen.getByRole("button", { name: "가입 신청" }) as HTMLButtonElement;
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    type("아이디", "jane.doe");
    type("비밀번호", "StrongPass!2026");
    type("이름", "제인");
    type("사용 목적", "프로젝트 개발에 사용합니다");
    expect(submit.disabled).toBe(true); // the confirmation is still empty
    type("비밀번호 확인", "StrongPass!2026");
    expect(submit.disabled).toBe(false);
    type("사용 목적", "  ");
    expect(submit.disabled).toBe(true); // the purpose is required
    type("사용 목적", "프로젝트 개발에 사용합니다");
    type("이름", "   ");
    expect(submit.disabled).toBe(true);
    type("이름", "제인");
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    expect(submit.disabled).toBe(true);
  });

  it("marks email and phone optional, sends only what is written, and keeps the purpose required", async () => {
    const calls = page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => json({ status: "PENDING" }, 202),
    });
    await screen.findByTestId("terms-text");
    type("아이디", "jane.doe");
    type("비밀번호", "StrongPass!2026");
    type("비밀번호 확인", "StrongPass!2026");
    type("이름", "제인");
    type("사용 목적", "프로젝트 개발에 사용합니다");
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("신청이 접수되었습니다")).toBeTruthy();
    const post = calls.find((c) => c.url === "/v1/synapse-lab/signups")!;
    expect(JSON.parse(String(post.init.body))).toEqual({
      loginId: "jane.doe",
      password: "StrongPass!2026",
      name: "제인",
      department: null,
      purpose: "프로젝트 개발에 사용합니다",
      termsVersion: "2026-12-v1",
    });
  });

  it("sends the signup with the shown terms version and an Idempotency-Key, no cookie, no confirm field", async () => {
    const calls = page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => json({ status: "PENDING" }, 202),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("신청이 접수되었습니다")).toBeTruthy();

    const post = calls.find((c) => c.url === "/v1/synapse-lab/signups")!;
    expect(post.init.credentials).toBe("omit");
    const headers = post.init.headers as Headers;
    expect(headers.get("Idempotency-Key")).toMatch(/^[0-9a-f-]{36}$/);
    const body = JSON.parse(String(post.init.body));
    expect(body).toEqual({
      loginId: "jane.doe",
      password: "StrongPass!2026",
      name: "제인",
      department: "프론트엔드개발팀",
      email: "jane.doe@corp.example.com",
      phone: "010-1234-5678",
      purpose: "프로젝트 개발에 사용합니다",
      termsVersion: "2026-12-v1",
    });
    // The done screen holds no password and no field.
    expect(document.body.textContent).not.toContain("StrongPass!2026");
    expect(screen.queryByLabelText("아이디")).toBeNull();
  });

  it("catches mistakes before sending: mismatched passwords and a short purpose", async () => {
    const calls = page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    fillNew();
    type("비밀번호 확인", "Different!2026x");
    type("사용 목적", "짧음");
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("비밀번호가 서로 다릅니다.")).toBeTruthy();
    expect(screen.getByText("10~500자로 적어 주세요.", { selector: "p[role=alert]" })).toBeTruthy();
    expect(calls.filter((c) => c.url === "/v1/synapse-lab/signups")).toHaveLength(0);
  });

  it("says a required box is required when it is left empty, and clears that on typing", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    const purpose = screen.getByLabelText("사용 목적");
    fireEvent.blur(purpose);
    expect(await screen.findByText("필수 항목입니다.")).toBeTruthy();
    // The writing guide stays as a hint, and is not the error.
    expect(screen.getByText("10~500자로 적어 주세요.", { selector: "p:not([role=alert])" })).toBeTruthy();
    type("사용 목적", "프로젝트 개발에 사용합니다");
    expect(screen.queryByText("필수 항목입니다.")).toBeNull();
    // Optional boxes are never called required.
    fireEvent.blur(screen.getByLabelText("이메일 (선택)"));
    expect(screen.queryByText("필수 항목입니다.")).toBeNull();
  });

  it("checks values the way the server does", () => {
    const ok = {
      loginId: "Jane.Doe",
      password: "StrongPass!2026",
      passwordConfirm: "StrongPass!2026",
      currentPassword: "",
      newPassword: "",
      name: "제인",
      department: "",
      groupId: "",
      email: "a@b.co",
      phone: "010-1234-5678",
      purpose: "프로젝트 개발에 사용합니다",
    };
    expect(checkValues("new", ok)).toEqual({});
    expect(checkValues("new", { ...ok, email: "", phone: " " })).toEqual({});
    expect(checkValues("new", { ...ok, purpose: "짧음" }).purpose).toBe("purposeLength");
    // An empty purpose is "required", not a length problem; the guide text is not its error.
    expect(checkValues("new", { ...ok, purpose: "  " }).purpose).toBe("required");
    expect(checkValues("new", { ...ok, name: " " }).name).toBe("required");
    expect(checkValues("new", { ...ok, loginId: "1abc" }).loginId).toBe("loginId");
    expect(checkValues("new", { ...ok, password: "xjane.doex1234" }).password).toBe(
      "passwordHasLoginId"
    );
    expect(checkValues("new", { ...ok, password: "short" }).password).toBe("passwordLength");
    expect(checkValues("resubmit", { ...ok, currentPassword: "" }).currentPassword).toBe(
      "required"
    );
    expect(checkValues("resubmit", { ...ok, currentPassword: "x", newPassword: "" })).toEqual({});
  });

  it("shows a server refusal under its field in words of its own, never the server's text", async () => {
    page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () =>
        json(
          { code: "validation_error", message: "Invalid email: SECRET-ECHO", details: { field: "email" } },
          400
        ),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("이메일 형식이 맞지 않습니다.")).toBeTruthy();
    expect(document.body.textContent).not.toContain("SECRET-ECHO");
    expect(screen.getByLabelText("이메일 (선택)").getAttribute("aria-invalid")).toBe("true");
  });

  it("asks for another login ID when it is taken", async () => {
    page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => json({ code: "login_id_unavailable", message: "x" }, 409),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("사용할 수 없는 아이디입니다. 다른 아이디를 입력하세요.")).toBeTruthy();
  });

  it("reloads the terms and asks again when they changed, and keeps what was typed", async () => {
    let reads = 0;
    page({
      [GET_SETTINGS]: () =>
        json(reads++ === 0 ? SETTINGS : { ...SETTINGS, termsVersion: "2026-12-v2", termsText: "새 약관" }),
      [POST_SIGNUP]: () => json({ code: "terms_version_mismatch", message: "x" }, 400),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText("개인정보·이용 약관 (2026-12-v2)")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("약관이 바뀌었습니다");
    expect((screen.getByLabelText("위 약관을 읽었으며 동의합니다.") as HTMLInputElement).checked).toBe(false);
    expect((screen.getByLabelText("이름") as HTMLInputElement).value).toBe("제인");
  });

  it("reuses the key when the same body is sent again after a network failure, and not after an edit", async () => {
    let attempt = 0;
    const calls = page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => {
        attempt += 1;
        if (attempt === 1) throw new TypeError("network down");
        return json({ code: "validation_error", message: "x", details: { field: "name" } }, 400);
      },
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    expect(await screen.findByText(/신청을 보내지 못했습니다/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    await screen.findByText("이름을 확인해 주세요.");
    type("이름", "제인 도");
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    await waitFor(() => expect(attempt).toBe(3));
    const keys = calls
      .filter((c) => c.url === "/v1/synapse-lab/signups")
      .map((c) => (c.init.headers as Headers).get("Idempotency-Key"));
    expect(keys[0]).toBe(keys[1]);
    expect(keys[2]).not.toBe(keys[1]);
  });

  it("tells a closed installation so and offers no form", async () => {
    page({ [GET_SETTINGS]: () => json({ ...SETTINGS, signupEnabled: false }) });
    expect(await screen.findByText("지금은 가입을 받지 않습니다")).toBeTruthy();
    expect(screen.queryByLabelText("아이디")).toBeNull();
  });

  it("resubmits with the login ID and current password, an optional new password and no confirm", async () => {
    const calls = page(
      {
        [GET_SETTINGS]: () => json(SETTINGS),
        [POST_RESUBMIT]: () => json({ status: "PENDING" }, 202),
      },
      "ko",
      "/signup/resubmit"
    );
    await screen.findByTestId("terms-text");
    expect(screen.queryByLabelText("비밀번호 확인")).toBeNull();
    type("아이디", "jane.doe");
    type("현재 비밀번호", "OldPass!2026ab");
    type("이름", "제인");
    type("이메일 (선택)", "jane.doe@corp.example.com");
    type("전화번호 (선택)", "+82 10-1234-5678");
    type("사용 목적", "프로젝트 개발에 사용합니다");
    fireEvent.click(screen.getByLabelText("위 약관을 읽었으며 동의합니다."));
    fireEvent.click(screen.getByRole("button", { name: "다시 신청" }));
    expect(await screen.findByText("신청이 접수되었습니다")).toBeTruthy();
    const post = calls.find((c) => c.url === "/v1/synapse-lab/signups/resubmit")!;
    expect((post.init.headers as Headers).get("Idempotency-Key")).toBeNull();
    expect(JSON.parse(String(post.init.body))).toEqual({
      loginId: "jane.doe",
      currentPassword: "OldPass!2026ab",
      newPassword: null,
      name: "제인",
      department: null,
      email: "jane.doe@corp.example.com",
      phone: "+82 10-1234-5678",
      purpose: "프로젝트 개발에 사용합니다",
      termsVersion: "2026-12-v1",
    });
  });

  it("opens the form its path names, with no toggle between them", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) }, "ko", "/signup/resubmit");
    await screen.findByTestId("terms-text");
    expect(screen.getByText("Synapse Lab 다시 신청")).toBeTruthy();
    expect(screen.getByLabelText("현재 비밀번호")).toBeTruthy();
    expect(screen.queryByLabelText("비밀번호 확인")).toBeNull();
    expect(screen.queryByRole("button", { name: "새로 가입" })).toBeNull();
    expect(screen.queryByRole("button", { name: "반려 후 다시 신청" })).toBeNull();
    cleanup();
    page({ [GET_SETTINGS]: () => json(SETTINGS) }, "ko", "/signup");
    await screen.findByTestId("terms-text");
    expect(screen.getByText("Synapse Lab 가입 신청")).toBeTruthy();
    expect(screen.getByLabelText("비밀번호 확인")).toBeTruthy();
  });

  it("moves between the forms by a link, keeps the login ID, and drops every typed password", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    type("아이디", "jane.doe");
    type("비밀번호", "StrongPass!2026");
    const toResubmit = screen.getByRole("link", { name: "다시 신청하기" });
    expect(toResubmit.getAttribute("href")).toBe("/signup/resubmit");
    fireEvent.click(toResubmit);
    expect(window.location.pathname).toBe("/signup/resubmit");
    expect((screen.getByLabelText("아이디") as HTMLInputElement).value).toBe("jane.doe");
    expect((screen.getByLabelText("현재 비밀번호") as HTMLInputElement).value).toBe("");
    type("현재 비밀번호", "OldPass!2026ab");
    const toNew = screen.getByRole("link", { name: "가입하기" });
    expect(toNew.getAttribute("href")).toBe("/signup");
    fireEvent.click(toNew);
    expect(window.location.pathname).toBe("/signup");
    expect((screen.getByLabelText("비밀번호") as HTMLInputElement).value).toBe("");
    expect(document.body.textContent).not.toContain("OldPass!2026ab");
  });

  it("follows the browser's back button between the forms", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    fireEvent.click(screen.getByRole("link", { name: "다시 신청하기" }));
    expect(screen.getByLabelText("현재 비밀번호")).toBeTruthy();
    window.history.replaceState(null, "", "/signup");
    fireEvent(window, new PopStateEvent("popstate"));
    expect(await screen.findByLabelText("비밀번호 확인")).toBeTruthy();
  });

  it("offers resubmission under a login ID the server says is unavailable", async () => {
    page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => json({ code: "login_id_unavailable", message: "x" }, 409),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    await screen.findByText("사용할 수 없는 아이디입니다. 다른 아이디를 입력하세요.");
    const hint = screen.getByText(/이전에 신청했다가 반려된 아이디라면/);
    fireEvent.click(hint.querySelector("a")!);
    expect(window.location.pathname).toBe("/signup/resubmit");
    expect((screen.getByLabelText("아이디") as HTMLInputElement).value).toBe("jane.doe");
    // Editing the ID takes the offer away again.
    cleanup();
    page({
      [GET_SETTINGS]: () => json(SETTINGS),
      [POST_SIGNUP]: () => json({ code: "login_id_unavailable", message: "x" }, 409),
    });
    await screen.findByTestId("terms-text");
    fillNew();
    fireEvent.click(screen.getByRole("button", { name: "가입 신청" }));
    await screen.findByText(/이전에 신청했다가 반려된 아이디라면/);
    type("아이디", "jane.doe2");
    expect(screen.queryByText(/이전에 신청했다가 반려된 아이디라면/)).toBeNull();
  });

  it("keeps resubmission open when new signups are paused", async () => {
    page(
      { [GET_SETTINGS]: () => json({ ...SETTINGS, signupEnabled: false }) },
      "ko",
      "/signup/resubmit"
    );
    expect(await screen.findByLabelText("현재 비밀번호")).toBeTruthy();
    expect(screen.queryByText("지금은 가입을 받지 않습니다")).toBeNull();
  });

  it("offers English, remembers the choice, and can show or hide a password", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    fireEvent.click(screen.getByRole("button", { name: "English" }));
    expect(await screen.findByText("Synapse Lab signup")).toBeTruthy();
    expect(window.localStorage.getItem("signup:language")).toBe("en");
    expect(screen.getByLabelText("ID")).toBeTruthy();
    const password = screen.getByLabelText("Password") as HTMLInputElement;
    expect(password.type).toBe("password");
    fireEvent.click(screen.getAllByRole("button", { name: "Show password" })[0]);
    expect(password.type).toBe("text");
  });

  it("keeps both language buttons one fixed width, so choosing one does not resize the control", async () => {
    page({ [GET_SETTINGS]: () => json(SETTINGS) });
    await screen.findByTestId("terms-text");
    const widths = ["한국어", "English"].map(
      (name) => screen.getByRole("button", { name }).className.match(/\bw-\[\d+px\]/)?.[0]
    );
    expect(widths[0]).toBeTruthy();
    expect(widths[0]).toBe(widths[1]);
    // The width class does not depend on which language is chosen.
    fireEvent.click(screen.getByRole("button", { name: "English" }));
    const after = ["한국어", "English"].map(
      (name) => screen.getByRole("button", { name }).className.match(/\bw-\[\d+px\]/)?.[0]
    );
    expect(after).toEqual(widths);
  });

  it("says so, and can try again, when the settings cannot be loaded", async () => {
    let reads = 0;
    page({
      [GET_SETTINGS]: () => {
        if (reads++ === 0) throw new TypeError("offline");
        return json(SETTINGS);
      },
    });
    expect(await screen.findByText(/불러오지 못했습니다/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "다시 불러오기" }));
    expect(await screen.findByTestId("terms-text")).toBeTruthy();
  });
});

describe("Recovery pages (ADR-0044, ADR-0049)", () => {
  function recoveryApi(
    handlers: Record<string, Handler>,
    channels: string[] = []
  ): { api: SignupApi; calls: { url: string; body: unknown }[] } {
    const calls: { url: string; body: unknown }[] = [];
    const fetchImpl = vi.fn<typeof fetch>(async (input, init) => {
      const url = String(input);
      const body = typeof init?.body === "string" ? JSON.parse(init.body) : undefined;
      calls.push({ url, body });
      if (url === "/v1/synapse-lab/signup-settings") {
        return json({ ...SETTINGS, recoveryChannels: channels });
      }
      const handler = handlers[`${init?.method ?? "GET"} ${url}`];
      if (!handler) throw new Error(`unexpected request ${init?.method} ${url}`);
      return handler(url, init ?? {});
    });
    return { api: new SignupApi(fetchImpl), calls };
  }

  const CHALLENGE = {
    id: "tfc_1",
    code: "0427",
    secret: "s3cret",
    expiresAt: new Date(Date.now() + 120_000).toISOString(),
  };

  it("point to an administrator when the server offers no other way, and lead back to sign-in", async () => {
    const { api, calls } = recoveryApi({}, []);
    render(<RecoveryPage kind="password" language="ko" client={api} />);
    expect(screen.getByText("Synapse Lab 비밀번호 찾기")).toBeTruthy();
    expect(screen.getByText("지금은 관리자에게 요청해 주세요")).toBeTruthy();
    expect(screen.getAllByText(/임시 비밀번호를 따로 전달/).length).toBeGreaterThan(0);
    await waitFor(() => expect(calls.length).toBe(1));
    // The administrator request is there without any other method (ADR-0053).
    expect(screen.getByLabelText("아이디")).toBeTruthy();
    expect(screen.getByRole("button", { name: "관리자에게 요청" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "확인 요청" })).toBeNull();
    expect(screen.getByRole("link", { name: "로그인으로 돌아가기" }).getAttribute("href")).toBe("/console/");
    cleanup();
    render(<RecoveryPage kind="loginId" language="en" client={api} />);
    expect(screen.getByText("Synapse Lab ID help")).toBeTruthy();
    expect(screen.getByText(/name and department/)).toBeTruthy();
  });

  it("asks an administrator without any other method and says only that it was received", async () => {
    const { api, calls } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/password/admin-request": () =>
          json({ received: true }, 202),
      },
      []
    );
    render(<RecoveryPage kind="password" language="ko" client={api} />);
    const ask = await screen.findByRole("button", { name: "관리자에게 요청" });
    // Nothing is sent until both boxes are filled.
    expect((ask as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("아이디"), { target: { value: "jane.doe" } });
    fireEvent.change(screen.getByLabelText("이름"), { target: { value: "제인" } });
    fireEvent.click(ask);
    expect(await screen.findByText("요청을 접수했습니다")).toBeTruthy();
    expect(calls.find((c) => c.url.endsWith("/password/admin-request"))?.body).toEqual({
      loginId: "jane.doe",
      name: "제인",
    });
    // It never starts the number match, and the page gives no sign of whether anything matched.
    expect(calls.some((c) => c.url.endsWith("/recovery/password"))).toBe(false);
    expect(screen.getByText(/입력한 내용이 맞는 계정이면/)).toBeTruthy();
    expect(screen.queryByLabelText("아이디")).toBeNull();
  });

  it("keeps the administrator request beside the number match and asks for a login ID by name", async () => {
    const { api, calls } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/login-id/admin-request": () =>
          json({ received: true }, 202),
      },
      ["app"]
    );
    render(<RecoveryPage kind="loginId" language="en" client={api} />);
    const ask = await screen.findByRole("button", { name: "Ask an administrator" });
    expect(screen.getByRole("button", { name: "Ask for approval" })).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Jane" } });
    fireEvent.change(screen.getByLabelText("Department (optional)"), {
      target: { value: "Platform" },
    });
    fireEvent.click(ask);
    expect(await screen.findByText("Your request was received")).toBeTruthy();
    expect(calls.find((c) => c.url.endsWith("/login-id/admin-request"))?.body).toEqual({
      name: "Jane",
      department: "Platform",
    });
    expect(calls.some((c) => c.url.endsWith("/recovery/login-id"))).toBe(false);
  });

  it("shows a refusal for too many requests and stays on the form", async () => {
    const { api } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/password/admin-request": () =>
          new Response(JSON.stringify({ code: "too_many_attempts", message: "slow" }), {
            status: 429,
            headers: { "content-type": "application/json", "retry-after": "600" },
          }),
      },
      []
    );
    render(<RecoveryPage kind="password" language="ko" client={api} />);
    fireEvent.change(await screen.findByLabelText("아이디"), { target: { value: "jane.doe" } });
    fireEvent.change(screen.getByLabelText("이름"), { target: { value: "제인" } });
    fireEvent.click(screen.getByRole("button", { name: "관리자에게 요청" }));
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("10분 뒤에 다시 시도하세요");
    expect(screen.queryByText("요청을 접수했습니다")).toBeNull();
  });

  it("offers English and remembers the choice like the signup page", () => {
    const { api } = recoveryApi({}, []);
    render(<RecoveryPage kind="loginId" language="ko" client={api} />);
    fireEvent.click(screen.getByRole("button", { name: "English" }));
    expect(screen.getByText("Synapse Lab ID help")).toBeTruthy();
    expect(window.localStorage.getItem("signup:language")).toBe("en");
  });

  it("asks, shows the number, waits for the client and shows the temporary password once", async () => {
    let confirms = 0;
    const { api, calls } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/password": () => json({ challenge: CHALLENGE }, 202),
        "POST /v1/synapse-lab/recovery/password/confirm": () => {
          confirms += 1;
          return confirms < 2
            ? json({ code: "two_factor_pending", message: "wait" }, 409)
            : json({ temporaryPassword: "Tmp-Pass-1234", expiresAt: "2026-12-19T00:00:00Z" });
        },
      },
      ["app"]
    );
    render(<RecoveryPage kind="password" language="ko" client={api} />);
    const idBox = await screen.findByLabelText("아이디");
    // Nothing is sent until both boxes are filled.
    expect((screen.getByRole("button", { name: "확인 요청" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(idBox, { target: { value: "jane.doe" } });
    fireEvent.change(screen.getByLabelText("이름"), { target: { value: "제인" } });
    vi.useFakeTimers({ shouldAdvanceTime: false });
    try {
      fireEvent.click(screen.getByRole("button", { name: "확인 요청" }));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
      });
      expect(screen.getByTestId("recovery-code").textContent).toBe("0427");
      expect(calls.find((c) => c.url.endsWith("/recovery/password"))?.body).toEqual({
        loginId: "jane.doe",
        name: "제인",
      });
      // The administrator route stays visible while waiting.
      expect(screen.getByText("지금은 관리자에게 요청해 주세요")).toBeTruthy();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(screen.getByTestId("recovery-code")).toBeTruthy(); // still pending
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(screen.getByTestId("recovery-result").textContent).toBe("Tmp-Pass-1234");
      expect(screen.queryByTestId("recovery-code")).toBeNull();
      expect(screen.getByText(/다시 볼 수 없습니다/)).toBeTruthy();
      // Polling stops once the result is shown.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(9000);
      });
      expect(confirms).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("ends as expired the same way for any request and lets the person ask again", async () => {
    const { api } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/login-id": () => json({ challenge: CHALLENGE }, 202),
        "POST /v1/synapse-lab/recovery/login-id/confirm": () =>
          json({ code: "two_factor_expired", message: "over" }, 409),
      },
      ["app"]
    );
    render(<RecoveryPage kind="loginId" language="en" client={api} />);
    fireEvent.change(await screen.findByLabelText("Name"), { target: { value: "Jane" } });
    vi.useFakeTimers({ shouldAdvanceTime: false });
    try {
      fireEvent.click(screen.getByRole("button", { name: "Ask for approval" }));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0);
      });
      await act(async () => {
        await vi.advanceTimersByTimeAsync(3000);
      });
      expect(screen.getByText("The request is over")).toBeTruthy();
      fireEvent.click(screen.getByRole("button", { name: "Ask again" }));
      expect(screen.getByLabelText("Department (optional)")).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });

  it("tells a limit apart without saying anything about accounts", async () => {
    const { api } = recoveryApi(
      {
        "POST /v1/synapse-lab/recovery/password": () =>
          json({ code: "too_many_attempts", message: "slow", details: { retryAfterSeconds: 600 } }, 429),
      },
      ["app"]
    );
    render(<RecoveryPage kind="password" language="ko" client={api} />);
    fireEvent.change(await screen.findByLabelText("아이디"), { target: { value: "jane.doe" } });
    fireEvent.change(screen.getByLabelText("이름"), { target: { value: "제인" } });
    fireEvent.click(screen.getByRole("button", { name: "확인 요청" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/요청이 너무 많습니다/);
  });
});
