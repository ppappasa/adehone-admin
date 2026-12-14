/**
 * The server stores and sends UTC timestamps; the console shows them in the administrator's
 * local time zone as `YYYY-MM-DD HH:mm` (docs/design-console.md §5).
 */
const SERVER_TIMESTAMP = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/;

const pad = (n: number) => String(n).padStart(2, "0");

function parse(value: string): Date | null {
  if (!SERVER_TIMESTAMP.test(value)) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

function minutes(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** A value that is not a server timestamp is returned unchanged rather than guessed at. */
export function formatDateTime(value: string | null | undefined, fallback = "-"): string {
  if (!value) return fallback;
  const date = parse(value);
  return date ? minutes(date) : value;
}

/** Seconds and UTC offset, for the hover text where minute precision is not enough. */
export function formatDateTimeDetail(value: string): string | undefined {
  const date = parse(value);
  if (!date) return undefined;
  const offset = -date.getTimezoneOffset();
  const sign = offset < 0 ? "-" : "+";
  const abs = Math.abs(offset);
  return `${minutes(date)}:${pad(date.getSeconds())} (UTC${sign}${pad(Math.floor(abs / 60))}:${pad(abs % 60)})`;
}

/** The local calendar day of a server timestamp (`YYYY-MM-DD`), or null for anything else. */
export function localDayOf(value: string): string | null {
  const date = parse(value);
  return date ? localToday(date) : null;
}

/** The local time of day of a server timestamp (`HH:mm`); other values are returned unchanged. */
export function formatTimeOfDay(value: string): string {
  const date = parse(value);
  return date ? `${pad(date.getHours())}:${pad(date.getMinutes())}` : value;
}

/** Today as a local calendar day (`YYYY-MM-DD`), for date inputs. */
export function localToday(now: Date = new Date()): string {
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

/** The first or last second of a local calendar day (`YYYY-MM-DD`), as a server timestamp. */
export function localDayBoundary(day: string, edge: "start" | "end"): string | undefined {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!match) return undefined;
  const [, y, m, d] = match.map(Number) as [number, number, number, number];
  const date =
    edge === "start" ? new Date(y, m - 1, d, 0, 0, 0) : new Date(y, m - 1, d, 23, 59, 59);
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString().replace(/\.\d{3}Z$/, "Z");
}

/** History period filter: a range relative to today, or days the administrator picked. */
export type PeriodPreset = "all" | "today" | "7d" | "30d" | "90d";
export type Period = { kind: PeriodPreset } | { kind: "custom"; from: string; to: string };

const PRESET_DAYS: Record<Exclude<PeriodPreset, "all">, number> = {
  today: 1,
  "7d": 7,
  "30d": 30,
  "90d": 90,
};

/**
 * The local calendar days (`YYYY-MM-DD`, empty when open) a period covers. Presets count today,
 * so `7d` is today and the six days before it. They are worked out on each call, so a screen
 * left open past midnight moves with the date on its next load.
 */
export function periodRange(period: Period, now: Date = new Date()): { from: string; to: string } {
  if (period.kind === "custom") return { from: period.from, to: period.to };
  if (period.kind === "all") return { from: "", to: "" };
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  start.setDate(start.getDate() - (PRESET_DAYS[period.kind] - 1));
  return { from: localToday(start), to: localToday(now) };
}
