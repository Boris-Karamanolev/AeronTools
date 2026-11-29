//! Unified cross-platform hardware controller (`AeronCore`) combining OS backends
//! (macOS, Linux/SteamOS, and Windows) with `hidapi` peripheral management and settings persistence.
//!
//! This file declares the modules, the `PlatformBackend` and `DdcReader` traits, and the
//! re-exports. `AeronCore` lives in `aeron_core`, the hardware watcher in `watcher`, the published
//! accessories snapshot in `accessories_cell`, and preferences on disk in `preferences`.

pub mod battery_alerts;
pub mod display_policy;
mod device_events;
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

use aeron_protocols::ddc::VcpValue;
use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::models::{
    BuiltinDisplayState, ExternalDisplayInfo, GameModePolicy, GameModeState, ThermalSnapshot,
    WattageSnapshot,
};

pub use aeron_core::AeronCore;
pub use preferences::{load_preferences, save_preferences};

/// Reads DDC/CI values from one external display. It works without the engine lock: a value takes
/// tens of milliseconds to read and a capabilities string several seconds.
pub trait DdcReader: Send {
    fn read(&self, vcp: u8) -> Option<VcpValue>;
    /// The MCCS capabilities string, which lists the inputs and controls the monitor supports.
    fn capabilities(&self) -> Option<String>;
}

pub trait PlatformBackend: Send {
    fn platform_name(&self) -> &'static str;
    fn is_steamos(&self) -> bool;
    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo>;
    fn displays(&self) -> Vec<ExternalDisplayInfo>;
    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String>;
    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String>;
    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String>;
    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String>;
    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String>;
    fn read_thermals(&self) -> ThermalSnapshot;
    fn read_wattage(&self) -> WattageSnapshot;
    fn read_game_mode(&self) -> GameModeState;
    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String>;
    fn read_dock_layouts(&self) -> (DockLayout, DockLayout);
    fn builtin_display_state(&self) -> BuiltinDisplayState {
        BuiltinDisplayState::default()
    }
    /// Turns the built-in screen off or back on, and nothing else: no display refresh, so it's quick
    /// enough to call from a UI thread.
    fn switch_builtin_display(&mut self, _enabled: bool) -> Result<(), String> {
        Err("Built-in display control is not supported on this platform".to_string())
    }
    fn set_builtin_display_enabled(&mut self, _enabled: bool) -> Result<(), String> {
        Err("Built-in display control is not supported on this platform".to_string())
    }
    fn apply_auto_turn_off_preference(&mut self, _auto_turn_off_builtin: bool) {}
    fn poll_display_topology(&mut self, _auto_turn_off_builtin: bool) {}
    /// The id of the external display under the pointer, where the platform can tell.
    fn display_under_pointer(&self) -> Option<String> {
        None
    }
    /// A DDC/CI reader for the display, if it has one.
    fn ddc_reader(&mut self, _display_id: &str) -> Option<Box<dyn DdcReader>> {
        None
    }
}
