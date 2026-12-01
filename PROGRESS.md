# Progress

Honest status. Items are marked **tested**, **compile-only** or **untested**.

## Phase 0: repo, CI, site

- [x] Public repo, fresh history, MIT licence.
- [x] `kokofeed-model` with the brand constants. Tested (`cargo test`).
- [x] CI: fmt, clippy with unwrap/expect/panic denied, tests, gitleaks, metadata check.
- [x] Cloudflare Pages site live at https://kokofeed.pages.dev, deployed by hand with wrangler. Checked with `scripts/check-metadata.py https://kokofeed.pages.dev`: `/oauth/client-metadata-web.json` returns 200, `application/json`, no redirects, and passes the atproto field rules. Tested against the live site on 2026-12-01.
- [ ] Deploy from CI on tag (needs the release workflow, phase 7).
- Not yet verified: that a real Bluesky server accepts this client_id. That needs the OAuth code from phase 3.

## Not started

Phases 1 to 8 from the brief. Nothing past phase 0 exists yet. No client builds, no protocol code.
