//! Power and temperature records.

use aeron_protocols::models::{FanReading, ThermalPressure, ThermalSnapshot, WattageSnapshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CoreThermalPressure {
    Nominal,
    Fair,
    Serious,
    Critical,
}

impl From<ThermalPressure> for CoreThermalPressure {
    fn from(v: ThermalPressure) -> Self {
        match v {
            ThermalPressure::Nominal => Self::Nominal,
            ThermalPressure::Fair => Self::Fair,
            ThermalPressure::Serious => Self::Serious,
            ThermalPressure::Critical => Self::Critical,
        }
    }
}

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
    pub pressure: CoreThermalPressure,
    pub cpu_celsius: Option<f64>,
    pub gpu_celsius: Option<f64>,
    pub battery_celsius: Option<f64>,
    pub fans: Vec<CoreFanReading>,
}

impl From<ThermalSnapshot> for CoreThermalSnapshot {
    fn from(v: ThermalSnapshot) -> Self {
        Self {
            supported: v.supported,
            pressure: v.pressure.into(),
            cpu_celsius: v.cpu_celsius,
            gpu_celsius: v.gpu_celsius,
            battery_celsius: v.battery_celsius,
            fans: v.fans.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreWattageSnapshot {
    pub supported: bool,
    pub is_plugged_in: bool,
    pub is_charging: bool,
    pub battery_level: Option<u8>,
    pub system_load_watts: Option<f64>,
    pub input_watts: Option<f64>,
    pub adapter_watts: Option<u32>,
    pub battery_watts: Option<f64>,
    pub voltage: Option<f64>,
    pub amperage: Option<f64>,
    pub battery_health_percent: Option<u8>,
    pub cycle_count: Option<u32>,
    pub design_cycle_count: Option<u32>,
}

impl From<WattageSnapshot> for CoreWattageSnapshot {
    fn from(v: WattageSnapshot) -> Self {
        Self {
            supported: v.supported,
            is_plugged_in: v.is_plugged_in,
            is_charging: v.is_charging,
            battery_level: v.battery_level,
            system_load_watts: v.system_load_watts,
            input_watts: v.input_watts,
            adapter_watts: v.adapter_watts,
            battery_watts: v.battery_watts,
            voltage: v.voltage,
            amperage: v.amperage,
            battery_health_percent: v.battery_health_percent,
            cycle_count: v.cycle_count,
            design_cycle_count: v.design_cycle_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CoreTelemetry {
    pub wattage: CoreWattageSnapshot,
    pub thermals: CoreThermalSnapshot,
}
