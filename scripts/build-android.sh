#!/bin/sh
# Builds the native library for Android and generates the Kotlin bindings next to the app.
# Needs cargo-ndk, the Android NDK (ANDROID_NDK_HOME) and the Rust Android targets.
set -eu
cd "$(dirname "$0")/.."
out=android/app/build/generated
rm -rf "$out"
# These two directories are this script's own output and they are large, so a host that runs out of
# room between builds is a real case. They are cleared only when the build would otherwise die for
# want of room: clearing them on every build throws away work that was nearly finished, and a build
# that deletes its own cache while space is merely tight can never finish on a small host.
free=$(df -Pk . | awk 'NR==2 {print $4}')
if [ "${free:-0}" -lt 3145728 ]; then
    rm -rf target/aarch64-linux-android target/x86_64-linux-android
    free=$(df -Pk . | awk 'NR==2 {print $4}')
fi
if [ "${free:-0}" -lt 3145728 ]; then
    echo "not enough room for the Android native build: $(( ${free:-0} / 1024 ))M free, 3G needed" >&2
    exit 1
fi
cargo ndk -t arm64-v8a -t x86_64 -o "$out/jniLibs" build --release -p kokofeed-ffi
cargo build -p kokofeed-ffi --features bindgen
cargo run -q -p kokofeed-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libkokofeed_ffi.so --language kotlin --out-dir "$out/uniffi"
