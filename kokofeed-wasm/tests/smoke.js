// Live check of the wasm build in Node. Build first, then:
//   wasm-bindgen --target nodejs --out-dir out target/wasm32-unknown-unknown/release/kokofeed_wasm.wasm
//   node kokofeed-wasm/tests/smoke.js out/kokofeed_wasm.js
const k = require(require("path").resolve(process.argv[2]));
(async () => {
  console.log("core", k.core_version());
  console.log(await k.resolveIdentity("bsky.app"));
  console.log(await k.resolveIdentity("@Jay.Bsky.Team"));
  const m = JSON.parse(await k.inspectInstance("mastodon.social"));
  console.log(m.domain, m.software, m.version, "max_chars", m.capabilities.max_chars, "quotes", m.capabilities.quotes);
  try { await k.inspectInstance("localhost"); } catch (e) { console.log("local ->", String(e)); }
  const login = JSON.parse(await k.beginBlueskyLogin("bsky.app", "https://kokofeed.pages.dev/oauth/client-metadata-web.json", "https://kokofeed.pages.dev/app/oauth/callback"));
  console.log("login url", login.url.slice(0, 60), "| state", login.pending.state.length, "| seed", login.dpopSeed.length);
  const ml = JSON.parse(await k.beginMastodonLogin("mastodon.social", "https://kokofeed.pages.dev/app/oauth/callback", "https://kokofeed.pages.dev"));
  console.log("mastodon login url", ml.url.slice(0, 50), "| app registered", ml.clientId.length > 10, "| verifier", ml.verifier.length);
  const app = new k.Kokofeed("", "https://kokofeed.pages.dev/oauth/client-metadata-web.json", "https://kokofeed.pages.dev/app/oauth/callback");
  console.log("accounts", app.accounts(), "| dump", app.dump());
  try { await app.feed("acct-none", '{"kind":"home"}'); } catch (e) { console.log("feed without account ->", String(e)); }
  try { await app.interact("acct-none", "{}", "like"); } catch (e) { console.log("bad post ->", String(e).slice(0, 60)); }
  const again = new k.Kokofeed(app.dump(), "x", "y");
  console.log("reload ok", again.accounts());
  try { await k.resolveIdentity("not a handle"); } catch (e) { console.log("bad input ->", String(e)); }
  try { await k.resolveIdentity("nobody-here-9f3a2.bsky.social"); } catch (e) { console.log("unknown ->", String(e)); }
})().catch(e => { console.error("FAILED", e); process.exit(1); });
