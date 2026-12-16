const t = (name: string) => `var(--avatar-${name})`;

interface PixelSpriteSpec {
  bg: string;
  map: Record<string, string>;
  rows: readonly string[];
}

export const PIXEL_BGS: readonly string[] = [
  t("c-slate-dark"), t("c-blue-dark"), t("bg-1"), t("bg-3"), t("bg-6"), t("bg-5"),
  t("c-indigo-mid"), t("bg-2"), t("bg-7"), t("bg-16"), t("bg-10"), t("bg-9"),
  t("midnight"), t("bg-8"), t("c-indigo-deep"), t("c-butter"), t("bg-22"), t("bg-11"),
  t("bg-18"), t("c-purple-deep"), t("c-pink-bg"), t("bg-17"), t("bg-13"),
];

const PIXELS: readonly PixelSpriteSpec[] = [
  // 01 Retro Bot
  {
    bg: PIXEL_BGS[0],
    map: { a: t("c-hanwha"), s: t("slate"), d: t("midnight"), c: t("c-cyan"), b: t("c-slate-mid") },
    rows: [".....aa.....",".....ss.....","..ssssssss..",".ssddddddss.",".sdccddccds.",".sdddddddds.",".sdccccccds.","..ssssssss..","....ssss....","..bbssssbb..","..bbbbbbbb..","............"],
  },
  // 02 Astronaut
  {
    bg: PIXEL_BGS[1],
    map: { w: t("chalk"), d: t("c-slate-dark"), o: t("c-amber"), r: t("c-red"), b: t("slate") },
    rows: ["...wwwwww...","..wwwwwwww..",".wwddddddww.",".wddooooodw.",".wddowwwwdw.",".wddddddddw.","..wwwwwwww..","..rrrrrrrr..",".wwwwwwwwww.",".wwbbwwbbww.","..wwwwwwww..","............"],
  },
  // 03 Pixel Cat
  {
    bg: PIXEL_BGS[2],
    map: { o: t("c-orange"), w: t("cream"), k: t("ink"), p: t("blush-6") },
    rows: ["..o......o..","..oo....oo..","..oooooooo..",".oowkoowkoo.",".oookkkkkoo.",".oowwppwwoo.","..oowwwwoo..","...oooooo...","..oooooooo..","..oowwwwoo..","..oooooooo..","............"],
  },
  // 04 Pixel Frog
  {
    bg: PIXEL_BGS[3],
    map: { g: t("c-green"), l: t("c-mint"), w: t("white"), k: t("ink"), p: t("blush-6") },
    rows: ["..gg....gg..",".gwkggggkwg.",".gggggggggg.",".gggggggggg.",".gpggggggpg.",".ggkkkkkkgg.","..gggggggg..","..ggllllgg..",".ggllllllgg.",".ggllllllgg.","..gg....gg..","............"],
  },
  // 05 Pixel Fox
  {
    bg: PIXEL_BGS[4],
    map: { o: t("c-orange"), w: t("cream"), k: t("ink") },
    rows: ["..o......o..","..oo....oo..","..oooooooo..",".ookoooooko.",".oooooooooo.",".wwooooooww.","..wwwkkwww..","...wwwwww...","..oooooooo..","..ooowwooo..","..oooooooo..","............"],
  },
  // 06 Pixel Panda
  {
    bg: PIXEL_BGS[5],
    map: { k: t("ink"), w: t("white") },
    rows: ["..kk....kk..","..kkwwwwkk..",".wwwwwwwwww.",".wwkkwwkkww.",".wwkkwwkkww.",".wwwwkkwwww.","..wwwwwwww..","...kkkkkk...","..kkwwwwkk..","..kkwwwwkk..","..kkkkkkkk..","............"],
  },
  // 07 Arcade Ghost
  {
    bg: PIXEL_BGS[6],
    map: { w: t("chalk"), k: t("c-slate-dark"), b: t("c-cyan"), p: t("c-pink") },
    rows: ["....wwww....","...wwwwww...","..wwwwwwww..","..wwkkwwkk..","..wwkbwwkb..","..wwwwwwww..","..wwppppww..","..wwwwwwww..","..wwwwwwww..","..ww.ww.ww..","..w..ww..w..","............"],
  },
  // 08 Crown Slime
  {
    bg: PIXEL_BGS[7],
    map: { y: t("c-yellow"), b: t("c-cobalt"), l: t("c-sky"), w: t("white"), k: t("midnight") },
    rows: ["...y.yy.y...","...yyyyyy...",".....bb.....","....bbbb....","...bbbbbb...","..bbwbbwbb..","..bbkbbkbb..","..bbbbbbbb..",".bbllllllbb.",".bbbbbbbbbb.","..bbbbbbbb..","............"],
  },
  // 09 Pixel Owl
  {
    bg: PIXEL_BGS[8],
    map: { p: t("c-slate-mid"), w: t("chalk"), k: t("ink"), b: t("c-amber"), y: t("c-gold"), c: t("silver") },
    rows: ["..p......p..","..pp....pp..","..pppppppp..",".pwwppppwwp.",".pwkpbbpkwp.",".pwwyppywwp.","..ppyyyypp..","..ppccccpp..",".ppccccccpp.",".ppccccccpp.","..pp....pp..","............"],
  },
  // 10 Pixel Penguin
  {
    bg: PIXEL_BGS[9],
    map: { k: t("c-slate-dark"), w: t("white"), y: t("c-amber") },
    rows: ["....kkkk....","...kkkkkk...","..kkwwwwkk..","..kwkwwkwk..","..kwwyywwk..","..kkwwwwkk..","..kkwwwwkk..",".kkkwwwwkkk.",".kkkwwwwkkk.","..kkwwwwkk..","...yy..yy...","............"],
  },
  // 11 Pixel Bear
  {
    bg: PIXEL_BGS[10],
    map: { b: t("c-brown"), t: t("skin-2"), k: t("ink") },
    rows: ["..bb....bb..","..btbbbbtb..","..bbbbbbbb..",".bbkbbbbkbb.",".bbbtbbtbbb.",".bbbkkkkbbb.","..bbttttbb..","...bbbbbb...","..bbbbbbbb..","..bbttttbb..","..bbbbbbbb..","............"],
  },
  // 12 Pixel Rabbit
  {
    bg: PIXEL_BGS[11],
    map: { w: t("white"), p: t("c-pink"), k: t("ink") },
    rows: ["...ww..ww...","...wp..pw...","...wp..pw...","...wwwwww...","..wwwwwwww..","..wwkwwkww..","..wwpwwpww..","...wwwwww...","..wwwwwwww..","..wwppppww..","..wwwwwwww..","............"],
  },
  // 13 Space Alien
  {
    bg: PIXEL_BGS[12],
    map: { g: t("c-emerald"), k: t("midnight") },
    rows: ["...g....g...","....g..g....","...gggggg...","..ggkggkgg..","..gggggggg..",".gggggggggg.",".g.gggggg.g.",".g.g....g.g.","....g..g....","...gg..gg...","............","............"],
  },
  // 14 Pixel Knight
  {
    bg: PIXEL_BGS[13],
    map: { r: t("c-red"), s: t("slate"), d: t("c-slate-dark"), y: t("c-yellow"), b: t("c-slate-mid") },
    rows: ["....rrrr....","...rrrrrr...","...ssssss...","..ssssssss..","..ssddddss..","..ssdyydss..","..ssssssss..","..ssddddss..","..ssssssss..","...ssssss...","..bbssssbb..","............"],
  },
  // 15 Pixel Wizard
  {
    bg: PIXEL_BGS[14],
    map: { p: t("c-purple"), y: t("c-yellow"), d: t("midnight") },
    rows: [".....pp.....","....pppp....","....pypp....","...pppppp...","..pppppppp..",".yyyyyyyyyy.","...dddddd...","...dyddyd...","...dddddd...","...pppppp...","..pppppppp..","............"],
  },
  // 16 Pixel Dragon
  {
    bg: PIXEL_BGS[15],
    map: { g: t("c-green"), l: t("c-lime"), y: t("c-amber"), k: t("ink") },
    rows: ["..y......y..","..yg....gy..","..gggggggg..",".ggkggggkgg.",".gggggggggg.",".gggllllggg.","..ggllllgg..","..gggggggg..",".ggllllllgg.",".ggllllllgg.","..gg....gg..","............"],
  },
  // 17 Pixel Octopus
  {
    bg: PIXEL_BGS[16],
    map: { r: t("c-rose"), w: t("white"), k: t("ink"), p: t("c-rose-soft") },
    rows: ["....rrrr....","...rrrrrr...","..rrrrrrrr..","..rwkrrkwr..","..rrrrrrrr..","..rrpppprr..","..rrrrrrrr..",".rr.rrrr.rr.",".r..r..r..r.","....r..r....","............","............"],
  },
  // 18 Pixel Duck
  {
    bg: PIXEL_BGS[17],
    map: { y: t("c-yellow"), o: t("c-hanwha"), l: t("c-lemon"), k: t("ink") },
    rows: ["....yyyy....","...yyyyyy...","..yyyyyyyy..","..yykyykyy..","..yyooooyy..","..yyooooyy..","...yyyyyy...","..yyyyyyyy..","..yyllllyy..","..yyyyyyyy..","...oo..oo...","............"],
  },
  // 19 Pixel Lion
  {
    bg: PIXEL_BGS[18],
    map: { o: t("c-terracotta"), y: t("c-amber"), k: t("ink") },
    rows: ["...oooooo...","..oooooooo..",".oooyyyyooo.",".ooykyykyoo.",".ooyyyyyyoo.",".ooyykkkyoo.",".oooyyyyooo.","..oooooooo..","...yyyyyy...","..yyyyyyyy..","..yyyyyyyy..","............"],
  },
  // 20 Crown Bot
  {
    bg: PIXEL_BGS[19],
    map: { y: t("c-yellow"), p: t("c-orchid"), d: t("midnight"), c: t("c-aqua") },
    rows: ["...y.yy.y...","...yyyyyy...","..pppppppp..",".ppddddddpp.",".pdcddddcdp.",".pddddddddp.",".ppddddddpp.","..pppppppp..","...pppppp...","..pppppppp..","..pp....pp..","............"],
  },
  // 21 Pixel Cactus
  {
    bg: PIXEL_BGS[20],
    map: { p: t("c-rose"), g: t("c-green"), o: t("c-rust"), r: t("c-amber") },
    rows: [".....pp.....","....pggp....","....gggg....",".g..gggg..g.",".gg.gggg.gg.",".gggggggggg.","..gggggggg..","....gggg....","..oooooooo..","..ooorrooo..","...oooooo...","............"],
  },
  // 22 Pixel Mushroom
  {
    bg: PIXEL_BGS[21],
    map: { r: t("c-red"), w: t("white"), c: t("c-butter"), k: t("ink") },
    rows: ["...rrrrrr...","..rrwrrwrr..",".rrrrwwrrrr.",".rwrrrrrrwr.",".rrrrrrrrrr.","..rrrrrrrr..","...cccccc...","...ckcckc...","...cccccc...","...cccccc...","....cccc....","............"],
  },
  // 23 Pixel Shiba
  {
    bg: PIXEL_BGS[22],
    map: { o: t("c-amber"), w: t("c-butter"), k: t("ink") },
    rows: ["..o......o..","..oo....oo..","..oooooooo..",".oowoooowoo.",".ookooookoo.",".oowwwwwwoo.","..wwwkkwww..","..oooooooo..","..oowwwwoo..","..oooooooo..","............","............"],
  },
];

/** 12x12 pixel character centered inside a 16x16 viewBox (`pixel-01`..`pixel-23`). Uses `--avatar-*` tokens only. */
export function PixelArt({ index }: { index: number }) {
  const spec = PIXELS[index];
  return (
    <>
      {spec.rows.flatMap((row, y) =>
        Array.from(row).map((ch, x) => {
          const fill = ch === "." ? undefined : spec.map[ch];
          return fill ? (
            <rect key={`${x}-${y}`} x={x + 2} y={y + 2} width="1" height="1" fill={fill} />
          ) : null;
        }),
      )}
    </>
  );
}
