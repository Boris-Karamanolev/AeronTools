//! Power and battery from `/sys/class/power_supply` and `hwmon` package power.

use std::fs;

use aeron_protocols::models::WattageSnapshot;

use super::{read_i64, read_u64};

// MARK: - Power & Battery (`/sys/class/power_supply` + `hwmon power1_average`)

fn read_hwmon_package_watts() -> Option<f64> {
    let mut sum = 0.0;
    let mut found = false;
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return None;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        let name = fs::read_to_string(dir.join("name"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if name.contains("amdgpu")
            || name.contains("zenpower")
            || name.contains("k10temp")
            || name.contains("jupiter")
            || name.contains("steamdeck")
        {
            if let Some(uw) = read_u64(&dir.join("power1_average"))
                .or_else(|| read_u64(&dir.join("power1_input")))
            {
                let w = uw as f64 / 1_000_000.0;
                if w > 0.1 && w < 400.0 {
                    sum += w;
                    found = true;
                }
            }
        }
    }
    found.then_some(sum)
}

pub(super) fn read_power_supply_wattage() -> WattageSnapshot {
    let mut is_plugged_in = false;
    let mut is_charging = false;
    let mut battery_level: Option<u8> = None;
    let mut battery_watts: Option<f64> = None;
    let mut voltage: Option<f64> = None;
    let mut amperage: Option<f64> = None;
    let mut battery_health_percent: Option<u8> = None;
    let mut cycle_count: Option<u32> = None;
    let mut adapter_watts: Option<u32> = None;
    let mut ac_input_watts: Option<f64> = None;
    let mut supported = false;

    if let Ok(entries) = fs::read_dir("/sys/class/power_supply") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let ptype = fs::read_to_string(dir.join("type"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();

            if ptype == "mains" || ptype == "usb" {
                if read_u64(&dir.join("online")).unwrap_or(0) == 1 {
                    is_plugged_in = true;
                    supported = true;

                    if let (Some(uv), Some(ua)) = (
                        read_u64(&dir.join("voltage_max")),
                        read_u64(&dir.join("current_max")),
                    ) {
                        let w = ((uv as f64 / 1e6) * (ua as f64 / 1e6)).round() as u32;
                        if w > 0 {
                            adapter_watts = Some(adapter_watts.map_or(w, |prev| prev.max(w)));
                        }
                    }

                    let live_in = read_u64(&dir.join("power_now"))
                        .map(|uw| uw as f64 / 1e6)
                        .or_else(|| {
                            match (
                                read_u64(&dir.join("voltage_now")),
                                read_i64(&dir.join("current_now")),
                            ) {
                                (Some(uv), Some(ua)) if uv > 0 && ua.abs() > 0 => {
                                    Some((uv as f64 / 1e6) * (ua.abs() as f64 / 1e6))
                                }
                                _ => None,
                            }
                        });
                    if let Some(w) = live_in.filter(|&w| w > 0.2 && w < 300.0) {
                        ac_input_watts = Some(ac_input_watts.map_or(w, |prev| prev.max(w)));
                    }
                }
            } else if ptype == "battery" {
                supported = true;
                battery_level = read_u64(&dir.join("capacity")).map(|c| c.min(100) as u8);
                let status = fs::read_to_string(dir.join("status"))
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                is_charging = status == "charging";
                if status == "charging" || status == "full" || status == "not charging" {
                    is_plugged_in = true;
                }
                voltage = read_u64(&dir.join("voltage_now")).map(|uv| uv as f64 / 1e6);
                amperage = read_i64(&dir.join("current_now")).map(|ua| ua.abs() as f64 / 1e6);
                let power_w = read_u64(&dir.join("power_now"))
                    .map(|uw| uw as f64 / 1e6)
                    .or_else(|| match (voltage, amperage) {
                        (Some(v), Some(a)) => Some(v * a),
                        _ => None,
                    });
                battery_watts = power_w.map(|w| {
                    if status == "charging" {
                        w
                    } else if status == "discharging" {
                        -w
                    } else {
                        0.0
                    }
                });
                cycle_count = read_u64(&dir.join("cycle_count")).map(|c| c as u32);

                let full = read_u64(&dir.join("energy_full"))
                    .or_else(|| read_u64(&dir.join("charge_full")));
                let design = read_u64(&dir.join("energy_full_design"))
                    .or_else(|| read_u64(&dir.join("charge_full_design")));
                if let (Some(f), Some(d)) = (full, design) {
                    if d > 0 {
                        battery_health_percent =
                            Some(((f as f64 / d as f64) * 100.0).round().clamp(0.0, 100.0) as u8);
                    }
                }
            }
        }
    }

    let hwmon_watts = read_hwmon_package_watts();
    if hwmon_watts.is_some() {
        supported = true;
    }

    let system_load_watts = if is_plugged_in {
        if let Some(in_w) = ac_input_watts {
            let batt_w = battery_watts.unwrap_or(0.0);
            Some((in_w - batt_w).max(0.5))
        } else {
            hwmon_watts
        }
    } else {
        battery_watts
            .map(|w| w.abs())
            .filter(|&w| w > 0.05)
            .or(hwmon_watts)
    };

    let input_watts = if is_plugged_in {
        ac_input_watts.or_else(|| {
            system_load_watts.map(|sys| sys + battery_watts.unwrap_or(0.0).max(0.0))
        })
    } else {
        None
    };

    WattageSnapshot {
        supported,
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
        design_cycle_count: None,
    }
}
