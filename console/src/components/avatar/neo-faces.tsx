import type { ReactNode } from "react";

const t = (name: string) => `var(--avatar-${name})`;

type HairStyle =
  | "swoosh"
  | "longwave"
  | "fade"
  | "bun"
  | "bob"
  | "afro"
  | "beret"
  | "beanie"
  | "pigtails"
  | "cap"
  | "pony"
  | "bucket"
  | "bald"
  | "band"
  | "spiky"
  | "curly"
  | "straight"
  | "part"
  | "lowbun"
  | "wavy"
  | "backcap";

type OutfitStyle =
  | "hoodie"
  | "blazer"
  | "turtle"
  | "cardi"
  | "tee"
  | "tie"
  | "stripe"
  | "scarf"
  | "overalls"
  | "vneck"
  | "peter"
  | "zip"
  | "collar";

type EyeStyle = "bright" | "calm" | "happy" | "wink";
type MouthStyle = "flat" | "smile" | "grin";
type GlassesStyle = "round" | "square" | "half" | "shades";
type BeardStyle = "full" | "trim" | "stache";

interface NeoFaceSpec {
  skin: string;
  ear: string;
  blush: string;
  hair: string;
  hi: string;
  shirt: string;
  shirt2: string;
  style: HairStyle;
  outfit: OutfitStyle;
  eye: EyeStyle;
  mouth: MouthStyle;
  glasses?: GlassesStyle;
  beard?: BeardStyle;
  headphones?: boolean;
  earrings?: boolean;
}

const SKIN_PRESETS = [
  { skin: t("skin-1"), ear: t("ear-1"), blush: t("blush-1") },
  { skin: t("skin-2"), ear: t("ear-2"), blush: t("blush-2") },
  { skin: t("skin-3"), ear: t("ear-3"), blush: t("blush-3") },
  { skin: t("skin-4"), ear: t("ear-4"), blush: t("blush-4") },
  { skin: t("skin-5"), ear: t("ear-5"), blush: t("blush-1") },
] as const;

