import type { ReactNode } from "react";

/** The number of faces: `face-01` to `face-23` (issue #87 added `face-12` to `face-23`). */
export const FACE_COUNT = 23;

/** `initial` draws the first character of the login ID; `face-01` to `face-23` are the faces. */
export const AVATAR_IDS: readonly string[] = [
  "initial",
  ...Array.from({ length: FACE_COUNT }, (_, i) => `face-${String(i + 1).padStart(2, "0")}`),
];

type HairStyle =
  | "short"
  | "long"
  | "curly"
  | "bun"
  | "side"
  | "cap"
  | "bob"
  | "buzz"
  | "ponytail"
  | "beanie"
  | "afro"
  | "bald"
  | "headband"
  | "pigtails"
  | "spiky"
  | "wavy"
  | "beret"
  | "bucket";

interface Face {
  skin: number;
  hair: number;
  style: HairStyle;
  flatMouth?: boolean;
  glasses?: boolean;
  beard?: boolean;
}

/** Colors come from `--avatar-*` in tokens.css: skin, hair, shirt and background by number. */
const FACES: readonly Face[] = [
  { skin: 1, hair: 1, style: "short" },
  { skin: 2, hair: 2, style: "long" },
  { skin: 4, hair: 2, style: "curly" },
  { skin: 5, hair: 3, style: "bun", glasses: true },
  { skin: 3, hair: 2, style: "side", flatMouth: true, glasses: true },
  { skin: 1, hair: 4, style: "long" },
  { skin: 6, hair: 1, style: "cap" },
  { skin: 4, hair: 2, style: "short", glasses: true },
  { skin: 2, hair: 5, style: "bun" },
  { skin: 5, hair: 2, style: "short", flatMouth: true },
  { skin: 3, hair: 6, style: "curly", glasses: true },
  { skin: 2, hair: 2, style: "bob" },
  { skin: 4, hair: 2, style: "buzz", beard: true },
  { skin: 5, hair: 6, style: "ponytail" },
  { skin: 1, hair: 3, style: "beanie", glasses: true },
  { skin: 4, hair: 2, style: "afro" },
  { skin: 3, hair: 7, style: "bald", beard: true, glasses: true },
  { skin: 2, hair: 5, style: "wavy", flatMouth: true },
  { skin: 6, hair: 3, style: "headband" },
  { skin: 1, hair: 4, style: "pigtails" },
  { skin: 5, hair: 6, style: "spiky", flatMouth: true },
  { skin: 5, hair: 2, style: "beret" },
  { skin: 4, hair: 1, style: "bucket" },
];

const v = (name: string, n: number) => `var(--avatar-${name}-${n})`;

function hairBehind(style: HairStyle, fill: string): ReactNode {
  if (style === "long") {
    return <path d="M11 18C10.5 9 15 6.5 20 6.5S29.5 9 29 18L30 33H10Z" fill={fill} />;
  }
  if (style === "curly") {
    return (
      <>
        {(
          [
            [12.5, 14],
            [15.5, 10],
            [20, 8.5],
            [24.5, 10],
            [27.5, 14],
          ] as const
        ).map(([x, y]) => (
          <circle key={`${x}-${y}`} cx={x} cy={y} r="3.8" fill={fill} />
        ))}
      </>
    );
  }
  if (style === "bun") return <circle cx="20" cy="6.2" r="3.6" fill={fill} />;
  if (style === "bob") {
    return <path d="M11 18C10.5 9 15 6.5 20 6.5S29.5 9 29 18L29.4 26.5Q20 29 10.6 26.5Z" fill={fill} />;
  }
  if (style === "ponytail") {
    return <path d="M26.5 11C34 11 35.5 20 31.5 27C31.5 21 29.5 17.5 26.5 16.5Z" fill={fill} />;
  }
  if (style === "afro") return <circle cx="20" cy="13.4" r="10.6" fill={fill} />;
  if (style === "beret") {
    return (
      <path d="M11 18C10.5 9 15 6.5 20 6.5S29.5 9 29 18L29.4 25.5Q20 27.6 10.6 25.5Z" fill={fill} />
    );
  }
  if (style === "wavy") {
    return (
      <path
        d="M11 18C10.4 9 15 6.5 20 6.5S29.6 9 29 18C30.6 20.4 28.8 22.6 30.2 25.4C31.2 27.4 29.4 29 30.2 31.4L9.8 31.4C10.6 29 8.8 27.4 9.8 25.4C11.2 22.6 9.4 20.4 11 18Z"
        fill={fill}
      />
    );
  }
  return null;
}

