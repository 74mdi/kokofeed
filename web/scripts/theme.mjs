// Turns design/tokens.json into src/theme.css, so the web client uses the same values as
// the desktop and Android clients.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export function themeCss(tokens) {
  const kebab = (s) => s.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
  const vars = (obj) =>
    Object.entries(obj)
      .map(([k, v]) => `  --${kebab(k)}: ${v};`)
      .join("\n");
  const px = (obj, prefix) =>
    Object.entries(obj)
      .map(([k, v]) => `  --${prefix}-${kebab(k)}: ${v}px;`)
      .join("\n");
  const fallback = tokens.font.fallback.join(", ");
  const type = Object.entries(tokens.type.scale)
    .map(([k, v]) => `  --text-${kebab(k)}: calc(${v}px * var(--font-scale, 1));`)
    .join("\n");
  const root = [
    `  --font: "${tokens.font.family}", ${fallback};`,
    type,
    px(tokens.space, "space"),
    px(tokens.shapes.sharp, "radius"),
    `  --touch: ${tokens.size.touch}px;`,
    `  --ease-out: cubic-bezier(${tokens.motion.easing.out.join(", ")});`,
    `  --t-hover: ${tokens.motion.duration.hover}ms;`,
    `  --menu-shadow: ${tokens.elevation.menu};`,
    vars(tokens.themes.dark),
  ].join("\n");
  let css = `/* Generated from design/tokens.json by scripts/theme.mjs. Do not edit. */\n:root {\n${root}\n}\n`;
  css += `@media (prefers-color-scheme: light) {\n  :root:not([data-theme]) {\n${vars(tokens.themes.light)}\n  }\n}\n`;
  for (const [name, theme] of Object.entries(tokens.themes)) {
    css += `:root[data-theme="${name}"] {\n${vars(theme)}\n}\n`;
  }
  for (const [name, shape] of Object.entries(tokens.shapes)) {
    css += `:root[data-shape="${name}"] {\n${px(shape, "radius")}\n}\n`;
  }
  return css;
}

const here = fileURLToPath(new URL(".", import.meta.url));
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const tokens = JSON.parse(readFileSync(`${here}../../design/tokens.json`, "utf8"));
  writeFileSync(`${here}../src/theme.css`, themeCss(tokens));
}
