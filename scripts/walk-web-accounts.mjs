// Signs two fixture accounts into the web client through the real OAuth flow and photographs the
// page acting as each one, so an account switch can be shown by what appears in the other account's
// own view rather than only by what the first one stopped showing.
//
// It drives the build that scripts/walk-web.sh serves (web/dist through web/scripts/serve-dist.mjs),
// so run that first, or start the server yourself:
//
//   sh scripts/walk-web.sh /tmp/ignore.png          # builds and serves, then exits
//   node web/scripts/serve-dist.mjs 5299 &          # or serve what is already built
//   node scripts/walk-web-accounts.mjs http://127.0.0.1:5299/app/
//
// A frame from this is a picture of this tree, not of the deployed site. The fixture it drives is
// described in /data/home/kf/gts/README.md, including the fact that editing its database does not
// reach the page until the server restarts.
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const require = createRequire(import.meta.url);
const { chromium } = require(process.env.KOKOFEED_PLAYWRIGHT ?? "/data/home/node_modules/playwright-core/index.js");

const base = process.argv[2] ?? "http://127.0.0.1:5299/app/";
const koko = {
    user: readFileSync(process.env.KOKOFEED_FIXTURE_USER_FILE ?? "/data/home/.kf/gts-user", "utf8").trim(),
    pass: readFileSync(process.env.KOKOFEED_FIXTURE_PASS_FILE ?? "/data/home/.kf/gts-pass", "utf8").trim(),
};
const ana = {
    user: "ana@example.org",
    pass: readFileSync(process.env.KOKOFEED_FIXTURE_ANA_PASS_FILE ?? "/data/home/kf/gts/ana.pw", "utf8").trim(),
};

const browser = await chromium.launch({
    headless: true,
    executablePath: process.env.KOKOFEED_CHROMIUM ?? "/usr/bin/chromium",
    // The fixture is a private address with its own CA. This is the browser being told to accept
    // that certificate for this walk, not the client skipping a check.
    args: ["--no-sandbox", "--ignore-certificate-errors"],
});
const context = await browser.newContext({ viewport: { width: 1100, height: 900 } });
const page = await context.newPage();
const problems = [];
page.on("pageerror", (e) => problems.push(`pageerror: ${String(e).slice(0, 160)}`));
page.on("console", (m) => {
    if (m.type() === "error") problems.push(m.text().slice(0, 160));
});

await page.goto(base, { waitUntil: "load", timeout: 30000 });
await page.waitForTimeout(3000);

async function signIn(who) {
    await page.getByRole("button", { name: "Mastodon", exact: true }).click().catch(() => {});
    await page.waitForTimeout(600);
    const field = page.locator('main input[type="text"], main input:not([type])').first();
    await field.fill("172.16.0.2:8443");
    await page.getByRole("button", { name: /Continue/ }).click();
    await page.waitForTimeout(5000);
    const user = page.locator('input[name="username"]').first();
    if (await user.count()) {
        await user.fill(who.user);
        await page.locator('input[name="password"]').first().fill(who.pass);
        await page.getByRole("button", { name: /sign in|log in/i }).first().click();
        await page.waitForTimeout(3500);
    }
    const allow = page.getByRole("button", { name: /allow|authorize|approve/i }).first();
    if (await allow.count()) {
        await allow.click().catch(() => {});
    }
    await page.waitForTimeout(5000);
}

await signIn(koko);
await page.waitForTimeout(3000);
await page.screenshot({ path: "/tmp/acct-1-koko.png" });

await page.getByRole("button", { name: "+ account" }).click().catch(async () => {
    await page.locator(".chip.add").click().catch(() => {});
});
await page.waitForTimeout(1500);
await signIn(ana);
await page.waitForTimeout(3000);

await page.getByRole("button", { name: "Act as ana@172.16.0.2" }).click();
await page.waitForTimeout(4000);
await page.screenshot({ path: "/tmp/acct-2-ana-active.png" });

await page.getByRole("button", { name: "Act as koko@172.16.0.2" }).click();
await page.waitForTimeout(4000);
await page.screenshot({ path: "/tmp/acct-3-koko-active.png" });

const chips = await page.locator(".accounts .chip .pick").allTextContents().catch(() => []);
console.log("chips:", chips.join(" | "));
console.log("acting as:", await page.locator("p.acting").first().textContent().catch(() => "none"));
console.log("console errors:", problems.length ? problems.join(" | ") : "none");
await browser.close();
