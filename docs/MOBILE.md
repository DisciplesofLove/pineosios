# PineOS on Android and iOS

PineOS also runs as an app on ordinary phones. The phone keeps its own OS,
kernel and radio; the app runs the same Rust system service, Joy agent and
Aurora shell as the PinePhone build, and does calls, texts, Wi-Fi and battery
through the phone's own APIs.

| | Android | iOS |
|---|---|---|
| How it runs | Home-screen launcher (pick it under Settings > Apps > Default apps > Home app), plus a normal app icon | Regular app (iOS doesn't allow replacement home screens) |
| Calls | Starts the call directly after Joy asks you (CALL_PHONE); can end calls (Android 9+) | Opens Apple's "Call?" prompt; can't end calls |
| Texts | Sends directly (SEND_SMS); reads the inbox (READ_SMS, sideloaded builds; Google Play only allows this for the default SMS app) | Opens a filled-in Messages sheet, you tap Send; can't read texts |
| Wi-Fi | Lists networks (needs location permission); joining opens Android's Wi-Fi panel with the network suggested (Android 10+) | Can't list networks; joins by name with the Hotspot entitlement; shows the current network |
| Battery | Yes | Yes |
| Joy / World AI | Connects to JoyCreate on your PC from Settings; offline assistant otherwise | Same |

![Home, Joy, call and settings in the app shell](screens/mobile-home.png)

## Joy, JoyCreate and World AI

Joy on the phone talks to **JoyCreate's API Gateway on your PC** over your
own Wi-Fi, and JoyCreate is what takes part in World AI. Chats go from the
phone to your PC and nowhere else.

1. In JoyCreate on the PC: turn on **API Gateway**, open it to the local
   network, and make a key (allow agents for the key if you want the
   Assistant or your agents to answer).
2. On the phone: **Settings > Joy · World AI**. Tap **Find my PC** (looks for
   JoyCreate on the same Wi-Fi, port 33110) or type the PC's address, paste
   the key, tap **Connect**.
3. Under **Who answers** pick Joy AI · World AI (the default), your main
   model, the Assistant on your PC, or one of your agents.

![Joy settings](screens/mobile-joy-settings.png)

The gateway answers in plain text and has no tool calling, so the phone
describes its tools (call, text, Wi-Fi, battery, reminders) in the prompt
and Joy asks for one with a single JSON line; see
`crates/pine-agent/src/remote.rs`. Calls and texts still need your yes on
the phone, whatever the model says. The address, key and choice are kept in
the app's private folder (`joy.json`). The connection is plain http, which
is what the gateway speaks; keep it to networks you trust.

### Talking to Joy

Joy listens and talks back, like Siri, alongside typing (Android for now).

* **Tap the mic** on the home screen's "Ask Joy anything" bar, or next to
  the message box in Joy. Your words show in the box as you speak; when you
  stop, Joy gets them and reads the answer aloud. Tap the mic again to stop.
* **Speaker button** (Joy's header) turns spoken replies on or off. Typed
  questions always get text only.
* **Hey Joy** (Joy's header): while PineOS is on screen, it listens quietly
  for "Hey Joy". Say "Hey Joy" and then your question, or both in one breath
  ("Hey Joy, set a timer for 10 minutes"). It stops when PineOS leaves the
  screen or the phone locks; it is not an always-on wake word.
* **As the phone's assistant**: pick PineOS under Settings > Apps > Default
  apps > Digital assistant app. Then swiping up from a bottom corner (or
  holding Home with the button bar) opens Joy already listening. A headset's
  voice button does the same.
* When Joy asks you something back, it listens for your answer.
* **Calls and texts still need a tap.** Joy reads out what it's about to do
  and says "Tap Yes on the screen"; it never takes a spoken yes.

* **Joy's voice** is Joanna, the same natural voice the JoyCreate CRM uses
  when it calls you. JoyCreate on the PC makes the audio
  (`POST /v1/audio/speech` on the API Gateway, through Telnyx with the CRM's
  Telnyx key and call voice) and the phone plays it. When the PC can't be
  reached, or has no Telnyx key, Joy uses the phone's most natural voice
  instead. Settings > Joy · World AI > Joy's voice can pick a phone voice
  instead; choosing one plays a sample.

Speech to text is Android's own recognizer (Google or Samsung speech
services; it may use the internet), and replies use the phone's
text-to-speech voice. The microphone is asked for the first time you tap the
mic. Code: `android/.../Voice.kt`, the `voice` part of
`crates/pine-mobile/src/bridge.js`; test: `crates/pine-mobile/tests/voice.mjs`.

![Joy reading out a text it needs your yes for](screens/mobile-voice.png)

### Away from home

The phone doesn't run the AI; your PC does. Away from your Wi-Fi the phone
needs a way to reach the PC. Run `deploy/pc/joy-remote.ps1` on the PC (in
PowerShell); it checks the gateway and prints what to enter on the phone.

| Way | What you enter on the phone | Notes |
|---|---|---|
| **Tailscale on both** (`-Mode tailscale`, recommended) | The PC's Tailscale address, like `100.101.102.103` | Private and encrypted; nothing is open to the internet. Needs the Tailscale app on the phone (Android, iOS, and Linux on the PinePhone). Works with every PineOS build. |
| **Tailscale Funnel** (`-Mode funnel`) | A fixed link, `https://your-pc.your-tailnet.ts.net` | Nothing to install on the phone, link never changes. The gateway becomes reachable from the internet, protected by its key. |
| **Cloudflare quick tunnel** (`-Mode cloudflare`) | An `https://….trycloudflare.com` link | No account needed, but the link changes each time the tunnel starts. Also open to the internet behind the key. |

Https links need TLS, which the Android and iOS app builds (`tls` feature)
and the PinePhone package (`remote-tls`) all turn on.

**Telegram.** JoyCreate's Assistant already answers you on Telegram through
your BotFather bot, and that keeps working from the Telegram app on any
phone. PineOS itself can't use that bot as its line to the PC: a bot only
hears people, not other programs using its own token, and JoyCreate is
already the one listening on it. To get the same Assistant inside PineOS,
connect as above and pick **The Assistant on your PC** under "Who answers"
(the key must allow agents).

## How it fits together

```
 Kotlin / Swift app                       Rust (crates/pine-mobile)
 ───────────────────                      ─────────────────────────
 WebView  ── taps (bridge.js) ─────────▶  ui.rs: UiAction → bus calls → pine-shell HTML
          ◀── pine.render(html) ───────
                                          system.rs (shared with the pineos binary)
                                            ├─ Joy agent (pine-agent)
 AndroidPlatform / IOSPlatform  ◀──────     └─ pine-hal host backend: "phone.dial",
   (TelephonyManager, SmsManager,              "sms.send", "wifi.scan", "power.battery" …
    WifiManager / CallKit, MessageUI,          JSON in, {"ok":…} or {"error":…} out
    NEHotspot, UIDevice)
```

* `crates/pine-hal/src/host.rs`: the hardware backend for phone OSes. Once
  an app installs a `Platform`, `Hal::detect()` uses it.
* `crates/pine-mobile`: the library both apps link. C ABI in
  `include/pineos.h` (iOS), JNI in `src/android.rs` (feature `android`).
* `android/`: Gradle project, Kotlin. `ios/`: Swift sources plus an XcodeGen
  spec.

## Test without a phone

```sh
CARGO_TARGET_DIR=/tmp/pine-target cargo test -p pine-hal -p pine-mobile
CARGO_TARGET_DIR=/tmp/pine-target cargo build -p pine-mobile --example webview_host
node crates/pine-mobile/tests/webview.mjs /tmp/pine-target/debug/examples/webview_host
node crates/pine-mobile/tests/voice.mjs /tmp/pine-target/debug/examples/webview_host
node crates/pine-mobile/tests/atom_done.mjs /tmp/pine-target/debug/examples/webview_host
```

The last step drives the real page in headless Chromium (needs Playwright):
asking Joy to text, confirming, dialing, and joining Wi-Fi.

## Build the Android app

Needs Android Studio (or the SDK + NDK), Rust, and:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
cd android && ./gradlew installDebug     # builds the Rust library first
```

Then press Home and choose PineOS, or open it from the app drawer.

Built this way on Windows on 2026-11-24 (debug APK, arm64-v8a and x86_64,
with `tls`), with no source changes. Two things to know on Windows:

* Gradle 8.10.2 runs on Java up to 23. Android Studio 2026.2 bundles Java
  25, so point `JAVA_HOME` at a JDK 21.
* If your user folder has a space in its name, Java can fail with "Unable
  to establish loopback connection". Give it a temp folder without spaces:
  `$env:JAVA_TOOL_OPTIONS="-Djdk.net.unixdomain.tmpdir=C:\Users\Public\jdktmp"`
  before `.\gradlew.bat assembleDebug`.

## Build the iOS app

Needs a Mac with Xcode, Rust and XcodeGen:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
brew install xcodegen
cd ios && ./build-rust.sh && xcodegen && open PineOS.xcodeproj
```

Set your team under Signing. Joining Wi-Fi needs the Hotspot Configuration
and Access Wi-Fi Information capabilities on your Apple developer account.

## Not done yet

* The Android app builds and runs in the Android 15 emulator (home, Joy
  answering a battery question through Android's own battery reading,
  Settings with the Wi-Fi list, the dialer). It hasn't run on a real phone yet. The iOS
  app hasn't been built: that needs a Mac with Xcode. The Rust library compiles for
  `aarch64-linux-android`, `x86_64-linux-android`, `aarch64-apple-ios` and
  `aarch64-apple-ios-sim`, and the shell page is tested in Chromium.
* Voice (Voice.kt) hasn't been compiled or run on a phone yet. iOS has no voice yet.
* Incoming calls and texts don't raise PineOS notifications yet.
* The JoyCreate connection is tested against a stand-in gateway that behaves
  like `joy-gateway` (text answers, key check), not yet against JoyCreate itself.
* `joy-remote.ps1` and https links haven't been run against a real PC and tunnel yet.
