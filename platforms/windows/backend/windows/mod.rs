//! Windows hardware backend:
//! - External Monitor DDC/CI via Win32 `dxva2.dll` (`GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature`)
//!   with a non-blocking coalescing background write queue (`aeron-ddc-writer`) so slider drags never stall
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

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use aeron_protocols::models::{ExternalDisplayInfo, GameModePolicy};

use crate::PlatformBackend;
use ddc::WindowsDdcWriteQueue;
use thermals::ThermalQuery;

pub(crate) use docks::scan_windows_usb_docks;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct WindowsBackend {
    cached_displays: Vec<ExternalDisplayInfo>,
    /// The monitor (HMONITOR) each display id belongs to, for finding the display under the pointer.
    display_monitors: Vec<(isize, String)>,
    vcp_max_brightness: HashMap<usize, u32>,
    vcp_max_volume: HashMap<usize, u32>,
    game_mode_policy: GameModePolicy,
    ddc_queue: WindowsDdcWriteQueue,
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
            cached_displays: Vec::new(),
            display_monitors: Vec::new(),
            vcp_max_brightness: HashMap::new(),
            vcp_max_volume: HashMap::new(),
            game_mode_policy: GameModePolicy::Automatic,
            ddc_queue: WindowsDdcWriteQueue::new(),
            thermal_query: OnceLock::new(),
        };
        backend.refresh_displays();
        backend
    }
}
