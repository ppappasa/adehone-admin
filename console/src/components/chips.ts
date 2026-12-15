/*
 * Pills (issue #81, ADR-0038). One shape for the kind of a request and for the state or detail of a
 * row. The colour says what it means: green is positive, orange needs a look, red is negative; the
 * grey ones only inform. Colours come from the `--pill-*` tokens.
 */
const CHIP =
  "inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full border px-2.5 py-px text-[11.5px] font-medium leading-[18px]";

export const OK_CHIP = `${CHIP} border-[var(--pill-ok-border)] bg-[var(--pill-ok-bg)] text-[var(--pill-ok-fg)]`;
export const WARN_CHIP = `${CHIP} border-[var(--pill-warn-border)] bg-[var(--pill-warn-bg)] text-[var(--pill-warn-fg)]`;
export const DANGER_CHIP = `${CHIP} border-[var(--pill-danger-border)] bg-[var(--pill-danger-bg)] text-[var(--pill-danger-fg)]`;
/** A state or value that is neither good nor bad: a version number, an agreed terms version. */
export const NEUTRAL_CHIP = `${CHIP} border-transparent bg-[var(--pill-neutral-bg)] text-[var(--pill-neutral-fg)]`;
/** Secondary information: a role, a binary file, a version from someone other than the owner. */
export const MUTED_CHIP = `${CHIP} border-[var(--pill-muted-border)] bg-[var(--pill-muted-bg)] text-[var(--pill-muted-fg)]`;
/** A scope or a note, often with an icon in front. */
export const OUTLINE_CHIP = `${CHIP} border-[var(--pill-outline-border)] bg-[var(--pill-outline-bg)] text-[var(--pill-outline-fg)]`;

export type ChipTone = "ok" | "warn" | "danger" | "neutral";

export const CHIP_BY_TONE: Record<ChipTone, string> = {
  ok: OK_CHIP,
  warn: WARN_CHIP,
  danger: DANGER_CHIP,
  neutral: NEUTRAL_CHIP,
};
