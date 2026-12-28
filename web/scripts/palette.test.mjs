import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { ACCENTS, SHAPES, TEXT_CONTRAST, THEMES, channels, contrast, fitAccent, luminance, mix, parseHex, readableOn } from "../src/lib/palette.js";

const tokens = JSON.parse(readFileSync(new URL("../../design/tokens.json", import.meta.url), "utf8"));

test("the accent, theme and shape lists match the tokens file", () => {
  assert.deepEqual(
    ACCENTS.map((a) => a.name),
    Object.keys(tokens.accents),
  );
  for (const accent of ACCENTS) {
    assert.equal(accent.hex.toLowerCase(), tokens.accents[accent.name].toLowerCase(), accent.name);
  }
  assert.deepEqual([...THEMES].sort(), Object.keys(tokens.themes).sort());
  assert.deepEqual([...SHAPES].sort(), Object.keys(tokens.shapes).sort());
});

test("hex text is normalised, and anything else is refused", () => {
  assert.equal(parseHex("#8FB4E8"), "#8fb4e8");
  assert.equal(parseHex("8fb4e8"), "#8fb4e8");
  assert.equal(parseHex("#abc"), "#aabbcc");
  assert.equal(parseHex("  #ABCDEF "), "#abcdef");
  assert.equal(parseHex("#abcd"), null);
  assert.equal(parseHex("blue"), null);
  assert.equal(parseHex("#gggggg"), null);
  assert.equal(parseHex(""), null);
});

test("channels split a colour into its three parts", () => {
  assert.deepEqual(channels("#000000"), [0, 0, 0]);
  assert.deepEqual(channels("#ffffff"), [255, 255, 255]);
  assert.deepEqual(channels("#8fb4e8"), [0x8f, 0xb4, 0xe8]);
  assert.equal(channels("nope"), null);
});

test("luminance runs from black to white", () => {
  assert.equal(luminance("#000000"), 0);
  assert.equal(luminance("#ffffff"), 1);
  const mid = luminance("#808080");
  assert.ok(mid !== null && mid > 0.2 && mid < 0.25, String(mid));
  assert.equal(luminance("nope"), null);
});

test("contrast is 21 to 1 for black on white and 1 for a colour against itself", () => {
  assert.equal(contrast("#000000", "#ffffff"), 21);
  assert.equal(contrast("#ffffff", "#000000"), 21);
  assert.equal(contrast("#8fb4e8", "#8fb4e8"), 1);
  assert.equal(contrast("nope", "#ffffff"), null);
});

test("every built-in accent is drawn unchanged on the themes it ships for", () => {
  for (const theme of ["dark", "amoled", "contrast"]) {
    for (const accent of ACCENTS) {
      const fitted = fitAccent(accent.hex, tokens.themes[theme].bg);
      assert.equal(fitted.changed, false, `${theme}/${accent.name}`);
    }
  }
});

test("an accent that is too faint is mixed toward black or white until it reads", () => {
  for (const [theme, colors] of Object.entries(tokens.themes)) {
    for (const accent of ACCENTS) {
      const fitted = fitAccent(accent.hex, colors.bg);
      const ratio = contrast(fitted.hex, colors.bg);
      assert.ok(ratio !== null && ratio >= TEXT_CONTRAST, `${theme}/${accent.name} was ${ratio}`);
    }
  }
  assert.deepEqual(fitAccent("not a colour", "#111110"), { hex: "#000000", changed: false });
});

test("mixing walks from one colour to the other", () => {
  assert.equal(mix("#000000", "#ffffff", 0), "#000000");
  assert.equal(mix("#000000", "#ffffff", 1), "#ffffff");
  assert.equal(mix("#000000", "#ffffff", 0.5), "#808080");
  assert.equal(mix("nope", "#ffffff", 0.5), null);
});

test("black or white is picked by which one reads better", () => {
  assert.equal(readableOn("#ffffff"), "#000000");
  assert.equal(readableOn("#000000"), "#ffffff");
  assert.equal(readableOn("#8fb4e8"), "#000000");
  assert.equal(readableOn("nope"), "#000000");
});
