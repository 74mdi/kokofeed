# Progress

Honest status. Items are marked **tested**, **compile-only** or **untested**.

## Phase 0: repo, CI, site

- [x] Public repo, fresh history, MIT licence.
- [x] `kokofeed-model` with the brand constants. Tested (`cargo test`).
- [x] CI: fmt, clippy with unwrap/expect/panic denied, tests, gitleaks, metadata check.
- [x] Cloudflare Pages site live at https://kokofeed.pages.dev, deployed by hand with wrangler. Checked with `scripts/check-metadata.py https://kokofeed.pages.dev`: `/oauth/client-metadata-web.json` returns 200, `application/json`, no redirects, and passes the atproto field rules. Tested against the live site on 2026-12-01.
- [ ] Deploy from CI on tag (needs the release workflow, phase 7).
- Not yet verified: that a real Bluesky server accepts this client_id. That needs the OAuth code from phase 3.

## Phase 1: model, design, store

- [x] `kokofeed-design`: theme schema v1, validation, presets from `design/tokens.json`, accents, WCAG contrast warnings, `.kokotheme.json` and share string import/export, font file checks. 20 unit tests pass (**tested**, run locally and in CI). Nothing renders it yet.
- [x] `kokofeed-model`: accounts, profiles, posts, media, polls, quotes, notifications, feeds, threads, capabilities, rich text tree, `link_domain`. 8 unit tests pass (**tested**). No network mapping yet; that arrives with the protocol crates.
- [x] `kokofeed-store`: accounts, timeline cache with cursors and scroll restore, FTS5 search, drafts, idempotent outbox with retry limit and crash recovery. 12 tests pass (**tested**), including reopen and newer-schema refusal. No memory or leak check yet.

## Phase 2 (in progress): networking and Mastodon

- [x] `kokofeed-http`: transport trait, retrying client, rate-limit handling, public-address checks. 15 tests against a scripted fake transport (**tested**). The reqwest transport (rustls, DNS filter, size and redirect limits) has 2 unit tests plus 1 live test against bsky.social and a rebinding name, run by hand (**tested**, live test not in CI). Android certificate-verifier setup is **untested**.
- [x] `kokofeed-mastodon` (code complete, **never run against a live account**): instance detection (v2 with v1 fallback, software and capability flags, PKCE confirmation) done, 10 tests against recorded mastodon.social and GoToSocial fixtures (**tested**). OAuth (app registration, PKCE S256, state check, token, revoke) done, 8 more tests (18 total, **tested** against scripted responses, not yet against a live server). HTML to rich text parser done (hand-written tolerant tokenizer, http(s) links only, scripts and handlers dropped, custom emoji, quote depth cap), 12 more tests including a seeded random-markup run and every prefix of a real post (30 total, **tested**, not a coverage-guided fuzzer). Status, account and poll mapping to the model plus Link-header cursors done, against four recorded mastodon.social statuses (reply, boost, native quote, link card): 39 tests total (**tested**). Authenticated REST client done: verify credentials, all timeline kinds with cursors, status, thread tree, like, boost, bookmark, delete, publish with idempotency key (polls, warnings, replies), edit, vote, notifications. 48 tests total against a scripted transport (**tested**, no live server and no live account yet). Search, people lookup, follow, mute, block, thread mute, report and lists done (53 tests total, **tested** against scripted responses). Media upload (multipart with alt text, processing poll) and scheduled posts done (57 tests total, **tested** against scripted responses; never run against a real server). Web Push is done: P-256 keys, aes128gcm decryption checked against the RFC 8291 example message (plus multi-record round trips and truncation/tamper cases), and subscription calls. Streaming URL building and event parsing are done; the WebSocket itself comes with the platform layer. 67 tests total (**tested** against scripted responses and recorded fixtures). The multi-record test uses a sender written inside the test, so only the single-record case is checked against an outside vector.

## Phase 3 (in progress): AT Protocol

