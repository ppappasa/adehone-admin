import { parsePresetAvatar, type AvatarCategory } from "../components/Avatar";
import type { AdminActivityItemDto } from "./api-client";
import { getMessages, type ConsoleLanguage } from "./i18n";

export interface ActivityDetailRow {
  label: string;
  value: string;
}

const PRESET_LABEL_KEY: Record<
  AvatarCategory,
  "avatarFaceName" | "avatarCritterName" | "avatarGeoName" | "avatarPixelName"
> = {
  human: "avatarFaceName",
  critter: "avatarCritterName",
  geo: "avatarGeoName",
  pixel: "avatarPixelName",
};

/** Formats a preset avatar ID (`face-01`, `critter-01`, `geo-01`, `pixel-01`) or returns `null`. */
export function presetAvatarLabel(
  id: string,
  account: ReturnType<typeof getMessages>["account"],
): string | null {
  const parsed = parsePresetAvatar(id);
  if (!parsed) return null;
  return account[PRESET_LABEL_KEY[parsed.category]](parsed.number);
}

const FIELD_CODES = ["name", "email", "phone", "department"] as const;
type FieldCode = (typeof FIELD_CODES)[number];

function isFieldCode(code: string): code is FieldCode {
  return (FIELD_CODES as readonly string[]).includes(code);
}

/**
 * The lines to show under an activity entry, worded for the console's language. The server sends
 * only a fixed set of keys (`changed`, `from`/`to`, `reason`, `endedConsoleSessions`,
 * `endedAppSessions`); each is read as plain text, and a key or value this does not know is left
 * out rather than shown raw.
 */
export function activityDetailRows(
  item: Pick<AdminActivityItemDto, "action" | "details">,
  lang: ConsoleLanguage
): ActivityDetailRow[] {
  const t = getMessages(lang);
  const d = t.account.detail;
  const get = (key: string) => item.details.find((x) => x.key === key)?.value;
  const rows: ActivityDetailRow[] = [];

  const changed = get("changed");
  if (changed) {
    const names = changed
      .split(",")
      .filter(isFieldCode)
      .map((code) => d.fields[code]);
    if (names.length > 0) rows.push({ label: d.changedLabel, value: names.join(", ") });
  }

  const from = get("from");
  const to = get("to");
  if (from !== undefined && to !== undefined) {
    const word = (value: string): string => {
      if (item.action === "admin.avatar.update") {
        const preset = presetAvatarLabel(value, t.account);
        if (preset) return preset;
        return value === "initial" ? d.avatarDefault : value;
      }
      if (item.action === "admin.idle_timeout.update" && /^\d+$/.test(value)) {
        return t.settings.durationLabel(Number(value));
      }
      return value;
    };
    rows.push({ label: d.changeLabel, value: `${word(from)} → ${word(to)}` });
  }

  const consoleCount = get("endedConsoleSessions");
  const appCount = get("endedAppSessions");
  if (consoleCount !== undefined && appCount !== undefined) {
    rows.push({
      label: d.endedSessionsLabel,
      value: d.endedSessions(Number(consoleCount) || 0, Number(appCount) || 0),
    });
  }

  const reason = get("reason");
  if (reason) rows.push({ label: t.account.detail.reasonLabel, value: reason });
  return rows;
}
