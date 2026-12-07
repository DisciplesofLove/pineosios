#!/bin/sh
# Builds crates/pine-mobile as a static library for iPhone and the simulator
# and wraps both in Rust/PineMobile.xcframework. Run on a Mac with Xcode and
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
set -e
# CI builds the library before Xcode runs, then passes SKIP_RUST_BUILD=1.
[ "$SKIP_RUST_BUILD" = 1 ] && exit 0
# Xcode's build settings would point the C compiler at one SDK; the loop
# below builds for two, so let each target pick its own.
unset SDKROOT IPHONEOS_DEPLOYMENT_TARGET
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
for t in aarch64-apple-ios aarch64-apple-ios-sim; do
  cargo rustc --release -p pine-mobile --features tls --target "$t" --crate-type staticlib
done
rm -rf ios/Rust/PineMobile.xcframework
mkdir -p ios/Rust
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/libpine_mobile.a -headers crates/pine-mobile/include \
  -library target/aarch64-apple-ios-sim/release/libpine_mobile.a -headers crates/pine-mobile/include \
  -output ios/Rust/PineMobile.xcframework
