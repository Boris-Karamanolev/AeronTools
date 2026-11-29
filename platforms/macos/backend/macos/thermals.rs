//! Thermals: SMC temperatures and fans, the Apple Silicon HID temperature fallback, and the
//! system's thermal pressure from notifyd.

use std::ffi::{c_void, CStr, CString};

use aeron_protocols::models::{FanReading, ThermalPressure, ThermalSnapshot};

use super::ffi::*;
use super::power::{dict_i64, read_smart_battery_dict};
use super::smc::SmcClient;
use super::MacosBackend;

impl MacosBackend {
    /// What `read_thermals` reports.
    pub(super) fn thermal_snapshot(&self) -> ThermalSnapshot {
        let mut smc_guard = self.smc.lock().expect("smc mutex");

        let avg = |smc: &mut SmcClient, keys: &[&str]| -> Option<f64> {
            let vals: Vec<f64> = keys
                .iter()
                .filter_map(|k| smc.read_value(k))
                .filter(|&v| (10.0..=120.0).contains(&v))
                .collect();
            if vals.is_empty() {
                None
            } else {
                Some(vals.iter().sum::<f64>() / vals.len() as f64)
            }
        };

        let mut cpu_celsius = None;
        let mut gpu_celsius = None;
        let mut smc_battery_celsius = None;
        let mut fans = Vec::new();

        if let Some(smc) = smc_guard.as_mut() {
            cpu_celsius = avg(smc, &self.sensor_keys.cpu);
            gpu_celsius = avg(smc, &self.sensor_keys.gpu);
            smc_battery_celsius = avg(smc, &["TB0T", "TB1T", "TB2T"]);

            let fan_count = smc.read_value("FNum").unwrap_or(0.0).round() as usize;
            for i in 0..fan_count {
                if let Some(rpm) = smc.read_value(&format!("F{i}Ac")) {
                    let max_rpm = smc
                        .read_value(&format!("F{i}Mx"))
                        .map(|v| v.max(0.0).round() as u32);
                    fans.push(FanReading {
                        index: i,
                        name: if fan_count > 1 {
                            format!("Fan {}", i + 1)
                        } else {
                            "Fan".into()
                        },
                        rpm: rpm.max(0.0).round() as u32,
                        max_rpm,
                        is_manual: smc.read_value(&format!("F{i}Md")) == Some(1.0),
                    });
                }
            }
        }
        drop(smc_guard);

        let mut battery_celsius = read_smart_battery_dict()
            .and_then(|dict| {
                dict_i64(&dict, "Temperature")
                    .filter(|&v| v > 0)
                    .map(|v| v as f64 / 100.0)
            })
            .or(smc_battery_celsius);

        // Fallback to Apple Silicon IOHIDEventSystemClient thermal sensors whenever SMC keys are unavailable
        if cpu_celsius.is_none() || gpu_celsius.is_none() || battery_celsius.is_none() {
            let (hid_cpu, hid_gpu, hid_bat) = read_hid_temperatures();
            if cpu_celsius.is_none() {
                cpu_celsius = hid_cpu;
            }
            if gpu_celsius.is_none() {
                gpu_celsius = hid_gpu;
            }
            if battery_celsius.is_none() {
                battery_celsius = hid_bat;
            }
        }

        let pressure = system_thermal_pressure();

        ThermalSnapshot {
            supported: cpu_celsius.is_some()
                || gpu_celsius.is_some()
                || battery_celsius.is_some()
                || !fans.is_empty(),
            pressure,
            cpu_celsius,
            gpu_celsius,
            battery_celsius,
            fans,
        }
    }
}

