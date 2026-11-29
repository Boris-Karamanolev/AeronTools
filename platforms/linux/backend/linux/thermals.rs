//! Thermals and fans from `/sys/class/hwmon`.

use std::fs;

use aeron_protocols::models::{FanReading, ThermalPressure, ThermalSnapshot};

use super::{read_i64, read_u64};

// MARK: - Thermals & Fans (`/sys/class/hwmon`)

pub(super) fn read_hwmon_thermals() -> ThermalSnapshot {
    let mut cpu: Option<f64> = None;
    let mut gpu: Option<f64> = None;
    let mut battery: Option<f64> = None;
    let mut fans: Vec<FanReading> = Vec::new();

    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let dir = entry.path();
            let name = fs::read_to_string(dir.join("name"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();

            if let Ok(files) = fs::read_dir(&dir) {
                for f in files.flatten() {
                    let fname = f.file_name().to_string_lossy().to_string();
                    if fname.starts_with("temp") && fname.ends_with("_input") {
                        if let Some(milli_c) = read_i64(&f.path()) {
                            let c = milli_c as f64 / 1000.0;
                            if c <= 0.0 || c > 130.0 {
                                continue;
                            }
                            if name.contains("k10temp")
                                || name.contains("zenpower")
                                || name.contains("coretemp")
                                || name.contains("cpu")
                                || name.contains("acpitz")
                            {
                                cpu = Some(cpu.map_or(c, |prev| prev.max(c)));
                            } else if name.contains("amdgpu")
                                || name.contains("nouveau")
                                || name.contains("i915")
                                || name.contains("xe")
                            {
                                gpu = Some(gpu.map_or(c, |prev| prev.max(c)));
                            } else if name.contains("bat")
                                || name.contains("jupiter")
                                || name.contains("steamdeck")
                            {
                                let prefix = fname.trim_end_matches("_input");
                                let lbl = fs::read_to_string(dir.join(format!("{prefix}_label")))
                                    .unwrap_or_default()
                                    .to_ascii_lowercase();
                                if lbl.contains("bat") || name.contains("bat") {
                                    battery = Some(c);
                                } else if lbl.contains("apu") || lbl.contains("cpu") {
                                    cpu = Some(cpu.map_or(c, |prev| prev.max(c)));
                                }
                            }
                        }
                    } else if fname.starts_with("fan") && fname.ends_with("_input") {
                        if let Some(rpm) = read_u64(&f.path()) {
                            let prefix = fname.trim_end_matches("_input");
                            let max_rpm = read_u64(&dir.join(format!("{prefix}_max")))
                                .map(|v| v as u32)
                                .or_else(|| {
                                    if name.contains("jupiter") || name.contains("steamdeck") {
                                        Some(7300)
                                    } else {
                                        None
                                    }
                                });
                            let label = fs::read_to_string(dir.join(format!("{prefix}_label")))
                                .ok()
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| format!("Fan {}", fans.len() + 1));
                            fans.push(FanReading {
                                index: fans.len() as u32,
                                name: label,
                                rpm: rpm as u32,
                                max_rpm,
                                is_manual: false,
                            });
                        }
                    }
                }
            }
        }
    }

    let peak = cpu.into_iter().chain(gpu).fold(0.0_f64, f64::max);
    let pressure = if peak >= 92.0 {
        ThermalPressure::Critical
    } else if peak >= 82.0 {
        ThermalPressure::Serious
    } else if peak >= 70.0 {
        ThermalPressure::Fair
    } else {
        ThermalPressure::Nominal
    };

    ThermalSnapshot {
        supported: cpu.is_some() || gpu.is_some() || !fans.is_empty(),
        pressure,
        cpu_celsius: cpu,
        gpu_celsius: gpu,
        battery_celsius: battery,
        fans,
    }
}
