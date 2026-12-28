// Renders blocks of known colour and screenshots them, so a capture path can be checked against
// values it cannot argue with. Needs playwright-core and a chromium binary; it is a build host tool,
// not a CI step. Pair it with scripts/check-capture.py, which reads the pixels back.
import pkg from "playwright-core";
const { chromium } = pkg;

const colours = [
  ["#000000", 0, 0, 0],
  ["#ffffff", 255, 255, 255],
  ["#ff0000", 255, 0, 0],
  ["#00ff00", 0, 255, 0],
  ["#0000ff", 0, 0, 255],
  ["#123456", 18, 52, 86],
  ["#c8c8ff", 200, 200, 255],
];
const blocks = colours
  .map(
    ([hex], i) =>
      `<div style="position:absolute;left:${(i % 4) * 200}px;top:${Math.floor(i / 4) * 200}px;width:200px;height:200px;background:${hex}"></div>`,
  )
  .join("");
const html = `<!doctype html><meta charset="utf-8"><style>html,body{margin:0;padding:0;background:#000}</style>${blocks}`;

const out = process.argv[2] ?? "/tmp/known.png";
const browser = await chromium.launch({
  headless: true,
  executablePath: process.env.CHROMIUM ?? "/usr/bin/chromium",
  args: ["--no-sandbox"],
});
const page = await (await browser.newContext({ viewport: { width: 800, height: 400 }, deviceScaleFactor: 1 })).newPage();
await page.setContent(html);
await page.waitForTimeout(300);
await page.screenshot({ path: out });
await browser.close();
console.log(out);
