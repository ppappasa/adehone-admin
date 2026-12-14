/** Longest version name the server accepts. */
export const MAX_TERMS_VERSION_CHARS = 40;
/** Longest terms text the server accepts. */
export const MAX_TERMS_TEXT_CHARS = 10_000;

/**
 * The name to offer for new terms: the last number in the previous name, one higher, with its
 * leading zeros kept (`2027-02-v4` → `2027-02-v5`). Empty when the name holds no number, or the
 * result would be too long to use. The administrator can change it.
 */
export function nextVersionName(previous: string): string {
  const match = /(\d+)(?!.*\d)/.exec(previous);
  if (!match || match[1].length > 15) return "";
  const digits = match[1];
  const bumped = String(Number(digits) + 1).padStart(digits.length, "0");
  const next = previous.slice(0, match.index) + bumped + previous.slice(match.index + digits.length);
  return next.length > MAX_TERMS_VERSION_CHARS ? "" : next;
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
