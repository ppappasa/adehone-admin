import type { components } from "../generated/api";

export type ErrorBody = components["schemas"]["ErrorBody"];
export type HealthResponse = components["schemas"]["HealthResponse"];
export type AdminMeResponse = components["schemas"]["AdminMeResponse"];

export class ApiClientError extends Error {
  readonly status: number;
  readonly body: ErrorBody;

  constructor(status: number, body: ErrorBody) {
    super(body.message);
    this.name = "ApiClientError";
    this.status = status;
    this.body = body;
  }
}

export interface ApiClientOptions {
  baseUrl?: string;
  fetchImpl?: typeof fetch;
}

/**
 * Same-origin cookie + CSRF admin console client consuming OpenAPI-generated types.
 */
export class AdminApiClient {
  private readonly baseUrl: string;
  private readonly fetchImpl: typeof fetch;
  private csrfToken: string | null = null;

  constructor(options: ApiClientOptions = {}) {
    this.baseUrl = options.baseUrl ?? "";
    this.fetchImpl = options.fetchImpl ?? fetch;
  }

  setCsrfToken(token: string | null): void {
    this.csrfToken = token;
  }

  async request<T>(method: string, path: string, body?: unknown): Promise<T> {
    const headers = new Headers();
    if (body !== undefined) {
      headers.set("Content-Type", "application/json");
    }
    if (method.toUpperCase() !== "GET" && this.csrfToken) {
      headers.set("X-CSRF-Token", this.csrfToken);
    }

    const res = await this.fetchImpl(`${this.baseUrl}${path}`, {
      method,
      credentials: "same-origin",
      headers,
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });

    if (!res.ok) {
      const errorBody = (await res.json()) as ErrorBody;
      throw new ApiClientError(res.status, errorBody);
    }

    if (res.status === 204) {
      return undefined as T;
    }

    return (await res.json()) as T;
  }

  async getHealth(): Promise<HealthResponse> {
    return this.request<HealthResponse>("GET", "/healthz");
  }

  async getMe(): Promise<AdminMeResponse> {
    const me = await this.request<AdminMeResponse>("GET", "/admin/api/auth/me");
    this.setCsrfToken(me.csrfToken);
    return me;
  }
}
