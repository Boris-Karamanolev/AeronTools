# Architecture

One Rust core runs every platform. The apps are thin: they show the core's state, send it the user's
changes, and make the few OS calls only they can make. A change to the core reaches the Mac app, the
Windows/Linux app and the Steam Deck panel alike.

```text
          Mac app (SwiftUI)      Windows/Linux app (React + Tauri)      Steam Deck panel (Decky)
                 │ UniFFI (core/ffi)          │ Tauri commands                  │ HTTP on 127.0.0.1
                 └────────────────────────────┼───────────── aeron-daemon (core/daemon) ┘
                                              ▼
                                  AeronCore (core/engine)
                     decisions, device protocols, state, preferences, events
                                              │
                      PlatformBackend: macOS │ Windows │ Linux (platforms/*/backend)
                                              │
                                   devices, displays, OS
```

## Where each system lives

| System | Decided in the core | Platform-specific part |
|---|---|---|
| Logitech, Keychron and Razer devices | `core/protocols` (HID++, Keychron 4K, Razer Chroma), `core/engine/src/hid_devices/` | none: hidapi on every OS |
| Mouse buttons, gestures, scrolling, F-key remapping | `core/engine/src/input_session/`, `hid_input.rs` | macOS only by design; posting the key or click is `platforms/macos/backend/input_perform.rs` |
| G keyboard Game Mode key | the same sessions, listen-only for a G keyboard | none: a session runs for it on every OS |
| Low-battery notifications | `battery_alerts.rs`, `aeron_core/alerts.rs` | showing the notification: Swift `UNUserNotificationCenter`, Tauri notification plugin |
| Device, dock and network change events | `device_events.rs`, `watcher.rs` | the OS notification APIs, in the same file per OS |
| Dock port layout | `core/protocols/src/dock_topology.rs` | reading the USB tree: each backend's `docks.rs` |
| Dock Ethernet link | `net_link.rs` | per OS in the same file |
| Monitor brightness, volume, input (DDC/CI) | `core/protocols/src/ddc.rs`; scaling a level to the monitor's range in `display_list.rs`; the coalescing write queue in `ddc_queue.rs` | the I2C transport, in each backend's `ddc.rs` |
| Built-in screen off/on, new-monitor levels, brightness schedule | `display_policy.rs` (tested); switching the screen in `platforms/macos/backend/macos/displays.rs`, with the panel kept in `builtin_state.rs` | Mac app: watching the screens and acting on the decisions; Apple displays' native brightness and gamma in `DisplayHardwareManager.swift` |
| Keep-awake | `keep_awake.rs`, `aeron_core/caffeine.rs` | the power assertion per OS |
| Temperatures and power | the backends' `thermals.rs` and `power.rs` | SMC/IOKit, hwmon/sysfs, PDH/`GetSystemPowerStatus` |
| Game Mode (Mac only) | `aeron_core/game_mode.rs`; `platforms/macos/backend/macos/game_mode.rs` drives Apple's `gamepolicyctl` | none: the other backends keep the trait's unsupported default, and neither the Windows/Linux app, the Steam Deck panel nor the daemon's API has it (`supports_game_mode`) |
| Preferences | `preferences.rs` (`preferences.json`, one file for every app) | none |
| Which settings each platform supports | `PlatformCapabilities` in `core/protocols/src/models.rs` | each UI hides what its platform lacks; `scripts/parity` checks it in CI |

## What stays in each app on purpose

- **Mac app:**
  - menu bar, popover and settings UI;
  - the on-screen indicator, media keys and global shortcuts;
  - Wireless Display (screen capture, the virtual display, the web stream);
  - audio switching, the keyboard backlight, gamma dimming, and Apple displays' native brightness.

  Its preferences, sensors, Game Mode, DDC, keep-awake, battery alerts, display decisions and built-in screen switching all come from the core.
- **Windows/Linux app:** the UI, the tray, the global shortcuts, launch at login and showing notifications. Every change goes through one `apply_action` command, the same `Action` enum the daemon serves at `/api/action` (`core/daemon/src/action.rs`), and answers with the snapshot after it.
- **Steam Deck panel:** the UI. It talks to `aeron-daemon`, which wraps the same `AeronCore`.

The Tauri app ships for Windows and Linux only. It still compiles on a Mac for development, but the
Mac has no engine-driven display policy: there the SwiftUI app watches the screens.

## Known duplication

No behaviour is written twice between the apps any more. Built-in screen switching was the last:
the Mac app had its own copy, and now uses the engine's. The engine saves the panel's ID and
brightness in the app's macOS preferences, so after a crash or relaunch it still knows which panel
to turn back on and at what brightness.

The three hardware backends still repeat one another in small ways:

- **Display assembly.** Each backend builds its `ExternalDisplayInfo` by hand, field by field:
  `platforms/macos/backend/macos/backend.rs`, `platforms/windows/backend/windows/displays.rs` and
  `platforms/linux/backend/linux/displays.rs`. They share the input-source list and the display
  list itself (`core/engine/src/display_list.rs`), but not the construction or its defaults.
- **Empty wattage values.** "No power data" is a `WattageSnapshot` spelled out with every field
  empty in the macOS and Windows backends and again in `core/engine/src/lib.rs`.
- **Thermal thresholds.** Linux and Windows each turn a temperature into a pressure level with
  their own ladder, and the numbers differ: 70/82/92 °C on Linux, 72/85/95 °C on Windows. macOS
  reads the system's thermal state instead.

None of these has caused a bug yet. A change to one of them has to be made in each backend.

## Checks

- **Rust unit tests:** protocols, display policy, battery alerts, and replays of recorded device traffic.
- **Compile checks:** Linux and Windows.
- **Mac app tests.**
- **UI tests:** the Windows/Linux settings window and the Steam Deck panel's logic.
- **Parity check:** every user-facing field is accounted for in each app.

A pull request runs them only when it touches code or the build: `core/`, `platforms/`, `ui/`,
`scripts/`, the Xcode project, `Cargo.toml`, `Cargo.lock` or the workflow itself. One that changes
only documentation runs none of them. A release tag always runs all of them, and nothing is built,
signed or published unless the tag is on `main` and names the version in the tree.

The Linux backend's unit tests run only on the Linux build, and the Windows backend's only on the
Windows build: each backend compiles for its own system alone.