- [ ] `kokofeed-atproto` (**never run against a live Bluesky account**, 60 tests against scripted responses and recorded bsky.app fixtures, **tested** that way only):
  - Identity: handle validation, handle to DID over HTTPS with the public Bluesky resolver as fallback, DID documents for did:plc and did:web, PDS extraction with a public-https check, handle verified both ways. DNS TXT lookups are not done (the transport has no DNS).
  - Authorization server discovery with the profile checks (PAR, S256, ES256 DPoP, iss parameter, client metadata documents).
  - DPoP: ES256 proofs, the RFC 9449 example proof verifies against its embedded key.
  - OAuth: PAR, PKCE S256, state and iss checks, nonce retry, token exchange with account check, rotating refresh, revoke.
  - XRPC: proofs bound to the token (ath), server nonces, one shared refresh for calls made together, rotated tokens handed to a save callback before use.
  - Mapping from recorded bsky.app feed and thread answers: posts, reposts, quotes, images, video, link cards, facets by byte offset, replies, threads with hidden-branch markers.
  - Calls: timeline, custom feed, list feed, author feed, likes, thread, profile, search, notifications with their posts, like, repost, follow, block, mute and the undo calls, posts with facets, mentions, images, replies and quotes, delete.
  - Native client metadata for desktop, android and ios added to the site (**not yet deployed or checked live**).
  - **Not done:** saved feed lists, moderation labeler subscriptions, drafts sync, video upload, link-card preview on compose, a real login against a live server.

## Phase 4 (in progress): core and web client

- [x] `kokofeed-core` (**tested** with scripted transports, never run against live accounts): `SecretStore` trait with an in-memory implementation, `AccountBook` that keeps accounts and credentials only in the secret store (debug output hides tokens), `merge_home` that merges accounts newest first without gaps and collapses duplicates, and `Hub`, which fetches any feed for any account over one shared transport, refreshes and saves Bluesky sessions, marks ended sessions expired, merges every active account's home feed with per-account failures reported, and does like, unlike, boost and unboost on both networks. 15 tests. Account fetches run one after another for now. A failed save of rotated Bluesky tokens is reported, but the hub builds a fresh signed-in client per call, so the tokens are lost with it.
- [x] `kokofeed-wasm`: a `fetch` transport (redirects refused, timeout through AbortController, body size checked after the read) and the calls the web client makes: `resolveIdentity`, `inspectInstance`, Bluesky sign-in begin and finish, Mastodon sign-in begin and finish, and a `Kokofeed` object that holds the accounts and does feeds, the merged home timeline and like, unlike, boost and unboost. Secrets stay in memory inside it; the page asks for them with `dump`, encrypts them and stores them. Checked live in Node 22 with `kokofeed-wasm/tests/smoke.js`: identity lookups, instance inspection, Bluesky sign-in begin through a real PAR request to bsky.social, Mastodon sign-in begin (registers an app on mastodon.social), and the empty-account paths. **Not run:** `finishBlueskyLogin`, `finishMastodonLogin`, `addBlueskyAccount`, `addMastodonAccount`, `feed`, `home` and `interact` have no live run, because that needs a signed-in account. They are covered only by the scripted tests in the crates underneath.
- [ ] Web client (`web/`, Svelte 5 and Vite, base path `/app/`): sign-in for both networks, unified home timeline, like and boost, account list and removal, four themes from `design/tokens.json`, encrypted storage in IndexedDB, a manifest. Deployed at https://kokofeed.pages.dev/app/. **Run in headless Chromium:** the page loads, wasm starts, and typing `bsky.app` then Continue ends on the real bsky.social authorize page. Not run: anything after approval (the callback, the timeline, posting), Mastodon in a browser, mobile browsers, and Firefox and Safari. No service worker yet, so no offline use. Compose and reply, a thread view and a notifications tab are in but have only been type-checked and built, never run signed in (the headless run stops at the sign-in page). Search with a profile view (follow, unfollow, mute, block) and per-target drafts (kept in the browser's IndexedDB, not encrypted) are in, type-checked and built only, never run signed in. **Not built:** importing and exporting theme files in the browser, a service worker. **Appearance (2026-12-28):** the header opens a display panel that picks the theme, an accent (six presets, any hex, or the theme's own) and the corner shape, saved with the other settings. An accent that misses 4.5:1 on the background is fitted toward black or white and the panel names the colour it drew. The colour maths has unit tests in CI, and the panel was rendered in headless Chromium in all four themes. The same controls are not in the desktop, Android or iOS apps yet.

