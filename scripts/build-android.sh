#!/bin/sh
# Builds the native library for Android and generates the Kotlin bindings next to the app.
# Needs cargo-ndk, the Android NDK (ANDROID_NDK_HOME) and the Rust Android targets.
set -eu
cd "$(dirname "$0")/.."
out=android/app/build/generated
rm -rf "$out"
cargo ndk -t arm64-v8a -t x86_64 -o "$out/jniLibs" build --release -p kokofeed-ffi
cargo build -p kokofeed-ffi --features bindgen
cargo run -q -p kokofeed-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libkokofeed_ffi.so --language kotlin --out-dir "$out/uniffi"
