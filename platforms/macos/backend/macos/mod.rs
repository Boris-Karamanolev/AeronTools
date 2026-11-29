//! Native macOS hardware backend (mirrors Swift AeronTools' SMCConnection, WattageManager,
//! ThermalManager, DDCController, DisplayHardwareManager, GameModeManager, and DockTopology)
//! so local testing on macOS uses 100% real hardware readings and controls.
//!
//! This file holds the backend's state. Its `PlatformBackend` impl is in `backend`, which hands
//! each call to the file for its concern: `smc`, `power`, `thermals`, `displays`, `ddc` and
//! `game_mode`. `ffi` and `private_fns` bind the system and private frameworks.

mod backend;
mod builtin_state;
mod ddc;
mod displays;
mod docks;
mod ffi;
mod game_mode;
mod power;
mod private_fns;
mod smc;
mod thermals;

use aeron_protocols::models::{ExternalDisplayInfo, GameModePolicy};

use ddc::{AVServiceEntry, DdcWriteQueue};
use ffi::{CGDirectDisplayID, IOPMAssertionRelease};
use private_fns::PrivateDisplayFns;
use smc::{SensorKeys, SmcClient};
use crate::PlatformBackend;

pub use docks::scan_macos_usb_docks;

// MARK: - MacosBackend

pub struct MacosBackend {
    smc: std::sync::Mutex<Option<SmcClient>>,
    sensor_keys: SensorKeys,
    fns: PrivateDisplayFns,
    ddc_queue: DdcWriteQueue,
    av_services: Vec<AVServiceEntry>,
    /// External displays online when `av_services` was discovered, and when.
    av_services_for: Vec<CGDirectDisplayID>,
    av_services_at: Option<std::time::Instant>,
    cached_displays: Vec<ExternalDisplayInfo>,
    builtin_display_id: Option<CGDirectDisplayID>,
    saved_panel_id: Option<CGDirectDisplayID>,
    saved_builtin_brightness: f32,
    is_builtin_turned_off: bool,
    real_external_ids: Vec<CGDirectDisplayID>,
    last_seen_external_ids: Vec<CGDirectDisplayID>,
    previous_external_count: usize,
    /// The `IOPMAssertion` keeping the Mac awake, while keep-awake is on. The system drops it if
    /// the app quits or crashes.
    keep_awake_assertion: Option<u32>,
    game_mode_policy: GameModePolicy,
}

impl Default for MacosBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MacosBackend {
    pub fn new() -> Self {
        let fns = PrivateDisplayFns::load();
        let ddc_queue = DdcWriteQueue::new(fns.av_write);
        let mut backend = Self {
            smc: std::sync::Mutex::new(SmcClient::open()),
            sensor_keys: SensorKeys::for_current_chip(),
            fns,
            ddc_queue,
            av_services: Vec::new(),
            av_services_for: Vec::new(),
            av_services_at: None,
            cached_displays: Vec::new(),
            builtin_display_id: None,
            // Left off by an earlier run, which may have crashed or quit with the screen off.
            saved_panel_id: builtin_state::load_panel_id(),
            saved_builtin_brightness: builtin_state::load_brightness().unwrap_or(0.75),
            is_builtin_turned_off: false,
            real_external_ids: Vec::new(),
            last_seen_external_ids: Vec::new(),
            previous_external_count: 0,
            keep_awake_assertion: None,
            game_mode_policy: GameModePolicy::Automatic,
        };
        backend.refresh_displays();
        backend
    }
}

impl Drop for MacosBackend {
    fn drop(&mut self) {
        if self.is_builtin_turned_off {
            let _ = self.turn_on_builtin_display();
        }
        if let Some(id) = self.keep_awake_assertion.take() {
            unsafe { IOPMAssertionRelease(id) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MacosBackend;
    use crate::PlatformBackend;

    #[test]
    #[ignore]
    fn live_macos_hardware_probe() {
        let backend = MacosBackend::new();
        println!("DISPLAYS: {:#?}", backend.displays());
        println!("WATTAGE:  {:#?}", backend.read_wattage());
        println!("THERMALS: {:#?}", backend.read_thermals());
        println!("GAMEMODE: {:#?}", backend.read_game_mode());
    }
}
