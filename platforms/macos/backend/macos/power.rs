//! Power, wattage and battery: the AppleSmartBattery registry entry read through `ioreg`, and the
//! wattage snapshot built from it and the SMC's live power keys.

use std::process::Command;

use aeron_protocols::models::WattageSnapshot;
use plist::Value as PlistValue;

use super::MacosBackend;

impl MacosBackend {
    /// What `read_wattage` reports.
    pub(super) fn wattage_snapshot(&self) -> WattageSnapshot {
        let mut smc_guard = self.smc.lock().expect("smc mutex");
        let live_system_watts = smc_guard
            .as_mut()
            .and_then(|s| s.read_value("PSTR"))
            .filter(|&v| v > 0.0);
        let live_input_watts = smc_guard
            .as_mut()
            .and_then(|s| s.read_value("PDTR"))
            .filter(|&v| v > 0.0);
        drop(smc_guard);

        let Some(dict) = read_smart_battery_dict() else {
            return WattageSnapshot {
                supported: live_system_watts.is_some(),
                is_plugged_in: true,
                is_charging: false,
                battery_level: None,
                system_load_watts: live_system_watts,
                input_watts: live_input_watts,
                adapter_watts: None,
                battery_watts: None,
                voltage: None,
                amperage: None,
                battery_health_percent: None,
                cycle_count: None,
                design_cycle_count: None,
            };
        };

        let is_plugged_in = dict_bool(&dict, "ExternalConnected").unwrap_or(false)
            || dict_i64(&dict, "AppleRawExternalConnected") == Some(1);
        let is_charging = dict_bool(&dict, "IsCharging").unwrap_or(false);
        let battery_level = dict_i64(&dict, "CurrentCapacity").map(|v| v.clamp(0, 100) as u8);

        let raw_voltage = dict_f64(&dict, "Voltage")
            .or_else(|| dict_f64(&dict, "AppleRawBatteryVoltage"))
            .unwrap_or(0.0);
        let voltage = (raw_voltage > 0.0).then_some(raw_voltage / 1000.0);

        let raw_amp = dict_f64(&dict, "InstantAmperage")
            .or_else(|| dict_f64(&dict, "Amperage"))
            .unwrap_or(0.0);
        let amperage = Some(raw_amp / 1000.0);

        let telemetry = dict.get("PowerTelemetryData").and_then(|v| v.as_dictionary());
        let mut battery_watts = telemetry
            .and_then(|t| dict_f64(t, "BatteryPower"))
            .map(|mw| mw / 1000.0);
        if battery_watts.is_none() {
            if let (Some(v), Some(a)) = (voltage, amperage) {
                battery_watts = Some((if is_charging { 1.0 } else { -1.0 }) * (v * a).abs());
            }
        }

        // Exact WattageManager.swift logic: live SMC PSTR is total system load; on battery it equals discharge.
        if !is_plugged_in {
            if let Some(live) = live_system_watts {
                battery_watts = Some(-live);
            }
        }

        let mut system_load_watts = live_system_watts;
        if system_load_watts.is_none() {
            system_load_watts = telemetry
                .and_then(|t| dict_f64(t, "SystemLoad"))
                .map(|mw| mw / 1000.0);
        }
        if system_load_watts.is_none() && !is_plugged_in {
            system_load_watts = battery_watts.map(|w| w.abs());
        }

        let mut input_watts = if is_plugged_in { live_input_watts } else { None };
        if input_watts.is_none() && is_plugged_in {
            input_watts = dict
                .get("PowerDistribution")
                .and_then(|v| v.as_dictionary())
                .and_then(|d| dict_f64(d, "IPDInputPower"))
                .map(|mw| mw / 1000.0)
                .or_else(|| {
                    telemetry
                        .and_then(|t| dict_f64(t, "SystemPowerIn"))
                        .map(|mw| mw / 1000.0)
                });
        }

        let adapter_watts = dict
            .get("AdapterDetails")
            .and_then(|v| v.as_dictionary())
            .and_then(|a| dict_i64(a, "Watts"))
            .map(|w| w as u32);

        let battery_data = dict.get("BatteryData").and_then(|v| v.as_dictionary());
        let nominal = battery_data
            .and_then(|b| dict_i64(b, "NominalChargeCapacity"))
            .or_else(|| dict_i64(&dict, "NominalChargeCapacity"))
            .or_else(|| dict_i64(&dict, "AppleRawMaxCapacity"));
        let design = battery_data
            .and_then(|b| dict_i64(b, "DesignCapacity"))
            .or_else(|| dict_i64(&dict, "DesignCapacity"));
        let battery_health_percent = match (nominal, design) {
            (Some(n), Some(d)) if n > 0 && d > 0 => {
                Some(((n as f64 / d as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
            }
            _ => None,
        };
        let cycle_count = dict_i64(&dict, "CycleCount").map(|c| c.max(0) as u32);
        let design_cycle_count = dict_i64(&dict, "DesignCycleCount9C")
            .filter(|&c| c > 0)
            .map(|c| c as u32);

        WattageSnapshot {
            supported: true,
            is_plugged_in,
            is_charging,
            battery_level,
            system_load_watts,
            input_watts,
            adapter_watts,
            battery_watts,
            voltage,
            amperage,
            battery_health_percent,
            cycle_count,
            design_cycle_count,
        }
    }
}

pub(super) fn read_smart_battery_dict() -> Option<plist::Dictionary> {
    let out = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "AppleSmartBattery", "-a"])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.is_empty() {
        return None;
    }
    let val = PlistValue::from_reader_xml(out.stdout.as_slice()).ok()?;
    let arr = val.as_array()?;
    arr.first()?.as_dictionary().cloned()
}

fn dict_bool(dict: &plist::Dictionary, key: &str) -> Option<bool> {
    dict.get(key).and_then(|v| v.as_boolean())
}

pub(super) fn dict_i64(dict: &plist::Dictionary, key: &str) -> Option<i64> {
    dict.get(key).and_then(|v| {
        v.as_signed_integer()
            .or_else(|| v.as_unsigned_integer().map(|u| u as i64))
    })
}

fn dict_f64(dict: &plist::Dictionary, key: &str) -> Option<f64> {
    dict.get(key).and_then(|v| {
        v.as_real()
            .or_else(|| v.as_signed_integer().map(|i| i as f64))
            // AppleSmartBattery encodes negative InstantAmperage / BatteryPower as 64-bit two's complement u64
            .or_else(|| v.as_unsigned_integer().map(|u| (u as i64) as f64))
            .or_else(|| v.as_string().and_then(|s| s.parse::<f64>().ok()))
    })
}
