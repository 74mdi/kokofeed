# Changelog

## Unreleased

- Nothing yet.

## 0.1.0-alpha.4

- Web: search for people and posts, a profile view with follow, mute and block, and drafts that survive closing the composer.
- Core: search, profiles and relationship changes for both networks, also available to the Android and iOS bindings.
- iOS CI builds the simulator app for arm64 only.

Still never run signed in against a live account. Search and profile screens are not in the Android and iOS apps yet.

## 0.1.0-alpha.3

- Desktop: post from the home screen.
- Android app (Compose) with sign-in, home, like and boost, and posting. The APK is signed with the debug key for now, so Android will warn about it.

## 0.1.0-alpha.2

- Desktop client (iced) for Linux, Windows and macOS: sign-in, unified home, like and boost. Release builds are produced by the release workflow.
- Web: thread view and notifications.

## 0.1.0-alpha.1

First public build. Only the web client is packaged. The desktop, Android and iOS clients are not built yet, so there are no installers.

- Web client at https://kokofeed.pages.dev/app/: sign in to Bluesky or Mastodon, a home timeline that merges your accounts, like and boost, reply and post, four themes.
- Bluesky sign-in uses OAuth with PKCE, PAR and DPoP. Mastodon registers an app on your instance and uses code flow with PKCE. Tokens are encrypted in the browser and never leave it.
- Protocol crates for Mastodon and Bluesky with tests against recorded responses.

Known limits: the signed-in parts (timeline, likes, posting, token refresh) have only been tested against scripted responses, not a live account. No threads, profiles, search or notifications in the web client yet. No offline mode.
