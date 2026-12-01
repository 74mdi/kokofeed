import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { themeCss } from "./theme.mjs";

const tokens = JSON.parse(readFileSync(new URL("../../design/tokens.json", import.meta.url), "utf8"));

test("every theme in the tokens file gets a block", () => {
  const css = themeCss(tokens);
  for (const name of Object.keys(tokens.themes)) {
    assert.ok(css.includes(`data-theme="${name}"`), name);
  }
});

test("the dark theme is the default and light follows the system", () => {
  const css = themeCss(tokens);
  assert.match(css, /--bg: #111110/);
  assert.match(css, /prefers-color-scheme: light/);
});

test("camelCase token names become kebab-case variables", () => {
  assert.match(themeCss(tokens), /--on-accent:/);
});
