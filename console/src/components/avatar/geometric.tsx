import type { ReactNode } from "react";

const t = (name: string) => `var(--avatar-${name})`;

export const GEO_BGS: readonly string[] = [
  t("sand"), t("black"), t("white"), t("bg-19"), t("c-teal"), t("bg-4"),
  t("bg-2"), t("c-grey-bg"), t("c-forest"), t("bg-14"), t("c-crimson"), t("c-slate-dark"),
  t("bg-9"), t("bg-10"), t("c-grey-bg"), t("c-sky-dark"), t("black"), t("bg-18"),
  t("c-monolith"), t("bg-20"), t("bg-16"), t("c-cobalt-deep"), t("white"),
];

const GEO_ARTS: readonly (() => ReactNode)[] = [
  // 01 Split semicircles
  () => (
    <>
      <path d="M6 20A14 14 0 0 1 34 20Z" fill={t("c-blue")} />
      <path d="M10 20A10 10 0 0 0 30 20Z" fill={t("c-orange")} />
      <circle cx="20" cy="20" r="3.5" fill={t("black")} />
    </>
  ),
  // 02 Solar eclipse
  () => (
    <>
      <circle cx="22" cy="18" r="11" fill={t("c-hanwha")} />
      <circle cx="17" cy="21" r="9.5" fill={t("sand")} />
      <circle cx="28" cy="29" r="3" fill={t("c-blue")} />
    </>
  ),
  // 03 Four quadrants
  () => (
    <>
      <path d="M20 20H0V0H20Z" fill={t("black")} />
      <path d="M20 20V0H40V20Z" fill={t("c-hanwha")} />
      <path d="M20 20H40V40H20Z" fill={t("c-blue")} />
      <path d="M20 20V40H0V20Z" fill={t("sand")} />
      <circle cx="20" cy="20" r="6" fill={t("white")} />
    </>
  ),
  // 04 Twin monoliths
  () => (
    <>
      <rect x="9" y="10" width="9" height="24" rx="2" fill={t("c-monolith")} />
      <rect x="21" y="16" width="10" height="18" rx="2" fill={t("c-blue")} />
      <circle cx="26" cy="10.5" r="4" fill={t("c-orange")} />
    </>
  ),
  // 05 Offset target
  () => (
    <>
      <circle cx="20" cy="20" r="13" fill={t("white")} />
      <circle cx="22" cy="18" r="8.5" fill={t("black")} />
      <circle cx="19" cy="21" r="4" fill={t("c-amber")} />
    </>
  ),
  // 06 Arch portal
  () => (
    <>
      <path d="M11 36V19A9 9 0 0 1 29 19V36Z" fill={t("black")} />
      <circle cx="20" cy="19" r="5" fill={t("c-orange")} />
      <rect x="17" y="26" width="6" height="10" fill={t("sand")} />
    </>
  ),
  // 07 Diagonal prism
  () => (
    <>
      <polygon points="0,40 40,0 40,40" fill={t("c-blue")} />
      <circle cx="14" cy="14" r="6.5" fill={t("c-orange")} />
      <circle cx="27" cy="27" r="5.5" fill={t("white")} />
    </>
  ),
  // 08 Dot matrix
  () => (
    <>
      <circle cx="11" cy="11" r="3.4" fill={t("black")} />
      <circle cx="20" cy="11" r="2.2" fill={t("black")} />
      <circle cx="29" cy="11" r="3.4" fill={t("c-hanwha")} />
      <circle cx="11" cy="20" r="2.2" fill={t("black")} />
      <circle cx="20" cy="20" r="4.2" fill={t("black")} />
      <circle cx="29" cy="20" r="2.2" fill={t("black")} />
      <circle cx="11" cy="29" r="3.4" fill={t("c-blue")} />
      <circle cx="20" cy="29" r="2.2" fill={t("black")} />
      <circle cx="29" cy="29" r="3.4" fill={t("black")} />
    </>
  ),
  // 09 Layered waves
  () => (
    <>
      <path d="M0 17Q10 10 20 17T40 17V40H0Z" fill={t("bg-23")} />
      <path d="M0 24Q10 17 20 24T40 24V40H0Z" fill={t("c-teal")} />
      <path d="M0 31Q10 25 20 31T40 31V40H0Z" fill={t("black")} />
      <circle cx="29" cy="10" r="3.5" fill={t("c-yellow")} />
    </>
  ),
  // 10 Hourglass
  () => (
    <>
      <polygon points="9,8 31,8 20,20" fill={t("c-plum")} />
      <polygon points="9,32 31,32 20,20" fill={t("black")} />
      <circle cx="20" cy="20" r="3.2" fill={t("c-amber")} />
    </>
  ),
  // 11 Swiss cross
  () => (
    <>
      <rect x="16" y="7" width="8" height="26" rx="1.5" fill={t("white")} />
      <rect x="7" y="16" width="26" height="8" rx="1.5" fill={t("white")} />
      <circle cx="20" cy="20" r="4.2" fill={t("black")} />
    </>
  ),
  // 12 Stepped ascent
  () => (
    <>
      <rect x="7" y="25" width="7" height="9" rx="1.5" fill={t("c-cyan")} />
      <rect x="16.5" y="19" width="7" height="15" rx="1.5" fill={t("c-indigo-soft")} />
      <rect x="26" y="11" width="7" height="23" rx="1.5" fill={t("c-hanwha")} />
      <circle cx="10.5" cy="14" r="3.2" fill={t("chalk")} />
    </>
  ),
  // 13 Crescent duo
  () => (
    <>
      <path d="M18 8A12 12 0 1 0 18 32A8 12 0 1 1 18 8Z" fill={t("c-magenta")} />
      <path d="M22 32A12 12 0 1 0 22 8A8 12 0 1 1 22 32Z" fill={t("black")} />
    </>
  ),
  // 14 Pinwheel
  () => (
    <>
      <path d="M20 20L20 6A14 14 0 0 1 34 20Z" fill={t("c-forest")} />
      <path d="M20 20L34 20A14 14 0 0 1 20 34Z" fill={t("black")} />
      <path d="M20 20L20 34A14 14 0 0 1 6 20Z" fill={t("c-orange")} />
      <path d="M20 20L6 20A14 14 0 0 1 20 6Z" fill={t("c-amber")} />
    </>
  ),
  // 15 Faceted diamond
  () => (
    <>
      <polygon points="20,6 34,20 20,20" fill={t("c-blue")} />
      <polygon points="34,20 20,34 20,20" fill={t("black")} />
      <polygon points="20,34 6,20 20,20" fill={t("c-grey-mid")} />
      <polygon points="6,20 20,6 20,20" fill={t("c-cyan")} />
    </>
  ),
  // 16 Orbit ring
  () => (
    <>
      <ellipse cx="20" cy="20" rx="14" ry="5.5" transform="rotate(-28 20 20)" fill="none" stroke={t("chalk")} strokeWidth="2.4" />
      <circle cx="20" cy="20" r="6.5" fill={t("c-hanwha")} />
      <circle cx="30.5" cy="13.5" r="2.6" fill={t("c-cyan")} />
    </>
  ),
  // 17 Quarter window
  () => (
    <>
      <path d="M19 19H7A12 12 0 0 1 19 7Z" fill={t("sand")} />
      <path d="M21 19V7A12 12 0 0 1 33 19Z" fill={t("c-orange")} />
      <path d="M21 21H33A12 12 0 0 1 21 33Z" fill={t("sand")} />
      <path d="M19 21V33A12 12 0 0 1 7 21Z" fill={t("c-blue")} />
    </>
  ),
  // 18 Folded ribbon
  () => (
    <>
      <polygon points="8,14 24,14 16,28 0,28" fill={t("c-blue")} />
      <polygon points="16,12 32,12 24,26 8,26" fill={t("c-orange")} />
      <circle cx="29" cy="29" r="3.6" fill={t("black")} />
    </>
  ),
  // 19 Equalizer bars
  () => (
    <>
      <rect x="8.5" y="16" width="3.8" height="14" rx="1.9" fill={t("chalk")} />
      <rect x="14.5" y="10" width="3.8" height="20" rx="1.9" fill={t("c-hanwha")} />
      <rect x="20.5" y="14" width="3.8" height="16" rx="1.9" fill={t("c-cyan")} />
      <rect x="26.5" y="18" width="3.8" height="12" rx="1.9" fill={t("chalk")} />
    </>
  ),
  // 20 Triangle trio
  () => (
    <>
      <polygon points="20,7 32,29 8,29" fill={t("black")} />
      <polygon points="20,14 29,30 11,30" fill={t("c-crimson")} />
      <polygon points="20,21 25,30 15,30" fill={t("c-amber")} />
    </>
  ),
  // 21 Interlocked capsules
  () => (
    <>
      <rect x="7" y="16" width="26" height="8" rx="4" fill={t("black")} />
      <rect x="16" y="7" width="8" height="26" rx="4" fill={t("c-teal")} />
      <rect x="16" y="16" width="8" height="8" fill={t("c-hanwha")} />
    </>
  ),
  // 22 Compass rose
  () => (
    <>
      <circle cx="20" cy="20" r="13" fill="none" stroke={t("c-sky-soft")} strokeWidth="1.6" />
      <polygon points="20,6 23.2,16.8 34,20 23.2,23.2 20,34 16.8,23.2 6,20 16.8,16.8" fill={t("white")} />
      <circle cx="20" cy="20" r="2.8" fill={t("c-hanwha")} />
    </>
  ),
  // 23 Mondrian grid
  () => (
    <>
      <rect x="0" y="0" width="24" height="24" fill={t("c-orange")} />
      <rect x="26" y="0" width="14" height="16" fill={t("c-blue")} />
      <rect x="26" y="18" width="14" height="22" fill={t("c-yellow")} />
      <rect x="0" y="26" width="24" height="14" fill={t("black")} />
      <rect x="24" y="0" width="2" height="40" fill={t("white")} />
      <rect x="0" y="24" width="26" height="2" fill={t("white")} />
      <rect x="24" y="16" width="16" height="2" fill={t("white")} />
    </>
  ),
];

/** Bauhaus / Swiss geometric composition (`geo-01`..`geo-23`). Uses `--avatar-*` tokens only. */
export function GeometricArt({ index }: { index: number }) {
  return <>{GEO_ARTS[index]()}</>;
}
