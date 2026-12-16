/// <reference types="vite/client" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// TEST-UI-043: the light theme is neutral grey with an ink-black key colour, and buttons take
// their colours from the shared `.btn-*` classes (issue #81).

// Vitest skips stylesheets (a `?raw` import of one is empty), so the tokens are read off disk;
// the suite always runs from the `console/` directory.
const css = readFileSync("src/styles/tokens.css", "utf8");

const sources = import.meta.glob<string>(["./**/*.tsx", "!./**/*.test.tsx"], {
  query: "?raw",
  import: "default",
  eager: true,
});

function block(selector: string): string {
  const start = css.indexOf(`\n${selector} {`);
  expect(start, `${selector} block`).toBeGreaterThan(-1);
  return css.slice(start, css.indexOf("\n}", start));
}

function tokens(body: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const m of body.matchAll(/(--[a-z0-9-]+):\s*([^;]+);/g)) out.set(m[1]!, m[2]!.trim());
  return out;
}

describe("Light theme tone", () => {
  const light = tokens(block(":root"));

  it("takes its greys from neutral values, with no blue cast", () => {
    // Page numbers keep their blue (`--text-link`), as do the status colours.
    const greys = [...light].filter(
      ([name]) => /^--(surface|border|text|nav)-/.test(name) && name !== "--text-link"
    );
    expect(greys.length).toBeGreaterThanOrEqual(15);
    for (const [name, value] of greys) {
      const hex = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/.exec(value);
      expect(hex, `${name} is a hex colour`).not.toBeNull();
      // The reference hover face (#ebebec) has one step of blue; anything more is a cast.
      const [r, g, b] = [1, 2, 3].map((i) => parseInt(hex![i]!, 16));
      expect(Math.max(r!, g!, b!) - Math.min(r!, g!, b!), `${name} is neutral`).toBeLessThanOrEqual(1);
    }
  });

  it("uses an ink-black key colour and no orange", () => {
    expect(light.get("--accent-primary")).toBe("#171717");
    expect(light.get("--accent-primary-hover")).toBe("#3a3a3a");
    expect(light.get("--accent-primary-active")).toBe("#000000");
    for (const name of ["--accent-primary", "--accent-primary-hover", "--accent-soft", "--accent-ink"]) {
      expect(light.get(name), name).not.toMatch(/^#(e85d04|cf5203|fff1e8|b34400)$/);
    }
  });

  it("marks the selected row of every list with a Hanwha-orange bar, not the ink key colour", () => {
    expect(light.get("--row-bar")).toBe("#f37321");
    expect(tokens(block(".dark")).get("--row-bar")).toBe("#f07b32");
    const rule = css.slice(css.indexOf(".ledger-row-selected {"), css.indexOf("}", css.indexOf(".ledger-row-selected {")));
    expect(rule).toContain("inset 3px 0 0 0 var(--row-bar)");
    expect(rule).not.toContain("--accent-primary");
  });

  it("matches the reference rail: grey rail, grey selected item with an edge, lighter hover", () => {
    expect(light.get("--surface-rail")).toBe("#f3f3f3");
    expect(light.get("--nav-selected")).toBe("#e7e7e7");
    expect(light.get("--nav-selected-border")).toBe("#dcdcdc");
    expect(light.get("--surface-hover")).toBe("#ebebec");
    expect(light.get("--border-default")).toBe("#e1e1e1");
  });

  it("gives the dark theme the same set of button and rail tokens", () => {
    const dark = tokens(block(".dark"));
    for (const name of [
      "--accent-primary-active",
      "--btn-hover",
      "--btn-active",
      "--danger-border",
      "--danger-hover",
      "--danger-active",
      "--status-danger-hover",
      "--status-danger-active",
      "--nav-selected",
      "--nav-selected-border",
    ]) {
      expect(dark.has(name), `${name} in dark`).toBe(true);
      expect(light.has(name), `${name} in light`).toBe(true);
    }
  });
});

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

function contrast(fg: string, bg: string): number {
  const [hi, lo] = [luminance(fg), luminance(bg)].sort((a, b) => b - a);
  return (hi! + 0.05) / (lo! + 0.05);
}

describe("Pill colours", () => {
  const light = tokens(block(":root"));
  const dark = tokens(block(".dark"));
  const TONES = ["ok", "warn", "danger", "neutral", "muted", "outline"] as const;

  it("takes the reference colours for the three meanings", () => {
    expect(light.get("--pill-ok-bg")).toBe("#e5efea");
    expect(light.get("--pill-ok-border")).toBe("#accfbd");
    expect(light.get("--pill-ok-fg")).toBe("#0c723e");
    expect(light.get("--pill-warn-bg")).toBe("#fff3e6");
    expect(light.get("--pill-warn-border")).toBe("#ffd5a0");
    expect(light.get("--pill-warn-fg")).toBe("#b94b08");
    expect(light.get("--pill-danger-bg")).toBe("#fce5e8");
    expect(light.get("--pill-danger-border")).toBe("#f5a4ab");
  });

  it("keeps the text of every pill readable (4.5:1) in both themes", () => {
    for (const [name, theme] of [["light", light], ["dark", dark]] as const) {
      for (const tone of TONES) {
        const fg = theme.get(`--pill-${tone}-fg`);
        const bg = theme.get(`--pill-${tone}-bg`);
        expect(fg && bg, `${tone} pill in ${name}`).toBeTruthy();
        expect(contrast(fg!, bg!), `${tone} pill in ${name}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("is drawn by the shared chip classes as a fully round pill on the pill tokens", () => {
    const chips = readFileSync("src/components/chips.ts", "utf8");
    expect(chips).toContain("rounded-full");
    for (const tone of TONES) expect(chips, tone).toContain(`--pill-${tone}-fg`);
    expect(chips).not.toContain("--status-");
  });
});

describe("Button colour classes", () => {
  it("defines hover and pressed faces that skip disabled buttons", () => {
    for (const cls of ["btn-outline", "btn-primary", "btn-danger", "btn-danger-solid"]) {
      expect(css, `${cls} hover`).toContain(`.${cls}:hover:not(:disabled)`);
      expect(css, `${cls} pressed`).toContain(`.${cls}:active:not(:disabled)`);
      expect(css, `${cls} focus`).toContain(`.${cls}:focus-visible`);
    }
  });

  it("keeps the black important button for the account sign-out and the sign-in button alone; every other action is a default button", () => {
    const black = Object.entries(sources)
      .filter(([, text]) => text.includes("btn-primary"))
      .map(([file]) => file)
      .sort();
    expect(black).toEqual(["./App.tsx", "./components/AccountSettings.tsx"]);
    const account = sources["./components/AccountSettings.tsx"]!;
    const logout = account.slice(account.indexOf("onClick={() => void signOut()}"), account.indexOf("{t.common.logout}"));
    expect(logout).toContain("btn-primary");
    // In the console shell it is the sign-in button, once, and nothing else.
    const app = sources["./App.tsx"]!;
    expect(app.match(/btn-primary/g)).toHaveLength(1);
    const login = app.slice(app.indexOf("onClick={() => void handleLoginSubmit()}"), app.indexOf("{t.login.submit}"));
    expect(login).toContain("btn-primary");
  });

  it("is used by every button, so none carries its own accent hover face", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(20);
    const own = Object.entries(sources)
      .filter(([, text]) => text.includes("hover:bg-[var(--accent-primary-hover)]"))
      .map(([file]) => file);
    expect(own).toEqual([]);
  });
});