const NEO_FACES: readonly NeoFaceSpec[] = [
  { ...SKIN_PRESETS[0], hair: t("ink"), hi: t("hair-hi-1"), shirt: t("c-orange"), shirt2: t("white"), style: "swoosh", outfit: "hoodie", eye: "bright", mouth: "grin" },
  { ...SKIN_PRESETS[1], hair: t("c-brown-warm"), hi: t("hair-hi-2"), shirt: t("c-navy"), shirt2: t("white"), style: "longwave", outfit: "blazer", eye: "bright", mouth: "smile", earrings: true },
  { ...SKIN_PRESETS[2], hair: t("black"), hi: t("hair-hi-3"), shirt: t("c-forest"), shirt2: t("c-mint"), style: "fade", outfit: "turtle", eye: "calm", beard: "trim", glasses: "round", mouth: "smile" },
  { ...SKIN_PRESETS[4], hair: t("c-rust"), hi: t("hair-hi-4"), shirt: t("c-amber"), shirt2: t("c-butter"), style: "bun", outfit: "cardi", eye: "happy", mouth: "grin" },
  { ...SKIN_PRESETS[0], hair: t("c-indigo-deep"), hi: t("hair-hi-5"), shirt: t("c-violet"), shirt2: t("c-indigo-soft"), style: "bob", outfit: "tee", eye: "wink", headphones: true, mouth: "smile" },
  { ...SKIN_PRESETS[3], hair: t("black"), hi: t("hair-hi-3"), shirt: t("c-teal-dark"), shirt2: t("chalk"), style: "afro", outfit: "tie", eye: "bright", glasses: "square", mouth: "grin" },
  { ...SKIN_PRESETS[1], hair: t("c-brown-warm"), hi: t("hair-hi-6"), shirt: t("c-rose-dark"), shirt2: t("c-pink-soft"), style: "beret", outfit: "stripe", eye: "happy", mouth: "smile", earrings: true },
  { ...SKIN_PRESETS[2], hair: t("charcoal"), hi: t("hair-hi-7"), shirt: t("charcoal"), shirt2: t("c-hanwha"), style: "beanie", outfit: "scarf", eye: "calm", beard: "stache", mouth: "flat" },
  { ...SKIN_PRESETS[0], hair: t("c-rust"), hi: t("hair-hi-8"), shirt: t("c-purple"), shirt2: t("c-pink-bg"), style: "pigtails", outfit: "overalls", eye: "bright", mouth: "grin" },
  { ...SKIN_PRESETS[4], hair: t("ink"), hi: t("hair-hi-1"), shirt: t("c-olive"), shirt2: t("c-mint"), style: "cap", outfit: "hoodie", eye: "wink", mouth: "grin" },
  { ...SKIN_PRESETS[1], hair: t("c-brown-deep"), hi: t("hair-hi-4"), shirt: t("c-indigo"), shirt2: t("c-blue-pale"), style: "pony", outfit: "vneck", eye: "bright", glasses: "round", mouth: "smile" },
  { ...SKIN_PRESETS[3], hair: t("black"), hi: t("hair-hi-3"), shirt: t("c-terracotta"), shirt2: t("c-peach"), style: "bucket", outfit: "tee", eye: "happy", mouth: "grin" },
  { ...SKIN_PRESETS[1], hair: t("slate"), hi: t("hair-hi-9"), shirt: t("c-sky-deep"), shirt2: t("c-blue-pale"), style: "bald", outfit: "blazer", eye: "calm", beard: "full", glasses: "half", mouth: "smile" },
  { ...SKIN_PRESETS[3], hair: t("black"), hi: t("hair-hi-3"), shirt: t("c-pink-hot"), shirt2: t("c-pink-soft"), style: "band", outfit: "peter", eye: "bright", earrings: true, mouth: "smile" },
  { ...SKIN_PRESETS[0], hair: t("c-slate-dark"), hi: t("c-slate-mid"), shirt: t("c-emerald-dark"), shirt2: t("white"), style: "spiky", outfit: "zip", eye: "bright", glasses: "shades", mouth: "flat" },
  { ...SKIN_PRESETS[2], hair: t("hair-5"), hi: t("hair-hi-1"), shirt: t("c-rust"), shirt2: t("c-butter"), style: "curly", outfit: "cardi", eye: "happy", mouth: "grin" },
  { ...SKIN_PRESETS[0], hair: t("c-indigo-mid"), hi: t("hair-hi-5"), shirt: t("c-violet-mid"), shirt2: t("white"), style: "straight", outfit: "turtle", eye: "calm", mouth: "smile" },
  { ...SKIN_PRESETS[4], hair: t("c-brown-deep"), hi: t("hair-hi-10"), shirt: t("c-cobalt"), shirt2: t("white"), style: "part", outfit: "collar", eye: "bright", glasses: "square", mouth: "smile" },
  { ...SKIN_PRESETS[1], hair: t("black"), hi: t("hair-hi-1"), shirt: t("c-red"), shirt2: t("c-pink-soft"), style: "lowbun", outfit: "vneck", eye: "happy", earrings: true, mouth: "smile" },
  { ...SKIN_PRESETS[2], hair: t("black"), hi: t("hair-hi-3"), shirt: t("c-slate-dark"), shirt2: t("c-cyan"), style: "fade", outfit: "zip", eye: "bright", mouth: "grin" },
  { ...SKIN_PRESETS[3], hair: t("c-brown-deep"), hi: t("hair-hi-2"), shirt: t("c-purple-bright"), shirt2: t("c-pink-bg"), style: "wavy", outfit: "scarf", eye: "calm", glasses: "round", mouth: "smile" },
  { ...SKIN_PRESETS[0], hair: t("c-terracotta"), hi: t("c-orange"), shirt: t("c-olive"), shirt2: t("white"), style: "swoosh", outfit: "stripe", eye: "bright", mouth: "smile" },
  { ...SKIN_PRESETS[4], hair: t("ink"), hi: t("hair-hi-1"), shirt: t("c-blue"), shirt2: t("c-yellow"), style: "backcap", outfit: "hoodie", eye: "wink", mouth: "grin" },
];

