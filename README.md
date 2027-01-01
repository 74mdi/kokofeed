# Kokofeed

A native client for Bluesky and Mastodon. One app, several accounts, any server. It talks straight to your PDS or instance. There is no Kokofeed backend, and your keys stay on your device.

![Home timeline, dark theme](docs/img/home-dark.png) ![Thread view, dark theme](docs/img/thread-dark.png) ![Home timeline, light theme](docs/img/home-light.png)

The screenshots are the real web components rendered with sample posts, not a signed-in account.

## Status

Pre-release. The newest build is on the [releases page](https://github.com/74mdi/kokofeed/releases). Read [PROGRESS.md](PROGRESS.md) for the exact state of each part. The short version:

- **Run against a real account:** Bluesky sign-in, home timeline and paging, token refresh, like and unlike, search, profile lookup and notifications, through the Rust core in a scripted run. Nothing else has touched a live account.
- **Tested with scripted responses only:** posting, follow, mute and block, threads, Mastodon end to end. No Mastodon account has been used.
- **Launched, against a test server:** the Linux desktop app and the Android app. The desktop app signs in through the system browser, draws the timeline, and keeps the account in the system keystore or, if you choose it, in the opt-in file. The Android app was installed and launched on a redroid emulator, signed in there and posted. Neither has been used against bsky.app or mastodon.social, and the Android app has not been run on a physical device.
- **Launched, on a simulator:** the iOS app. The simulator build installs, launches, and draws its sign-in screen (`docs/img/ios-first-launch.png`); the CI step now fails only when the process it launched is gone. It has not run on a phone, and an unsigned simulator build has no keychain, so signing in on iOS is untested.
- **Compiles on CI, never launched:** the desktop app on macOS and Windows.
- **Web client:** deployed at https://kokofeed.pages.dev/app/. Run in headless Chromium: the page loads, wasm starts, the sign-in screen draws, and one session against a test server signed in, posted and drew the timeline. Not tried: a real Bluesky or Mastodon account, a mobile browser, Firefox or Safari, and the parts that are only type-checked and built (compose and reply, thread view, notifications, search with follow and mute).

## What is in it

A Rust core shared by every client: desktop (iced), Android (Compose), iOS (UIKit) and web (Svelte over WASM). Sign-in uses OAuth for both networks (atproto OAuth with PKCE, PAR and DPoP; Mastodon code flow with PKCE). Tokens go in the platform keystore or encrypted browser storage and are never logged.

The look comes from [koko](https://github.com/74mdi/koko): Paper Mono, sharp corners by default, four built-in themes, and in the web app an accent and a corner shape of your own.

![The display panel in the web app](docs/img/display-dark.png)

Decisions and the reasons for them are in [docs/decisions.md](docs/decisions.md).

## Install

Builds for each release are on the [releases page](https://github.com/74mdi/kokofeed/releases) with a `SHA256SUMS` file. Check it before you run anything:

```
sha256sum -c SHA256SUMS
```

The Android APK is signed with this project's own release key, not a debug key: the certificate in the v0.1.15 APK reads `CN=Kokofeed, O=Kokofeed, C=MA` with SHA-256 `59654b000cf64293974c05722b3a212c80bb9433b987717d651c122b0cbf9218`, so Android will not warn you about a debug certificate. Installing it still means allowing installs from outside Play. There is no iOS installer yet; it needs Apple signing.

## Build

```
cargo test --workspace
cd web && npm install && npm run wasm && npm run build
```

Rust 1.89 or newer. Android and iOS builds are described in `scripts/build-android.sh` and `scripts/build-ios.sh`.

## Checks

`scripts/gate.sh` runs the five commands ci runs, in the same order and with the same flags: `cargo fmt --all --check`, clippy over the workspace with every target and feature and `-D warnings`, the workspace tests with every feature, `cargo deny check`, and `scripts/prose-check.py`. Each step writes its own output to `/tmp/kokofeed-gate-<step>.log` and keeps its own exit code, and the script fails if any of them failed or if the test step ran no suites at all. Run it before pushing; a pass here is meant to mean what a pass there means.

The `ios` workflow is the one place a red mark does not mean a break. Its build job needs a macOS runner, and this account is often refused one: GitHub then abandons the queued job with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts", and a cancelled job counts towards the run's conclusion even when a second attempt passed. Read the `verdict` job rather than the run's colour. It is green when a build passed and red only when one actually ran and failed, and its summary lists each build job and what it did. A red `ios` run with a green verdict means the queue, and the iOS build shipped.

## Licence

MIT. By [7amdi](https://7amdi.is-a.dev). Paper Mono is under the SIL Open Font Licence, see `design/fonts/OFL.txt`.
