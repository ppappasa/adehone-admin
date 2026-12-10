import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Check, ChevronDown } from "lucide-react";

/**
 * The toolbar button of a filter; a filter narrowing the list, or open, reads stronger. The value
 * never wraps: beside a long description in a settings row, `6시간` must not break into two lines.
 */
export function filterButtonClass(emphasized: boolean): string {
  return `inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-[var(--radius-md)] border px-2.5 py-1.5 text-[12px] hover:bg-[var(--surface-hover)] ${
    emphasized
      ? "border-[var(--border-strong)] bg-[var(--surface-hover)] text-[var(--text-primary)]"
      : "border-[var(--border-default)] bg-[var(--surface-sheet)] text-[var(--text-secondary)]"
  }`;
}

/** The popup under a filter button; the caller adds the side it lines up with. */
export const FILTER_POPUP =
  "absolute top-full z-30 mt-1 rounded-[var(--radius-md)] border border-[var(--border-strong)] bg-[var(--surface-sheet)] py-1 text-[12.5px]";

export interface FilterMenuOption<T extends string> {
  value: T;
  /** Plain text, shown on the button once chosen. */
  label: string;
  /** How the option reads in the menu, e.g. with its status icon. Defaults to `label`. */
  content?: ReactNode;
}

interface FilterMenuProps<T extends string> {
  /**
   * What the filter narrows, shown before the chosen value: `처리: 전체`. A setting whose row
   * already names it leaves this out, and the button shows the value alone.
   */
  label?: string;
  /** Accessible name of the menu; without `label`, it also names the button. */
  menuLabel: string;
  value: T;
  options: FilterMenuOption<T>[];
  onChange: (value: T) => void;
  /**
   * Whether a value other than the first reads stronger, as a narrowed list does. A setting
   * that is merely chosen turns this off.
   */
  emphasizeChange?: boolean;
  /** The side the menu lines up with; `right` for a button at the right edge of a row. */
  align?: "left" | "right";
  /** Shows the value without letting it change, for a read-only view. */
  disabled?: boolean;
}

/**
 * A toolbar button showing one filter's current value; it opens a menu of the values to pick
 * one. Closes on choice, Escape, Tab or a click elsewhere, and returns focus to the button.
 */
export function FilterMenu<T extends string>({
  label,
  menuLabel,
  value,
  options,
  onChange,
  emphasizeChange = true,
  align = "left",
  disabled = false,
}: FilterMenuProps<T>) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const menuId = useId();
  const chosen = options.find((o) => o.value === value) ?? options[0];

  useEffect(() => {
    if (!open) return;
    const onPointer = (e: MouseEvent) => {
      if (!rootRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", onPointer);
    // Start on the current value, like a native select.
    const index = Math.max(
      0,
      options.findIndex((o) => o.value === value)
    );
    itemRefs.current[index]?.focus();
    return () => document.removeEventListener("mousedown", onPointer);
    // Focus only when the menu opens.
  }, [open]);

  function close() {
    setOpen(false);
    buttonRef.current?.focus();
  }

  function onMenuKey(e: React.KeyboardEvent<HTMLDivElement>) {
    const items = itemRefs.current.filter(Boolean) as HTMLButtonElement[];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    const move = (to: number) => {
      e.preventDefault();
      items[(to + items.length) % items.length]?.focus();
    };
    if (e.key === "ArrowDown") move(at + 1);
    else if (e.key === "ArrowUp") move(at - 1);
    else if (e.key === "Home") move(0);
    else if (e.key === "End") move(items.length - 1);
    else if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "Tab") setOpen(false);
  }

  const active = emphasizeChange && value !== options[0]?.value;

  return (
    <div ref={rootRef} className="relative">
      <button
        ref={buttonRef}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        aria-label={label ? undefined : `${menuLabel}: ${chosen?.label ?? ""}`}
        disabled={disabled}
        onClick={() => setOpen((v) => !v)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" && !open) {
            e.preventDefault();
            setOpen(true);
          }
        }}
        className={`${filterButtonClass(active || open)} disabled:cursor-default disabled:opacity-60 disabled:hover:bg-[var(--surface-sheet)]`}
      >
        {label && <span className="text-[var(--text-muted)]">{label}:</span>}
        <span className="font-semibold">{chosen?.label}</span>
        <ChevronDown
          className={`h-3.5 w-3.5 text-[var(--text-muted)] ${open ? "rotate-180" : ""}`}
          aria-hidden="true"
        />
      </button>
      {open && (
        <div
          id={menuId}
          role="menu"
          aria-label={menuLabel}
          onKeyDown={onMenuKey}
          className={`${FILTER_POPUP} ${align === "right" ? "right-0" : "left-0"} max-h-80 min-w-[200px] overflow-auto`}
        >
          {options.map((option, index) => {
            const checked = option.value === value;
            return (
              <button
                key={option.value || "ALL"}
                ref={(el) => {
                  itemRefs.current[index] = el;
                }}
                type="button"
                role="menuitemradio"
                aria-checked={checked}
                tabIndex={-1}
                onClick={() => {
                  onChange(option.value);
                  close();
                }}
                className={`flex w-full items-center gap-2.5 px-3 py-1.5 text-left hover:bg-[var(--surface-hover)] focus:bg-[var(--surface-hover)] focus:outline-none ${
                  checked ? "font-semibold text-[var(--text-primary)]" : "text-[var(--text-secondary)]"
                }`}
              >
                <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center">
                  {checked && <Check className="h-3.5 w-3.5" strokeWidth={2.4} aria-hidden="true" />}
                </span>
                {option.content ?? option.label}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
