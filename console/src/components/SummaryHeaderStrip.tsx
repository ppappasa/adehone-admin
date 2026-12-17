import { DANGER_CHIP, WARN_CHIP } from "./chips";

export interface SummaryPillMetric {
  label: string;
  value: string | number;
  tone?: "primary" | "ok" | "muted" | "danger";
}

const VALUE_TONE_CLASS: Record<NonNullable<SummaryPillMetric["tone"]>, string> = {
  primary: "text-[var(--text-primary)]",
  ok: "text-[var(--status-ok)]",
  muted: "text-[var(--text-muted)]",
  danger: "text-[var(--status-danger)]",
};

/**
 * Compact header KPI capsule shared by Groups, Users, and Skills screens (Proposal C).
 */
export function HeaderSummaryPill({
  testId,
  items,
}: {
  testId: string;
  items: SummaryPillMetric[];
}) {
  return (
    <div
      data-testid={testId}
      className="tabular-nums inline-flex flex-wrap items-center gap-2 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-2.5 py-1 text-[11.5px] text-[var(--text-secondary)]"
    >
      {items.map((item, idx) => (
        <span key={item.label} className="inline-flex items-center gap-2">
          {idx > 0 && (
            <span aria-hidden="true" className="text-[var(--border-strong)]">
              ·
            </span>
          )}
          <span>
            {item.label}{" "}
            <strong
              className={`font-bold ${VALUE_TONE_CLASS[item.tone ?? "primary"]}`}
            >
              {item.value}
            </strong>
          </span>
        </span>
      ))}
    </div>
  );
}

/**
 * Slim full-width conditional alert strip under the page header, shown only when counts > 0.
 * Uses `-mt-px border-y` so both its top and bottom borders stay sharp above `ListToolbar`.
 */
export function ConditionalStatusBanner({
  testId,
  tone,
  badge,
  message,
}: {
  testId: string;
  tone: "warn" | "danger";
  badge: string;
  message: string;
}) {
  const isDanger = tone === "danger";
  const barClass = isDanger
    ? "border-[var(--pill-danger-border)] bg-[var(--status-danger-soft)] text-[var(--pill-danger-fg)]"
    : "border-[var(--pill-warn-border)] bg-[var(--status-warn-soft)] text-[var(--pill-warn-fg)]";
  const chipClass = isDanger ? DANGER_CHIP : WARN_CHIP;
  const dotClass = isDanger ? "bg-[var(--status-danger)]" : "bg-[var(--status-warn)]";

  return (
    <div
      data-testid={testId}
      className={`tabular-nums -mt-px flex flex-wrap items-center gap-2 border-y px-6 py-1.5 text-[11.5px] ${barClass}`}
    >
      <span className={chipClass}>
        <span aria-hidden="true" className={`h-1.5 w-1.5 rounded-full ${dotClass}`} />
        {badge}
      </span>
      <span>{message}</span>
    </div>
  );
}