## Phase 4/5 additions

- [x] `kokofeed-core` search, profile and follow, mute and block (`people.rs`), exposed through wasm and ffi. 24 core tests pass against scripted responses (**tested** that way only).
- [x] `kokofeed-ffi` (UniFFI): same JSON API as wasm with a keystore callback. 3 tests.
- [x] Android app (Compose): sign-in, home, like and boost, posting. The Kotlin compiles and the CI job builds a debug APK with the native library inside. **Never installed or launched.** Search and profiles are not in its UI yet. The rustls certificate verifier on Android is untested.
- [x] iOS app (UIKit): the CI job builds the xcframework and the simulator app for arm64 and passed on f3d44ba (**compiles**). **Never launched**: no simulator or device run, so sign-in and Keychain code are untested. Search and profile screens are not in its UI yet.

## Phase 8: audit so far (2026-12-02)

- [x] `cargo test --workspace --locked` on the build host: 216 tests passed, 0 failed, across 19 suites (includes doc tests; all against scripted responses and recorded fixtures).
- [x] gitleaks over the full history, run by hand (83 commits): no leaks. CI runs it on every push too.
- [x] cargo-deny (advisories, licences, bans, sources) passes, and runs in CI. One advisory is ignored on purpose, see decision 026.
- [x] Tokens in logs: the non-test source has no `println`, `eprintln`, `dbg`, `tracing` or `log` calls at all, checked by grep. Debug output of the account book hides tokens (unit tested).
- [x] AddressSanitizer with LeakSanitizer (nightly, x86_64 Linux) over the unit tests of model, store, core, mastodon, atproto and http: 189 tests passed, no sanitizer or leak reports. That covers the Rust libraries only. It does not cover the iced desktop client, the wasm build, the FFI layer on a device, or any run with a real UI.
- [ ] No profile of memory use or startup time for any client; none has been launched.
- [ ] Mastodon has never run against a real account. Bluesky has, only through the scripted core run.

## Not started

Phases 5 to 8 from the brief, and the rest of phase 4. No client builds exist yet.

- Desktop client (`kokofeed-client`, iced): sign-in for both networks through the system browser and a loopback callback, unified home, like and boost, keystore-backed secrets. Compiles, passes clippy and 8 unit tests. **Launched for the first time on 2026-12-28** under Xvfb on the build host with software rendering: the window opens, the sign-in screen draws, and the appearance row (four themes, an accent swatch per preset plus the theme's own, three corner shapes) renders and follows a saved choice (screenshot in `docs/img/desktop-signin.png`). Never signed in. **Bug found by that launch and fixed the same day:** on Linux the keystore path panicked in `zbus` with "Cannot start a runtime from within a runtime", because the synchronous Secret Service call ran inside the tokio runtime, so the account list never loaded. Each keystore call now runs on a thread of its own. A second launch on the same host, which has no Secret Service at all, shows the error in the window ("the name org.freedesktop.secrets was not provided by any .service files") instead of panicking. A machine with a working keystore has not been tried. Whether bsky.social accepts a variable loopback port is untested.
- Desktop appearance (2026-12-28): the look is saved to `appearance.json` in the platform config directory (or `KOKOFEED_CONFIG_DIR`) and applied at boot. Compile, clippy and 6 unit tests for the prefs module; the saved look was checked by launching the app twice with different files.
