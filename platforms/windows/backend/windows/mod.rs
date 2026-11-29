//! Windows hardware backend:
//! - External Monitor DDC/CI via Win32 `dxva2.dll` (`GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature`),
//!   written through the engine's coalescing queue so slider drags never stall
//! - Caffeine keep-awake via `SetThreadExecutionState`
//! - Battery & power status via `GetSystemPowerStatus`
//! - Windows Game Mode registry policy (`HKCU\Software\Microsoft\GameBar\AutoGameModeEnabled`)
//! - USB / Thunderbolt 4 dock port topology via the SetupAPI PnP USB tree -> `dock_topology::build_layout()`
//! - ACPI thermal zone temperatures via the Performance Data Helper (no admin rights, no child processes)
//!
//! This file holds the backend's state and the helper the others share. Its `PlatformBackend`
//! impl is in `backend`; each concern has its own file: `ddc`, `displays`, `power`, `thermals`,
//! `game_mode` and `docks`.

mod backend;
mod ddc;
mod displays;
mod docks;
mod game_mode;
mod power;
mod thermals;

use std::sync::{Mutex, OnceLock};

use aeron_protocols::models::GameModePolicy;

use crate::ddc_queue::DdcWriteQueue;
use crate::{DisplayList, PlatformBackend};
use thermals::ThermalQuery;

pub(crate) use docks::scan_windows_usb_docks;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct WindowsBackend {
    displays: DisplayList,
    /// The monitor (HMONITOR) each display id belongs to, for finding the display under the pointer.
    display_monitors: Vec<(isize, String)>,
    game_mode_policy: GameModePolicy,
    /// Writes by physical monitor index.
    ddc_queue: DdcWriteQueue<usize, ()>,
    /// The thermal zone query, opened on the first read and kept for later reads.
    /// `None` inside means the counters aren't available on this machine.
    thermal_query: OnceLock<Option<Mutex<ThermalQuery>>>,
}

impl Default for WindowsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsBackend {
    pub fn new() -> Self {
        let mut backend = Self {
            displays: DisplayList::default(),
            display_monitors: Vec::new(),
            game_mode_policy: GameModePolicy::Automatic,
            ddc_queue: ddc::write_queue(),
            thermal_query: OnceLock::new(),
        };
        backend.refresh_displays();
        backend
    }
}
