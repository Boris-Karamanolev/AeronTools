//! Windows hardware backend:
//! - External Monitor DDC/CI via Win32 `dxva2.dll` (`GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature`),
//!   written through the engine's coalescing queue so slider drags never stall
//! - Caffeine keep-awake via a power request (`PowerCreateRequest` / `PowerSetRequest`), which no thread owns
//! - Battery & power status via `GetSystemPowerStatus`
//! - USB / Thunderbolt 4 dock port topology via the SetupAPI PnP USB tree -> `dock_topology::build_layout()`
//! - ACPI thermal zone temperatures via the Performance Data Helper (no admin rights, no child processes)
//!
//! This file holds the backend's state and the helper the others share. Its `PlatformBackend`
//! impl is in `backend`; each concern has its own file: `ddc`, `displays`, `power`, `thermals`
//! and `docks`.

mod backend;
mod ddc;
mod displays;
mod docks;
mod power;
mod thermals;

use std::sync::{Mutex, OnceLock};

use crate::ddc_queue::DdcWriteQueue;
use crate::{DisplayList, PlatformBackend};
use backend::KeepAwakeRequest;
use thermals::ThermalQuery;

pub(crate) use docks::scan_windows_usb_docks;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct WindowsBackend {
    displays: DisplayList,
    /// The monitor (HMONITOR) each display id belongs to, for finding the display under the pointer.
    display_monitors: Vec<(isize, String)>,
    /// Writes by physical monitor index.
    ddc_queue: DdcWriteQueue<usize, ()>,
    /// The thermal zone query, opened on the first read and kept for later reads.
    /// `None` inside means the counters aren't available on this machine.
    thermal_query: OnceLock<Option<Mutex<ThermalQuery>>>,
    /// The power request keeping the PC awake, while keep-awake is on. Dropping it lets go.
    keep_awake_request: Option<KeepAwakeRequest>,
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
            ddc_queue: ddc::write_queue(),
            thermal_query: OnceLock::new(),
            keep_awake_request: None,
        };
        backend.refresh_displays();
        backend
    }
}
