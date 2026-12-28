// Colour maths for the appearance controls, and the lists those controls show. Plain
// JavaScript so the node tests load it without a build step, and the app imports it as is.

/** Accent swatches, keyed the same way as `accents` in design/tokens.json. */
export const ACCENTS = [
  { name: "blue", hex: "#8fb4e8" },
  { name: "green", hex: "#8fd0a0" },
  { name: "amber", hex: "#e6c274" },
  { name: "rose", hex: "#d897b8" },
  { name: "violet", hex: "#b897d8" },
  { name: "teal", hex: "#97d8d8" },
];

/** Theme names, in the order scripts/theme.mjs writes their data-theme blocks. */
export const THEMES = ["dark", "light", "amoled", "contrast"];

/** Corner shapes, in the order scripts/theme.mjs writes their data-shape blocks. */
export const SHAPES = ["sharp", "rounded", "pill"];

/**
 * A hex colour as #rrggbb, or null when the text is not one.
 * @param {string} text
 * @returns {string | null}
 */
export function parseHex(text) {
  const bare = String(text).trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{3}$/.test(bare)) {
    return "#" + [...bare].map((c) => c + c).join("").toLowerCase();
  }
  if (/^[0-9a-fA-F]{6}$/.test(bare)) return "#" + bare.toLowerCase();
  return null;
}

/**
 * The red, green and blue channels of a colour, or null when it is not a hex colour.
 * @param {string} hex
 * @returns {number[] | null}
 */
export function channels(hex) {
  const text = parseHex(hex);
  if (!text) return null;
  return [1, 3, 5].map((i) => parseInt(text.slice(i, i + 2), 16));
}

/**
 * WCAG relative luminance, 0 for black and 1 for white, or null for a colour it cannot read.
 * @param {string} hex
 * @returns {number | null}
 */
export function luminance(hex) {
  const rgb = channels(hex);
  if (!rgb) return null;
  const linear = rgb.map((value) => {
    const c = value / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
}

/**
 * The WCAG contrast ratio between two colours, from 1 to 21, or null for a colour it cannot
 * read. 4.5 is the threshold for body text and 3 for controls and large text.
 * @param {string} a
 * @param {string} b
 * @returns {number | null}
 */
export function contrast(a, b) {
  const la = luminance(a);
  const lb = luminance(b);
  if (la === null || lb === null) return null;
  const lighter = Math.max(la, lb);
  const darker = Math.min(la, lb);
  return (lighter + 0.05) / (darker + 0.05);
}

/**
 * Black or white, whichever reads better on the given background. The same rule the design
 * crate uses when it picks `on_accent`.
 * @param {string} bg
 * @returns {string}
 */
export function readableOn(bg) {
  const black = contrast(bg, "#000000");
  const white = contrast(bg, "#ffffff");
  if (black === null || white === null) return "#000000";
  return black >= white ? "#000000" : "#ffffff";
}

/**
 * Two colours mixed, `amount` being the share of the second one.
 * @param {string} from
 * @param {string} to
 * @param {number} amount
 * @returns {string | null}
 */
export function mix(from, to, amount) {
  const a = channels(from);
  const b = channels(to);
  if (!a || !b) return null;
  const parts = a.map((value, i) => Math.round(value + (b[i] - value) * amount));
  return "#" + parts.map((v) => v.toString(16).padStart(2, "0")).join("");
}

/** Text needs this much contrast against its background. */
export const TEXT_CONTRAST = 4.5;

/**
 * The accent to actually draw on a background: unchanged when it already reaches 4.5:1, and
 * otherwise the nearest mix toward black or white that does. The accent presets are tuned for
 * the dark themes, so a preset on a light background comes back darker rather than unreadable.
 * @param {string} hex
 * @param {string} bg
 * @returns {{ hex: string; changed: boolean }}
 */
export function fitAccent(hex, bg) {
  const start = parseHex(hex);
  if (!start) return { hex: "#000000", changed: false };
  const ratio = contrast(start, bg);
  if (ratio === null || ratio >= TEXT_CONTRAST) return { hex: start, changed: false };
  const target = readableOn(bg);
  let low = 0;
  let high = 1;
  for (let step = 0; step < 20; step += 1) {
    const middle = (low + high) / 2;
    const ratioAt = contrast(mix(start, target, middle) ?? start, bg);
    if (ratioAt !== null && ratioAt >= TEXT_CONTRAST) high = middle;
    else low = middle;
  }
  return { hex: mix(start, target, high) ?? start, changed: true };
}
