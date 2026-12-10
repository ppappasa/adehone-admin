import { json } from "./json";

/**
 * Answers the console's idle sign-out checks (`/admin/api/auth/session*`) with a session that is
 * far from ending, so tests about other screens see only their own requests.
 */
export function withSession(fetchImpl: typeof fetch): typeof fetch {
  return async (input, init) => {
    if (String(input).startsWith("/admin/api/auth/session")) {
      return json({ idleMinutes: 30, remainingSeconds: 1800 });
    }
    return fetchImpl(input, init);
  };
}
