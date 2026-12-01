import { ApiClientError } from "./api-client";

/** A 409 means the row on screen is stale, so the caller reloads before the admin retries. */
export function isConflict(error: unknown): boolean {
  return error instanceof ApiClientError && error.status === 409;
}

export const CONFLICT_MESSAGE =
  "다른 곳에서 먼저 변경되어 처리하지 않았습니다. 다시 불러온 내용을 확인해 주세요.";

export function errorMessage(error: unknown, fallback: string): string {
  return error instanceof ApiClientError ? error.body.message : fallback;
}
