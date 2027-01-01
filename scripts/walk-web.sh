#!/bin/sh
# Builds the web client from this tree and takes a frame of it in a headless browser.
#
# The bundle is built with the /app/ base path the deployed site uses, so it is served through
# web/scripts/serve-dist.mjs, which answers only the paths production would answer. A frame from this
# script is a picture of this tree, not of the deployed site, and it should be described that way
# wherever it is used: it says nothing about what is live until the same change is released.
#
# Usage: sh scripts/walk-web.sh OUT.png [WIDTHxHEIGHT] [PATH]
set -eu
cd "$(dirname "$0")/.." || exit 1

out=${1:?usage: walk-web.sh OUT.png [WIDTHxHEIGHT] [PATH]}
size=${2:-1100x800}
page=${3:-/app/}
port=${KOKOFEED_WEB_PORT:-5299}
playwright=${KOKOFEED_PLAYWRIGHT:-/data/home/node_modules/playwright-core/index.js}
chromium=${KOKOFEED_CHROMIUM:-/usr/bin/chromium}

# wasm-bindgen is a cargo install rather than something npm brings, so it is found where cargo puts
# it instead of being assumed to be on the path.
PATH="$HOME/.cargo/bin:/data/home/.cargo/bin:$PATH"
export PATH

(cd web && sh scripts/build-wasm.sh)
(cd web && npm run build)

node web/scripts/serve-dist.mjs "$port" >/tmp/kokofeed-walk-serve.log 2>&1 &
serve=$!
trap 'kill $serve 2>/dev/null || true' EXIT INT TERM
sleep 2

node --input-type=module - "$out" "$size" "http://127.0.0.1:$port$page" "$playwright" "$chromium" <<'JS'
const [out, size, url, playwrightPath, chromiumPath] = process.argv.slice(2);
const [width, height] = size.split("x").map(Number);
const { createRequire } = await import("node:module");
const require = createRequire(import.meta.url);
const { chromium } = require(playwrightPath);
const browser = await chromium.launch({ headless: true, executablePath: chromiumPath, args: ["--no-sandbox"] });
const context = await browser.newContext({ viewport: { width, height } });
const page = await context.newPage();
const problems = [];
page.on("console", (m) => {
    if (m.type() === "error") problems.push(m.text().slice(0, 200));
});
page.on("pageerror", (e) => problems.push(`pageerror: ${String(e).slice(0, 200)}`));
await page.goto(url, { waitUntil: "load", timeout: 30000 });
await page.waitForTimeout(3000);
await page.screenshot({ path: out });
console.log(`frame: ${out} at ${width}x${height}`);
console.log(`console errors: ${problems.length === 0 ? "none" : problems.join(" | ")}`);
await browser.close();
JS
