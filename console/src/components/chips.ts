const CHIP =
  "inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-[var(--radius-sm)] border px-1.5 py-0.5 text-[11px]";

export const MUTED_CHIP = `${CHIP} border-[var(--border-default)] bg-[var(--surface-subtle)] text-[var(--text-secondary)]`;
export const WARN_CHIP = `${CHIP} border-[var(--status-warn)] bg-[var(--status-warn-soft)] font-medium text-[var(--status-warn)]`;
export const DANGER_CHIP = `${CHIP} border-[var(--status-danger)] bg-[var(--status-danger-soft)] font-medium text-[var(--status-danger)]`;
export const OK_CHIP = `${CHIP} border-[var(--status-ok)] bg-[var(--status-ok-soft)] font-medium text-[var(--status-ok)]`;
