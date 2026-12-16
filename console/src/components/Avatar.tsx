import type { ReactNode } from "react";
import { CRITTER_BGS, CritterArt } from "./avatar/critters";
import { GEO_BGS, GeometricArt } from "./avatar/geometric";
import { NeoFaceArt } from "./avatar/neo-faces";
import { PIXEL_BGS, PixelArt } from "./avatar/pixels";

/** The preset avatar count per category (`01` to `23`). */
export const PRESETS_PER_CATEGORY = 23;
/** Kept for callers expecting the human face count constant. */
export const FACE_COUNT = PRESETS_PER_CATEGORY;

export const AVATAR_CATEGORIES = ["human", "critter", "geo", "pixel"] as const;
export type AvatarCategory = (typeof AVATAR_CATEGORIES)[number];

const CATEGORY_PREFIX: Record<AvatarCategory, string> = {
  human: "face",
  critter: "critter",
  geo: "geo",
  pixel: "pixel",
};

const PREFIX_TO_CATEGORY: Record<string, AvatarCategory> = {
  face: "human",
  critter: "critter",
  geo: "geo",
  pixel: "pixel",
};

const PRESET_RE = /^(face|critter|geo|pixel)-(0[1-9]|1\d|2[0-3])$/;

function idsForPrefix(prefix: string): string[] {
  return Array.from(
    { length: PRESETS_PER_CATEGORY },
    (_, i) => `${prefix}-${String(i + 1).padStart(2, "0")}`,
  );
}

/** `initial` followed by every preset ID across the four categories (`face-`, `critter-`, `geo-`, `pixel-`). */
export const AVATAR_IDS: readonly string[] = [
  "initial",
  ...AVATAR_CATEGORIES.flatMap((cat) => idsForPrefix(CATEGORY_PREFIX[cat])),
];

/** The 24 choices shown in a category tab: `initial` first, then the 23 presets of that category. */
export function categoryAvatarIds(category: AvatarCategory): readonly string[] {
  return ["initial", ...idsForPrefix(CATEGORY_PREFIX[category])];
}

/** Parses a preset avatar ID into its category and 1-based index (`1..23`), or `null` otherwise. */
export function parsePresetAvatar(
  avatar: string,
): { category: AvatarCategory; number: number } | null {
  const match = PRESET_RE.exec(avatar);
  if (!match) return null;
  return {
    category: PREFIX_TO_CATEGORY[match[1]],
    number: Number(match[2]),
  };
}

/** The category tab an avatar belongs to (`initial` opens in `human`). */
export function avatarCategoryOf(avatar: string): AvatarCategory {
  return parsePresetAvatar(avatar)?.category ?? "human";
}

/** How many background colors the initial avatar chooses from (`--avatar-initial-1` to `-30`). */
export const INITIAL_COLOR_COUNT = 30;

/**
 * Which of the 30 colors an account's initial avatar has: an FNV-1a hash of its login ID, so it
 * looks random from one account to the next yet is the same on every screen and every visit
 * (nothing is stored). Returns 1 to 30.
 */
export function initialColorNumber(loginId: string): number {
  let hash = 0x811c9dc5;
  for (const ch of loginId.trim().normalize("NFC")) {
    hash ^= ch.codePointAt(0)!;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return (hash % INITIAL_COLOR_COUNT) + 1;
}

/** The first character of the login ID, in capitals for letters. */
export function avatarInitial(loginId: string): string {
  const first = Array.from(loginId.trim())[0] ?? "?";
  return first.toLocaleUpperCase();
}

const WIDE = /[\p{Script=Hangul}\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;

function presetBackground(category: AvatarCategory, number: number): string {
  const index = number - 1;
  if (category === "human") return `var(--avatar-bg-${number})`;
  if (category === "critter") return CRITTER_BGS[index];
  if (category === "geo") return GEO_BGS[index];
  return PIXEL_BGS[index];
}

function presetArtwork(category: AvatarCategory, number: number): ReactNode {
  const index = number - 1;
  if (category === "human") return <NeoFaceArt index={index} />;
  if (category === "critter") return <CritterArt index={index} />;
  if (category === "geo") return <GeometricArt index={index} />;
  return <PixelArt index={index} />;
}

export interface AvatarProps {
  /** `initial`, or `01`–`23` in `face-`, `critter-`, `geo-`, `pixel-`; anything else draws `initial`. */
  avatar: string;
  loginId: string;
  /** Diameter in pixels. */
  size: number;
  className?: string;
}

/**
 * An account's avatar: its login ID's first character on one of 30 colors, or a preset from one
 * of the four categories. Drawn as inline SVG from `--avatar-*` tokens; no image is loaded.
 */
export function Avatar({ avatar, loginId, size, className = "" }: AvatarProps) {
  const parsed = parsePresetAvatar(avatar);
  const initial = avatarInitial(loginId);
  const isPixel = parsed?.category === "pixel";
  return (
    <span
      data-testid="avatar"
      data-avatar={parsed ? avatar : "initial"}
      aria-hidden="true"
      className={`inline-block shrink-0 overflow-hidden rounded-full ${className}`}
      style={{
        width: size,
        height: size,
        background: parsed
          ? presetBackground(parsed.category, parsed.number)
          : `var(--avatar-initial-${initialColorNumber(loginId)})`,
      }}
    >
      <svg
        viewBox={isPixel ? "0 0 16 16" : "0 0 40 40"}
        width="100%"
        height="100%"
        focusable="false"
        shapeRendering={isPixel ? "crispEdges" : undefined}
      >
        {parsed ? (
          presetArtwork(parsed.category, parsed.number)
        ) : (
          <text
            x="20"
            y="20"
            textAnchor="middle"
            dominantBaseline="central"
            fontSize={WIDE.test(initial) ? 22 : 23}
            fontWeight={500}
            fill="var(--avatar-initial-fg)"
            fontFamily="var(--font-sans)"
          >
            {initial}
          </text>
        )}
      </svg>
    </span>
  );
}