/// Reads Apple Silicon HID thermal sensors (PMU tdie / SOC MTR / GPU MTR / gas gauge battery).
fn read_hid_temperatures() -> (Option<f64>, Option<f64>, Option<f64>) {
    let mut cpu_vals = Vec::new();
    let mut gpu_vals = Vec::new();
    let mut bat_vals = Vec::new();

    unsafe {
        let client = IOHIDEventSystemClientCreate(std::ptr::null());
        if client.is_null() {
            return (None, None, None);
        }

        let k_page = CString::new("PrimaryUsagePage").unwrap();
        let k_usage = CString::new("PrimaryUsage").unwrap();
        let k_prod = CString::new("Product").unwrap();
        let cf_k_page =
            CFStringCreateWithCString(std::ptr::null(), k_page.as_ptr(), K_CF_STRING_ENCODING_UTF8);
        let cf_k_usage = CFStringCreateWithCString(
            std::ptr::null(),
            k_usage.as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        );
        let cf_k_prod =
            CFStringCreateWithCString(std::ptr::null(), k_prod.as_ptr(), K_CF_STRING_ENCODING_UTF8);

        let page_num: i32 = 0xFF00;
        let usage_num: i32 = 5; // Temperature sensor
        // kCFNumberSInt32Type = 3
        let cf_v_page = CFNumberCreate(std::ptr::null(), 3, (&page_num as *const i32) as *const c_void);
        let cf_v_usage =
            CFNumberCreate(std::ptr::null(), 3, (&usage_num as *const i32) as *const c_void);

        let keys = [cf_k_page, cf_k_usage];
        let vals = [cf_v_page, cf_v_usage];
        let matching = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            vals.as_ptr(),
            2,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );

        IOHIDEventSystemClientSetMatching(client, matching);
        let services = IOHIDEventSystemClientCopyServices(client);

        if !services.is_null() {
            let count = CFArrayGetCount(services);
            for i in 0..count {
                let svc = CFArrayGetValueAtIndex(services, i);
                if svc.is_null() {
                    continue;
                }
                let prop = IOHIDServiceClientCopyProperty(svc, cf_k_prod);
                if prop.is_null() {
                    continue;
                }
                let mut name_buf = [0i8; 256];
                let mut name = String::new();
                if CFGetTypeID(prop) == CFStringGetTypeID()
                    && CFStringGetCString(
                        prop,
                        name_buf.as_mut_ptr(),
                        name_buf.len() as isize,
                        K_CF_STRING_ENCODING_UTF8,
                    ) != 0
                {
                    name = CStr::from_ptr(name_buf.as_ptr())
                        .to_string_lossy()
                        .into_owned();
                }
                CFRelease(prop);

                if name.is_empty() {
                    continue;
                }
                // kIOHIDEventTypeTemperature = 15, field = 15 << 16
                let event = IOHIDServiceClientCopyEvent(svc, 15, 0, 0);
                if event.is_null() {
                    continue;
                }
                let temp = IOHIDEventGetFloatValue(event, 15 << 16);
                CFRelease(event);

                if !(10.0..=120.0).contains(&temp) {
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                if lower.contains("pmu tdie")
                    || lower.contains("pacc mtr")
                    || lower.contains("eacc mtr")
                    || lower.contains("soc mtr")
                {
                    cpu_vals.push(temp);
                } else if lower.contains("gpu mtr") {
                    gpu_vals.push(temp);
                } else if lower.contains("gas gauge battery") || lower.contains("battery") {
                    bat_vals.push(temp);
                }
            }
            CFRelease(services);
        }

        CFRelease(matching);
        CFRelease(cf_v_page);
        CFRelease(cf_v_usage);
        CFRelease(cf_k_page);
        CFRelease(cf_k_usage);
        CFRelease(cf_k_prod);
        CFRelease(client);
    }

    let mean = |v: Vec<f64>| -> Option<f64> {
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    (mean(cpu_vals), mean(gpu_vals), mean(bat_vals))
}

/// The system's own thermal pressure, as `ProcessInfo.thermalState` reports it. Published through
/// notifyd as OSThermalPressureLevel: 0 nominal, 1 moderate, 2 heavy, 3 trapping, 4 sleeping.
fn system_thermal_pressure() -> ThermalPressure {
    extern "C" {
        fn notify_register_check(name: *const std::ffi::c_char, token: *mut i32) -> u32;
        fn notify_get_state(token: i32, state: *mut u64) -> u32;
    }
    static TOKEN: std::sync::OnceLock<Option<i32>> = std::sync::OnceLock::new();
    let token = *TOKEN.get_or_init(|| {
        let mut token = 0;
        // SAFETY: a valid C string and an out-pointer; the token stays registered for the process.
        let status = unsafe { notify_register_check(c"com.apple.system.thermalpressurelevel".as_ptr(), &mut token) };
        (status == 0).then_some(token)
    });
    let mut level = 0u64;
    // SAFETY: `token` came from notify_register_check.
    if token.is_none_or(|token| unsafe { notify_get_state(token, &mut level) } != 0) {
        return ThermalPressure::Nominal;
    }
    match level {
        0 => ThermalPressure::Nominal,
        1 => ThermalPressure::Fair,
        2 => ThermalPressure::Serious,
        _ => ThermalPressure::Critical,
    }
}