function hairFront(style: HairStyle, fill: string, accent: string): ReactNode {
  if (
    style === "short" ||
    style === "long" ||
    style === "bun" ||
    style === "bob" ||
    style === "ponytail" ||
    style === "pigtails" ||
    style === "wavy"
  ) {
    return (
      <path
        d="M12.2 17C11.8 10.5 15.5 7.8 20 7.8S28.2 10.5 27.8 17C26 14.2 23.5 12.8 20 12.8S14 14.2 12.2 17Z"
        fill={fill}
      />
    );
  }
  if (style === "side") {
    return (
      <path
        d="M12 17C11.5 10 15.5 7.5 20 7.5S28.5 10 28 17C27 13.5 24 12 20 12S14.5 12.5 13.5 14.5Z"
        fill={fill}
      />
    );
  }
  if (style === "cap") {
    return (
      <>
        <path d="M12 15C12 9 15.5 7 20 7S28 9 28 15Z" fill={fill} />
        <rect x="11" y="14.2" width="18" height="2" rx="1" fill={fill} />
      </>
    );
  }
  if (style === "buzz") {
    return (
      <path
        d="M12.8 16.4C12.6 11.4 15.8 9.4 20 9.4S27.4 11.4 27.2 16.4C25.4 14.6 23.4 13.8 20 13.8S14.6 14.6 12.8 16.4Z"
        fill={fill}
      />
    );
  }
  if (style === "beanie") {
    return (
      <>
        <path d="M11.8 15.6C11.8 8.4 15.4 6.4 20 6.4S28.2 8.4 28.2 15.6Z" fill={fill} />
        <rect x="10.8" y="13.6" width="18.4" height="3.2" rx="1.6" fill={accent} />
        <circle cx="20" cy="5.4" r="1.9" fill={accent} />
      </>
    );
  }
  if (style === "afro") {
    return (
      <path
        d="M12.6 16.6C12.8 11.6 15.8 9.6 20 9.6S27.2 11.6 27.4 16.6C25.4 14.6 23.2 13.8 20 13.8S14.6 14.6 12.6 16.6Z"
        fill={fill}
      />
    );
  }
  if (style === "headband") {
    return (
      <>
        <path
          d="M12.2 17C11.8 10.5 15.5 7.8 20 7.8S28.2 10.5 27.8 17C26 14.2 23.5 12.8 20 12.8S14 14.2 12.2 17Z"
          fill={fill}
        />
        <rect x="11.6" y="12.2" width="16.8" height="2.4" rx="1.2" fill={accent} />
      </>
    );
  }
  if (style === "spiky") {
    return (
      <path
        d="M12.4 17L12.6 10.4L15.8 13L17.6 7.6L20 11.8L22.4 7.6L24.2 13L27.4 10.4L27.6 17C25.8 14.6 23.6 13.6 20 13.6S14.2 14.6 12.4 17Z"
        fill={fill}
      />
    );
  }
  if (style === "bucket") {
    return (
      <>
        <path
          d="M12.2 17C11.8 10.5 15.5 7.8 20 7.8S28.2 10.5 27.8 17C26 14.2 23.5 12.8 20 12.8S14 14.2 12.2 17Z"
          fill={fill}
        />
        <path d="M12 14.4C12 8 15.4 5.8 20 5.8S28 8 28 14.4Z" fill={accent} />
        <path
          d="M8.4 16.2C8.4 14.8 13.2 13.8 20 13.8S31.6 14.8 31.6 16.2C31.6 17.6 26.8 18.2 20 18.2S8.4 17.6 8.4 16.2Z"
          fill={accent}
        />
        <rect x="12" y="11.4" width="16" height="1.5" fill={fill} />
      </>
    );
  }
  if (style === "beret") {
    return (
      <>
        <path
          d="M12.2 17C11.8 10.5 15.5 7.8 20 7.8S28.2 10.5 27.8 17C26 14.2 23.5 12.8 20 12.8S14 14.2 12.2 17Z"
          fill={fill}
        />
        <path
          d="M11.4 12.6C10.6 7 15.2 4.4 20.8 4.6C26.4 4.8 29.8 8 28.6 12.6C24 10.8 16 10.8 11.4 12.6Z"
          fill={accent}
        />
        <circle cx="20.8" cy="4.3" r="1" fill={accent} />
      </>
    );
  }
  return null;
}

