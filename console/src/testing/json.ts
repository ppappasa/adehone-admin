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
