import { describe, expect, it } from "vitest";
import { getMessages, type ConsoleLanguage } from "./i18n";

describe("console copy", () => {
  it.each<ConsoleLanguage>(["ko", "en"])(
    "titles every page with its menu name (%s)",
    (lang) => {
      const t = getMessages(lang);
      const pages = {
        pending: t.pending.title,
        reviews: t.reviews.title,
        history: t.history.title,
        users: t.users.title,
        skills: t.skills.title,
        shares: t.shares.title,
        audit: t.audit.title,
        settings: t.settings.title,
      };
      expect(pages).toEqual(t.rail.tabs);
    }
  );

  it.each<ConsoleLanguage>(["ko", "en"])(
    "keeps search hints to what is searched, without a key hint (%s)",
    (lang) => {
      const hints: string[] = [];
      const walk = (value: unknown) => {
        if (typeof value === "string") hints.push(value);
        else if (value && typeof value === "object") Object.values(value).forEach(walk);
      };
      walk(getMessages(lang));
      expect(hints.filter((text) => text.includes("(Enter)"))).toEqual([]);
    }
  );
});
