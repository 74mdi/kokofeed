# Contributing

- One logical change per commit, conventional commit style (`feat:`, `fix:`, `docs:`).
- Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` before you push.
- No `unwrap`, `expect` or panics in non-test code. Return a typed error.
- No TODOs, stubs or fake data in shipped code.
- Write plain, short prose. No filler.

## Writing

Prose and code comments follow the humanizer and anti-slop rule sets: say the point directly, no staged openers or closers, no stock AI words, no comments that restate the code. `scripts/prose-check.py` catches the mechanical ones in CI. The rest is review.