function hairBehind(s: NeoFaceSpec): ReactNode {
  if (s.style === "longwave" || s.style === "wavy") {
    return (
      <path
        d="M9.5 18C9 9.5 14 6.2 20 6.2S31 9.5 30.5 18C32 20.5 30.2 23.5 31.4 26.5C32.2 28.8 30.4 31.5 31.2 34H8.8C9.6 31.5 7.8 28.8 8.6 26.5C9.8 23.5 8 20.5 9.5 18Z"
        fill={s.hair}
      />
    );
  }
  if (s.style === "straight") {
    return <path d="M10.2 18C9.8 9.2 14.5 6.2 20 6.2S30.2 9.2 29.8 18L31 34H9Z" fill={s.hair} />;
  }
  if (s.style === "bob") {
    return <path d="M10.2 18C9.8 9.4 14.5 6.4 20 6.4S30.2 9.4 29.8 18L30.4 26.8Q20 29 9.6 26.8Z" fill={s.hair} />;
  }
  if (s.style === "bun") {
    return (
      <>
        <circle cx="20" cy="6.4" r="4.2" fill={s.hair} />
        <path d="M17.8 5.2Q20 3.8 22.2 5.2" fill="none" stroke={s.hi} strokeWidth="1.2" strokeLinecap="round" />
      </>
    );
  }
  if (s.style === "lowbun") {
    return (
      <>
        <circle cx="27.5" cy="22.8" r="3.6" fill={s.hair} />
        <path d="M10.8 18C10.4 9.5 14.6 6.6 20 6.6S29.6 9.5 29.2 18" fill={s.hair} />
      </>
    );
  }
  if (s.style === "pony") {
    return <path d="M26.5 10.5C34.5 10.5 36 20 31.8 27.2C31.5 21 29.5 17 26.5 16Z" fill={s.hair} />;
  }
  if (s.style === "pigtails") {
    return (
      <>
        <ellipse cx="9.2" cy="21.5" rx="3" ry="6" transform="rotate(8 9.2 21.5)" fill={s.hair} />
        <ellipse cx="30.8" cy="21.5" rx="3" ry="6" transform="rotate(-8 30.8 21.5)" fill={s.hair} />
      </>
    );
  }
  if (s.style === "curly") {
    return (
      <>
        {(
          [
            [11.8, 13.5],
            [15.2, 9.2],
            [20, 7.6],
            [24.8, 9.2],
            [28.2, 13.5],
          ] as const
        ).map(([x, y]) => (
          <circle key={`${x}-${y}`} cx={x} cy={y} r="4.3" fill={s.hair} />
        ))}
      </>
    );
  }
  if (s.style === "afro") return <circle cx="20" cy="13.8" r="11.2" fill={s.hair} />;
  if (s.style === "beret") {
    return <path d="M10.5 18C10 9.5 14.6 6.6 20 6.6S30 9.5 29.5 18L30.2 26Q20 28 9.8 26Z" fill={s.hair} />;
  }
  if (s.style === "backcap") {
    return <path d="M12.5 13.2H7C6.2 13.2 6.2 15.6 7.2 15.6H12.5Z" fill={s.shirt} />;
  }
  return null;
}

