import test from "node:test";
import assert from "node:assert/strict";
import { themeFileName, themeName, themeSettings, themeVars } from "../src/lib/theme-file.js";

const theme = {
  version: 1,
  name: "Night garden",
  colors: {
    bg: "#101010",
    surface: "#1a1a1a",
    ink: "#f0f0f0",
    ink2: "#9a9a9a",
    line: "#ffffff14",
    accent: "#b897d8",
    on_accent: "#000000",
    danger: "#ff0000",
  },
  radii: { sm: 2, md: 4, lg: 8, row: 3 },
};

test("every colour the file carries becomes a variable", () => {
  const vars = new Map(themeVars(theme));
  assert.equal(vars.get("--bg"), "#101010");
  assert.equal(vars.get("--ink"), "#f0f0f0");
  assert.equal(vars.get("--accent"), "#b897d8");
  assert.equal(vars.get("--on-accent"), "#000000");
});

test("the corner radii become pixel variables", () => {
  const vars = new Map(themeVars(theme));
  assert.equal(vars.get("--radius-sm"), "2px");
  assert.equal(vars.get("--radius-row"), "3px");
});

test("a colour that is not a hex value is left out, not passed through", () => {
  const vars = new Map(themeVars({ colors: { bg: "red", ink: "#12345" } }));
  assert.equal(vars.has("--bg"), false);
  assert.equal(vars.has("--ink"), false);
});

test("a radius out of range is left out", () => {
  const vars = new Map(themeVars({ radii: { sm: 900 } }));
  assert.equal(vars.has("--radius-sm"), false);
});

test("a file with no colours changes nothing", () => {
  assert.deepEqual(themeVars({}), []);
  assert.deepEqual(themeVars(null), []);
});

test("the name falls back and the file name is made safe", () => {
  assert.equal(themeName({}), "Imported theme");
  assert.equal(themeName({ name: "  " }), "Imported theme");
  assert.equal(themeName(theme), "Night garden");
  assert.equal(themeFileName(theme), "night-garden.kokotheme.json");
  assert.equal(themeFileName({}), "imported-theme.kokotheme.json");
});

test("a theme file's font scale, shapes, counts, density and motion are read", () => {
  const settings = themeSettings({
    font_scale: 1.2,
    avatar_shape: "square",
    media_shape: "square",
    density: "comfortable",
    show_counts: false,
    motion: "reduced",
  });
  const vars = new Map(settings.vars);
  assert.equal(vars.get("--font-scale"), "1.2");
  assert.equal(vars.get("--avatar-radius"), "0");
  assert.equal(vars.get("--media-radius"), "0");
  assert.deepEqual(settings.data, { density: "comfortable", counts: "off", motion: "reduced" });
});

test("a theme file's font and line height reach the page", () => {
  const vars = new Map(
    themeSettings({ font: { kind: "system" }, line_height: 1.6 }).vars,
  );
  assert.match(vars.get("--font"), /system-ui/);
  assert.equal(vars.get("--line-height"), "1.6");
});

test("a font the page cannot draw and an out of range line height are left alone", () => {
  const vars = new Map(
    themeSettings({ font: { kind: "custom", id: "mine" }, line_height: 3 }).vars,
  );
  assert.equal(vars.has("--font"), false);
  assert.equal(vars.has("--line-height"), false);
  assert.match(new Map(themeSettings({ font: "paper_mono" }).vars).get("--font"), /Paper Mono/);
});

test("values outside the schema's range are ignored", () => {
  const settings = themeSettings({ font_scale: 4, density: "airy", motion: "slow" });
  assert.equal(new Map(settings.vars).has("--font-scale"), false);
  assert.deepEqual(settings.data, {});
});

test("a circle avatar and rounded media use the theme's own corner radius", () => {
  const vars = new Map(themeSettings({ avatar_shape: "circle", media_shape: "rounded" }).vars);
  assert.equal(vars.get("--avatar-radius"), "50%");
  assert.equal(vars.get("--media-radius"), "var(--radius-md)");
});
