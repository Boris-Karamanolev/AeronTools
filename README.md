# Aeron Tools

Shared hardware behavior lives in `core/`. Each OS keeps its own helpers and its own UI under `platforms/<name>/`. The desktop React UI is shared, so it stays in `ui/`.

- **Windows and Linux desktop** use `ui/` (React + Tauri) on top of `core/`.
- **SteamOS Gaming Mode** uses `platforms/steamos/decky` plus the headless daemon in `core/daemon`.
- **macOS menu-bar app** is `platforms/macos/app`. It starts `SharedCoreEngine`, which owns HID input, DDC reads and writes, the app's preferences (`preferences.json`, shared with Windows and Linux), keep-awake, and the display decisions: when the built-in screen turns off or on, a new monitor's levels, and brightness automation. The Swift app makes the macOS calls those decisions need, and keeps media keys, the OSD and wireless display.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for where each system lives.

## Code signing policy

Windows releases are signed once SignPath Foundation approves the project; until then the `.exe` is unsigned. Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). See the [code signing policy](CODE_SIGNING_POLICY.md) for the team roles and the privacy policy.

## License

[MIT](LICENSE)

## Layout

```text
core/
├── protocols/     # DDC/CI, HID++ 2.0, Logitech G/MX, Keychron, Razer Chroma, dock topology
├── engine/        # AeronCore: HID scan, preferences, display/caffeine orchestration, Game Mode (macOS)
├── daemon/        # Loopback HTTP API on 127.0.0.1:47620
└── ffi/           # UniFFI surface over AeronCore
ui/
├── src/           # Shared React UI (Windows, Linux, browser)
└── src-tauri/     # Shared Tauri shell
platforms/
├── macos/
│   ├── app/       # SwiftUI menu-bar app
│   ├── tests/
│   ├── backend/   # IOKit, SMC, CGDisplay, dock walk
│   └── ffi/       # XCFramework build + AeronCoreKit
├── windows/
│   └── backend/   # dxva2, Win32 power, PnP dock walk
├── linux/
│   └── backend/   # sysfs, i2c/ddcutil
└── steamos/
    ├── decky/     # Gaming Mode Quick Access UI
    └── install/   # udev rules, user systemd unit, install script
scripts/
└── parity/        # Checks that every app handles every field, and that a tag names the version
docs/
├── ARCHITECTURE.md    # What lives in the engine, what each app adds, and the checks
└── SIGNPATH_SETUP.md  # Setting up Windows code signing
```

## Included Features (Shared Engine)

- **External Monitor DDC/CI:** Brightness, speaker volume, mute, and VCP 0x60 input switching (`IOAVService` on Apple Silicon macOS; `dxva2` on Windows; `ddcutil` + `/sys/class/backlight` on Linux/SteamOS).
- **Peripherals (via `hidapi`):**
  - Logitech MX Master (battery, DPI, Ratchet/Free-Spin, SmartShift)
  - Logitech MX Keyboard (battery, Backlight2, effects, Fn inversion)
  - Logitech G Mouse (battery, Extended DPI, polling rate, analog triggers)
  - Logitech G515 Keyboard (battery, RGB effects, brightness, Game Mode)
  - Keychron M3 Mini 4K (battery, 5-stage DPI, 125–4000 Hz polling rate, lift-off, motion sync, angle snapping)
  - Razer Thunderbolt 4 Dock Chroma (underglow RGB lighting, brightness, firmware/serial, USB port topology)
  - Satechi Thunderbolt 4 Slim Hub Pro (USB port topology)
