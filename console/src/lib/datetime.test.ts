import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { formatDateTime, formatDateTimeDetail, localDayBoundary, periodRange } from "./datetime";

beforeEach(() => {
  vi.stubEnv("TZ", "Asia/Seoul");
});

afterEach(() => {
  vi.unstubAllEnvs();
});

describe("console timestamps", () => {
  it("shows server UTC as local time to the minute, across the date line", () => {
    expect(formatDateTime("2026-12-03T08:16:04Z")).toBe("2026-12-03 17:16");
    expect(formatDateTime("2026-12-31T20:30:59Z")).toBe("2027-01-01 05:30");
    expect(formatDateTimeDetail("2026-12-03T08:16:04Z")).toBe("2026-12-03 17:16:04 (UTC+09:00)");
  });

  it("uses the fallback for missing values and never rewrites other text", () => {
    expect(formatDateTime(null)).toBe("-");
    expect(formatDateTime(undefined, "없음")).toBe("없음");
    expect(formatDateTime("1796000000")).toBe("1796000000");
    expect(formatDateTimeDetail("not a time")).toBeUndefined();
  });

  it("turns a local calendar day into its UTC boundaries", () => {
    expect(localDayBoundary("2026-12-01", "start")).toBe("2026-11-30T15:00:00Z");
    expect(localDayBoundary("2026-12-01", "end")).toBe("2026-12-01T14:59:59Z");
    expect(localDayBoundary("", "start")).toBeUndefined();
  });

  it("turns a history period into local days, counting today, across a month boundary", () => {
    const now = new Date(2026, 11, 3, 0, 30);
    expect(periodRange({ kind: "all" }, now)).toEqual({ from: "", to: "" });
    expect(periodRange({ kind: "today" }, now)).toEqual({ from: "2026-12-03", to: "2026-12-03" });
    expect(periodRange({ kind: "7d" }, now)).toEqual({ from: "2026-11-27", to: "2026-12-03" });
    expect(periodRange({ kind: "30d" }, now)).toEqual({ from: "2026-11-04", to: "2026-12-03" });
    expect(periodRange({ kind: "90d" }, now)).toEqual({ from: "2026-09-05", to: "2026-12-03" });
    expect(periodRange({ kind: "custom", from: "2026-12-01", to: "" }, now)).toEqual({
      from: "2026-12-01",
      to: "",
    });
  });
});
