#!/bin/sh
# Builds the native library for Android and generates the Kotlin bindings next to the app.
# Needs cargo-ndk, the Android NDK (ANDROID_NDK_HOME) and the Rust Android targets.
set -eu
cd "$(dirname "$0")/.."
out=android/app/build/generated
rm -rf "$out"
# The two Android target directories are this script's own output and the largest thing it writes,
# so when room is short they are the first thing to go. They are cleared only when the build cannot
# finish without it: a build that clears its own cache while space is merely tight can never finish
# on a small host, which is how this one thrashed. The room the build needs is what it must write,
# about 3G from cold and about 1G when both directories are already there.
free=$(df -Pk . | awk 'NR==2 {print $4}')
need=1048576
if [ ! -d target/aarch64-linux-android ] || [ ! -d target/x86_64-linux-android ]; then
    need=3145728
fi
if [ "${free:-0}" -lt "$need" ]; then
    rm -rf target/aarch64-linux-android target/x86_64-linux-android
    free=$(df -Pk . | awk 'NR==2 {print $4}')
    need=3145728
fi
if [ "${free:-0}" -lt "$need" ]; then
    echo "not enough room for the Android native build: $(( ${free:-0} / 1024 ))M free, $(( need / 1024 ))M needed" >&2
    exit 1
fi
cargo ndk -t arm64-v8a -t x86_64 -o "$out/jniLibs" build --release -p kokofeed-ffi
cargo build -p kokofeed-ffi --features bindgen
cargo run -q -p kokofeed-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libkokofeed_ffi.so --language kotlin --out-dir "$out/uniffi"
