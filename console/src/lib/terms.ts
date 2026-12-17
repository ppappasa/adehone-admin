/** Longest version name the server accepts. */
export const MAX_TERMS_VERSION_CHARS = 40;
/** Longest terms text the server accepts. */
export const MAX_TERMS_TEXT_CHARS = 10_000;

/**
 * The name to offer for new terms: `yyyy-mm-dd-vN` for `today` (`YYYY-MM-DD`), `N` one above the
 * highest already used that day (issue #104). The administrator can change it.
 */
export function suggestedVersionName(existing: readonly string[], today: string): string {
  const prefix = `${today}-v`;
  let highest = 0;
  for (const name of existing) {
    // Names are unique ignoring case, so `-V2` takes `-v2` too.
    const rest = name.toLowerCase().startsWith(prefix) ? name.slice(prefix.length) : "";
    if (/^\d{1,9}$/.test(rest)) highest = Math.max(highest, Number(rest));
  }
  return `${prefix}${highest + 1}`;
}

/** Whether a name can be sent: 1 to 40 characters on one line once trimmed. */
export function isValidTermsVersion(version: string): boolean {
  const trimmed = version.trim();
  return (
    trimmed.length > 0 &&
    [...trimmed].length <= MAX_TERMS_VERSION_CHARS &&
    !/[\p{Cc}]/u.test(trimmed)
  );
}

/** Whether a text can be sent: 1 to 10,000 characters once trimmed. */
export function isValidTermsText(text: string): boolean {
  const trimmed = text.trim();
  return trimmed.length > 0 && [...trimmed].length <= MAX_TERMS_TEXT_CHARS;
}
