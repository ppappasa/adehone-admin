import type { KeyboardEvent } from "react";

/**
 * Guards Enter-key form/search triggers during Korean/CJK IME composition
 * (docs/architecture.md §4.6).
 */
export function isImeComposing(event: KeyboardEvent<HTMLElement>): boolean {
  return event.nativeEvent.isComposing || event.keyCode === 229;
}
