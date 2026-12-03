export interface ToggleSwitchProps {
  checked: boolean;
  disabled?: boolean;
  labelledBy?: string;
  ariaLabel?: string;
  onChange: (next: boolean) => void;
}

/**
 * Accessible two-state pill switch modeled after desktop/iOS settings toggles.
 */
export function ToggleSwitch({
  checked,
  disabled = false,
  labelledBy,
  ariaLabel,
  onChange,
}: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-labelledby={labelledBy}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-[20px] w-[36px] shrink-0 cursor-pointer items-center rounded-full p-[2px] transition-colors duration-150 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[var(--accent-primary)] disabled:cursor-not-allowed disabled:opacity-40 ${
        checked ? "bg-[var(--switch-track-on)]" : "bg-[var(--switch-track-off)]"
      }`}
    >
      <span
        aria-hidden="true"
        className={`pointer-events-none inline-block h-[16px] w-[16px] rounded-full bg-[var(--switch-thumb)] shadow-xs transition-transform duration-150 ${
          checked ? "translate-x-[16px]" : "translate-x-0"
        }`}
      />
    </button>
  );
}
