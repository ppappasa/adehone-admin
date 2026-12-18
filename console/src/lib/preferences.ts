import type { ConsoleLanguage } from "./i18n";

// The language and theme this browser remembers. Kept apart from `i18n.ts`, so the open signup
// and recovery pages can read the theme without downloading the console's words (issue #109).

export type ConsoleTheme = "light" | "dark";

const LANGUAGE_STORAGE_KEY = "console:language";
const THEME_STORAGE_KEY = "console:theme";

export function readStoredLanguage(): ConsoleLanguage {
  try {
    const raw = window.localStorage.getItem(LANGUAGE_STORAGE_KEY);
    return raw === "en" ? "en" : "ko";
  } catch {
    return "ko";
  }
}

export function writeStoredLanguage(lang: ConsoleLanguage): void {
  try {
    window.localStorage.setItem(LANGUAGE_STORAGE_KEY, lang);
  } catch {
    // Ignore storage quota or restricted environment errors.
  }
}

export function readStoredTheme(): ConsoleTheme {
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    return raw === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

export function writeStoredTheme(theme: ConsoleTheme): void {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, theme);
  } catch {
    // Ignore storage quota or restricted environment errors.
  }
}
