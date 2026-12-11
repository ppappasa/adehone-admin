/**
 * A fake server response for console tests. A list body (`{ items }`) gets the `total` every
 * admin list returns, counted from its items unless the test sets one.
 */
export function json(body: unknown, status = 200): Response {
  const withTotal =
    body !== null &&
    typeof body === "object" &&
    Array.isArray((body as { items?: unknown }).items) &&
    !("total" in body)
      ? { ...body, total: (body as { items: unknown[] }).items.length }
      : body;
  return new Response(JSON.stringify(withTotal), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

interface Requested {
  requestedAt: string;
}

/**
 * The skill queue's "all" view as the server merges it: share requests and deletion requests,
 * newest first (issue #61).
 */
export function skillQueue<V extends Requested, D extends Requested>(
  versions: V[],
  deletions: D[] = []
): { items: unknown[] } {
  const rows = [
    ...versions.map((v) => ({ kind: "VERSION", requestedAt: v.requestedAt, versionRequest: v })),
    ...deletions.map((d) => ({ kind: "DELETION", requestedAt: d.requestedAt, deletionRequest: d })),
  ];
  rows.sort((a, b) => b.requestedAt.localeCompare(a.requestedAt));
  return { items: rows };
}

/**
 * The user queue's "all" view as the server merges it: sign-ups and account deletion requests,
 * newest first (issue #61).
 */
export function userQueue<U extends { createdAt: string }, D extends Requested>(
  users: U[],
  deletions: D[] = []
): { items: unknown[] } {
  const rows = [
    ...users.map((u) => ({ kind: "SIGNUP", requestedAt: u.createdAt, user: u })),
    ...deletions.map((d) => ({ kind: "DELETION", requestedAt: d.requestedAt, deletionRequest: d })),
  ];
  rows.sort((a, b) => b.requestedAt.localeCompare(a.requestedAt));
  return { items: rows };
}

/**
 * For fakes written against the sign-up list: answers the user queue's "all" view
 * (`/admin/api/approvals/user-queue`) from the fake's `GET /admin/api/users?status=PENDING`, as
 * the server does when no account deletion request is waiting. The fake sees, and records, the
 * sign-up list request.
 */
export function signupsAsUserQueue(fetchImpl: typeof fetch): typeof fetch {
  return async (input, init) => {
    const url = String(input);
    if (!url.startsWith("/admin/api/approvals/user-queue")) return fetchImpl(input, init);
    const params = new URLSearchParams(url.split("?")[1] ?? "");
    const query = new URLSearchParams({ status: "PENDING" });
    for (const [key, value] of params) query.set(key, value);
    const res = await fetchImpl(`/admin/api/users?${query.toString()}`, init);
    if (!res.ok) return res;
    const body = (await res.json()) as { items: { createdAt: string }[] };
    return json({ ...body, ...userQueue(body.items) });
  };
}
