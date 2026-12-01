import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { App } from "./App";
import { AdminApiClient } from "./lib/api-client";

describe("Console security invariants", () => {
  it("renders untrusted payloads strictly as plain text (XSS defense)", () => {
    const payload = `<script>alert("xss")</script><img src=x onerror=alert(1)>`;
    render(<App untrustedPreviewText={payload} />);
    const preview = screen.getByTestId("plain-text-preview");
    expect(preview.textContent).toBe(payload);
    expect(preview.querySelector("script")).toBeNull();
    expect(preview.querySelector("img")).toBeNull();
  });

  it("attaches same-origin credentials and X-CSRF-Token on mutating requests", async () => {
    const fetchMock = vi.fn<typeof fetch>(async () =>
      new Response(JSON.stringify({ status: "ok", version: "0.1.0" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    const client = new AdminApiClient({ fetchImpl: fetchMock });
    client.setCsrfToken("csrf-secret-123");

    await client.request("POST", "/admin/api/users/u1/approve", { version: 1 });
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const init = fetchMock.mock.calls[0]?.[1];
    expect(init?.credentials).toBe("same-origin");
    const headers = init?.headers as Headers;
    expect(headers.get("X-CSRF-Token")).toBe("csrf-secret-123");
  });
});
