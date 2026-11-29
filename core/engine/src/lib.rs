//! Unified cross-platform hardware controller (`AeronCore`) combining OS backends
//! (macOS, Linux/SteamOS, and Windows) with `hidapi` peripheral management and settings persistence.
//!
//! This file declares the modules, the `PlatformBackend` and `DdcReader` traits, and the
//! re-exports. `AeronCore` lives in `aeron_core`, the hardware watcher in `watcher`, the published
//! accessories snapshot in `accessories_cell`, and preferences on disk in `preferences`. What the
//! backends share is in `display_list`, `ddc_queue` and `platform_shared`.

pub mod battery_alerts;
mod ddc_queue;
mod display_list;
pub mod display_policy;
mod device_events;
mod disk;
pub mod hid_devices;
mod net_link;
mod accessory_store;
mod hid_input;
mod hid_transport;
pub mod host_actions;
mod input_session;
pub mod keep_awake;
mod accessories_cell;
mod aeron_core;
// Tests run on every OS; only the Linux and Windows backends call it.
#[cfg(any(not(target_os = "macos"), test))]
mod platform_shared;
mod preferences;
mod saver;
mod sync;
mod watcher;

#[cfg(target_os = "macos")]
#[path = "../../../platforms/macos/backend/input_perform.rs"]
mod input_perform;

#[cfg(target_os = "macos")]
#[path = "../../../platforms/macos/backend/macos/mod.rs"]
pub mod macos;
#[cfg(target_os = "linux")]
#[path = "../../../platforms/linux/backend/linux/mod.rs"]
pub mod linux;
#[cfg(target_os = "windows")]
#[path = "../../../platforms/windows/backend/windows/mod.rs"]
pub mod windows;
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
compile_error!("aeron-platform has backends for macOS, Linux and Windows only");

// The display policy types derive their UniFFI records and enums here, so this crate carries its
// own scaffolding.
#[cfg(feature = "ffi")]
uniffi::setup_scaffolding!();

use aeron_protocols::ddc::VcpValue;
use aeron_protocols::models::{
    BuiltinDisplayState, GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot,
};

pub use aeron_core::AeronCore;
pub use display_list::DisplayList;
pub use preferences::{load_preferences, save_preferences};

/// Reads DDC/CI values from one external display. It works without the engine lock: a value takes
/// tens of milliseconds to read and a capabilities string several seconds.
pub trait DdcReader: Send {
    fn read(&self, vcp: u8) -> Option<VcpValue>;
    /// The MCCS capabilities string, which lists the inputs and controls the monitor supports.
    fn capabilities(&self) -> Option<String>;
}

pub trait PlatformBackend: Send {
    /// "macos", "windows", "linux" or "steamos".
    fn platform_name(&self) -> &'static str;
    /// Reads the external displays again, into the list `displays` returns.
    fn refresh_displays(&mut self);
    fn displays(&self) -> &DisplayList;
    fn displays_mut(&mut self) -> &mut DisplayList;
    /// Queues a DDC/CI write to a display and returns at once. A display without DDC/CI is skipped.
    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16);
    /// Queues a 0-1 level for a display whose maximum for `vcp` nobody has read, and returns at
    /// once. A backend with a write queue has its worker read the maximum first and scale to it.
    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        let value = display_list::scale_level(level, display_list::DEFAULT_VCP_MAX);
        self.write_display_vcp(display_id, vcp, value);
    }
    /// What a monitor's DDC/CI range is remembered under. Override it where a display id can come
    /// to mean a different monitor.
    fn monitor_key(&self, display_id: &str) -> String {
        display_id.to_string()
    }
    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String>;
    fn read_thermals(&self) -> ThermalSnapshot;
    fn read_wattage(&self) -> WattageSnapshot;
    /// Game Mode exists on the Mac only (`PlatformCapabilities::supports_game_mode`), so the other
    /// backends keep these defaults.
    fn read_game_mode(&self) -> GameModeState {
        GameModeState {
            supported: false,
            is_active: false,
            policy: GameModePolicy::Automatic,
            backend_name: String::new(),
        }
    }
    fn set_game_mode_policy(&mut self, _policy: GameModePolicy) -> Result<GameModeState, String> {
        Err("Game Mode is not supported on this platform".to_string())
    }
    fn builtin_display_state(&self) -> BuiltinDisplayState {
        BuiltinDisplayState::default()
    }
    /// Turns the built-in screen off or back on, and nothing else: no display refresh, so it's quick
    /// enough to call from a UI thread.
    fn switch_builtin_display(&mut self, _enabled: bool) -> Result<(), String> {
        Err("Built-in display control is not supported on this platform".to_string())
    }
    /// The id of the external display under the pointer, where the platform can tell.
    fn display_under_pointer(&self) -> Option<String> {
        None
    }
    /// A DDC/CI reader for the display, if it has one.
    fn ddc_reader(&mut self, _display_id: &str) -> Option<Box<dyn DdcReader>> {
        None
    }
}
