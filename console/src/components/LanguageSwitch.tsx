/**
 * The language control of the open pages and the login screen: a segmented pill, the chosen
 * language on a grey face. Both faces have one fixed width, so bold on the chosen one cannot
 * resize the control.
 */
export function LanguageSwitch<L extends string>({
  value,
  onChange,
  label,
  options,
}: {
  value: L;
  onChange: (next: L) => void;
  label: string;
  options: readonly { value: L; label: string }[];
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="flex shrink-0 gap-0.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-0.5"
    >
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={value === option.value}
          onClick={() => onChange(option.value)}
          className={`w-[72px] rounded-[calc(var(--radius-md)-2px)] py-1 text-center text-[12px] ${
            value === option.value
              ? "bg-[var(--surface-hover)] font-bold text-[var(--text-primary)]"
              : "font-medium text-[var(--text-muted)] hover:text-[var(--text-primary)]"
          }`}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

/** The two languages every screen offers, each named in its own language. */
export const LANGUAGE_OPTIONS = [
  { value: "ko", label: "한국어" },
  { value: "en", label: "English" },
] as const;
