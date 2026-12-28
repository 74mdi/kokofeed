import test from "node:test";
import assert from "node:assert/strict";
import { themeFileName, themeName, themeVars } from "../src/lib/theme-file.js";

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
