# Kokofeed

A native client for Bluesky and Mastodon. One app, several accounts, any server. It talks straight to your PDS or instance. There is no Kokofeed backend.

Status: phase 0. The repo, CI and a landing page exist. There is no usable app yet. See [PROGRESS.md](PROGRESS.md) for what works and what does not.

## Plan

A Rust core shared by every client: desktop (iced), Android (Compose), iOS (UIKit) and web (Svelte over WASM). The look comes from [koko](https://github.com/74mdi/koko): Paper Mono, sharp corners by default, and a theme you can change fully, in every client.

Decisions and the reasons for them are in [docs/decisions.md](docs/decisions.md).

## Build

```
cargo test --workspace
```

## Licence

MIT. By [7amdi](https://7amdi.is-a.dev). Paper Mono is under the SIL Open Font Licence, see `design/fonts/OFL.txt`.
