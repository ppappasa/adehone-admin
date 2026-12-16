/**
 * "Remember ID" on the console's login screen. Only the login ID is kept, in this browser's
 * storage, and only when the person ticks the box; the password is never kept. An ID is not a
 * secret, but it still stays off by default so a shared computer remembers nobody unasked.
 */
export const REMEMBERED_LOGIN_ID_KEY = "console:remembered-login-id";

/** The remembered login ID, or `null` when none is kept or storage cannot be read. */
export function readRememberedLoginId(): string | null {
  try {
    const raw = window.localStorage.getItem(REMEMBERED_LOGIN_ID_KEY);
    return raw && raw.length <= 100 ? raw : null;
  } catch {
    return null;
  }
}

/** Keeps `loginId` for the next visit, or forgets it when `loginId` is `null`. */
export function writeRememberedLoginId(loginId: string | null): void {
  try {
    if (loginId) window.localStorage.setItem(REMEMBERED_LOGIN_ID_KEY, loginId);
    else window.localStorage.removeItem(REMEMBERED_LOGIN_ID_KEY);
  } catch {
    // Storage may be blocked; the box then simply does not remember.
  }
}
