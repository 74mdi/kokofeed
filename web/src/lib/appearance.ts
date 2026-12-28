// How the app looks: which built-in theme, an accent of the reader's own, and how round the
// corners are. Saved with the rest of the settings and applied as CSS variables, so
// scripts/theme.mjs keeps owning every value it already sets.

import { fitAccent, parseHex, readableOn, SHAPES, THEMES } from "./palette";
import { loadSetting, saveSetting } from "./vault";

export type Appearance = { theme: string; accent: string; shape: string };

/** Dark theme, the theme's own accent, sharp corners: what the tokens file sets. */
export const DEFAULT_APPEARANCE: Appearance = { theme: "dark", accent: "", shape: "sharp" };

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
  };
}

export function serializeAppearance(a: Appearance): string {
  return JSON.stringify({ theme: a.theme, accent: a.accent, shape: a.shape });
}

/** Sets the theme, shape and accent on the document. An empty accent means the theme's own. */
export function applyAppearance(a: Appearance): void {
  const root = document.documentElement;
  root.dataset.theme = a.theme;
  root.dataset.shape = a.shape;
  if (a.accent) {
    const drawn = fitAccent(a.accent, background()).hex;
    root.style.setProperty("--accent", drawn);
    root.style.setProperty("--on-accent", readableOn(drawn));
  } else {
    root.style.removeProperty("--accent");
    root.style.removeProperty("--on-accent");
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
