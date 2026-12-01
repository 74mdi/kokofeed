#!/bin/sh
# Builds the native library for iOS, generates the Swift bindings and packs an xcframework.
# Needs a Mac with Xcode and the Rust iOS targets.
set -eu
cd "$(dirname "$0")/.."
rm -rf ios/Generated ios/Frameworks target/ios-bindings target/ios-headers
mkdir -p ios/Generated ios/Frameworks target/ios-headers
cargo rustc --release -p kokofeed-ffi --lib --crate-type staticlib --target aarch64-apple-ios
cargo rustc --release -p kokofeed-ffi --lib --crate-type staticlib --target aarch64-apple-ios-sim
cargo build -p kokofeed-ffi --features bindgen
cargo run -q -p kokofeed-ffi --features bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libkokofeed_ffi.dylib --language swift --out-dir target/ios-bindings
cp target/ios-bindings/*.h target/ios-headers/
cp target/ios-bindings/*.modulemap target/ios-headers/module.modulemap
cp target/ios-bindings/*.swift ios/Generated/
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libkokofeed_ffi.a -headers target/ios-headers \
  -library target/aarch64-apple-ios-sim/release/libkokofeed_ffi.a -headers target/ios-headers \
  -output ios/Frameworks/KokofeedFFI.xcframework
