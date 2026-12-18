import type { components } from "../generated/api";

export type SignupSettings = components["schemas"]["SignupSettingsResponse"];
export type SignupRequest = components["schemas"]["SignupRequest"];
export type SignupResubmitRequest = components["schemas"]["SignupResubmitRequest"];
export type RecoveryChallenge = components["schemas"]["RecoveryChallenge"];
export type RecoveryPasswordResult = components["schemas"]["RecoveryPasswordResult"];
export type RecoveryLoginIdResult = components["schemas"]["RecoveryLoginIdResult"];
export type SignupErrorBody = components["schemas"]["ErrorBody"];

/** A refusal from the signup endpoints, with the server's `code` and the field it names. */
export class SignupApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly field: string | null;
  /** Seconds to wait before trying again, from `Retry-After`, when the server sent one. */
  readonly retryAfterSeconds: number | null;

  constructor(status: number, body: SignupErrorBody, retryAfterSeconds: number | null) {
    super(body.message);
    this.name = "SignupApiError";
    this.status = status;
    this.code = body.code;
    const field = (body.details as { field?: unknown } | null | undefined)?.field;
    this.field = typeof field === "string" ? field : null;
    this.retryAfterSeconds = retryAfterSeconds;
  }
}

/**
 * The unauthenticated signup calls, same-origin (ADR-0035). No cookie is sent or needed, and
 * nothing the user typed is kept anywhere but in the request.
 */
export class SignupApi {
  private readonly fetchImpl: typeof fetch;

  constructor(fetchImpl?: typeof fetch) {
    this.fetchImpl = fetchImpl ?? ((input, init) => fetch(input, init));
  }

  private async send<T>(
    method: string,
    path: string,
    body?: unknown,
    idempotencyKey?: string
  ): Promise<T> {
    const headers = new Headers();
    if (body !== undefined) headers.set("Content-Type", "application/json");
    if (idempotencyKey) headers.set("Idempotency-Key", idempotencyKey);
    const res = await this.fetchImpl(path, {
      method,
      credentials: "omit",
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) {
      let errorBody: SignupErrorBody;
      try {
        errorBody = (await res.json()) as SignupErrorBody;
      } catch {
        errorBody = { code: "http_error", message: `HTTP ${res.status}` };
      }
      const retry = Number(res.headers.get("Retry-After"));
      throw new SignupApiError(res.status, errorBody, Number.isFinite(retry) && retry > 0 ? retry : null);
    }
    return (await res.json()) as T;
  }

  getSettings(): Promise<SignupSettings> {
    return this.send("GET", "/v1/synapse-lab/signup-settings");
  }

  submit(body: SignupRequest, idempotencyKey: string): Promise<{ status: string }> {
    return this.send("POST", "/v1/synapse-lab/signups", body, idempotencyKey);
  }

  resubmit(body: SignupResubmitRequest): Promise<{ status: string }> {
    return this.send("POST", "/v1/synapse-lab/signups/resubmit", body);
  }

  /** Starts a password recovery. The answer has one shape whether or not the account exists. */
  recoverPassword(loginId: string, name: string): Promise<{ challenge: RecoveryChallenge }> {
    return this.send("POST", "/v1/synapse-lab/recovery/password", { loginId, name });
  }

  recoverLoginId(name: string, department: string): Promise<{ challenge: RecoveryChallenge }> {
    return this.send("POST", "/v1/synapse-lab/recovery/login-id", {
      name,
      department: department.trim() === "" ? null : department,
    });
  }

  /** Asks an administrator for a new password. The answer is the same whatever matched. */
  requestAdminPassword(loginId: string, name: string): Promise<{ received: boolean }> {
    return this.send("POST", "/v1/synapse-lab/recovery/password/admin-request", { loginId, name });
  }

  /** Asks an administrator for a forgotten login ID. The answer is the same whatever matched. */
  requestAdminLoginId(name: string, department: string): Promise<{ received: boolean }> {
    return this.send("POST", "/v1/synapse-lab/recovery/login-id/admin-request", {
      name,
      department: department.trim() === "" ? null : department,
    });
  }

  /** `409 two_factor_pending` until the linked client approves, then the result once. */
  confirmPasswordRecovery(challenge: RecoveryChallenge): Promise<RecoveryPasswordResult> {
    return this.send("POST", "/v1/synapse-lab/recovery/password/confirm", {
      challengeId: challenge.id,
      secret: challenge.secret,
    });
  }

  confirmLoginIdRecovery(challenge: RecoveryChallenge): Promise<RecoveryLoginIdResult> {
    return this.send("POST", "/v1/synapse-lab/recovery/login-id/confirm", {
      challengeId: challenge.id,
      secret: challenge.secret,
    });
  }
}
