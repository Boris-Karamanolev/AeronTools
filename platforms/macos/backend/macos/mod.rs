//! Native macOS hardware backend: power and temperatures from the SMC and IOKit, DDC/CI to
//! external monitors, the built-in screen switch, Game Mode and the dock topology.
//!
//! This file holds the backend's state. Its `PlatformBackend` impl is in `backend`, which hands
//! each call to the file for its concern: `smc`, `power`, `thermals`, `displays`, `builtin_state`,
//! `ddc`, `docks` and `game_mode`. `ffi` and `private_fns` bind the system and private frameworks.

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

use aeron_protocols::models::GameModePolicy;

use ddc::{AVServiceEntry, MacDdcWriteQueue};
use ffi::{CGDirectDisplayID, IOPMAssertionRelease};
use private_fns::PrivateDisplayFns;
use smc::{SensorKeys, SmcClient};
use crate::{DisplayList, PlatformBackend};

pub use docks::scan_macos_usb_docks;

// MARK: - MacosBackend

pub struct MacosBackend {
    smc: std::sync::Mutex<Option<SmcClient>>,
    sensor_keys: SensorKeys,
    fns: PrivateDisplayFns,
    ddc_queue: MacDdcWriteQueue,
    av_services: Vec<AVServiceEntry>,
    /// External displays online when `av_services` was discovered, and when.
    av_services_for: Vec<CGDirectDisplayID>,
    av_services_at: Option<std::time::Instant>,
    displays: DisplayList,
    builtin_display_id: Option<CGDirectDisplayID>,
    saved_panel_id: Option<CGDirectDisplayID>,
    saved_builtin_brightness: f32,
    /// This backend turned the built-in screen off and hasn't turned it back on.
    turned_off_builtin: bool,
    /// The `IOPMAssertion` keeping the Mac awake, while keep-awake is on. The system drops it if
    /// the app quits or crashes.
    keep_awake_assertion: Option<u32>,
    game_mode_policy: GameModePolicy,
    /// The battery's registry entry as the last wattage read saw it, and when, left for the
    /// thermals read that follows it in the same telemetry pass.
    battery_for_thermals: std::sync::Mutex<Option<(std::time::Instant, Option<plist::Dictionary>)>>,
}

impl Default for MacosBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl MacosBackend {
    pub fn new() -> Self {
        let fns = PrivateDisplayFns::load();
        let ddc_queue = ddc::write_queue(fns.av_write, fns.av_read);
        let mut backend = Self {
            smc: std::sync::Mutex::new(SmcClient::open()),
            sensor_keys: SensorKeys::for_current_chip(),
            fns,
            ddc_queue,
            av_services: Vec::new(),
            av_services_for: Vec::new(),
            av_services_at: None,
            displays: DisplayList::default(),
            builtin_display_id: None,
            // Left off by an earlier run, which may have crashed or quit with the screen off.
            saved_panel_id: builtin_state::load_panel_id(),
            saved_builtin_brightness: builtin_state::load_brightness().unwrap_or(0.75),
            turned_off_builtin: false,
            keep_awake_assertion: None,
            game_mode_policy: GameModePolicy::Automatic,
            battery_for_thermals: std::sync::Mutex::new(None),
        };
        backend.refresh_displays();
        backend
    }
}

impl Drop for MacosBackend {
    fn drop(&mut self) {
        // Only a screen this backend turned off. One that an earlier run left off, or that
        // something else disabled, isn't this backend's to turn on.
        if self.turned_off_builtin {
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
        println!("DISPLAYS: {:#?}", backend.displays().all());
        println!("WATTAGE:  {:#?}", backend.read_wattage());
        println!("THERMALS: {:#?}", backend.read_thermals());
        println!("GAMEMODE: {:#?}", backend.read_game_mode());
    }
}
