# Decisions

Newest at the bottom. Each entry says what was decided and why. When a spec disagrees with the project brief, the spec wins and the entry says so.

## 001. Name lives in one place

The product name is `Kokofeed`, a working name. `brand.json` holds the name, slug, site and author. `kokofeed-model` exposes `APP_NAME` and `APP_SLUG`, and a test fails if they drift from `brand.json`. `scripts/rename.py` renames everything in one pass, so a rename is one commit.

## 002. Crates are added when they have real code

The brief lists ten crates. Empty crates would be stubs, so the workspace starts with `kokofeed-model` only and each crate lands with its first working code and tests, in the order of work.

## 003. Design tokens will not be generated at build time

koko bakes its tokens into CSS, Kotlin, Swift and iced files with `gen.py`. Kokofeed needs custom themes at runtime in every client, so `kokofeed-design` will own a versioned schema and the clients will read it at runtime. Only `design/tokens.json` (the default theme source) and the Paper Mono fonts are carried over from koko now. koko's `gen.py` is not copied because it targets compile-time constants.

## 004. One OAuth client_id per client variant

The atproto OAuth spec (https://atproto.com/specs/oauth, read 2026-12-01) says distinct variants of the same software may have distinct `client_id` values, and that a native redirect scheme must be the `client_id` hostname in reverse order. Kokofeed will publish one metadata document per variant under `/oauth/`: web, desktop, android, ios. Only `client-metadata-web.json` exists today. The others are added with their clients.

For `kokofeed.pages.dev` the reverse-domain scheme is `dev.pages.kokofeed`. If the site moves to a custom domain, the `client_id` values change and existing sessions on native clients have to sign in again.

## 005. OAuth scopes: `atproto transition:generic` for now

The brief says to request the narrowest scopes the current spec offers. The permissions spec (https://atproto.com/specs/permission) defines granular scopes such as `repo:`, `blob:` and `rpc:`. On 2026-12-01 the `bsky.social` authorization server lists only `atproto` and the `transition:*` scopes in `scopes_supported`. So the narrowest set that works against the main entryway today is `atproto transition:generic`. We do not ask for `transition:email` or `transition:chat.bsky`. The client will read `scopes_supported` from each server and use granular scopes when the server lists them. Revisit in phase 3.

## 006. Hosting and domain

The site is Cloudflare Pages at `kokofeed.pages.dev`, deployed with wrangler. Pages serves `/oauth/*.json` as static files with no redirects when the file is addressed by its exact name, which the atproto metadata rules need. `_headers` forces `application/json`. CI checks this after each deploy.

## 007. Theme schema v1

`kokofeed-design` holds one `Theme` struct, read by every client at runtime. It has 16 colour tokens (koko's set plus `link`), four corner radii, a font choice (bundled Paper Mono, system, system mono, or a custom font by id), font scale and line height, density, timeline layout, avatar and media shape, motion, counts, action bar style and autoplay. There is no field that takes CSS or code.

- Built-in themes (dark, light, amoled, contrast) are read from `design/tokens.json` at runtime, so that file stays the single source. A test checks all four meet WCAG AA on the pairs we check.
- Files and share strings use `deny_unknown_fields`, so a typo or a smuggled field is an error and not silently ignored. A version newer than 1 gets its own message before field checking.
- Limits: 64 KiB per theme file, 16 KiB per share string, 3 MiB per font file, name up to 40 characters. Custom fonts are checked for size and signature only. Clients decode them off the main thread and fall back to Paper Mono if the text engine refuses them.
- Contrast below AA produces warnings and never blocks the theme.
- Share strings are `kokotheme1:` plus unpadded base64url of the compact JSON.

## 008. Model shape

`Account` is a signed-in account and `Profile` is anyone else. Posts carry `Option` fields and variants for network-only things (content warning, poll, quote, boost, labels, record ids for undoing likes) and `Capabilities` says what each server supports, so a UI reads flags and never checks the network name.

- Text is a typed tree (`RichText`), never HTML. Network crates parse into it.
- `link_domain` extracts the host that is really on the link, with userinfo and backslash tricks handled, so every link can show its domain.
- Deleted, blocked and hidden posts are variants in quotes and threads, not errors, so one bad branch never breaks a thread.
- Notification kinds the server adds later map to `Other` and are kept.
- Timestamps are Unix milliseconds. Durations are milliseconds. No floats in the model so every type can derive `Eq`.

## 009. Store

SQLite through `rusqlite` with the bundled SQLite (no system library, same behaviour on every platform), WAL mode, versioned migrations that are only ever appended. A database from a newer app version is refused with a clear error and not opened.

- Tokens and keys never go in the database. They live in the OS keystore.
- Posts are stored once per account and shared by every feed that shows them. A refresh replaces a feed's order, scrolling appends.
- Search is FTS5 with the `unicode61` tokenizer and diacritics folded. User input is reduced to quoted words with the last as a prefix, so no FTS syntax can come through.
- The outbox entry key is chosen when the person taps send and is kept across retries. The posting code must pass it to the network: Mastodon gets it as the `Idempotency-Key` header, and Bluesky gets a record key derived from it so a retried `createRecord` cannot create a second post. A crash leaves entries in `sending`, and `recover_sending` puts them back in line at startup. Retries stop after 6 attempts and wait for the person.
- Cached data for a removed account is deleted with it. Drafts and outbox entries are left to the caller's decision.

## 010. A transport trait in `kokofeed-http` (a crate the brief did not list)

Both protocol crates need the same hardened HTTP behaviour, and the web client cannot use reqwest's sockets (it must use `fetch`). So protocol code talks to a `Transport` trait with four methods (send, sleep, clock, random). Native builds will use reqwest with rustls, the web build `fetch`, and tests a scripted fake. That is also how the recorded-fixture and DPoP-nonce tests run without a network or real time.

- `Client` adds the User-Agent, retries with exponential backoff and jitter (500 ms doubling, 30 s cap, 4 attempts), honours `Retry-After` on 429 for every method, and repeats 5xx and network failures only for idempotent methods or requests marked `retry_safe` (those carry an idempotency key). A wait over 60 seconds becomes a `RateLimited` error for the UI.
- It reads Mastodon (`X-RateLimit-Remaining/Reset`, RFC 3339 reset) and Bluesky (`ratelimit-remaining/reset`, epoch seconds) headers and holds later requests to that host until the window resets.
- `parse_public_https` refuses http, userinfo, IP literals in private, loopback, link-local, CGNAT, documentation and ULA ranges (IPv4-mapped IPv6 included, decimal and hex IP tricks fall out of URL normalisation), and single-label or `.local`/`.internal` names. Transports must also check the addresses a name resolves to, to stop DNS rebinding. `Limits` carries a body cap, a timeout and a redirect budget; metadata fetches use 256 KiB, 10 s and no redirects.
- `Timestamp::parse_rfc3339` lives in the model crate so every crate shares one parser.

## 011. Native transport

`NativeTransport` (feature `native`) uses reqwest 0.13 with rustls, https only, no system proxy, a 10 s connect timeout and a per-request total timeout. It resolves names itself and drops every non-public address, which blocks DNS rebinding. Redirects are off unless the request allows them, then limited to 5 hops and every hop must pass the public-https check. The body is read in chunks and cut at the limit, so a huge or compressed-bomb response stops early.

Checked against the real internet (an `#[ignore]` test, run by hand): bsky.social's OAuth metadata returns 200 JSON, and a public name that resolves to 127.0.0.1 (`localtest.me`) is refused.

Open point for phase 5: reqwest's rustls uses the platform certificate verifier. On Android that needs one-time JNI setup in the app. If that proves fragile, the fallback is bundled web PKI roots.

## 012 Mastodon instance detection and PKCE

- Instance info comes from /api/v2/instance, falling back to v1 on a 404. No redirects are followed.
- Every field is read tolerantly: a field with an odd shape is dropped, not fatal.
- Mastodon feature flags (edit, scheduled posts, hashtag follows) are decided by version. Other servers get conservative flags, so the UI hides what we cannot confirm. A 0.x version means some other implementation (GoToSocial), since Mastodon never had one.
- PKCE is always sent. Mastodon supports it from 4.3.0, and GoToSocial has no oauth metadata document, so the app records whether the server confirmed it and shows a note when it could not.
- Quotes stay off until the status docs are read.
- Fixtures are trimmed real responses from mastodon.social and gts.superseriousbusiness.org. Pleroma and Akkoma fixtures could not be fetched, so that detection is tested on synthetic version strings only.

## 013 HTML sanitizer is a small tolerant parser

Mastodon sends HTML. The parser tokenizes it and builds the model tree directly. No DOM and no raw markup survive, only http and https links are kept, and unknown tags are dropped while their text stays. Input is capped at 200k characters, quote depth at 6. The fuzz test is a seeded random run in the normal test suite, so it is repeatable and in CI. A coverage-guided fuzzer (cargo-fuzz) is not set up yet.

## 014 Mastodon mapping choices

- Mastodon 4.5 and later send native quotes (a quote object with a state and the quoted status). They map to the model quote, with rejected, revoked, pending and muted states shown as hidden. A recorded mastodon.social status is the fixture. This replaces the earlier assumption in 012 that quotes stay off.
- A reply carries only its parent id, so the thread root is set to the parent until the thread view loads context.
- A status that is sensitive with no warning text becomes a content warning with empty text and sensitive media set.
- An unknown visibility value is shown as followers only, the most restrictive audience.
- A list entry that cannot be read is skipped and counted so one odd post cannot hide a timeline.

## 015 Push keys and stream tokens

- The push private key and auth secret are the app's secrets. The crate only builds and restores them from bytes the caller supplies, and keeps them out of Debug output. The OS keystore holds them.
- The streaming token goes in the `Sec-WebSocket-Protocol` header, never in the URL, so it stays out of proxy and server logs. `stream_url` refuses `ws://` and drops any query the base address carried.
- Decryption follows RFC 8291 and RFC 8188. Record size is capped at 64 KiB and the message at 64 KiB, because real pushes are a few hundred bytes.

## 016 Handle resolution without DNS

The transport trait only does HTTP, so `_atproto` DNS TXT records cannot be read. A handle is resolved over HTTPS at `/.well-known/atproto-did` and, when that fails, by asking `public.api.bsky.app`. Neither answer is trusted alone: the DID document must list the handle back, otherwise the lookup fails. Handles that only publish a DNS TXT record still work through the public resolver. If that resolver is down they do not. Discovery of the authorization server accepts endpoints on any public https host, since the profile does not tie them to the issuer host, but the issuer must equal the address the metadata came from.

## 017: atproto OAuth state lives in plain structs

Login and refresh are free functions over a Transport. PendingLogin and Session are plain data the platform layer stores in the keystore. Nonces are kept per server and replayed once on use_dpop_nonce.

## 018: Bluesky mapping skips bad posts instead of failing the page

A feed item with no usable time or missing required fields is dropped. The rest of the page still shows. Facet offsets are bytes; facets that are out of range, split a character or overlap are ignored and the plain text is kept. Only http and https links become links. Quotes nest two levels, then fold.

## 019: The web client keeps secrets in memory and in an encrypted IndexedDB blob

The core holds tokens and keys in memory only. After anything that can change them (sign-in, a fetch that rotated tokens) the page calls `dump`, encrypts the result with an AES-GCM key created non-extractable, and stores it in IndexedDB. The key stops scripts from reading its bytes. It does not stop code running on this page from asking the browser to decrypt, so a script injection would still get the tokens. The page has no inline script and its policy allows scripts from its own origin only, which is the real defence. The sign-in state that must survive the trip to the server (PKCE verifier, DPoP seed) sits in sessionStorage until the browser comes back, then is deleted.

## 020: The web app's policy allows any https server

The site's own pages keep a tight policy. `/app/*` must reach whichever Bluesky or Mastodon server the person signs in to, so `connect-src` and `img-src` allow any https address. Scripts and styles stay limited to the site's own origin, plus `wasm-unsafe-eval` so the core can start.

## 021: Handle lookup falls back in the browser

`https://<handle>/.well-known/atproto-did` is blocked by CORS on most hosts, bsky.app included. The browser build therefore usually gets its answer from the public resolver, and the DID document still has to list the handle back.

## 022: The desktop client signs in through a loopback redirect

RFC 8252 says native apps should use `http://127.0.0.1:<port>` and pick a free port at run time. The desktop client does that for Mastodon. For Bluesky the registered redirect is `http://127.0.0.1/oauth/callback` without a port, and the authorization server is supposed to match the port loosely. That has not been tried against bsky.social yet. If it refuses, the fallback is a fixed port.

## 023: Desktop secrets are stored in chunks

Windows rejects a credential larger than 2560 bytes. Token sets with a DPoP key can pass that, so the keystore splits every value into 1000 byte pieces under numbered entries and joins them on read.

## 024: Android gets one native library and generated bindings

The Compose app talks to the Rust core through `kokofeed-ffi`. The Kotlin side is generated from the built library, not written by hand, so it cannot drift from the Rust signatures. Answers are JSON strings, the same shapes the web build uses. The app supplies its own keystore: an AES-GCM key in the Android Keystore encrypts each value before it is stored in private preferences. Sign-in uses a Custom Tab and the redirect `dev.pages.kokofeed:/oauth/callback`. The native library is built on CI with cargo-ndk, because the build host has no NDK.

## 025: The iOS app is built on CI only

The iOS client is UIKit over the same `kokofeed-ffi` library as Android, packed as an xcframework with generated Swift bindings. Secrets go in the Keychain, readable after first unlock and never synced. Sign-in uses `ASWebAuthenticationSession` with the `dev.pages.kokofeed` scheme. There is no Mac on the build host, so the project is generated and built by a macOS CI job, and a green CI run is the only proof it compiles. A signed IPA needs Apple signing secrets that are not set, so releases do not carry an iOS build yet.

## 026: Dependency audit findings

cargo-deny runs in CI (`deny.toml`). Two advisories were open on 2026-12-01.

- RUSTSEC-2026-0459, bundled SQLite in `libsqlite3-sys`: fixed by moving `rusqlite` from 0.37 to 0.41, which bundles SQLite 3.54. This raises the minimum Rust version to 1.89. The store tests pass on the new version.
- RUSTSEC-2026-0387, constant-time issues in `crypto-bigint` 0.5.5: the patched 0.7.6 needs a newer `p256` than any release we can use. The code path is the P-256 signing for DPoP and Web Push on the user's own device. We ignore the advisory, record it here, and will drop the ignore once `p256` ships on the new `crypto-bigint`. This is a known open risk, not a fix.


## 027: Appearance in the web client is a theme, an accent and a shape

The web client used to offer the four themes in a select in the header. It now opens a display panel with the theme, an accent colour and the corner shape, saved as one JSON setting in the browser's store. Older builds saved the theme on its own, and that value is still read when the new setting is missing.

The accent is one of the six presets from `design/tokens.json`, a colour the reader picks, or the theme's own. The presets are tuned for the dark themes: blue reaches 2.1:1 on the light background, under the 4.5:1 that text needs. Rather than warn and leave links unreadable, the client mixes the chosen accent toward black or white until it reaches 4.5:1 and says which colour it drew. The design crate's `contrast_warnings` still warns in the other clients, where a theme file can carry any pair; the browser controls change only the accent.

The corner shape uses the `data-shape` switch the tokens file already defines, so `sharp`, `rounded` and `pill` come from `design/tokens.json` and nothing is duplicated.

Not in this yet: importing and exporting theme files and share strings in the browser, and the same controls in the desktop, Android and iOS apps.

## 028: A D-Bus advisory is ignored until zbus 6.9 reaches our dependencies

cargo-deny reported RUSTSEC-2026-0724 on 2026-12-28. A peer that can send messages on the session bus may include a header field zbus does not know; zbus stops reading the connection and the program loses the bus. The fix is in zbus 6.9. We reach zbus two ways: `keyring` 3.6 through `secret-service` 4 (the Linux keystore) pins zbus 4.4, and iced's accessibility bridge `mundy` 0.2 pins zbus 5.19. Neither takes zbus 6.9 yet, and zbus 5.19.1 is the newest patch that exists.

The advisory rates it a local denial of service with no effect on confidentiality or integrity (CVSS 5.5). Kokofeed is a client of the bus, so what a local attacker gains is a lost connection to the keystore or the accessibility bridge until the app restarts, which is less than they could do with the same access anyway. We ignore it in `deny.toml` with this reasoning and will drop the ignore once either dependency moves to zbus 6.9.

The same check on the same day found three serde_json advisories (RUSTSEC-2026-0649, 0650, 0659). Those are fixed by moving serde_json from 1.0.154 to 1.0.157, which is in this change.

## 029: The desktop keeps its appearance in a plain file next to its config

The desktop client saves the theme preset, the accent and the corner shape to `appearance.json` in the platform config directory: `%APPDATA%\kokofeed` on Windows, `~/Library/Application Support/kokofeed` on macOS, and `$XDG_CONFIG_HOME/kokofeed` or `~/.config/kokofeed` on Linux. `KOKOFEED_CONFIG_DIR` overrides all of them, which is how the headless screenshot run picks a look without touching a real profile.

The file holds no secrets, so it is not encrypted and does not go through the keystore. A missing file, a broken file and a key this build does not know all fall back to the default look instead of refusing to start. The accent is stored as hex and applied through the design crate's `with_accent`, which also flips the text colour on top of it; an accent that will not parse leaves the preset's own.

## 030: The service worker caches the app, never the timeline

The web client registers a service worker at `/app/sw.js` with the scope `/app/`. The build writes the worker after vite finishes, from the list of files that build actually made, so the precache list is never a hand kept list that drifts. The cache name carries a hash of that list, and the worker drops every other cache on activate.

What it does not cache matters as much as what it does. Only same-origin GET requests are considered, so every call to a PDS or a Mastodon instance goes to the network untouched: those answers belong to a signed-in account and a stale copy would show the wrong thing. Account secrets stay where they were, in IndexedDB under a non-extractable AES key; the worker never touches them.

The app font lives beside the marketing site rather than in the app, so the build copies `PaperMono-var.subset.woff2` into the app output and the worker carries it. Offline the app therefore keeps its own type, not a fallback.

Verification: the build was served on a local port in headless Chromium, the worker was allowed to install, the server was then killed, and the page reloaded. It came back with its own font and the sign-in screen. Playwright's offline emulation was not usable for this: it fails the navigation before the worker is asked, which looks like a broken worker when the worker is fine.

## 031: The Android palettes are written out in Kotlin, with a check to keep them true

The web client reads `design/tokens.json` at build time and the desktop client at compile time. Android cannot do either without a generator in the gradle build, so the four palettes, the six accents and the three shape sets are written out in `Appearance.kt`.

Writing them out invites drift, so `scripts/check-android-theme.py` reads both files and fails when a colour, an accent or a radius no longer matches. It runs in the CI site job next to the metadata and prose checks, which means a tokens change that skips Android goes red before it reaches main.

The chosen look is saved in shared preferences under the app's own file, not in the keystore: it holds no secrets. An accent is stored as hex like the other clients, and an unreadable value falls back to the preset's own accent rather than refusing to start.

## 032: Theme files are checked by the core, applied by the page

The web client can now export the look it is showing as a `.kokotheme.json` and import one back. The file format, its limits and its validation already existed in `kokofeed-design` for the desktop and for share strings, so the browser does not get its own parser: two wasm calls, one that composes a theme from the three controls and one that checks a file, do the work, and the page only maps the checked answer onto CSS variables.

What a theme file can change in the browser today: its colours, its corner radii, the text scale, the density, the avatar and media shapes, whether counts show, and reduced motion. The text scale works through one factor, so `scripts/theme.mjs` writes every size as `calc(<size>px * var(--font-scale, 1))` and a theme sets only the factor.

Still not drawn, because the web client has no switch for them: the timeline layout, the action bar style, autoplay, line height and the font itself. A file that sets those is accepted and those fields are ignored, which is honest but incomplete. It is the remaining gap for theme parity across the clients.

A file the core refuses is reported in the panel with the reason the core gave, for example an unknown enum value. Nothing changes on the page in that case.

An imported file overrides the accent the controls picked, and removing it goes back to the preset. The file is stored in the same settings record as the rest of the appearance, so a reload keeps it.

## 033: The desktop keeps an imported theme as its text, not as a path

The desktop window now has the same theme file exchange the browser got in decision 032, and it
goes through the same code in `kokofeed-design`: `Theme::to_json` writes the file and
`Theme::from_json` checks one before anything is applied. A file the crate refuses leaves the
window as it was and the crate's reason is shown in the danger colour.

What the app saves is the file's text, in a `custom` field of `appearance.json`, not the path. A
path would mean the next launch reads whatever happens to sit there: a deleted file would quietly
fall back to the preset and an edited one would change the look without the person touching the
app. Keeping the text makes the look the person imported the look they get, and the field is empty
until they import something.

Once a theme is imported the row grows a Clear button, and it is not drawn while nothing is imported, so there is no button that does nothing. Clear empties `custom`, restyles the window back to the preset and says so. Without it the only way back to the preset was to edit `appearance.json` by hand, which is not something a client should ask of anyone.

The path box defaults to `kokofeed.kokotheme.json` beside `appearance.json`, the same directory
the prefs live in, and a typed path overrides it for that session. Export writes the theme in use,
so an exported file carries an imported theme's colours rather than the preset's.

Text sizes go through one factor, `scaled()`, which multiplies the size by the theme's
`font_scale` and clamps it to 8 through 48 px. Before this the sizes were literals in the view
code, so a theme file's scale reached the browser but not the desktop.

Still not drawn on the desktop, and therefore ignored when a file sets them: the font itself, line
height, density, the avatar and media shapes, motion, the action bar style and autoplay. The
browser has the same gap for a different list (decision 032). Closing it means giving each client
a switch for each field, which is the next piece of theme parity work.

Verified on the build host under Xvfb with software rendering, driving the window with `xdotool`:
one run clicked Export and produced a version 1 file with the preset's colours, and a second run
started on a config directory holding a roomy test theme and clicked Import, which switched the
window to that theme's navy background, teal accent, mono font and 1.2 text scale and wrote the
text into `appearance.json`. The window has still never run signed in, so nothing about how the
timeline looks under an imported theme is tested.

## 034: The desktop takes its gaps and padding from the theme's density

The desktop view had its gaps and padding as literals, so a theme file's density reached the browser
and stopped there. Every `.spacing()` and `.padding()` in the window now goes through `spaced()`,
which multiplies the number by the density: 0.7 for compact, 1.0 for comfortable. Two densities
exist in the schema, so there is no roomy factor to guess at.

A factor rather than a second set of numbers keeps the layout proportional: the header, the
appearance rows and the theme file row all tighten together instead of one part of the window
staying loose. Verified by launching the same build twice with the same colours and text size, once
with a compact theme and once with a comfortable one: the compact window starts its content closer
to the edge and stacks the rows tighter (screenshots `docs/img/desk-density-compact.png` against
`docs/img/desk-theme-import.png`). Nothing here is signed in, so the timeline's density is untested.

## 035: The web page draws a theme file's font and line height, and says what it cannot draw

Decision 032 listed the font and the line height among the fields a browser theme file could not
change. Both now do. The font is a stack chosen by `fontStack()` from the schema's `FontChoice`:
Paper Mono with its fallbacks, the system UI font, or the system monospace. A `custom` font names a
file the person added, and the browser has no way to add one yet, so that case draws the stack the
page already had rather than a made up family that would silently fall back to something random.

The line height goes through a `--line-height` variable that `body` reads. The body rule used to
carry `font: var(--text-base) / 1.5 var(--font)`, which bakes the line height into a shorthand, so
it is now three longhands: family, size and line height. A value outside 1.0 to 2.0 is dropped the
way the schema's own range says it should be.

Verified in headless Chromium against a local build of the app, with a theme file written into the
same storage the panel writes to and the page reloaded: the computed body font became the system
stack, the computed line height became 23.4px from a 13px size at 1.8, and the page shows it
(screenshot `docs/img/web-font-system.png` against `docs/img/web-font-base.png`). The unit tests
cover the stack mapping and the range check; 29 web tests pass and `svelte-check` is clean.

The panel still has no switch for the font or the line height, so today they arrive only in a theme
file. The remaining fields neither client draws are the timeline layout, the action bar style and
autoplay.

## 036: The web panel picks the font, the text size and the spacing

Until now those three arrived only in a theme file, which is a strange thing to ask of someone who
just wants the app in a font they can read. The display panel has three more rows: Type (mono,
system, the system's code font), Text (small, normal, large) and Spacing (comfortable, compact).
They are saved with the rest of the look in the same record and applied at once, like the theme and
the accent.

The defaults are the values the tokens file already uses, so a first visit shows a highlighted
button in every row and the page looks exactly as it did. A saved value outside the panel's list
falls back to the default rather than leaving a row with nothing chosen.

Precedence follows decision 032: the panel's own choices apply first and an imported theme file
overrides them while it is in use. Removing the file brings the panel's choices back, which is what
the accent already did.

Verified in headless Chromium against a local build: clicking System, Large and Compact changed the
computed body font to the system stack, the size to 14.95px (13px at 1.15) and the root density to
compact, and a reload kept all three (screenshots `docs/img/web-panel.png` and
`docs/img/web-panel-type.png`). `svelte-check` is clean and 29 web tests pass. The line height got the same row a step later (tight 1.3, normal 1.5, loose 1.8), so every field the panel can draw is now reachable without a file: the computed line box moved from 16.9px to 23.4px on a 13px size and the choice survived a reload.

## 037: Android scales its text through the density's font scale

Compose sizes text in scaled pixels, so the smallest honest way to offer a text size is to change
the font scale the screen composes at rather than to rewrite fifteen type styles. `Root` reads the
current density, keeps its dp density and multiplies the font scale by the pick: 0.9 for small, 1
for normal, 1.15 for large. Everything sized in sp follows, and everything sized in dp stays where
it was, which keeps the layout from shifting sideways when only the text was meant to change.

The pick lives in the same shared preferences file as the theme, the accent and the shape, and an
unknown saved value falls back to normal instead of leaving the screen at an odd scale. The row
marks the current choice with a star, the way the other three rows do.

Verified on the redroid emulator: tapping large grew the title, the row labels and the body text
together (`docs/img/android-large.png`), tapping small shrank them (`docs/img/android-small.png`),
and the star moved with the pick. The app has never been signed in, so nothing about a timeline at a
larger text size is tested, and the font, line height and spacing controls the web client has are
still missing here.

## 038: Android gets the bundled font and a spacing factor

The web client has had a font choice and a spacing choice since decisions 035 and 036; Android had
neither. Both are cheap here. The font is a `FontFamily` built from the two subset TTFs the design
already ships, `PaperMono-Regular` and `PaperMono-Medium`, copied into `res/font` so they travel in
the APK and need no network. It is applied by rebuilding every type style with that family, because
Material's styles carry their own family and a local text style would not reach them.

Spacing is a multiplier on the dp density, 0.9 for compact and 1 for comfortable, applied next to
the font scale override decision 037 added. Text and layout therefore scale independently: the text
size changes only sp, the spacing changes only dp.

The app carries the two static weights and not the variable woff2, which keeps the APK smaller and
is what Android's font resources want anyway.

Verified on the redroid emulator: the screen renders in Paper Mono with mono picked, switches to the
system font with system picked (`docs/img/android-system-font.png`), and tightens every row with
compact picked so the whole sign-in screen fits without scrolling (`docs/img/android-compact.png`).
The app has never been signed in, so a timeline at these settings is untested, and the line height
is the one web control Android still lacks.

## 039: The desktop draws in Paper Mono or the platform's own font

The window already loaded Paper Mono at startup and made it the default font, so there was no font
choice to offer, only a switch. `words()` builds every run of text in the window and gives it the
typeface the look asks for: mono keeps `Font::with_name("Paper Mono")`, system uses
`Family::SansSerif`, which is the platform's own. Every `text()` call in the view goes through it,
so one pick moves the whole window instead of the labels someone remembered to change.

Precedence follows the rest of the look: the saved pick applies, and an imported theme file's font
choice wins while the file is in use. `FontChoice::Custom` is a font file the person added, which
the desktop cannot load yet, so it draws the bundled mono rather than a family that would silently
fall back to something random.

The pick lives in `appearance.json` beside the theme, accent, shape and imported file.

Verified under Xvfb on the build host with software rendering: the same build launched twice with
only the font differing draws in Paper Mono (`docs/img/desk-font-mono.png`) and in the platform's
sans (`docs/img/desk-font-system.png`). `cargo clippy -D warnings` is clean and the 9 client tests
pass. The window has never run signed in, so the timeline in either face is untested.

## 040: The desktop draws at the theme's line height

iced lets a text widget set its line height, so the desktop can honour a theme file's `line_height`
the way the browser does. The same helper that gives every run of text its typeface now gives it the
line height as `LineHeight::Relative(theme.line_height)`, which means the choice follows the theme in
use: a preset's own value, or an imported file's, and no second control to keep in step.

One value serves the whole window. Sizes stay in the type scale and spacing stays with the density
factor from decision 034, so the three adjustments do not fight each other: text size multiplies the
font size, line height multiplies the gap between lines, density multiplies the gaps between
elements.

Verified under Xvfb on the build host, one build launched twice with the same colours and type at a
line height of 1.0 and of 1.9: the wrapped sign-in hint packs its lines together in the first and
spreads them in the second, and the whole page grows with it
(`docs/img/desk-line-tight.png`, `docs/img/desk-line-loose.png`). `cargo clippy -D warnings` is clean
and the 9 client tests pass. The window has never run signed in, so a timeline at either line height
is untested.

## 041: Android scales line height through the typography, not the density

The text size pick already multiplies the font scale the screen is composed at, so every `sp` grows,
line heights included. The line height pick could ride the same lever, but then two picks would move
the same number and the second would undo the first. It scales the typography instead: every style's
line height is multiplied by the pick's factor, which moves the gap between lines and nothing else.

The line height is derived from the font size rather than scaled from Material's own: each style
keeps its size and gets `fontSize * pick` as its leading. That is what tight, normal and loose mean,
and it needs nothing from the unit a style happens to carry.

The first attempt scaled the existing line heights instead, and checked `TextUnit.isSp` to leave the
unitless ones alone, because multiplying a unitless height had crashed the app to the launcher on the
first tap. `androidx.compose.ui.unit.isSp` does not resolve in this Compose version, so the android
CI job failed on it and `main` was red for one commit (d039e6b fixed it). The local build that had
reported success on that file did not compile it; restoring the line and rebuilding locally
reproduces the CI error exactly, which is how that was settled rather than guessed.

Text size multiplies the font, line height sets the leading, spacing multiplies the gaps, and the
three do not fight.

Verified on the redroid emulator, after the derivation above: tapping loose spreads the appearance
rows and pushes the hint past the bottom of the screen, tapping tight packs them so the hint fits on
one line, with the app confirmed as the focused window before each screen was read
(`docs/img/android-lines-loose.png`, `docs/img/android-lines-tight.png`). The earlier pair of
screenshots was taken against the scaled-Material version and was replaced, not kept. The app was never signed
in, so a timeline at either line height is untested.

## 042: A local server for the first signed-in run

No client had ever held a session, so every theme field was checked against a sign-in screen. The
answer is a server of our own rather than the person's account: GoToSocial 0.22.6 in a container,
SQLite, one test account, and four statuses written from the client's own compose.

The client refuses non-public addresses on purpose (decision 013): the instance domain must be
https and must not be a loopback or a local name, which is what stops a feed entry from pointing the
app at something on the machine it runs on. That check stays. The test rig works with it rather than
around it: the server presents a self-signed certificate for `kf.local.test`, and the browser under
test maps that name to the local port with `--host-resolver-rules`, ignoring certificate errors.
To the client the instance is an ordinary https host, so the OAuth flow, the CORS preflights, the
token exchange and every API call are the real ones.

What this proves: sign-in over the Mastodon authorization-code flow, token storage, the home
timeline, and the display panel's line height, text size and spacing drawn against real posts
(`docs/img/web-signed-in.png`, `docs/img/web-signed-in-lines-loose.png`,
`docs/img/web-signed-in-lines-tight.png`).

What it does not prove: anything Bluesky, anything on the desktop, Android or iOS apps, paging,
threads, search, notifications, posting an image, and how the client behaves against a large
instance. The account is a throwaway on a machine that will be wiped, not a person's account.

## 043: The desktop signed in over a tunnel, with a keyring

The desktop client checks certificates and has no ignore flag, so the self-signed local server from
decision 042 could not serve it. The same container was put behind an ephemeral Cloudflare quick
tunnel with a random name: a real https hostname, a real certificate, and nothing of the person's
attached to it. The window then did what it does in the field: registered an app on the instance,
opened the authorize page in the system browser, listened on a loopback port for the callback,
exchanged the code with PKCE, and stored the token.

Two host-side facts that made the run possible, and that a person on a desktop will not have to
think about: the system browser is chosen through `BROWSER`, so a logged shim can hand the URL to
the harness, and the keyring needs a running Secret Service. Without one the window shows the
keyring error in place of the timeline, which is the behaviour the off-thread keystore change gave
us; it is honest but it does mean a bare headless Linux box cannot hold a session.

Verified: the window drew the home timeline with four real posts from the test account
(`docs/img/desktop-signed-in.png`). Not verified: Bluesky, posting from the desktop, threads,
paging, notifications, and how the window behaves once the tunnel is gone (the account it points at
no longer exists).

## 044: The desktop's appearance controls are a grid, not a flow

The row was built as two horizontal runs with a filler between them, so iced put each group wherever
it fit: the corner shapes landed on the theme row, the typeface sat at the far right of the accent
row, and the theme file path was squeezed until the name was cut mid-word. It read as a panel that
had not been laid out at all.

It is now a label column at a fixed width and a control column beside it, one group per row: theme,
accent, corners, type, and the theme file with its path taking the remaining width and its buttons
after it. The label does not wrap, and the column is wide enough for the longest of them.

Checked in the running window under Xvfb: five rows, labels in one column, controls starting at one
x, the path showing the whole name before the buttons (`docs/img/desktop-panel-grid.png`).

## 045: A failure on screen is a sentence, not a stack

The window printed `acct-28656170e993c7c6: the server said no (530): no reason given`, which is an
internal account id, the transport's phrasing and the absence of a reason, one after another. None of
it helps the person reading it, and all of it makes the app look broken rather than out of touch with
a server.

`plain_problem` maps the core's error to one sentence: a server that could not be reached says so and
suggests the address may have changed; a keystore that did not answer says that; an account that is
gone says it has to be added again. The raw error, id and status included, goes to stderr for
diagnosis. Checked in the running window with the test server torn down: one sentence in the window,
the detail in the log.

## 046: The Android screen scrolls instead of losing its own text

At the loose line height the hint under Continue went past the bottom of the screen and was simply
gone: the column had no scroll, so anything past the fold did not exist. That is content vanishing
because of a display preference, which is not a trade the pick is allowed to make.

The screen is now a scrolling column, so a larger text size or a looser line height moves content
below the fold instead of deleting it. Verified on the redroid emulator at loose, with the app
confirmed as the focused window: the hint is cut at the bottom edge, a swipe brings it fully into
view, and it reads in two lines (`docs/img/android-lines-loose.png`).


## 047: The iOS build gets its own gate

`ci.yml` was red on 2026-12-28 with every code job green. The ios job was given a macOS runner at
07:59, ran no steps at all, and was cancelled at 08:14. The same happened to several commits that
day while others got a runner and passed. A run that fails for a reason outside the change cannot
be the gate for merging, and `continue-on-error` would have hidden a real iOS failure behind a
green tick.

The iOS build now lives in `ios.yml`, which still runs on every push and pull request so its result
stays visible. `release.yml` calls it and waits for it, so nothing ships with a broken iOS build.
`ci.yml` keeps the jobs that say whether the code is sound.


## 048: Android asks Java about certificates, once, at startup

The first Android sign-in attempt printed `Expect rustls-platform-verifier to be initialized` and
not one request reached the server. `kokofeed-http` uses reqwest 0.13, whose rustls feature checks
certificates through rustls-platform-verifier, and on Android that library has to meet the JVM once
before any request. Nothing did that, so every HTTPS call failed before it was sent, and everything
Android had shown until then was the interface only.

The app now resolves the component from the crate's own Maven repository, calls it from
`Tls.start` in `onCreate` with the application context (loading the native library first, because
the bindings only load it when they are first touched), and keeps R8 from stripping it with a
ProGuard rule. When the verifier cannot start, the screen says one sentence and the library's own
words go to logcat.

The second failure was the verifier's revocation check, a network call made on the main thread,
which the platform refuses with `NetworkOnMainThreadException`. Every call the screen starts now
runs on `Dispatchers.IO`, and the transport's error carries its whole chain of causes so the log
says why a request failed instead of `error sending request`.

Checked on the redroid emulator in a debug build and again in a release build signed with the debug
key: no failure sentence, and tapping Continue on mastodon.social opens the real authorize page in
the WebView browser the image does have (`docs/img/android-authorize.png`). The R8 mapping keeps
all 63 `org.rustls.platformverifier` entries and `usage.txt` lists none of them.

Not proven: the browser handing the callback back to the app. This image has no browser that
dispatches a `dev.pages.kokofeed:` link, so that step is proven on its own.


## 049: The minified build died before the first frame

The first release build crashed in `onCreate` with `ExceptionInInitializerError`, from
`com.sun.jna.Structure`: `Structure class M1.l has unknown or zero size (ensure all fields are
public)`. R8 had renamed or removed the fields of the structures that UniFFI's generated bindings
extend, so JNA could not compute their size and the class initialiser failed before the activity
drew anything. Android then fell back to whatever was on top of the stack, which is why the screen
looked like another app had taken the foreground.

The ProGuard rules only kept `com.sun.jna.**` and the app's own package, so the generated
`uniffi.**` classes were fair game. They now keep `uniffi.**` and the fields of every `Structure`
subclass. A release build signed with the debug key launches and draws the sign-in screen on the
emulator.

The debug variant never had this, which is exactly why a release build has to be the one that is
checked. Minification is only on in the configuration people install.


## 050: The sign-in came back to an app that had forgotten it

The first callback that reached the Android app was answered with `no sign-in is waiting`. The
callback path was fine: the intent arrived, the app handled it, and the core reported nothing
pending. The pending sign-in had been lost twice over.

The browser opens in the app's task, so the callback creates a new MainActivity. A plain `remember`
in the old instance is gone by then, so the screen no longer knew which network was being signed in
to. That is the first layer, and this change carries the pending network in a process-scoped holder
instead.

Under it sat the second, and it is the one that matters. `onCreate` built a fresh `Kokofeed` core
for every activity, so even with the state carried across, the new activity would have held a core
that had never started a sign-in. The login lives inside the core, so the code would have arrived
at the wrong instance and been refused. This change makes the core a process-wide singleton, which
is what a client whose sign-in spans two activities needs.

The first layer would have hidden the second. Carrying the state across activities makes the app
look fixed until the callback reaches a core with nothing pending, and then the failure reads like
the first fix not working rather than like a second cause.

This change also makes a callback with no pending sign-in say one sentence on screen instead of
doing nothing. A browser that returns to an unchanged screen is the worst way for a sign-in to
fail, because it looks like the person never pressed anything. Checked on the emulator by firing a
callback with nothing pending: one sentence, and nothing else on screen
(`docs/img/android-forgotten-signin.png`).

What would have caught it: a test that drives the callback across an activity boundary. Every test
that stays inside one activity passes for both bugs and would have kept passing, which is why
neither showed up until the code arrived from outside the app. Any sign-in, deep link or share
intent that leaves the app and comes back belongs in that shape of test.

Note on the checks in this session: the foreground checks took the first `mCurrentFocus` from
`dumpsys window`, which repeats the value from the last ANR before the live one. The check was
weaker than reported. The evidence was not: every conclusion was paired with a frame of the app's
own screen.

## 051: The timeline crashed the app the moment it had something to draw

With the sign-in finally completing, the app died composing the signed-in screen:
`IllegalStateException: Vertically scrollable component was measured with an infinity maximum
height constraints`. The timeline was a LazyColumn inside the `Column(Modifier.verticalScroll)`
the sign-in screen uses, so as soon as there were posts to lay out, the list had no bounded height
to measure against and the process died. An empty timeline is why no earlier run saw it: the
screen had nothing to draw.

The timeline is a plain Column over the items now. A page of posts is small enough that laziness
buys nothing, and the screen already scrolls as a whole. Checked on the emulator against the test
server: the timeline draws its posts and a post made from the app appears at the top
(`docs/img/android-timeline.png`).

What would have caught it: running the client signed in. Every layout test that renders the
signed-out screen passes with the bug in place.


## 052: A refused request is not an unreachable server

The desktop client answered every protocol error with "Couldn't reach that server. It may be
offline, or the address may have changed." That sentence was written for a connection that never
opened, and it was being used for servers that had answered and refused: a wrong password, a
revoked token, a 404. The person reading it goes to check their network, not their sign-in.

The protocol errors now say what happened, by class. A server that will not let the app in asks for
the sign-in details to be checked, a 404 asks for the address, a 5xx asks to try again later, an
ended session asks to sign in again, and a rate limit says how long to wait. The status code and
the server's own words stay in the log.

The core carries the same shape, so the web, iOS and Android clients inherit it: the sentence is
the part before the first colon, and everything after it is detail for the log. That is the split
the clients already use for every other failure.

Checked: a unit test in kokofeed-mastodon over every class (401, 403, 404, 422, 429, 503 and one
that falls through), five tests on the desktop mapping including one that asserts no sentence
carries a status code, the client's own 14 tests, and cargo clippy over the workspace with all
targets and all features, clean.

## 053: A private address is the one he is most likely to type

The client refused every address that was not a public host: loopback, 10/8, 172.16/12, 192.168/16,
link-local, and any name without a dot or ending in .local, .internal or .lan. The reasoning was
that a server on a private network is not something a feed client should talk to.

That reasoning is wrong for this client. He runs his own server at home, in Docker, on a private
address, and that is the instance he is most likely to point the client at. The refusal was also
silent about the reason: the window said the address points at a private network, which tells a
person their setup is not supported when in fact it is the setup they have.

So private and LAN addresses are allowed. What is still refused is an address that is not a host at
all (0.0.0.0 and ::), anything that is not https, and an address carrying a name and password. The
check stays in one place, `parse_public_https`, and the web client's sentence for it changed with
it.

Checked: the tests in `kokofeed-http/src/url_check.rs` now assert that loopback, the three private
ranges, link-local, a bare name, `.local` and `.internal` all parse, and that 0.0.0.0, ::, http and
a URL with credentials are still refused. Not run: a client pointed at a private address on a
network, which the build host cannot do from inside its own container network without a second
machine.

## 054: A keystore that does not answer is said out loud, and no plaintext fallback is silent

Decided 2026-12-29, after the desktop client was run against a server on a private address and the sign-in reached the end of OAuth and then could not be saved.

The client keeps tokens and keys only in the operating system's keystore, and a keystore that does not answer is a failure rather than something it works around: the window says so, and nothing writes a token to a file in the clear. That stays. The sign-in screen makes a promise in the same words ("Kokofeed never sees your password, and keeps its keys in the system keystore"), and a client that quietly dropped a token into a dotfile the first time a keyring was missing would break that promise at exactly the moment the person was not looking.

What was wrong was not the refusal, it was the telling. The keystore failure shared the one message line with every other kind of news, so pressing Refresh after a failed save replaced the only sentence explaining why with a note about there being no account. The sentence also named a component the person had never heard of, and the detail went nowhere: no details button, because the sentence has no colon to split on, and nothing printed, so the failure left no trace for anyone debugging it either.

The standing failure now has its own line above the message line, out of reach of every other message, cleared the moment a keystore call answers rather than when everything else also goes right. Its words name what to start. Its detail goes to stderr with the other failures.

**The fallback is opt-in, and it is the next change rather than this one.** A single file with 0600 permissions, off by default, offered by the standing line itself with the warning in the words rather than in a tooltip. It is a separate change because it moves where secrets are written, and that deserves its own tests (the permissions, and that it is off unless chosen) rather than riding along with a display fix. Until it lands, a machine whose keyring does not answer cannot use the desktop client, and the window says so in words that make that plain.

## 055: No notification badge, and that is the shape rather than a gap

Decided 2026-12-30, after a sweep of every client's status surfaces found that none of them has a badge, an unread count or a notification indicator of any kind.

A badge is a number the client has to keep true between loads. None of these clients polls in the background: the desktop fetches when the person asks, the web fetches on a tab, and the Android and iOS apps fetch when they open. A count drawn once and left on screen would be a claim about now that the client stopped checking the moment it drew it, which is the same defect this project keeps hunting: a surface asserting something it does not know.

So there is no badge, and adding one means first adding a background fetch with its own refresh interval, its own failure line for when the refresh stops working, and a decision about what a count means when one account is unreachable and another is not. That is a feature with a plan behind it, not a decoration to hang on the header. Until then the notifications surface says what it fetched and when it failed, and nothing pretends to know how many arrived since.

## 056: A certificate a person has accepted for their own server

A self-hosted instance can present a certificate the device will not take. The client refuses it and, since 01cf8c8, says so. That sentence still leaves the person nowhere to go: their server's certificate is fine to them and the client has no way to hear it. On Android the platform verifier makes it worse than it needs to be, because it labels any PKIX revocation throw as Revoked, so a leaf with no OCSP responder is reported as revoked when it is not.

Trust here is a stored decision about one host and one certificate, made by the person. It is never a setting that turns verification off.

What a person sees when a certificate is refused: the host, the certificate's subject, its issuer, its validity dates, and its SHA-256 fingerprint in groups of four characters. Two actions, "Trust this certificate" and "Cancel". The fingerprint is on the screen before the button, so nothing is trusted by pressing through a dialog.

The refusal has two headlines, decided by the failure kind the client already carries.

- "This device does not trust this certificate." The chain did not reach a root the device knows. The offer to trust follows, because that is usually a self-hosted server whose certificate the person issued themselves.
- "This certificate has been reported as revoked." The platform's revocation check refused it. The offer is still there, because it is still their server, but the paragraph under the headline says plainly that a revoked certificate is usually withdrawn because something went wrong, and that accepting it should be a decision about a server they know is being put right. The detail line carries the platform's own words rather than a summary of them, which on Android can read "Certificate does not specify OCSP responder", so a person reading it is not misled by us either.

The match is the host and the certificate's print, not the port. rustls hands a verifier a host and never a port, and it does not need one: an entry asserts that this certificate belongs to this host, and the port is how the entry got there rather than part of what it says. A host with entries recorded on two ports is answered by whichever print the server presents, which is not a hole, because whoever can present that certificate holds that server's key. The port is kept in the file because it helps a person recognise which account an entry belongs to.

What is stored, per host and port, in the app's own config directory beside the preferences, one file: the host and port, the leaf certificate's SHA-256 fingerprint, the subject and issuer as they were shown, the moment it was trusted, and the build that stored it. It holds no secret. It is readable and removable, and every entry has "forget this certificate" beside it.

How a connection is decided, in one function so there is one answer:

1. No stored entry for the host: the platform verifier decides, exactly as before. A refusal is the sentence above, with the offer to look at the certificate.
2. A stored entry whose fingerprint matches the leaf the server presents: accepted, and the hostname is still checked against the certificate.
3. A stored entry that does not match: refused, loudly, and named as a change. The screen shows both fingerprints, the stored one and the presented one, and says the certificate changed since it was trusted. Trusting the new one is a separate, explicit act; the old entry is replaced only then.
4. Public issuers keep the platform's revocation check. An entry exists only for a leaf the platform refused, so a normal public certificate never takes this path.

What this does not do: no global "ignore certificate problems", no trusting a CA by name, no wildcard for subdomains, no inheritance from a parent host, nothing that applies to a second server.

The limit, stated here so it is not discovered later: only the leaf is pinned. The rest of the chain is whatever the device trusts at that moment, so a changed intermediate is not detected by a stored entry; it is caught only if the device's own trust or revocation check refuses it. A stored entry answers exactly one question, whether the certificate this host presents is the one the person accepted. That is why the changed-leaf sentence sits here beside it.

The trust file does not travel. No backup, no export, no sync, so a restore onto a new device starts with no stored trust, because a decision made on one phone is not a decision made on another. The export action in the appearance panel does not include it. If a full app backup is added later, this note gets a line then; until then the answer is "not carried".

Tests this needs, over the decision function and without a network: no entry refuses; a matching entry accepts; a different fingerprint refuses and reports a change with both prints; an entry for another port or host does not apply; a removed entry refuses again; the file round-trips and an entry with a malformed fingerprint is refused rather than accepted; and a public certificate's path is untouched by an entry for a different host.

The release note line, when it ships: "A certificate your device refuses can now be trusted for that one server, with its fingerprint shown first; a server whose certificate changes after that is refused until you look again."

What a release build does with a certificate the person installed, settled by observation. Both variants' merged manifests carry networkSecurityConfig, and in release that attribute arrives from the rustls-platform-verifier AAR's own manifest rather than from our sources, pointing at the library's file. Read only in the tree, that made it look as if a release build trusted the library's list and nothing else, and as if a certificate installed by hand on the phone would be refused. It is not so. The library verifies through Android's own PKIX machinery, with AndroidCAStore, TrustManagerFactory and PKIXBuilderParameters in its constant pool, and those anchors are the device's system store plus the certificates a person installed. The observation, on the published v0.1.24 APK (sha256 dfd5a0ff004ca05df6f440ed3c70801ebf6576171efef668b75139781d83d62c): with the fixture's CA installed the app signed in and loaded the timeline; with that same CA removed from the device and nothing else changed, Refresh answered "That server's certificate was refused"; with the CA put back, the timeline loaded again. A release build therefore accepts what the device accepts, and the network security config does not decide that question. What is left for this decision is the certificate the device itself refuses, usually a self-signed leaf with no CA behind it, which is the case the offer to trust exists for. The debug variant's own file, android/app/src/debug/res/xml/network_security_config.xml, still trusts the system store and the user store, which is why the fixture works there too.

## 057: A plausible fallback hid a mapping whose branches never fired

The Android screen maps a failure's text to the sentence it shows. Every branch compared a capitalised sentence ("That server's certificate was refused") against a lower case literal, so no branch had ever fired, for any failure, in any build that shipped. Network down, a rejected sign-in, a rate limit, a bad address: each showed the fallback's first clause instead of the advice written for it. The certificate case looked right because the fallback happens to print the same first clause for it, which is why it survived the frame that showed the refusal.

The fallback is the defect, not the comparison. A fallback that is plausible makes a broken branch indistinguishable from a working one from outside, and it removes the only signal that would have sent someone to look. That is the same shape as a check whose failure looks like success.

The rule: a mapping over text built somewhere else is tested branch by branch, and each test asserts something only that branch produces. "There is advice" passes on the fallback, which is how this got through. Text compared against a literal is lower cased first, on both sides, unless the case is the point.

Where it was found: the walk that added the refusal state to the Android screen, 31 December 2026. The state would not apply, and the mapping turned out never to have matched at all.

## 058: A green test run was read as a green build

d4077a4 broke clippy with an index in a match arm (`found[0]`) in a crate whose tests were green, and it was pushed. ci went red on that commit and on the three after it, and nobody saw it for an hour because the next piece of work was already building on top. The rule existed. It was not run, because at that moment the tests passed and the change was small, which is exactly when a rule held in memory gets skipped.

A test run says nothing about lints, formatting or the prose check: they are different checks that fail for different reasons. So the fix is not a stronger intention but a step that cannot be forgotten.

The rule: a push runs the cheap half of the gate first, as a hook rather than a habit. `.githooks/pre-push` runs `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and refuses the push when either fails; `git config core.hooksPath .githooks` enables it once per clone. A window that pushes anything ends by reading ci for those commits in the same window, because a red that sits is a red the next work is built on.
