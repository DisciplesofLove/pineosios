# Joy for iPhone

The iPhone version of the Joy phone. It's a Swift app around a shared Rust
core. The same core runs the Android app and the PinePhone OS, which live in
the `pineos` repo. This repo keeps its own copy of that core, so you can
build it without access to `pineos`.

What the iPhone version is meant to become, and what iOS does and doesn't
allow, is in [docs/IPHONE-PLAN.md](docs/IPHONE-PLAN.md). There are clickable
mockups of the screens too. Ask Terry for the link.

## What's where

| Path | What it is |
|---|---|
| `ios/` | The iPhone app: Swift sources, an XcodeGen spec (`project.yml`), the app icon, and `build-rust.sh` |
| `ios/PineOS/ShellView.swift` | WKWebView that shows the Joy UI. Taps go to Rust through the `pine` message handler |
| `ios/PineOS/IOSPlatform.swift` | Calls, texts, Wi-Fi and battery done with iOS APIs, answering the Rust core's hardware calls |
| `crates/pine-mobile/` | The Rust library the app links (C header in `include/pineos.h`). Its `src/bridge.js`, `space.js` and `avatars.js` are the Joy Space home screen and Joy UI, shared with Android |
| `crates/`, `vendor/` | The rest of the Rust core: Joy agent, apps, p2p chat. A copy of `pineos`, see below |
| `.github/workflows/ios.yml` | Builds on a GitHub Mac and uploads to TestFlight |
| `docs/` | `IPHONE-PLAN.md` (the plan), `IOS-TESTFLIGHT.md` (Apple account setup), `MOBILE.md` (how the mobile apps work) |

## Build on a Mac

Needs Xcode 26 or newer, Rust (<https://rustup.rs>) and XcodeGen.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
brew install xcodegen
cd ios
./build-rust.sh        # builds Rust/PineMobile.xcframework (device + Apple-silicon simulator)
xcodegen               # makes PineOS.xcodeproj
open PineOS.xcodeproj
```

In Xcode, pick your team under Signing & Capabilities and run. The
simulator slice is arm64 only, so use an Apple-silicon Mac. Xcode runs
`build-rust.sh` before each build. To skip that when you're only changing
Swift, set the build setting `SKIP_RUST_BUILD=1`.

Joy talks to JoyCreate on Terry's PC (the API Gateway on port 33110, or
Terry's Cloudflare Tunnel link). Enter it in the app under Settings > Joy ·
World AI. Ask Terry for an address and key.

## TestFlight

See [docs/IOS-TESTFLIGHT.md](docs/IOS-TESTFLIGHT.md). Once the four App
Store Connect secrets are set, every push to `main` builds and uploads.

## Keeping the core in step with pineos

The Rust core and Joy Space screens are developed in `pineos`, mostly for
the Android app. To bring their changes here:

```sh
scripts/sync-core.sh /path/to/pineos   # copies crates/, vendor/, Cargo.*; records the commit in CORE_VERSION
```

Swift work stays in `ios/`. If you need to change the Rust core or the
shared JS, make the change in `pineos` too (or send it to Terry), or the
next sync will undo it.

## State today

- The Rust core compiled for `aarch64-apple-ios` and `aarch64-apple-ios-sim` before the p2p Messenger was added. Nobody has built it for iPhone since then.
- The Swift app has never been built or run yet. Expect some fixes on the first build.
- Not started: iPhone voice (talk to Joy), widgets, Siri / App Intents, Live Activities, push. See the phases in the plan.
