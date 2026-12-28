// Reads a theme file (the `.kokotheme.json` the design crate writes) into the CSS variables the
// app draws with. The file is checked by the Rust core first; this only maps what it answered.

/** The colour keys a theme file carries, in the order the app sets them. */
const COLORS = [
  "bg",
  "surface",
  "surface2",
  "highlight",
  "ink",
  "ink2",
  "ink3",
  "line",
  "accent",
  "on_accent",
  "ok",
  "warn",
  "danger",
  "mention",
  "scrim",
];

const RADII = [
  ["sm", "--radius-sm"],
  ["md", "--radius-md"],
  ["lg", "--radius-lg"],
  ["row", "--radius-row"],
];

const HEX = /^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$/;

/**
 * The variables a theme file sets, as name and value pairs. Anything missing or unreadable is
 * left out, so a partial file changes only what it names.
 * @param {any} theme
 * @returns {[string, string][]}
 */
export function themeVars(theme) {
  const pairs = [];
  const colors = theme?.colors;
  if (!colors || typeof colors !== "object") return pairs;
  for (const key of COLORS) {
    const value = colors[key];
    if (typeof value === "string" && HEX.test(value)) {
      pairs.push([key === "on_accent" ? "--on-accent" : `--${key}`, value]);
    }
  }
  const radii = theme?.radii;
  if (radii && typeof radii === "object") {
    for (const [key, name] of RADII) {
      const value = radii[key];
      if (Number.isInteger(value) && value >= 0 && value <= 48) {
        pairs.push([name, `${value}px`]);
      }
    }
  }
  return pairs;
}

/**
 * A name for the file, for the download and the button that removes it.
 * @param {any} theme
 * @returns {string}
 */
export function themeName(theme) {
  const name = typeof theme?.name === "string" ? theme.name.trim() : "";
  return name === "" ? "Imported theme" : name.slice(0, 40);
}

/**
 * A file name for the export, from the theme's own name.
 * @param {any} theme
 * @returns {string}
 */
export function themeFileName(theme) {
  const slug = themeName(theme)
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return `${slug === "" ? "kokofeed" : slug}.kokotheme.json`;
}

/**
 * Everything a theme file asks for that the page can draw: the CSS variables to set and the
 * data attributes that switch a behaviour. Fields the page has no switch for are left out.
 * @param {any} theme
 * @returns {{ vars: [string, string][], data: Record<string, string> }}
 */
/**
 * The CSS font stack for a theme's font choice, or null for one the page cannot draw yet.
 * @param {any} font
 * @returns {string | null}
 */
export function fontStack(font) {
  const kind = String((typeof font === "string" ? font : font?.kind) ?? "").toLowerCase();
  if (kind === "paper_mono") {
    return '"Paper Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  }
  if (kind === "system") {
    return 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif';
  }
  if (kind === "system_mono") {
    return 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace';
  }
  return null;
}

export function themeSettings(theme) {
  const vars = themeVars(theme);
  const data = {};

  const scale = theme?.font_scale;
  if (typeof scale === "number" && scale >= 0.8 && scale <= 1.6) {
    vars.push(["--font-scale", String(scale)]);
  }

  const avatar = String(theme?.avatar_shape ?? "").toLowerCase();
  if (avatar === "circle") vars.push(["--avatar-radius", "50%"]);
  else if (avatar === "square") vars.push(["--avatar-radius", "0"]);
  else if (avatar === "rounded") vars.push(["--avatar-radius", "var(--radius-md)"]);

  const media = String(theme?.media_shape ?? "").toLowerCase();
  if (media === "square") vars.push(["--media-radius", "0"]);
  else if (media === "rounded") vars.push(["--media-radius", "var(--radius-md)"]);

  const font = fontStack(theme?.font);
  if (font) vars.push(["--font", font]);

  const lineHeight = Number(theme?.line_height);
  if (Number.isFinite(lineHeight) && lineHeight >= 1 && lineHeight <= 2) {
    vars.push(["--line-height", String(lineHeight)]);
  }

  const density = String(theme?.density ?? "").toLowerCase();
  if (density === "compact" || density === "comfortable") {
    data.density = density;
  }
  if (typeof theme?.show_counts === "boolean") {
    data.counts = theme.show_counts ? "on" : "off";
  }
  const motion = String(theme?.motion ?? "").toLowerCase();
  if (motion === "reduced" || motion === "full") {
    data.motion = motion;
  }
  return { vars, data };
}
