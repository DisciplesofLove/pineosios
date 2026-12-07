# PineOS architecture and roadmap

## Layers

```
 ┌──────────────────────────────────────────────────────────────┐
 │ Apps: dialer, messages, settings, camera, browser, store     │  Dioxus, JoyCreate apps
 ├──────────────────────────────────────────────────────────────┤
 │ Shell: Joy OS look (Aurora theme), lock screen, top bar,     │  pine-shell (M2)
 │        dock/launcher, notification drawer, agent overlay     │  Dioxus + joy-theme
 ├──────────────────────────────────────────────────────────────┤
 │ System bus (JSON lines on /run/pineos/bus.sock; D-Bus bridge)│  pine-core
 ├───────────────┬────────────────┬─────────────────────────────┤
 │ System daemon │ Agent daemon   │ Notifications, permissions  │  pineos, pine-agent
 │ (phone, sms,  │ (planner, tool │ contacts, settings store    │
 │ wifi, power)  │ policy, memory)│                             │
 ├───────────────┴────────────────┴─────────────────────────────┤
 │ HAL: EG25-G modem (AT / ModemManager), NetworkManager, sysfs,│  pine-hal
 │      libcamera, PipeWire, iio sensors, backlight             │
 ├──────────────────────────────────────────────────────────────┤
 │ Linux kernel: mainline + PinePhone patches (megi), eg25-mgr  │  not Rust; reused
 └──────────────────────────────────────────────────────────────┘
```

Why Linux and not a from-scratch Rust kernel: drivers for the A64 display,
modem power sequencing, Wi-Fi (RTL8723CS), camera (OV5640) and power
management already exist and work in mainline. Writing those again would take
years before the phone could make a call. Everything above the kernel is Rust.

## Key design choices

* **One namespace for apps and the agent.** Bus methods and agent tools share
  names (`sms.send` is service `sms`, method `send`). Every capability added
  to the OS is automatically usable by the assistant.
* **Sensitive tools need consent.** Calls, texts (and later payments, posting,
  deleting) are marked `sensitive`; the agent stops and asks before running
  them. Policy will become per-tool and per-contact.
* **Pluggable AI backend.** `AiBackend::next_step(history, tools)` returns a
  tool call or a reply. `LocalBackend` works offline; `RemoteBackend` speaks
  the OpenAI-compatible tool-calling API; a Joy/World AI backend and an
  on-device model (llama.cpp / candle) can be added side by side.
* **Looks and thinks like JoyCreate.** The phone shell is Dioxus 0.7, the
  same UI stack as joycreate-rust, styled by its `joy-theme` crate (Aurora
  tokens, glass windows, the dock, the top bar) adapted to a 720x1440 touch
  screen. The agent reaches Joy/World AI through JoyCreate's API Gateway
  (OpenAI-style, model `joy-ai`), so World AI's rule holds: chats stay on the
  owner's devices; only add-on weights, hashes and scores join the network.
  Later the phone can join World AI areas in `pull` mode itself.
* **Simulated hardware everywhere off-device.** The same binary runs in CI,
  on a laptop and under QEMU with `PINEOS_HAL=sim`.

## Roadmap

| Milestone | Goal | Done when |
|---|---|---|
| **M0** (this) | Workspace, bus, HAL traits + sim, agent loop with consent, text shell, aarch64 static build | `pineos demo` passes on x86 and under qemu-aarch64 ✅ |
| M1 | Runs on the phone | Boot postmarketOS, run `pineos daemon` as a service; real SMS send/receive, dial, Wi-Fi join, battery verified on hardware; ModemManager D-Bus backend |
| M2 | Graphical shell | Dioxus shell with joy-theme on a kiosk Wayland compositor (cage, later Smithay): lock screen, top bar, dock launcher, notification drawer, agent overlay (hold power button to talk) |
| M3 | Core apps | Dialer (incoming call UI, audio routing via PipeWire/ALSA UCM), Messages, Contacts, Settings, Camera (libcamera), Browser (WebKitGTK or Servo shell) |
| M4 | Agentic layer | Joy/World AI backend ✅ (via JoyCreate API Gateway), voice in/out (whisper.cpp / Piper), long-term memory, scheduled tasks, per-tool permission policy, audit log of agent actions |
| M4b | Joy Wireless | Carrier service on Reach Platform: read ICCID (AT+QCCID), in-phone activation, APN and VoLTE profile for the EG25-G. PinePhone takes physical nano-SIM only (no eSIM) |
| M5 | Apps platform | App manifest + sandbox (Landlock/namespaces), bus permissions per app, apps expose their own tools to the agent, web-app support |
| M6 | Daily-driver polish | Suspend/resume with modem wake, power tuning, OTA updates, image builder (pmbootstrap or mkosi) for a flashable PineOS image |

## Open questions

* Should PineOS reuse joycreate-rust crates directly (joy-theme, joy-llm,
  joy-assistant) as git dependencies, or copy what it needs?
* PinePhone or PinePhone Pro? (Pro is RK3399S; only the HAL and build target change.)
