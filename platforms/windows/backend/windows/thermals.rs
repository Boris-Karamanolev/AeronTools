//! Thermals: ACPI thermal zone temperatures through the Performance Data Helper (no admin rights,
//! no child processes).

use std::sync::Mutex;

use aeron_protocols::models::{ThermalPressure, ThermalSnapshot};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_MORE_DATA,
};

use super::{wide, WindowsBackend};

impl WindowsBackend {
    /// The hottest thermal zone as the CPU temperature, from the query opened on the first read.
    pub(super) fn read_zone_thermals(&self) -> ThermalSnapshot {
        let cpu = self
            .thermal_query
            .get_or_init(|| ThermalQuery::open().map(Mutex::new))
            .as_ref()
            .and_then(|query| {
                query
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .hottest_celsius()
            });
        ThermalSnapshot {
            supported: cpu.is_some(),
            pressure: cpu.map_or(ThermalPressure::Nominal, thermal_pressure),
            cpu_celsius: cpu,
            gpu_celsius: None,
            battery_celsius: None,
            fans: Vec::new(),
        }
    }
}

/// Tenths of a Kelvin, available on Windows 10 and later.
const THERMAL_COUNTER_HIGH_PRECISION: &str =
    r"\Thermal Zone Information(*)\High Precision Temperature";
/// Whole Kelvin, the older counter.
const THERMAL_COUNTER_KELVIN: &str = r"\Thermal Zone Information(*)\Temperature";
/// `PDH_FMT_NOSCALE`, which `windows-sys` doesn't export: return the raw value, unscaled.
const PDH_FMT_NOSCALE: u32 = 0x0000_1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThermalUnit {
    TenthsKelvin,
    Kelvin,
}

/// Converts a raw thermal zone value to Celsius. Returns `None` for zones that report nothing
/// usable: zero, which firmware uses for "no reading", or anything outside 1-150 °C.
fn thermal_zone_celsius(raw: f64, unit: ThermalUnit) -> Option<f64> {
    if !raw.is_finite() || raw <= 0.0 {
        return None;
    }
    let kelvin = match unit {
        ThermalUnit::TenthsKelvin => raw / 10.0,
        ThermalUnit::Kelvin => raw,
    };
    let celsius = kelvin - 273.15;
    (1.0..=150.0).contains(&celsius).then_some(celsius)
}

/// The same thresholds the macOS backend used before it read the system's thermal state.
fn thermal_pressure(celsius: f64) -> ThermalPressure {
    if celsius >= 95.0 {
        ThermalPressure::Critical
    } else if celsius >= 85.0 {
        ThermalPressure::Serious
    } else if celsius >= 72.0 {
        ThermalPressure::Fair
    } else {
        ThermalPressure::Nominal
    }
}

/// An open PDH query over every thermal zone instance. Temperatures are instantaneous counters,
/// so one collection per read is enough (rate counters would need two).
pub(super) struct ThermalQuery {
    query: isize,
    /// High precision first, so it wins when both counters exist.
    counters: Vec<(isize, ThermalUnit)>,
}

impl ThermalQuery {
    fn open() -> Option<Self> {
        let mut query: isize = 0;
        // SAFETY: a null data source means live data; PDH writes the handle into `query`.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut counters = Vec::new();
        for (path, unit) in [
            (THERMAL_COUNTER_HIGH_PRECISION, ThermalUnit::TenthsKelvin),
            (THERMAL_COUNTER_KELVIN, ThermalUnit::Kelvin),
        ] {
            let path = wide(path);
            let mut counter: isize = 0;
            // SAFETY: an open query, a NUL-terminated path and a place for the counter handle.
            if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } == 0 {
                counters.push((counter, unit));
            }
        }
        if counters.is_empty() {
            // SAFETY: the query was opened above and is closed once.
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        Some(Self { query, counters })
    }

    /// The hottest zone in Celsius, from the high precision counter, or from the Kelvin counter
    /// when the high precision one has no usable zone.
    fn hottest_celsius(&self) -> Option<f64> {
        // SAFETY: `self.query` stays open until drop.
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return None;
        }
        self.counters.iter().find_map(|&(counter, unit)| {
            read_counter_values(counter)
                .into_iter()
                .filter_map(|raw| thermal_zone_celsius(raw, unit))
                .reduce(f64::max)
        })
    }
}

impl Drop for ThermalQuery {
    fn drop(&mut self) {
        // SAFETY: closing the query also frees its counters; nothing uses them afterwards.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Reads every instance of `counter` as raw doubles. The item array is followed in the same
/// buffer by the instance name strings, so the first call only asks for the size in bytes.
fn read_counter_values(counter: isize) -> Vec<f64> {
    let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::new();
    // Instances can appear between the size query and the read, so allow a couple of retries.
    for _ in 0..3 {
        let mut size_bytes = (items.len() * item_size) as u32;
        let mut count = 0u32;
        let buffer = if items.is_empty() {
            std::ptr::null_mut()
        } else {
            items.as_mut_ptr()
        };
        // SAFETY: `buffer` is null with a size of zero, or holds `size_bytes` writable bytes.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE | PDH_FMT_NOSCALE,
                &mut size_bytes,
                &mut count,
                buffer,
            )
        };
        if status == PDH_MORE_DATA {
            let len = (size_bytes as usize).div_ceil(item_size).max(1);
            // SAFETY: the item is plain data (pointers, integers and a union), so zero is valid.
            items = vec![unsafe { std::mem::zeroed() }; len];
            continue;
        }
        if status != 0 {
            return Vec::new();
        }
        let count = (count as usize).min(items.len());
        return items[..count]
            .iter()
            .filter(|item| {
                matches!(
                    item.FmtValue.CStatus,
                    PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                )
            })
            // SAFETY: PDH_FMT_DOUBLE fills the `doubleValue` member.
            .map(|item| unsafe { item.FmtValue.Anonymous.doubleValue })
            .collect();
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_thermal_zone_values_to_celsius() {
        let close = |a: Option<f64>, b: f64| (a.expect("a reading") - b).abs() < 1e-9;
        assert!(close(
            thermal_zone_celsius(3231.5, ThermalUnit::TenthsKelvin),
            50.0
        ));
        assert!(close(
            thermal_zone_celsius(3731.5, ThermalUnit::TenthsKelvin),
            100.0
        ));
        assert!(close(
            thermal_zone_celsius(323.15, ThermalUnit::Kelvin),
            50.0
        ));
        assert!(close(
            thermal_zone_celsius(301.0, ThermalUnit::Kelvin),
            27.85
        ));
        // Zero means no reading; Kelvin values read as tenths land below freezing.
        assert_eq!(thermal_zone_celsius(0.0, ThermalUnit::TenthsKelvin), None);
        assert_eq!(thermal_zone_celsius(323.0, ThermalUnit::TenthsKelvin), None);
        assert_eq!(thermal_zone_celsius(-5.0, ThermalUnit::Kelvin), None);
        assert_eq!(thermal_zone_celsius(f64::NAN, ThermalUnit::Kelvin), None);
        assert_eq!(thermal_zone_celsius(500.0, ThermalUnit::Kelvin), None);
    }

    #[test]
    fn derives_pressure_from_temperature() {
        assert_eq!(thermal_pressure(50.0), ThermalPressure::Nominal);
        assert_eq!(thermal_pressure(72.0), ThermalPressure::Fair);
        assert_eq!(thermal_pressure(85.0), ThermalPressure::Serious);
        assert_eq!(thermal_pressure(95.0), ThermalPressure::Critical);
    }
}
