//! Temperature records, and the power and temperature pair the sensor cards read.

use aeron_protocols::models::{FanReading, ThermalPressure, ThermalSnapshot, WattageSnapshot};

/// `FanReading` with a `u32` index: the model's is a `usize`, which UniFFI has no type for.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreFanReading {
    pub index: u32,
    pub name: String,
    pub rpm: u32,
    pub max_rpm: Option<u32>,
    pub is_manual: bool,
}

impl From<FanReading> for CoreFanReading {
    fn from(v: FanReading) -> Self {
        Self {
            index: v.index as u32,
            name: v.name,
            rpm: v.rpm,
            max_rpm: v.max_rpm,
            is_manual: v.is_manual,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreThermalSnapshot {
    pub supported: bool,
    pub pressure: ThermalPressure,
    pub cpu_celsius: Option<f64>,
    pub gpu_celsius: Option<f64>,
    pub battery_celsius: Option<f64>,
    pub fans: Vec<CoreFanReading>,
}

impl From<ThermalSnapshot> for CoreThermalSnapshot {
    fn from(v: ThermalSnapshot) -> Self {
        Self {
            supported: v.supported,
            pressure: v.pressure,
            cpu_celsius: v.cpu_celsius,
            gpu_celsius: v.gpu_celsius,
            battery_celsius: v.battery_celsius,
            fans: v.fans.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreTelemetry {
    pub wattage: WattageSnapshot,
    pub thermals: CoreThermalSnapshot,
}