function outfitLayer(s: NeoFaceSpec): ReactNode {
  const base = <path d="M6 40C6 31 11.8 28 20 28S34 31 34 40Z" fill={s.shirt} />;
  if (s.outfit === "hoodie") {
    return (
      <>
        {base}
        <path d="M13.5 28.4Q20 34 26.5 28.4" fill="none" stroke={t("shade")} strokeWidth="2.2" strokeLinecap="round" />
        <path d="M17.2 31.5V37.2M22.8 31.5V37.2" stroke={s.shirt2} strokeWidth="1.4" strokeLinecap="round" />
      </>
    );
  }
  if (s.outfit === "blazer") {
    return (
      <>
        {base}
        <polygon points="15.2,28.2 20,37.5 24.8,28.2" fill={s.shirt2} />
        <polygon points="15.2,28.2 18.2,34.5 14.2,33.5" fill={t("shade-strong")} />
        <polygon points="24.8,28.2 21.8,34.5 25.8,33.5" fill={t("shade-strong")} />
      </>
    );
  }
  if (s.outfit === "turtle") {
    return (
      <>
        {base}
        <rect x="15.8" y="26.4" width="8.4" height="4.4" rx="1.6" fill={s.shirt} />
        <path d="M16.2 29H23.8" stroke={t("shade")} strokeWidth="1.2" />
      </>
    );
  }
  if (s.outfit === "cardi") {
    return (
      <>
        {base}
        <polygon points="15.6,28.2 20,37 24.4,28.2" fill={s.shirt2} />
        <circle cx="20" cy="38.2" r=".8" fill={s.shirt2} />
      </>
    );
  }
  if (s.outfit === "tie") {
    return (
      <>
        {base}
        <polygon points="15.2,28.2 20,38 24.8,28.2" fill={s.shirt2} />
        <polygon points="19.1,29.5 20.9,29.5 21.2,36 20,38.2 18.8,36" fill={s.shirt} />
      </>
    );
  }
  if (s.outfit === "stripe") {
    return (
      <>
        {base}
        <path d="M8.5 33.4H31.5M7 37H33" stroke={s.shirt2} strokeWidth="1.8" />
      </>
    );
  }
  if (s.outfit === "scarf") {
    return (
      <>
        {base}
        <path d="M12.5 28.2Q20 33.4 27.5 28.2C28 31.8 24.8 34.8 20 34.8S12 31.8 12.5 28.2Z" fill={s.shirt2} />
        <path d="M21 33.4V40H25.2V32.4" fill={s.shirt2} />
      </>
    );
  }
  if (s.outfit === "overalls") {
    return (
      <>
        <path d="M6 40C6 31 11.8 28 20 28S34 31 34 40Z" fill={s.shirt2} />
        <rect x="13.2" y="29" width="3" height="11" fill={s.shirt} />
        <rect x="23.8" y="29" width="3" height="11" fill={s.shirt} />
        <rect x="13.2" y="34.5" width="13.6" height="5.5" fill={s.shirt} />
      </>
    );
  }
  if (s.outfit === "vneck") {
    return (
      <>
        {base}
        <polygon points="15.6,28.2 20,34.4 24.4,28.2" fill={s.skin} />
      </>
    );
  }
  if (s.outfit === "peter") {
    return (
      <>
        {base}
        <path d="M15 28.4C15.2 32 18.2 32.8 20 30.2C21.8 32.8 24.8 32 25 28.4Z" fill={s.shirt2} />
      </>
    );
  }
  if (s.outfit === "zip") {
    return (
      <>
        {base}
        <path d="M20 30.5V40" stroke={s.shirt2} strokeWidth="1.5" />
        <polygon points="15.8,28.2 20,32.5 24.2,28.2" fill={t("shade")} />
      </>
    );
  }
  if (s.outfit === "collar") {
    return (
      <>
        {base}
        <polygon points="15.6,28.2 18.4,32.5 20,30.2" fill={s.shirt2} />
        <polygon points="24.4,28.2 21.6,32.5 20,30.2" fill={s.shirt2} />
      </>
    );
  }
  return (
    <>
      {base}
      <path d="M15.4 28.4Q20 32.6 24.6 28.4" fill="none" stroke={s.shirt2} strokeWidth="1.8" strokeLinecap="round" />
    </>
  );
}

