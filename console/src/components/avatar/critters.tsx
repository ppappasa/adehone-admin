import type { ReactNode } from "react";

const t = (name: string) => `var(--avatar-${name})`;
const ink = t("ink");

function eyes(y = 20.5, dx = 4.4, r = 1.35): ReactNode {
  return (
    <>
      <circle cx={20 - dx} cy={y} r={r} fill={ink} />
      <circle cx={20 + dx} cy={y} r={r} fill={ink} />
    </>
  );
}

function cheeks(y = 23.2, dx = 6.2, fill = t("blush-5"), opacity = 0.55): ReactNode {
  return (
    <>
      <circle cx={20 - dx} cy={y} r="1.8" fill={fill} opacity={opacity} />
      <circle cx={20 + dx} cy={y} r="1.8" fill={fill} opacity={opacity} />
    </>
  );
}

export const CRITTER_BGS: readonly string[] = [
  t("bg-1"), t("bg-2"), t("bg-3"), t("bg-4"), t("bg-5"), t("bg-6"), t("bg-7"), t("bg-8"),
  t("bg-18"), t("bg-10"), t("bg-21"), t("bg-17"), t("bg-20"), t("bg-23"), t("bg-11"), t("bg-16"),
  t("bg-22"), t("bg-9"), t("bg-15"), t("bg-19"), t("bg-8"), t("bg-14"), t("bg-12"),
];

