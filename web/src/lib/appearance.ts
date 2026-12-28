// How the app looks: which built-in theme, an accent of the reader's own, and how round the
// corners are. Saved with the rest of the settings and applied as CSS variables, so
// scripts/theme.mjs keeps owning every value it already sets.

import { fitAccent, parseHex, readableOn, SHAPES, THEMES } from "./palette";
import { fontStack, themeSettings } from "./theme-file";
import { loadSetting, saveSetting } from "./vault";

export type Appearance = {
  theme: string;
  accent: string;
  shape: string;
  /** An imported theme file, as the core answered it, or an empty string for none. */
  custom: string;
  /** The font the panel picked, or empty to leave the theme's. */
  font: string;
  /** The text scale the panel picked, or 0 to leave the theme's. */
  scale: number;
  /** The line height the panel picked, or 0 to leave the theme's. */
  lineHeight: number;
  /** The spacing the panel picked, or empty to leave the theme's. */
  density: string;
};

/** The font choices the panel offers, as the schema names them. */
export const FONTS = ["paper_mono", "system", "system_mono"];

/** The spacing choices the panel offers. */
export const DENSITIES = ["compact", "comfortable"];

/** Dark theme, the theme's own accent, sharp corners: what the tokens file sets. */
export const DEFAULT_APPEARANCE: Appearance = {
  theme: "dark",
  accent: "",
  shape: "sharp",
  custom: "",
  font: "paper_mono",
  scale: 1,
  lineHeight: 1.5,
  density: "comfortable",
};

function known(value: unknown, list: string[]): boolean {
  return typeof value === "string" && list.includes(value);
}

/**
 * Reads a saved appearance. Anything missing or unrecognised falls back to the default, so a
 * setting written by an older build still loads.
 */
export function parseAppearance(raw: string | undefined): Appearance {
  if (!raw) return { ...DEFAULT_APPEARANCE };
  let saved: Partial<Record<keyof Appearance, unknown>>;
  try {
    saved = JSON.parse(raw) as Partial<Record<keyof Appearance, unknown>>;
  } catch {
    return { ...DEFAULT_APPEARANCE };
  }
  const accent = typeof saved.accent === "string" ? parseHex(saved.accent) : null;
  return {
    theme: known(saved.theme, THEMES) ? (saved.theme as string) : DEFAULT_APPEARANCE.theme,
    accent: accent ?? "",
    shape: known(saved.shape, SHAPES) ? (saved.shape as string) : DEFAULT_APPEARANCE.shape,
    custom: typeof saved.custom === "string" ? saved.custom : "",
    font: known(saved.font, FONTS) ? (saved.font as string) : DEFAULT_APPEARANCE.font,
    scale: typeof saved.scale === "number" && saved.scale >= 0.8 && saved.scale <= 1.6
      ? saved.scale
      : DEFAULT_APPEARANCE.scale,
    lineHeight: typeof saved.lineHeight === "number" && saved.lineHeight >= 1 && saved.lineHeight <= 2
      ? saved.lineHeight
      : DEFAULT_APPEARANCE.lineHeight,
    density: known(saved.density, DENSITIES) ? (saved.density as string) : DEFAULT_APPEARANCE.density,
  };
}

export function serializeAppearance(a: Appearance): string {
  return JSON.stringify({
    theme: a.theme,
    accent: a.accent,
    shape: a.shape,
    custom: a.custom,
    font: a.font,
    scale: a.scale,
    lineHeight: a.lineHeight,
    density: a.density,
  });
}

/** The variables this module sets inline, so a change clears what the last look set. */
const MANAGED = ["--accent", "--on-accent"];

/** The data switches a theme file can set, cleared before each look is applied. */
const SWITCHES = ["density", "counts", "motion"];

function clear(root: HTMLElement): void {
  for (const name of MANAGED.splice(0)) root.style.removeProperty(name);
  for (const key of SWITCHES) delete root.dataset[key];
}

function put(root: HTMLElement, name: string, value: string): void {
  root.style.setProperty(name, value);
  if (!MANAGED.includes(name)) MANAGED.push(name);
}

/**
 * Sets the theme, shape and accent on the document. An empty accent means the theme's own, and
 * an imported theme file overrides whatever the three controls picked.
 */
export function applyAppearance(a: Appearance): void {
  const root = document.documentElement;
  clear(root);
  root.dataset.theme = a.theme;
  root.dataset.shape = a.shape;
  if (a.accent) {
    const drawn = fitAccent(a.accent, background()).hex;
    put(root, "--accent", drawn);
    put(root, "--on-accent", readableOn(drawn));
  }
  const stack = a.font ? fontStack({ kind: a.font }) : null;
  if (stack) put(root, "--font", stack);
  if (a.scale > 0) put(root, "--font-scale", String(a.scale));
  if (a.lineHeight > 0) put(root, "--line-height", String(a.lineHeight));
  if (a.density) root.dataset.density = a.density;
  if (a.custom) {
    try {
      const settings = themeSettings(JSON.parse(a.custom));
      for (const [name, value] of settings.vars) put(root, name, value);
      for (const [key, value] of Object.entries(settings.data)) root.dataset[key] = value;
    } catch {
      // A saved file that will not parse changes nothing; the three controls still apply.
    }
  }
  const bg = getComputedStyle(root).getPropertyValue("--bg").trim();
  const meta = document.querySelector('meta[name="theme-color"]');
  if (meta && bg) meta.setAttribute("content", bg);
}

/** The background the accent will sit on, read after the theme is applied. */
function background(): string {
  return getComputedStyle(document.documentElement).getPropertyValue("--bg").trim();
}

/**
 * A sentence for the reader when the accent had to move to stay readable on the current
 * background, or an empty string when it is drawn as picked. The design crate uses the same
 * 4.5 threshold for text.
 */
export function accentNote(a: Appearance): string {
  if (!a.accent) return "";
  const fitted = fitAccent(a.accent, background());
  if (!fitted.changed) return "";
  return `Drawn as ${fitted.hex} so links keep 4.5:1 on this background.`;
}

/** The saved appearance, falling back to the plain theme setting older builds wrote. */
export async function loadAppearance(): Promise<Appearance> {
  const saved = await loadSetting("appearance");
  if (saved) return parseAppearance(saved);
  const legacy = await loadSetting("theme");
  if (legacy) return { ...DEFAULT_APPEARANCE, theme: known(legacy, THEMES) ? legacy : DEFAULT_APPEARANCE.theme };
  return { ...DEFAULT_APPEARANCE };
}

export async function saveAppearance(a: Appearance): Promise<void> {
  await saveSetting("appearance", serializeAppearance(a));
}