function hairFront(s: NeoFaceSpec): ReactNode {
  if (
    s.style === "longwave" ||
    s.style === "bob" ||
    s.style === "bun" ||
    s.style === "pony" ||
    s.style === "pigtails" ||
    s.style === "wavy" ||
    s.style === "lowbun"
  ) {
    return (
      <>
        <path d="M12 17C11.6 10.2 15.4 7.6 20 7.6S28.4 10.2 28 17C26 13.8 23.5 12.4 20 12.4S14 13.8 12 17Z" fill={s.hair} />
        <path d="M15 10.2Q20 8.5 25 10.2" fill="none" stroke={s.hi} strokeWidth="1.2" strokeLinecap="round" />
      </>
    );
  }
  if (s.style === "straight") {
    return (
      <>
        <path d="M11.8 16.6C11.8 9.8 15.4 7.6 20 7.6S28.2 9.8 28.2 16.6L26 14.4H14Z" fill={s.hair} />
        <path d="M15 10.4H25" stroke={s.hi} strokeWidth="1.1" strokeLinecap="round" />
      </>
    );
  }
  if (s.style === "swoosh" || s.style === "part") {
    return (
      <>
        <path d="M11.8 17C11.4 9.8 15.5 7.4 20 7.4S28.6 9.8 28.2 17C26.6 13.2 23.8 12 20 12S14.4 12.8 13.2 14.8Z" fill={s.hair} />
        <path d="M15.4 10Q20.4 8.2 25.4 10.4" fill="none" stroke={s.hi} strokeWidth="1.2" strokeLinecap="round" />
      </>
    );
  }
  if (s.style === "fade" || s.style === "afro") {
    return <path d="M12.2 16.2C12.2 10.4 15.6 8.2 20 8.2S27.8 10.4 27.8 16.2C25.6 13.6 23.2 12.8 20 12.8S14.4 13.6 12.2 16.2Z" fill={s.hair} />;
  }
  if (s.style === "curly") {
    return <path d="M12.2 16.2C12.4 11 15.8 9.2 20 9.2S27.6 11 27.8 16.2C25.4 13.8 23.2 13 20 13S14.6 13.8 12.2 16.2Z" fill={s.hair} />;
  }
  if (s.style === "spiky") {
    return <path d="M12 16.8L12.4 9.8L15.8 12.4L17.6 7L20 11.4L22.4 7L24.2 12.4L27.6 9.8L28 16.8C25.8 14 23.5 13 20 13S14.2 14 12 16.8Z" fill={s.hair} />;
  }
  if (s.style === "cap") {
    return (
      <>
        <path d="M11.8 14.8C11.8 8.6 15.4 6.6 20 6.6S28.2 8.6 28.2 14.8Z" fill={s.shirt} />
        <path d="M10.8 14.2H31.2C32 14.2 32 16.2 30.8 16.2H10.8Z" fill={s.shirt2} />
      </>
    );
  }
  if (s.style === "backcap") {
    return (
      <>
        <path d="M12 15.2C12 9 15.5 6.8 20 6.8S28 9 28 15.2Z" fill={s.shirt} />
        <path d="M13 15.2C15.5 13.4 24.5 13.4 27 15.2" fill="none" stroke={s.shirt2} strokeWidth="1.3" />
      </>
    );
  }
  if (s.style === "beanie") {
    return (
      <>
        <path d="M11.6 15.2C11.6 8.2 15.4 6 20 6S28.4 8.2 28.4 15.2Z" fill={s.shirt} />
        <rect x="10.6" y="13.2" width="18.8" height="3.4" rx="1.7" fill={s.shirt2} />
        <circle cx="20" cy="5.2" r="2" fill={s.shirt2} />
      </>
    );
  }
  if (s.style === "beret") {
    return (
      <>
        <path d="M12 17C11.6 10.6 15.4 8 20 8S28.4 10.6 28 17C26 14 23.5 12.8 20 12.8S14 14 12 17Z" fill={s.hair} />
        <path d="M11 12.4C10.2 6.8 15 4.2 20.8 4.4C26.6 4.6 30 7.8 28.8 12.4C24 10.6 16 10.6 11 12.4Z" fill={s.shirt} />
        <circle cx="20.8" cy="4.2" r="1.1" fill={s.shirt} />
      </>
    );
  }
  if (s.style === "bucket") {
    return (
      <>
        <path d="M11.8 14.2C11.8 7.8 15.4 5.6 20 5.6S28.2 7.8 28.2 14.2Z" fill={s.shirt} />
        <rect x="11.8" y="11.4" width="16.4" height="1.6" fill={s.shirt2} />
        <path d="M8.2 16C8.2 14.6 13 13.6 20 13.6S31.8 14.6 31.8 16C31.8 17.4 26.8 18 20 18S8.2 17.4 8.2 16Z" fill={s.shirt} />
      </>
    );
  }
  if (s.style === "band") {
    return (
      <>
        <path d="M12 17C11.6 10.4 15.4 7.8 20 7.8S28.4 10.4 28 17C26 14 23.5 12.6 20 12.6S14 14 12 17Z" fill={s.hair} />
        <rect x="11.4" y="11.8" width="17.2" height="2.6" rx="1.3" fill={s.shirt2} />
      </>
    );
  }
  return null;
}