const EYES = [16.8, 23.2] as const;

function FaceArt({ index }: { index: number }) {
  const face = FACES[index];
  const skin = v("skin", face.skin);
  const ink = "var(--avatar-ink)";
  const hair = v("hair", face.hair);
  return (
    <>
      {hairBehind(face.style, hair)}
      <path d="M7 40C7 31.5 12.5 28.5 20 28.5S33 31.5 33 40Z" fill={v("shirt", index + 1)} />
      <rect x="17.3" y="25" width="5.4" height="5" rx="2" fill={skin} />
      <ellipse cx="20" cy="19" rx="7.6" ry="8.6" fill={skin} />
      {face.beard && (
        <path d="M12.8 20.6C13 28 16.2 30.2 20 30.2S27 28 27.2 20.6C25.6 25.6 23.4 27 20 27S14.4 25.6 12.8 20.6Z" fill={hair} />
      )}
      {hairFront(face.style, hair, v("shirt", index + 1))}
      {EYES.map((x) => (
        <circle key={x} cx={x} cy="19.6" r="1.05" fill={ink} />
      ))}
      {face.flatMouth ? (
        <path d="M18 24.2H22" stroke={ink} strokeWidth=".9" strokeLinecap="round" />
      ) : (
        <path
          d="M17.4 23.4Q20 26 22.6 23.4"
          stroke={ink}
          strokeWidth=".9"
          fill="none"
          strokeLinecap="round"
        />
      )}
      {face.glasses && (
        <>
          {EYES.map((x) => (
            <circle key={x} cx={x} cy="19.6" r="2.7" fill="none" stroke={ink} strokeWidth=".8" />
          ))}
          <path d="M19.5 19.4H20.5" stroke={ink} strokeWidth=".8" />
        </>
      )}
    </>
  );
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

export interface AvatarProps {
  /** `initial` or `face-01` to `face-23`; anything else is drawn as `initial`. */
  avatar: string;
  loginId: string;
  /** Diameter in pixels. */
  size: number;
  className?: string;
}

/**
 * An account's avatar: its login ID's first character on one of 30 colors, or one of the faces.
 * Drawn as inline SVG from `--avatar-*` tokens; no image is loaded.
 */
export function Avatar({ avatar, loginId, size, className = "" }: AvatarProps) {
  const faceIndex = /^face-(0[1-9]|1\d|2[0-3])$/.test(avatar) ? Number(avatar.slice(5)) - 1 : -1;
  const initial = avatarInitial(loginId);
  return (
    <span
      data-testid="avatar"
      data-avatar={faceIndex >= 0 ? avatar : "initial"}
      aria-hidden="true"
      className={`inline-block shrink-0 overflow-hidden rounded-full ${className}`}
      style={{
        width: size,
        height: size,
        background:
          faceIndex >= 0 ? v("bg", faceIndex + 1) : v("initial", initialColorNumber(loginId)),
      }}
    >
      <svg viewBox="0 0 40 40" width="100%" height="100%" focusable="false">
        {faceIndex >= 0 ? (
          <FaceArt index={faceIndex} />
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
