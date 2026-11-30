//! Linux & SteamOS hardware backend:
//! - External Monitor DDC/CI via native `/dev/i2c-*` ioctl + `ddcutil` fallback
//! - Thermals & fans via `/sys/class/hwmon/*` (supports Steam Deck `jupiter`/`steamdeck_hwmon`, AMD `k10temp`/`amdgpu`, Intel `coretemp`)
//! - Accurate Power & Battery telemetry via `/sys/class/power_supply/*` + USB-C PD (`ucsi`) + `hwmon power1_average`
//! - Caffeine keep-awake via a `systemd-inhibit` child process that ends with this one
//! - USB dock topology via `/sys/bus/usb/devices/*`
//!
//! This file holds the backend's state and the sysfs readers the others share. Its
//! `PlatformBackend` impl is in `backend`; each concern has its own file: `ddc`, `displays`,
//! `ddcutil_detect`, `power`, `thermals` and `docks`.

mod backend;
mod ddc;
mod ddcutil_detect;
mod displays;
mod docks;
mod power;
mod thermals;

use std::fs;
use std::path::Path;
use std::process::Child;

use crate::ddc_queue::DdcWriteQueue;
use crate::{DisplayList, PlatformBackend};

pub(crate) use docks::scan_sysfs_usb_docks;

pub struct LinuxBackend {
    is_steamos: bool,
    /// The `systemd-inhibit` holding the sleep lock, while keep-awake is on. It lets go when its
    /// stdin closes, which happens however this process ends.
    inhibit_child: Option<Child>,
    displays: DisplayList,
    ddc_bus_map: Vec<(String, String)>, // (display_id, i2c bus number)
    /// Writes by I2C bus number.
    ddc_queue: DdcWriteQueue<String, ()>,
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
            displays: DisplayList::default(),
            ddc_bus_map: Vec::new(),
            ddc_queue: ddc::write_queue(),
        };
        backend.refresh_displays();
        backend
    }
}

impl Drop for LinuxBackend {
    fn drop(&mut self) {
        if let Some(child) = self.inhibit_child.take() {
            backend::release_inhibitor(child);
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
