# Contributing

- One logical change per commit, conventional commit style (`feat:`, `fix:`, `docs:`).
- Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` before you push.
- No `unwrap`, `expect` or panics in non-test code. Return a typed error.
- No TODOs, stubs or fake data in shipped code.
- Write plain, short prose. No filler.
