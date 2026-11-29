//! The `Core*` records written by hand. Everything else Swift sees is a model from
//! `aeron-protocols` or a display policy type from `aeron-platform`: those crates derive the
//! UniFFI records and enums behind their `ffi` features and name them `Core…` for Swift there.
//!
//! The three here have no type of the same shape in the engine.

use aeron_platform::display_policy::AutomationMemory;
use aeron_protocols::models::{ThermalSnapshot, WattageSnapshot};

/// The power and temperature pair the sensor cards read. The engine returns them as a tuple.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreTelemetry {
    pub wattage: WattageSnapshot,
    pub thermals: ThermalSnapshot,
}

/// A low-battery notification to show, decided by the engine. Its `LowBatteryAlert` carries the
/// accessory's name and charge; the title and body are worded here, from its methods.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CoreLowBatteryAlert {
    /// Stable per accessory, for replacing an earlier notification.
    pub id: String,
    pub title: String,
    pub body: String,
}

/// What `display_automation_step` returns. The engine's function updates the memory in place,
/// which a call from Swift can't do, so the updated memory comes back with the level.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct CoreAutomationStep {
    /// The level to apply to every external monitor now, if any.
    pub level: Option<f32>,
    /// Pass this back next time.
    pub memory: AutomationMemory,
}
