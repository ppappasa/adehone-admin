import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { periodRange, type Period, type PeriodPreset } from "../lib/datetime";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { FILTER_POPUP, filterButtonClass } from "./FilterMenu";

const PRESETS: PeriodPreset[] = ["all", "today", "7d", "30d", "90d"];

interface PeriodFilterProps {
  /** What the period applies to, shown before the value: `신청 기간: 전체`. */
  label: string;
  /** Accessible name of the popup. */
  menuLabel: string;
  value: Period;
  /** The period the screen starts with; the button reads stronger once it differs. */
  initial: Period;
  onChange: (period: Period) => void;
  lang?: ConsoleLanguage;
}

const DATE_INPUT =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2 py-1 text-[12.5px] text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none";

/**
 * The history period as one toolbar button. A preset applies at once; picked days apply only
 * with `적용`, so the list is not reloaded while a date is being typed.
 */
export function PeriodFilter({
  label,
  menuLabel,
  value,
  initial,
  onChange,
  lang = "ko",
}: PeriodFilterProps) {
  const t = getMessages(lang);
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState({ from: "", to: "" });
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const presetRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const popupId = useId();

  const presetLabel = (preset: PeriodPreset) =>
    preset === "all"
      ? t.common.periodAll
      : preset === "today"
        ? t.common.periodToday
        : t.common.periodLastDays(Number.parseInt(preset, 10));

  const shown =
    value.kind === "custom"
      ? `${value.from}${value.from || value.to ? " ~ " : ""}${value.to}`.trim()
      : presetLabel(value.kind);

  useEffect(() => {
    if (!open) return;
    // Picked days start from what is shown now, so a preset is easy to adjust.
    setDraft(periodRange(value));
    const onPointer = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onPointer);
    const index = value.kind === "custom" ? -1 : PRESETS.indexOf(value.kind);
    presetRefs.current[Math.max(0, index)]?.focus();
    return () => document.removeEventListener("mousedown", onPointer);
    // Start over only when the popup opens.
  }, [open]);

  function close() {
    setOpen(false);
    buttonRef.current?.focus();
  }

  function choose(period: Period) {
    onChange(period);
    close();
  }

  const misordered = Boolean(draft.from && draft.to && draft.from > draft.to);
  const canApply = Boolean(draft.from || draft.to) && !misordered;

  function onPresetKey(e: React.KeyboardEvent<HTMLDivElement>) {
    const items = presetRefs.current.filter(Boolean) as HTMLButtonElement[];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = at + (e.key === "ArrowDown" ? 1 : -1);
      items[(next + items.length) % items.length]?.focus();
    }
  }

  const isInitial =
    value.kind === initial.kind &&
    (value.kind !== "custom" ||
      (initial.kind === "custom" && value.from === initial.from && value.to === initial.to));

  return (
    <div ref={rootRef} className="relative">
      <button
        ref={buttonRef}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? popupId : undefined}
        onClick={() => setOpen((v) => !v)}
        className={filterButtonClass(!isInitial || open)}
      >
        <span className="text-[var(--text-muted)]">{label}:</span>
        <span className="font-semibold tabular-nums">{shown}</span>
        <ChevronDown
          className={`h-3.5 w-3.5 text-[var(--text-muted)] ${open ? "rotate-180" : ""}`}
          aria-hidden="true"
        />
      </button>
      {open && (
        <div
          id={popupId}
          role="dialog"
          aria-label={menuLabel}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              close();
            }
          }}
          className={`${FILTER_POPUP} left-0 w-[248px]`}
        >
          <div role="group" aria-label={t.common.periodPresetsAria} onKeyDown={onPresetKey}>
            {PRESETS.map((preset, index) => {
              const checked = value.kind === preset;
              return (
                <button
                  key={preset}
                  ref={(el) => {
                    presetRefs.current[index] = el;
                  }}
                  type="button"
                  aria-pressed={checked}
                  onClick={() => choose({ kind: preset })}
                  className={`flex w-full items-center gap-2.5 px-3 py-1.5 text-left hover:bg-[var(--surface-hover)] focus:bg-[var(--surface-hover)] focus:outline-none ${
                    checked
                      ? "font-semibold text-[var(--text-primary)]"
                      : "text-[var(--text-secondary)]"
                  }`}
                >
                  <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center">
                    {checked && (
                      <Check className="h-3.5 w-3.5" strokeWidth={2.4} aria-hidden="true" />
                    )}
                  </span>
                  {presetLabel(preset)}
                </button>
              );
            })}
          </div>

          <form
            className="mt-1 border-t border-[var(--border-default)] px-3 pb-2 pt-2.5"
            onSubmit={(e) => {
              e.preventDefault();
              if (canApply) choose({ kind: "custom", from: draft.from, to: draft.to });
            }}
          >
            <div className="flex items-center gap-1.5 text-[12px] font-semibold text-[var(--text-primary)]">
              <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center">
                {value.kind === "custom" && (
                  <Check className="h-3.5 w-3.5" strokeWidth={2.4} aria-hidden="true" />
                )}
              </span>
              {t.common.periodCustom}
            </div>
            <div className="mt-2 grid grid-cols-[44px_minmax(0,1fr)] items-center gap-x-2 gap-y-1.5 text-[12px]">
              <label htmlFor={`${popupId}-from`} className="text-[var(--text-muted)]">
                {t.common.periodFrom}
              </label>
              <input
                id={`${popupId}-from`}
                type="date"
                value={draft.from}
                max={draft.to || undefined}
                onChange={(e) => setDraft((d) => ({ ...d, from: e.target.value }))}
                className={DATE_INPUT}
              />
              <label htmlFor={`${popupId}-to`} className="text-[var(--text-muted)]">
                {t.common.periodTo}
              </label>
              <input
                id={`${popupId}-to`}
                type="date"
                value={draft.to}
                min={draft.from || undefined}
                onChange={(e) => setDraft((d) => ({ ...d, to: e.target.value }))}
                className={DATE_INPUT}
              />
            </div>
            {misordered && (
              <p aria-live="polite" className="mt-1.5 text-[11.5px] text-[var(--status-danger)]">
                {t.common.periodOrderError}
              </p>
            )}
            <div className="mt-2.5 flex justify-end gap-1.5">
              <button
                type="button"
                onClick={() => setDraft({ from: "", to: "" })}
                className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)]"
              >
                {t.common.periodClear}
              </button>
              <button
                type="submit"
                disabled={!canApply}
                className="rounded-[var(--radius-md)] border border-[var(--border-strong)] bg-[var(--surface-subtle)] px-2.5 py-1 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)] disabled:opacity-40"
              >
                {t.common.periodApply}
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
