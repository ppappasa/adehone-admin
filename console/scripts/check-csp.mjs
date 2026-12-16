#!/usr/bin/env node
/**
 * Verifies production build satisfies docs/architecture.md §4.3 & §4.6 CSP rules:
 * - Zero inline <script> blocks (compatible with `script-src 'self'`)
 * - Zero external http(s) CDN/font URLs in built HTML or CSS
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const distDir = path.join(__dirname, "..", "dist");
// The console and the signup page (issue #78) share one bundle and one CSP.
const pages = ["index.html", "signup.html"];
for (const page of pages) {
  const pagePath = path.join(distDir, page);
  if (!fs.existsSync(pagePath)) {
    console.error(`Missing built page: ${pagePath}. Run 'npm run build' first.`);
    process.exit(1);
  }
  const html = fs.readFileSync(pagePath, "utf8");

  // Check for inline <script> blocks (any <script> tag without a `src=` attribute)
  const scriptTags = [...html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)];
  for (const [, attrs, body] of scriptTags) {
    if (!/\bsrc\s*=/i.test(attrs) || body.trim().length > 0) {
      console.error(`CSP VIOLATION: Inline <script> detected in dist/${page}`);
      process.exit(1);
    }
  }

  // Check for external CDN/font URLs in the page
  const externalUrlPattern = /https?:\/\/[^\s"'<>)]+/gi;
  const htmlExternal = html.match(externalUrlPattern) ?? [];
  if (htmlExternal.length > 0) {
    console.error(`CSP VIOLATION: External URLs in dist/${page}: ${htmlExternal.join(", ")}`);
    process.exit(1);
  }
}
const externalUrlPattern = /https?:\/\/[^\s"'<>)]+/gi;

const assetsDir = path.join(distDir, "assets");
if (fs.existsSync(assetsDir)) {
  for (const file of fs.readdirSync(assetsDir)) {
    if (!file.endsWith(".css")) continue;
    // Strip CSS comments (e.g. Tailwind MIT license header) before checking for external URLs
    const css = fs
      .readFileSync(path.join(assetsDir, file), "utf8")
      .replace(/\/\*[\s\S]*?\*\//g, "");
    const cssExternal = css.match(externalUrlPattern) ?? [];
    if (cssExternal.length > 0) {
      console.error(`CSP VIOLATION: External URLs in ${file}: ${cssExternal.join(", ")}`);
      process.exit(1);
    }
  }
}

console.log("CSP verification OK: zero inline scripts and zero external URLs in console/dist (console and signup page).");
