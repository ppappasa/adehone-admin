import type { ReactNode } from "react";

/** `initial` draws the first character of the login ID; `face-01` to `face-11` are the faces. */
export const AVATAR_IDS: readonly string[] = [
  "initial",
  ...Array.from({ length: 11 }, (_, i) => `face-${String(i + 1).padStart(2, "0")}`),
];

type HairStyle = "short" | "long" | "curly" | "bun" | "side" | "cap";

interface Face {
  skin: number;
  hair: number;
  style: HairStyle;
  flatMouth?: boolean;
  glasses?: boolean;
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
  return null;
}

function hairFront(style: HairStyle, fill: string): ReactNode {
  if (style === "short" || style === "long" || style === "bun") {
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
  return null;
}

const EYES = [16.8, 23.2] as const;

function FaceArt({ index }: { index: number }) {
  const face = FACES[index];
  const skin = v("skin", face.skin);
  const ink = "var(--avatar-ink)";
  return (
    <>
      {hairBehind(face.style, v("hair", face.hair))}
      <path d="M7 40C7 31.5 12.5 28.5 20 28.5S33 31.5 33 40Z" fill={v("shirt", index + 1)} />
      <rect x="17.3" y="25" width="5.4" height="5" rx="2" fill={skin} />
      <ellipse cx="20" cy="19" rx="7.6" ry="8.6" fill={skin} />
      {hairFront(face.style, v("hair", face.hair))}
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

/** The first character of the login ID, in capitals for letters. */
export function avatarInitial(loginId: string): string {
  const first = Array.from(loginId.trim())[0] ?? "?";
  return first.toLocaleUpperCase();
}

const WIDE = /[\p{Script=Hangul}\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;

export interface AvatarProps {
  /** `initial` or `face-01` to `face-11`; anything else is drawn as `initial`. */
  avatar: string;
  loginId: string;
  /** Diameter in pixels. */
  size: number;
  className?: string;
}

/**
 * An account's avatar: its login ID's first character on the accent color, or one of the faces.
 * Drawn as inline SVG from `--avatar-*` tokens; no image is loaded.
 */
export function Avatar({ avatar, loginId, size, className = "" }: AvatarProps) {
  const faceIndex = /^face-(0[1-9]|1[01])$/.test(avatar) ? Number(avatar.slice(5)) - 1 : -1;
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
        background: faceIndex >= 0 ? v("bg", faceIndex + 1) : "var(--accent-primary)",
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
            fontWeight={700}
            fill="var(--accent-primary-fg)"
            fontFamily="var(--font-sans)"
          >
            {initial}
          </text>
        )}
      </svg>
    </span>
  );
}
