//! Linux & SteamOS hardware backend:
//! - External Monitor DDC/CI via native `/dev/i2c-*` ioctl + `ddcutil` fallback, plus built-in `/sys/class/backlight`
//! - Thermals & fans via `/sys/class/hwmon/*` (supports Steam Deck `jupiter`/`steamdeck_hwmon`, AMD `k10temp`/`amdgpu`, Intel `coretemp`)
//! - Accurate Power & Battery telemetry via `/sys/class/power_supply/*` + USB-C PD (`ucsi`) + `hwmon power1_average`
//! - Caffeine keep-awake via `systemd-inhibit` child process
//! - Game Mode via SteamOS `gamescope` / Feral `gamemoded`
//! - USB dock topology via `/sys/bus/usb/devices/*`
//!
//! This file holds the backend's state and the sysfs readers the others share. Its
//! `PlatformBackend` impl is in `backend`; each concern has its own file: `ddc`, `displays`,
//! `power`, `thermals`, `game_mode` and `docks`.

mod backend;
mod ddc;
mod displays;
mod docks;
mod game_mode;
mod power;
mod thermals;

use std::fs;
use std::path::Path;
use std::process::Child;

use aeron_protocols::models::{ExternalDisplayInfo, GameModePolicy};

use crate::PlatformBackend;
use ddc::LinuxDdcWriteQueue;

pub(crate) use docks::scan_sysfs_usb_docks;

pub struct LinuxBackend {
    is_steamos: bool,
    inhibit_child: Option<Child>,
    game_mode_policy: GameModePolicy,
    cached_displays: Vec<ExternalDisplayInfo>,
    ddc_bus_map: Vec<(String, String)>, // (display_id, i2c bus number)
    ddc_queue: LinuxDdcWriteQueue,
}

impl Default for LinuxBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxBackend {
    pub fn new() -> Self {
        let is_steamos = detect_steamos();
        let mut backend = Self {
            is_steamos,
            inhibit_child: None,
            game_mode_policy: GameModePolicy::Automatic,
            cached_displays: Vec::new(),
            ddc_bus_map: Vec::new(),
            ddc_queue: LinuxDdcWriteQueue::new(),
        };
        backend.refresh_displays();
        backend
    }
}

impl Drop for LinuxBackend {
    fn drop(&mut self) {
        if let Some(mut child) = self.inhibit_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn detect_steamos() -> bool {
    fs::read_to_string("/etc/os-release")
        .map(|s| {
            let lower = s.to_ascii_lowercase();
            lower.contains("id=steamos") || lower.contains("steamos")
        })
        .unwrap_or(false)
}

pub(super) fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

pub(super) fn read_i64(path: &Path) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse::<i64>().ok()
}