/** Neo-Flat layered human bust (`face-01`..`face-23`). Uses `--avatar-*` tokens only. */
export function NeoFaceArt({ index }: { index: number }) {
  const s = NEO_FACES[index];
  const ink = t("ink");
  return (
    <>
      <circle cx="20" cy="21" r="15.5" fill={t("halo")} />
      {hairBehind(s)}
      {outfitLayer(s)}
      <rect x="17" y="24" width="6" height="6" rx="2.5" fill={s.skin} />
      <path d="M17 25.4Q20 28.2 23 25.4V27.6Q20 29.4 17 27.6Z" fill={t("shade")} />
      <circle cx="12" cy="19.6" r="2.1" fill={s.ear} />
      <circle cx="28" cy="19.6" r="2.1" fill={s.ear} />
      {s.earrings && (
        <>
          <circle cx="11.6" cy="22" r="1.15" fill={t("c-gold")} />
          <circle cx="28.4" cy="22" r="1.15" fill={t("c-gold")} />
        </>
      )}
      <path d="M12.2 18.2C12.2 11.8 15.6 9.4 20 9.4S27.8 11.8 27.8 18.2C27.8 24.2 24.4 27.4 20 27.4S12.2 24.2 12.2 18.2Z" fill={s.skin} />
      <circle cx="15" cy="21.8" r="1.7" fill={s.blush} opacity="0.4" />
      <circle cx="25" cy="21.8" r="1.7" fill={s.blush} opacity="0.4" />
      {s.beard === "full" && (
        <path d="M12.4 20.2C12.6 27.4 16 30 20 30S27.4 27.4 27.6 20.2C25.6 25 23.4 26.2 20 26.2S14.4 25 12.4 20.2Z" fill={s.hair} />
      )}
      {s.beard === "trim" && (
        <path d="M13 21.8C13.6 26.6 16.4 28 20 28S26.4 26.6 27 21.8C25.2 25 23 25.8 20 25.8S14.8 25 13 21.8Z" fill={s.hair} />
      )}
      {s.beard === "stache" && <path d="M16.5 22.8Q20 21.2 23.5 22.8Q20 23.8 16.5 22.8Z" fill={s.hair} />}
      {hairFront(s)}
      <path d="M15.2 17Q16.8 16.2 18.2 16.9M21.8 16.9Q23.2 16.2 24.8 17" fill="none" stroke={s.hair} strokeWidth="1.1" strokeLinecap="round" />
      {s.eye === "calm" && (
        <>
          <circle cx="16.8" cy="19.2" r="1.1" fill={ink} />
          <circle cx="23.2" cy="19.2" r="1.1" fill={ink} />
        </>
      )}
      {s.eye === "bright" && (
        <>
          <circle cx="16.8" cy="19.2" r="1.25" fill={ink} />
          <circle cx="23.2" cy="19.2" r="1.25" fill={ink} />
          <circle cx="17.2" cy="18.8" r=".4" fill={t("white")} />
          <circle cx="23.6" cy="18.8" r=".4" fill={t("white")} />
        </>
      )}
      {s.eye === "happy" && (
        <path d="M15.2 19.6Q16.8 17.8 18.4 19.6M21.6 19.6Q23.2 17.8 24.8 19.6" fill="none" stroke={ink} strokeWidth="1.3" strokeLinecap="round" />
      )}
      {s.eye === "wink" && (
        <>
          <path d="M15.2 19.4Q16.8 17.8 18.4 19.4" fill="none" stroke={ink} strokeWidth="1.3" strokeLinecap="round" />
          <circle cx="23.2" cy="19.2" r="1.25" fill={ink} />
          <circle cx="23.6" cy="18.8" r=".4" fill={t("white")} />
        </>
      )}
      <ellipse cx="20" cy="20.9" rx=".9" ry=".6" fill={s.ear} />
      {s.mouth === "flat" && <path d="M18.2 23.8H21.8" stroke={ink} strokeWidth="1.1" strokeLinecap="round" />}
      {s.mouth === "smile" && <path d="M17.6 23.3Q20 25.4 22.4 23.3" fill="none" stroke={ink} strokeWidth="1.15" strokeLinecap="round" />}
      {s.mouth === "grin" && <path d="M17.4 23Q20 26.2 22.6 23Z" fill={t("white")} />}
      {s.glasses === "round" && (
        <>
          <circle cx="16.8" cy="19.2" r="2.7" fill={t("lens")} stroke={ink} strokeWidth="1" />
          <circle cx="23.2" cy="19.2" r="2.7" fill={t("lens")} stroke={ink} strokeWidth="1" />
          <path d="M19.5 19H20.5" stroke={ink} strokeWidth="1" />
        </>
      )}
      {s.glasses === "square" && (
        <>
          <rect x="13.8" y="16.8" width="5.6" height="4.4" rx="1.1" fill={t("lens")} stroke={ink} strokeWidth="1.1" />
          <rect x="20.6" y="16.8" width="5.6" height="4.4" rx="1.1" fill={t("lens")} stroke={ink} strokeWidth="1.1" />
          <path d="M19.4 18.8H20.6" stroke={ink} strokeWidth="1.1" />
        </>
      )}
      {s.glasses === "half" && (
        <>
          <path d="M14.2 19.2H19.4V20.8A2.6 2.2 0 0 1 14.2 20.8Z" fill={t("lens")} stroke={ink} strokeWidth="1" />
          <path d="M20.6 19.2H25.8V20.8A2.6 2.2 0 0 1 20.6 20.8Z" fill={t("lens")} stroke={ink} strokeWidth="1" />
          <path d="M19.4 19.2H20.6" stroke={ink} strokeWidth="1" />
        </>
      )}
      {s.glasses === "shades" && (
        <>
          <rect x="13.8" y="17" width="5.6" height="4.2" rx="1.3" fill={ink} />
          <rect x="20.6" y="17" width="5.6" height="4.2" rx="1.3" fill={ink} />
          <path d="M19.4 18.6H20.6" stroke={ink} strokeWidth="1.2" />
          <path d="M14.8 18L16 19.8M21.6 18L22.8 19.8" stroke={t("lens-sheen")} strokeWidth=".75" strokeLinecap="round" />
        </>
      )}
      {s.headphones && (
        <>
          <path d="M10.2 19C10.2 10.8 14.4 6.8 20 6.8S29.8 10.8 29.8 19" fill="none" stroke={s.shirt} strokeWidth="2" />
          <rect x="8.6" y="16.4" width="3.2" height="6.4" rx="1.6" fill={s.shirt2} />
          <rect x="28.2" y="16.4" width="3.2" height="6.4" rx="1.6" fill={s.shirt2} />
        </>
      )}
    </>
  );
}
