#!/bin/sh
# Build the Rust core for the browser into src/wasm. Run from web/.
set -eu
cargo build -p kokofeed-wasm --target wasm32-unknown-unknown --release --manifest-path ../Cargo.toml
wasm-bindgen --target web --out-dir src/wasm ../target/wasm32-unknown-unknown/release/kokofeed_wasm.wasm
