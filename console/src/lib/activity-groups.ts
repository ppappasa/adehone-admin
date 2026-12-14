import type { AdminActivityItemDto } from "./api-client";
import { localDayOf, localToday } from "./datetime";
import { getMessages, type ConsoleLanguage } from "./i18n";

export interface ActivityDayGroup {
  /** The local calendar day, `YYYY-MM-DD`; empty for entries whose time cannot be read. */
  day: string;
  /** `오늘`, `어제`, or the full date with its weekday. */
  title: string;
  /** The full date beside `오늘` and `어제`; none for other days, whose title is already it. */
  subtitle: string | null;
  items: AdminActivityItemDto[];
}

function withWeekday(day: string, lang: ConsoleLanguage): string {
  const [y, m, d] = day.split("-").map(Number) as [number, number, number];
  const weekday = getMessages(lang).account.weekdays[new Date(y, m - 1, d).getDay()];
  return `${day} (${weekday})`;
}

/**
 * Groups entries by the local day they happened, in the order given (newest first). Entries of one
 * day are always next to each other, so a page appended later joins the day it continues instead
 * of starting a second heading for it. Days are the viewer's, not the server's: the same entry
 * can fall on another date in another time zone, as its time of day does.
 */
export function groupActivityByDay(
  items: readonly AdminActivityItemDto[],
  lang: ConsoleLanguage,
  now: Date = new Date()
): ActivityDayGroup[] {
  const a = getMessages(lang).account;
  const today = localToday(now);
  const yesterdayDate = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  const yesterday = localToday(yesterdayDate);
  const groups: ActivityDayGroup[] = [];
  for (const item of items) {
    const day = localDayOf(item.createdAt) ?? "";
    const last = groups[groups.length - 1];
    if (last && last.day === day) {
      last.items.push(item);
      continue;
    }
    if (day === "") {
      groups.push({ day, title: "-", subtitle: null, items: [item] });
    } else if (day === today || day === yesterday) {
      groups.push({
        day,
        title: day === today ? a.today : a.yesterday,
        subtitle: withWeekday(day, lang),
        items: [item],
      });
    } else {
      groups.push({ day, title: withWeekday(day, lang), subtitle: null, items: [item] });
    }
  }
  return groups;
}