- **System Controls & Telemetry:** Thermals & fan RPMs (AppleSMC/HID on macOS, `/sys/class/hwmon` on Linux), Power & Battery wattage, Caffeine, and Global Shortcuts. Game Mode is in the Mac app only (Apple's, through `gamepolicyctl`).
- **SteamOS Gaming Mode:** Headless `aeron-daemon` + Decky Loader Quick Access plugin.

## Building the Shared Rust Core for Xcode (macOS)

Whenever you change code in `core/protocols`, `core/engine`, or `core/ffi`, rebuild the UniFFI static library and Swift bindings before building in Xcode:

```bash
# Host architecture. CI and releases build this way on Apple Silicon: the published app is arm64-only.
./platforms/macos/ffi/build-xcframework.sh

# Universal build (Apple Silicon + Intel), for local use only
./platforms/macos/ffi/build-xcframework.sh --universal
```

## Local Development (Windows / Linux / Tauri)

Install **Rust** (`rustup`) and **Node.js 22**:

```bash
# macOS / Linux
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

On **Linux (Ubuntu / Debian / SteamOS dev container)** also install Tauri & HID system libraries:

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libudev-dev pkg-config ddcutil
```

From the repo root:

```bash
# Run workspace unit tests (protocols, engine, daemon, FFI)
cargo test --workspace

# Build standalone headless daemon (for SteamOS Gaming Mode)
cargo build --release -p aeron-daemon
```

Shared desktop UI:

```bash
cd ui
npm install
npm run tauri dev
npm run tauri build
```

UI tests and type checks, for the desktop UI and the Steam Deck panel:

```bash
cd ui
npm ci
npx tsc --noEmit
npm test

cd ../platforms/steamos/decky
npm ci
npm run typecheck
npm test
npm run build
npm run check-bundle   # the built panel has no import Steam cannot resolve
```

Parity checks, from the repo root (they need only Node):

```bash
# Every field of the Rust models is handled, or deliberately left out, on each frontend
node scripts/parity/check.mjs --report

# ui/src/types.ts, the Action union and the Steam Deck routes match the Rust
node scripts/parity/check-types.mjs
```

## Installing on SteamOS (Steam Deck)

Gaming Mode has no desktop window. It runs `aeron-daemon` and the Decky plugin. The AppImage is the Desktop Mode app.

Extract `Aeron-Tools-Linux.tar.gz` and, from Desktop Mode:

```bash
chmod +x install-steamos.sh
./install-steamos.sh --udev
```

That installs `~/.local/bin/aeron-daemon`, the user service, and `~/homebrew/plugins/aeron-tools`. `--udev` writes `/etc/udev/rules.d/99-aeron-tools.rules`, which persists across SteamOS updates and grants access to Logitech, Keychron, and Razer HID devices and `/dev/i2c-*`. After Decky restarts, open Aeron Tools from the Quick Access menu.

Desktop Mode, and other Linux desktops, run `Aeron-Tools.AppImage` from the same archive. On SteamOS, if FUSE cannot mount it:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 ./Aeron-Tools.AppImage
```

From a git checkout the same installer is `platforms/steamos/install/install-steamos.sh`. Build the daemon with `cargo build --release -p aeron-daemon` and the plugin with `npm run build` in `platforms/steamos/decky` first.

## Automated Builds & GitHub Releases (macOS, Windows, Linux / SteamOS)

`.github/workflows/cross-platform.yml` builds three release files. A version tag is one run: it builds them and publishes the GitHub Release. Pushing `main` does not start a second run. Pull requests still build, and **Run workflow** does too.

A version tag (`v*`), e.g. `git tag v1.1.0 && git push origin v1.1.0`, publishes:

- `Aeron-Tools-macOS-arm64.dmg` — native SwiftUI menu-bar app, Apple Silicon only
- `Aeron-Tools-Linux.tar.gz` — Desktop Mode AppImage, plus `aeron-daemon`, the Decky plugin, and `install-steamos.sh` for Gaming Mode
- `Aeron-Tools-Windows.exe` — portable executable, no installer

The run publishes nothing unless the tagged commit is on `main` and the tag matches the version in `Cargo.toml`, `ui/package.json`, `ui/src-tauri/tauri.conf.json`, `platforms/steamos/decky/package.json` and the Xcode project's `MARKETING_VERSION`. `node scripts/parity/check-release-version.mjs 1.1.0` runs the same check before you tag.