const CRITTER_ARTS: readonly (() => ReactNode)[] = [
  // 01 Fox
  () => (
    <>
      <path d="M9 9L16 14L11 21Z" fill={t("c-orange")} />
      <path d="M31 9L24 14L29 21Z" fill={t("c-orange")} />
      <path d="M10.5 11.4L14.5 14.5L11.8 18.2Z" fill={t("cream")} />
      <path d="M29.5 11.4L25.5 14.5L28.2 18.2Z" fill={t("cream")} />
      <path d="M9.5 21C9.5 14.5 14 11.5 20 11.5S30.5 14.5 30.5 21C30.5 27.5 24.5 31.5 20 31.5S9.5 27.5 9.5 21Z" fill={t("c-orange")} />
      <path d="M10.2 22.5C13 21.5 16.5 23 20 28.5C23.5 23 27 21.5 29.8 22.5C28.8 27.8 23.8 31.5 20 31.5S11.2 27.8 10.2 22.5Z" fill={t("cream")} />
      {eyes(19.6, 4.3, 1.3)}
      <ellipse cx="20" cy="25.2" rx="2" ry="1.4" fill={ink} />
    </>
  ),
  // 02 Cat
  () => (
    <>
      <path d="M10.5 9.5L16.2 14.2L10.8 19.5Z" fill={t("c-amber")} />
      <path d="M29.5 9.5L23.8 14.2L29.2 19.5Z" fill={t("c-amber")} />
      <path d="M11.6 11.8L14.8 14.5L11.8 17.5Z" fill={t("c-pink-soft")} />
      <path d="M28.4 11.8L25.2 14.5L28.2 17.5Z" fill={t("c-pink-soft")} />
      <ellipse cx="20" cy="22" rx="10.2" ry="9.2" fill={t("c-amber")} />
      <ellipse cx="20" cy="24.8" rx="5.5" ry="4.2" fill={t("c-butter")} />
      <path d="M18.6 12.9H21.4L20 16Z" fill={t("c-rust")} />
      {eyes(20.2, 4.4, 1.3)}
      <path d="M18.7 23.4H21.3L20 25Z" fill={t("c-pink")} />
      <path d="M9 22.5H13M9 24.8H13M27 22.5H31M27 24.8H31" stroke={t("c-rust")} strokeWidth="1" strokeLinecap="round" />
    </>
  ),
  // 03 Dog
  () => (
    <>
      <ellipse cx="10.2" cy="22.5" rx="3.4" ry="7" transform="rotate(10 10.2 22.5)" fill={t("c-brown")} />
      <ellipse cx="29.8" cy="22.5" rx="3.4" ry="7" transform="rotate(-10 29.8 22.5)" fill={t("c-brown")} />
      <ellipse cx="20" cy="21" rx="9.5" ry="9.2" fill={t("c-tan")} />
      <ellipse cx="20" cy="24.5" rx="6" ry="4.8" fill={t("c-butter")} />
      {eyes(19.5, 4.2, 1.35)}
      <ellipse cx="20" cy="23.4" rx="2.1" ry="1.5" fill={ink} />
      <path d="M18.2 26.2Q20 27.6 21.8 26.2" stroke={ink} strokeWidth="1.1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 04 Bear
  () => (
    <>
      <circle cx="11.5" cy="12.5" r="4" fill={t("c-brown")} />
      <circle cx="28.5" cy="12.5" r="4" fill={t("c-brown")} />
      <circle cx="11.5" cy="12.5" r="2.1" fill={t("skin-2")} />
      <circle cx="28.5" cy="12.5" r="2.1" fill={t("skin-2")} />
      <ellipse cx="20" cy="21.5" rx="10.4" ry="9.5" fill={t("c-brown")} />
      <ellipse cx="20" cy="24.4" rx="5.2" ry="4.2" fill={t("skin-5")} />
      {eyes(19.4, 4.4, 1.3)}
      <ellipse cx="20" cy="23" rx="2.2" ry="1.5" fill={ink} />
      <path d="M18.4 25.8Q20 27 21.6 25.8" stroke={ink} strokeWidth="1.1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 05 Panda
  () => (
    <>
      <circle cx="11.4" cy="12.2" r="4" fill={ink} />
      <circle cx="28.6" cy="12.2" r="4" fill={ink} />
      <ellipse cx="20" cy="21.5" rx="10.4" ry="9.4" fill={t("white")} />
      <ellipse cx="15.2" cy="20" rx="3" ry="3.6" transform="rotate(18 15.2 20)" fill={ink} />
      <ellipse cx="24.8" cy="20" rx="3" ry="3.6" transform="rotate(-18 24.8 20)" fill={ink} />
      <circle cx="15.4" cy="19.6" r="1" fill={t("white")} />
      <circle cx="24.6" cy="19.6" r="1" fill={t("white")} />
      <ellipse cx="20" cy="23.6" rx="2" ry="1.3" fill={ink} />
      <path d="M18 26.2Q20 27.5 22 26.2" stroke={ink} strokeWidth="1.1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 06 Rabbit
  () => (
    <>
      <ellipse cx="15.2" cy="11.5" rx="3" ry="7.6" transform="rotate(-8 15.2 11.5)" fill={t("ivory")} />
      <ellipse cx="24.8" cy="11.5" rx="3" ry="7.6" transform="rotate(8 24.8 11.5)" fill={t("ivory")} />
      <ellipse cx="15.2" cy="11.5" rx="1.5" ry="5.2" transform="rotate(-8 15.2 11.5)" fill={t("blush-5")} />
      <ellipse cx="24.8" cy="11.5" rx="1.5" ry="5.2" transform="rotate(8 24.8 11.5)" fill={t("blush-5")} />
      <ellipse cx="20" cy="24" rx="9.8" ry="8.6" fill={t("ivory")} />
      {eyes(22.4, 4.2, 1.3)}
      {cheeks(25, 6.2)}
      <ellipse cx="20" cy="24.6" rx="1.5" ry="1.1" fill={t("c-pink")} />
    </>
  ),
  // 07 Owl
  () => (
    <>
      <path d="M10.5 11L15 14L12 18Z" fill={t("c-slate-mid")} />
      <path d="M29.5 11L25 14L28 18Z" fill={t("c-slate-mid")} />
      <ellipse cx="20" cy="22.5" rx="10.2" ry="9.8" fill={t("c-slate-mid")} />
      <circle cx="15.4" cy="20.4" r="4.2" fill={t("chalk")} />
      <circle cx="24.6" cy="20.4" r="4.2" fill={t("chalk")} />
      <circle cx="15.4" cy="20.4" r="1.8" fill={ink} />
      <circle cx="24.6" cy="20.4" r="1.8" fill={ink} />
      <path d="M18.4 22.8H21.6L20 26.2Z" fill={t("c-amber")} />
      <path d="M14 28.5Q20 31.2 26 28.5" stroke={t("silver")} strokeWidth="2" fill="none" strokeLinecap="round" />
    </>
  ),
  // 08 Penguin
  () => (
    <>
      <ellipse cx="20" cy="22" rx="10.4" ry="10.2" fill={t("c-slate-dark")} />
      <path d="M12.2 22C12.2 16.5 15.8 14.5 18 16.2C19.2 17.2 20 18.2 20 18.2C20 18.2 20.8 17.2 22 16.2C24.2 14.5 27.8 16.5 27.8 22C27.8 27.8 24.4 31.2 20 31.2S12.2 27.8 12.2 22Z" fill={t("white")} />
      {eyes(20.2, 4.1, 1.3)}
      {cheeks(22.6, 5.8)}
      <path d="M17.8 22.4H22.2L20 25.4Z" fill={t("c-amber")} />
    </>
  ),
  // 09 Lion
  () => (
    <>
      <circle cx="20" cy="21" r="12" fill={t("c-terracotta")} />
      <circle cx="12" cy="14" r="4" fill={t("c-terracotta")} />
      <circle cx="28" cy="14" r="4" fill={t("c-terracotta")} />
      <circle cx="10.5" cy="22" r="4" fill={t("c-terracotta")} />
      <circle cx="29.5" cy="22" r="4" fill={t("c-terracotta")} />
      <circle cx="20" cy="21" r="8.2" fill={t("c-amber")} />
      <ellipse cx="20" cy="23.8" rx="4.4" ry="3.2" fill={t("c-butter")} />
      {eyes(19.6, 3.8, 1.25)}
      <path d="M18.6 22.4H21.4L20 24.2Z" fill={ink} />
    </>
  ),
  // 10 Tiger
  () => (
    <>
      <circle cx="11.8" cy="12.8" r="3.6" fill={t("c-orange")} />
      <circle cx="28.2" cy="12.8" r="3.6" fill={t("c-orange")} />
      <ellipse cx="20" cy="21.5" rx="10.2" ry="9.4" fill={t("c-orange")} />
      <path d="M19 12.2H21V16H19ZM16 12.8L17.4 12.5L17.8 15.2L16.4 15.5ZM24 12.8L22.6 12.5L22.2 15.2L23.6 15.5Z" fill={ink} />
      <path d="M10.2 21H13.5M10.8 23.6H13.6M29.8 21H26.5M29.2 23.6H26.4" stroke={ink} strokeWidth="1.4" strokeLinecap="round" />
      <ellipse cx="20" cy="24.8" rx="4.8" ry="3.4" fill={t("cream")} />
      {eyes(19.6, 4.2, 1.3)}
      <path d="M18.6 23.2H21.4L20 25Z" fill={ink} />
    </>
  ),
  // 11 Koala
  () => (
    <>
      <circle cx="10.5" cy="18.5" r="5.2" fill={t("slate")} />
      <circle cx="29.5" cy="18.5" r="5.2" fill={t("slate")} />
      <circle cx="10.5" cy="18.5" r="2.8" fill={t("c-slate-light")} />
      <circle cx="29.5" cy="18.5" r="2.8" fill={t("c-slate-light")} />
      <ellipse cx="20" cy="21.5" rx="9" ry="8.8" fill={t("slate")} />
      {eyes(19.8, 4.4, 1.3)}
      <ellipse cx="20" cy="22.4" rx="2.4" ry="3.6" fill={ink} />
    </>
  ),
  // 12 Frog
  () => (
    <>
      <circle cx="14" cy="14.6" r="4.2" fill={t("c-green")} />
      <circle cx="26" cy="14.6" r="4.2" fill={t("c-green")} />
      <circle cx="14" cy="14.6" r="2.2" fill={t("white")} />
      <circle cx="26" cy="14.6" r="2.2" fill={t("white")} />
      <circle cx="14" cy="14.6" r="1.2" fill={ink} />
      <circle cx="26" cy="14.6" r="1.2" fill={ink} />
      <ellipse cx="20" cy="23.2" rx="10.8" ry="7.8" fill={t("c-green")} />
      <ellipse cx="20" cy="25.6" rx="7.6" ry="4.4" fill={t("c-mint")} />
      {cheeks(22.6, 6.8)}
      <path d="M16 24.4Q20 26.8 24 24.4" stroke={ink} strokeWidth="1.2" fill="none" strokeLinecap="round" />
    </>
  ),
  // 13 Raccoon
  () => (
    <>
      <path d="M10.5 10L16 14L11 19Z" fill={t("c-grey-mid")} />
      <path d="M29.5 10L24 14L29 19Z" fill={t("c-grey-mid")} />
      <ellipse cx="20" cy="21.8" rx="10.2" ry="9" fill={t("c-grey-mid")} />
      <path d="M11 20.5C12.5 18 17 18.5 20 20.8C23 18.5 27.5 18 29 20.5C29 23.5 24 24 20 22.8C16 24 11 23.5 11 20.5Z" fill={t("c-slate-dark")} />
      <circle cx="15.6" cy="20.6" r="1.25" fill={t("white")} />
      <circle cx="24.4" cy="20.6" r="1.25" fill={t("white")} />
      <ellipse cx="20" cy="25.4" rx="4.4" ry="3.2" fill={t("chalk")} />
      <ellipse cx="20" cy="24.4" rx="1.8" ry="1.3" fill={ink} />
    </>
  ),
  // 14 Deer
  () => (
    <>
      <path d="M14 14L11 7M12.5 10.5L15 9M26 14L29 7M27.5 10.5L25 9" stroke={t("c-cocoa")} strokeWidth="1.8" strokeLinecap="round" />
      <ellipse cx="11.5" cy="16.5" rx="3.2" ry="1.8" transform="rotate(-20 11.5 16.5)" fill={t("shirt-12")} />
      <ellipse cx="28.5" cy="16.5" rx="3.2" ry="1.8" transform="rotate(20 28.5 16.5)" fill={t("shirt-12")} />
      <ellipse cx="20" cy="22.4" rx="8.6" ry="8.8" fill={t("shirt-12")} />
      <ellipse cx="20" cy="26.2" rx="4.6" ry="3.8" fill={t("c-butter")} />
      {eyes(20.6, 3.8, 1.3)}
      <ellipse cx="20" cy="24.6" rx="1.8" ry="1.3" fill={ink} />
    </>
  ),
  // 15 Duck
  () => (
    <>
      <path d="M18.5 11C19 7.5 22.5 7.5 22 11.5" stroke={t("c-amber")} strokeWidth="2.4" fill="none" strokeLinecap="round" />
      <circle cx="20" cy="21.8" r="9.6" fill={t("c-yellow")} />
      {eyes(19.8, 4.3, 1.35)}
      {cheeks(22.4, 6.4, t("c-hanwha"), 0.5)}
      <ellipse cx="20" cy="24.2" rx="4.6" ry="2.4" fill={t("c-orange")} />
    </>
  ),
  // 16 Whale
  () => (
    <>
      <path d="M19.5 12V7.5M19.5 10C17.5 7.5 15 8.5 15 10M20.5 10C22.5 7.5 25 8.5 25 10" stroke={t("c-cyan")} strokeWidth="1.8" fill="none" strokeLinecap="round" />
      <path d="M8.5 24C8.5 16.5 13.5 13.5 20 13.5S31.5 16.5 31.5 24C31.5 29.5 26.5 32.5 20 32.5S8.5 29.5 8.5 24Z" fill={t("c-blue")} />
      <path d="M11 26.2C11 24 15 23.2 20 23.2S29 24 29 26.2C29 29.8 25 32.2 20 32.2S11 29.8 11 26.2Z" fill={t("c-blue-pale")} />
      <circle cx="14.8" cy="21" r="1.3" fill={t("white")} />
      <circle cx="25.2" cy="21" r="1.3" fill={t("white")} />
    </>
  ),
  // 17 Octopus
  () => (
    <>
      <path d="M11.5 27.5Q12 32.5 15 29.5Q17.5 33 20 29.5Q22.5 33 25 29.5Q28 32.5 28.5 27.5" stroke={t("c-coral")} strokeWidth="3.2" fill="none" strokeLinecap="round" />
      <ellipse cx="20" cy="19.5" rx="9.4" ry="9" fill={t("c-coral")} />
      <circle cx="16.2" cy="20" r="2.2" fill={t("white")} />
      <circle cx="23.8" cy="20" r="2.2" fill={t("white")} />
      <circle cx="16.2" cy="20" r="1.1" fill={ink} />
      <circle cx="23.8" cy="20" r="1.1" fill={ink} />
      <path d="M18.4 24Q20 25.4 21.6 24" stroke={ink} strokeWidth="1.1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 18 Sheep
  () => (
    <>
      <circle cx="14" cy="13.5" r="4.8" fill={t("ivory")} />
      <circle cx="20" cy="12" r="5" fill={t("ivory")} />
      <circle cx="26" cy="13.5" r="4.8" fill={t("ivory")} />
      <circle cx="11" cy="20" r="4.6" fill={t("ivory")} />
      <circle cx="29" cy="20" r="4.6" fill={t("ivory")} />
      <circle cx="13.5" cy="26.5" r="4.6" fill={t("ivory")} />
      <circle cx="26.5" cy="26.5" r="4.6" fill={t("ivory")} />
      <circle cx="20" cy="28" r="4.8" fill={t("ivory")} />
      <ellipse cx="20" cy="21.5" rx="6.8" ry="6.8" fill={t("c-cocoa")} />
      <circle cx="17.2" cy="20.8" r="1.2" fill={t("white")} />
      <circle cx="22.8" cy="20.8" r="1.2" fill={t("white")} />
      <path d="M18.6 24Q20 25.2 21.4 24" stroke={t("skin-1")} strokeWidth="1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 19 Hamster
  () => (
    <>
      <circle cx="12.2" cy="14" r="3.4" fill={t("skin-2")} />
      <circle cx="27.8" cy="14" r="3.4" fill={t("skin-2")} />
      <ellipse cx="20" cy="22.2" rx="10.4" ry="9" fill={t("skin-2")} />
      <path d="M12.5 23.5C12.5 20.5 16 19.5 20 22.5C24 19.5 27.5 20.5 27.5 23.5C27.5 27.8 24.2 31 20 31S12.5 27.8 12.5 23.5Z" fill={t("ivory")} />
      {eyes(19.4, 4.2, 1.3)}
      {cheeks(23, 6.2, t("blush-6"), 0.5)}
      <ellipse cx="20" cy="23.4" rx="1.4" ry="1" fill={t("c-pink")} />
    </>
  ),
  // 20 Otter
  () => (
    <>
      <circle cx="11.2" cy="15.5" r="3" fill={t("hair-6")} />
      <circle cx="28.8" cy="15.5" r="3" fill={t("hair-6")} />
      <ellipse cx="20" cy="21.5" rx="9.8" ry="9" fill={t("hair-6")} />
      <ellipse cx="20" cy="24.2" rx="6.6" ry="4.6" fill={t("skin-5")} />
      {eyes(19.4, 4.2, 1.3)}
      <ellipse cx="20" cy="22.6" rx="2.1" ry="1.4" fill={ink} />
      <path d="M17.5 25.5Q20 27 22.5 25.5" stroke={ink} strokeWidth="1" fill="none" strokeLinecap="round" />
    </>
  ),
  // 21 Hedgehog
  () => (
    <>
      <path d="M9 21L10.5 13L15 11.5L20 8L25 11.5L29.5 13L31 21Z" fill={t("hair-5")} />
      <circle cx="12.2" cy="17.5" r="2.6" fill={t("skin-1")} />
      <circle cx="27.8" cy="17.5" r="2.6" fill={t("skin-1")} />
      <ellipse cx="20" cy="22.8" rx="8.8" ry="8.2" fill={t("skin-1")} />
      {eyes(21.2, 4, 1.3)}
      {cheeks(23.8, 5.8)}
      <ellipse cx="20" cy="24.2" rx="1.7" ry="1.2" fill={ink} />
    </>
  ),
  // 22 Wolf
  () => (
    <>
      <path d="M10.5 9.5L16.5 14L10.5 20Z" fill={t("c-slate-mid")} />
      <path d="M29.5 9.5L23.5 14L29.5 20Z" fill={t("c-slate-mid")} />
      <ellipse cx="20" cy="21.5" rx="9.6" ry="9.2" fill={t("c-slate-mid")} />
      <path d="M11 22C13.5 20 17 21 20 23.5C23 21 26.5 20 29 22C28.5 27.5 24 30.8 20 30.8S11.5 27.5 11 22Z" fill={t("c-slate-light")} />
      <circle cx="15.8" cy="19.6" r="1.3" fill={t("chalk")} />
      <circle cx="24.2" cy="19.6" r="1.3" fill={t("chalk")} />
      <circle cx="15.8" cy="19.6" r=".7" fill={ink} />
      <circle cx="24.2" cy="19.6" r=".7" fill={ink} />
      <ellipse cx="20" cy="24.8" rx="1.8" ry="1.3" fill={ink} />
    </>
  ),
  // 23 Alpaca
  () => (
    <>
      <ellipse cx="14" cy="12" rx="2.4" ry="5.5" transform="rotate(-12 14 12)" fill={t("ivory")} />
      <ellipse cx="26" cy="12" rx="2.4" ry="5.5" transform="rotate(12 26 12)" fill={t("ivory")} />
      <circle cx="20" cy="14" r="4.5" fill={t("ivory")} />
      <ellipse cx="20" cy="23.2" rx="9.2" ry="8.6" fill={t("ivory")} />
      <ellipse cx="20" cy="24.5" rx="5.5" ry="4.2" fill={t("c-peach")} />
      {eyes(21.6, 3.8, 1.3)}
      {cheeks(24.2, 5.8)}
      <path d="M18.6 24.4L20 25.6L21.4 24.4" stroke={ink} strokeWidth="1.1" fill="none" strokeLinecap="round" />
    </>
  ),
];

/** Flat minimalist animal portrait (`critter-01`..`critter-23`). Uses `--avatar-*` tokens only. */
export function CritterArt({ index }: { index: number }) {
  return <>{CRITTER_ARTS[index]()}</>;
}
