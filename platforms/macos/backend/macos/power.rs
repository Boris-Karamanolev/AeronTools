//! Power, wattage and battery: the AppleSmartBattery registry entry read through IOKit, and the
//! wattage snapshot built from it and the SMC's live power keys.

use std::io::Cursor;
use std::time::{Duration, Instant};

use aeron_protocols::models::WattageSnapshot;
use plist::Value as PlistValue;

use super::ffi::*;
use super::MacosBackend;

/// How long the battery entry a wattage read left behind is still the same telemetry pass. The
/// engine reads thermals straight after wattage, so anything older belongs to an earlier pass.
const SAME_PASS: Duration = Duration::from_millis(500);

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

        let battery = read_smart_battery_dict();
        let snapshot = wattage_from(battery.as_ref(), live_system_watts, live_input_watts);
        // The thermals read that follows wants the battery's temperature from the same entry.
        *self.battery_for_thermals.lock().expect("battery mutex") = Some((Instant::now(), battery));
        snapshot
    }

    /// The battery's registry entry for a thermals read: the one the wattage read of this
    /// telemetry pass just took, or a fresh one when thermals are read on their own.
    pub(super) fn smart_battery_for_thermals(&self) -> Option<plist::Dictionary> {
        match self.battery_for_thermals.lock().expect("battery mutex").take() {
            Some((at, battery)) if at.elapsed() < SAME_PASS => battery,
            _ => read_smart_battery_dict(),
        }
    }
}

/// The wattage snapshot for a battery registry entry and the SMC's live system load (PSTR) and
/// input power (PDTR), in watts. No entry means a desktop Mac.
fn wattage_from(
    dict: Option<&plist::Dictionary>,
    live_system_watts: Option<f64>,
    live_input_watts: Option<f64>,
) -> WattageSnapshot {
    let Some(dict) = dict else {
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

    let is_plugged_in = dict_bool(dict, "ExternalConnected").unwrap_or(false)
        || dict_i64(dict, "AppleRawExternalConnected") == Some(1);
    let is_charging = dict_bool(dict, "IsCharging").unwrap_or(false);
    let battery_level = dict_i64(dict, "CurrentCapacity").map(|v| v.clamp(0, 100) as u8);

    let raw_voltage = dict_f64(dict, "Voltage")
        .or_else(|| dict_f64(dict, "AppleRawBatteryVoltage"))
        .unwrap_or(0.0);
    let voltage = (raw_voltage > 0.0).then_some(raw_voltage / 1000.0);

    let raw_amp = dict_f64(dict, "InstantAmperage")
        .or_else(|| dict_f64(dict, "Amperage"))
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
        .or_else(|| dict_i64(dict, "NominalChargeCapacity"))
        .or_else(|| dict_i64(dict, "AppleRawMaxCapacity"));
    let design = battery_data
        .and_then(|b| dict_i64(b, "DesignCapacity"))
        .or_else(|| dict_i64(dict, "DesignCapacity"));
    let battery_health_percent = match (nominal, design) {
        (Some(n), Some(d)) if n > 0 && d > 0 => {
            Some(((n as f64 / d as f64) * 100.0).round().clamp(0.0, 100.0) as u8)
        }
        _ => None,
    };
    let cycle_count = dict_i64(dict, "CycleCount").map(|c| c.max(0) as u32);
    let design_cycle_count = dict_i64(dict, "DesignCycleCount9C")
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

/// The battery's temperature in °C, where its registry entry carries one (hundredths of a degree).
pub(super) fn battery_celsius(dict: &plist::Dictionary) -> Option<f64> {
    dict_i64(dict, "Temperature")
        .filter(|&v| v > 0)
        .map(|v| v as f64 / 100.0)
}

/// The AppleSmartBattery registry entry's properties, or None on a Mac without a battery.
///
/// Read in-process: IOKit copies the properties and CoreFoundation serializes them for the plist
/// parser. `ioreg -r -c AppleSmartBattery -a` prints the same properties the same way, but costs
/// a fork and an exec on every telemetry pass, with the engine's lock held.
fn read_smart_battery_dict() -> Option<plist::Dictionary> {
    let bytes = read_service_properties(c"AppleSmartBattery")?;
    PlistValue::from_reader(Cursor::new(bytes)).ok()?.into_dictionary()
}

/// The properties of the first registry entry of `class`, as a binary property list.
fn read_service_properties(class: &std::ffi::CStr) -> Option<Vec<u8>> {
    // SAFETY: each object is checked before use and released once. `IOServiceGetMatchingService`
    // consumes the matching dictionary; the properties and the data are owned by this function
    // until their `CFRelease`, and the bytes are copied out before the data is released.
    unsafe {
        let matching = IOServiceMatching(class.as_ptr());
        if matching.is_null() {
            return None;
        }
        let service = IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching);
        if service == 0 {
            return None;
        }
        let mut properties: CFDictionaryRef = std::ptr::null();
        let status = IORegistryEntryCreateCFProperties(service, &mut properties, std::ptr::null(), 0);
        IOObjectRelease(service);
        if status != KERN_SUCCESS || properties.is_null() {
            return None;
        }
        let data = CFPropertyListCreateData(
            std::ptr::null(),
            properties,
            K_CF_PROPERTY_LIST_BINARY_FORMAT_V1_0,
            0,
            std::ptr::null_mut(),
        );
        CFRelease(properties);
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data) as usize).to_vec();
        CFRelease(data);
        Some(bytes)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// `ioreg -r -c AppleSmartBattery -a` on a MacBook Pro (M1, 2020) running on battery, cut
    /// down to the keys the parser reads. The serial number and the port, charger and lifetime
    /// tables are left out.
    const ON_BATTERY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<array>
	<dict>
		<key>AdapterDetails</key>
		<dict>
			<key>FamilyCode</key>
			<integer>0</integer>
		</dict>
		<key>Amperage</key>
		<integer>-230</integer>
		<key>AppleRawBatteryVoltage</key>
		<integer>11867</integer>
		<key>AppleRawExternalConnected</key>
		<false/>
		<key>BatteryData</key>
		<dict>
			<key>AppleRawMaxCapacity</key>
			<integer>4255</integer>
			<key>BatteryPower</key>
			<integer>-2729</integer>
			<key>DesignCapacity</key>
			<integer>5103</integer>
			<key>NominalChargeCapacity</key>
			<integer>4388</integer>
		</dict>
		<key>CurrentCapacity</key>
		<integer>80</integer>
		<key>CycleCount</key>
		<integer>826</integer>
		<key>DesignCycleCount9C</key>
		<integer>1000</integer>
		<key>ExternalConnected</key>
		<false/>
		<key>InstantAmperage</key>
		<integer>-230</integer>
		<key>IsCharging</key>
		<false/>
		<key>MaxCapacity</key>
		<integer>100</integer>
		<key>PowerDistribution</key>
		<dict>
			<key>IPDInputPower</key>
			<integer>0</integer>
			<key>IPDInputVoltage</key>
			<integer>5000</integer>
		</dict>
		<key>PowerTelemetryData</key>
		<dict>
			<key>BatteryPower</key>
			<integer>-2835</integer>
			<key>SystemLoad</key>
			<integer>2835</integer>
			<key>SystemPowerIn</key>
			<integer>0</integer>
		</dict>
		<key>Voltage</key>
		<integer>11867</integer>
	</dict>
</array>
</plist>
"#;

    /// The battery entry in a plist as `ioreg` prints it: an array of the matching entries.
    fn battery(xml: &str) -> plist::Dictionary {
        let entries = PlistValue::from_reader_xml(xml.as_bytes()).unwrap().into_array().unwrap();
        entries.into_iter().next().unwrap().into_dictionary().unwrap()
    }

    #[test]
    fn a_captured_battery_entry_parses_to_its_wattage() {
        let snapshot = wattage_from(Some(&battery(ON_BATTERY)), None, None);
        assert_eq!(
            snapshot,
            WattageSnapshot {
                supported: true,
                is_plugged_in: false,
                is_charging: false,
                battery_level: Some(80),
                system_load_watts: Some(2.835),
                input_watts: None,
                adapter_watts: None,
                battery_watts: Some(-2.835),
                voltage: Some(11.867),
                amperage: Some(-0.23),
                // 4388 mAh of the 5103 it was designed for.
                battery_health_percent: Some(86),
                cycle_count: Some(826),
                design_cycle_count: Some(1000),
            }
        );
    }

    #[test]
    fn the_smc_load_wins_over_the_battery_telemetry() {
        let snapshot = wattage_from(Some(&battery(ON_BATTERY)), Some(3.1), Some(0.4));
        assert_eq!(snapshot.system_load_watts, Some(3.1));
        // On battery the whole load is the battery's discharge, and nothing comes in.
        assert_eq!(snapshot.battery_watts, Some(-3.1));
        assert_eq!(snapshot.input_watts, None);
    }

    #[test]
    fn a_negative_reading_parses_the_same_signed_or_as_an_unsigned_64_bit_value() {
        // Some systems print a negative reading as its 64-bit two's complement.
        let unsigned = ON_BATTERY
            .replace("<integer>-230</integer>", "<integer>18446744073709551386</integer>")
            .replace("<integer>-2835</integer>", "<integer>18446744073709548781</integer>");
        assert_ne!(unsigned, ON_BATTERY);
        assert_eq!(
            wattage_from(Some(&battery(&unsigned)), None, None),
            wattage_from(Some(&battery(ON_BATTERY)), None, None)
        );
    }

    #[test]
    fn the_entry_parses_the_same_from_the_binary_form_the_backend_reads() {
        let entry = battery(ON_BATTERY);
        let mut bytes = Vec::new();
        PlistValue::Dictionary(entry.clone()).to_writer_binary(&mut bytes).unwrap();
        let reread = PlistValue::from_reader(Cursor::new(bytes)).unwrap().into_dictionary().unwrap();
        assert_eq!(wattage_from(Some(&reread), None, None), wattage_from(Some(&entry), None, None));
    }

    #[test]
    fn a_mac_without_a_battery_reports_only_what_the_smc_measures() {
        let desktop = wattage_from(None, Some(41.5), Some(44.0));
        assert!(desktop.supported && desktop.is_plugged_in && !desktop.is_charging);
        assert_eq!((desktop.system_load_watts, desktop.input_watts), (Some(41.5), Some(44.0)));
        assert_eq!(desktop.battery_level, None);
        assert!(!wattage_from(None, None, None).supported);
    }

    #[test]
    fn the_battery_temperature_is_read_in_hundredths_of_a_degree() {
        // The captured entry has no temperature: Apple Silicon reports it through the HID sensors.
        let mut entry = battery(ON_BATTERY);
        assert_eq!(battery_celsius(&entry), None);
        entry.insert("Temperature".into(), PlistValue::Integer(3014.into()));
        assert_eq!(battery_celsius(&entry), Some(30.14));
        entry.insert("Temperature".into(), PlistValue::Integer(0.into()));
        assert_eq!(battery_celsius(&entry), None);
    }

    /// The in-process read against `ioreg`, on this Mac's own battery. The readings move between
    /// the two reads, so only what stays put is compared.
    #[test]
    #[ignore]
    fn live_in_process_read_matches_ioreg() {
        let out = std::process::Command::new("/usr/sbin/ioreg")
            .args(["-r", "-c", "AppleSmartBattery", "-a"])
            .output()
            .unwrap();
        let from_ioreg = (!out.stdout.is_empty()).then(|| battery(std::str::from_utf8(&out.stdout).unwrap()));
        let in_process = read_smart_battery_dict();
        assert_eq!(in_process.is_some(), from_ioreg.is_some());
        let (Some(in_process), Some(from_ioreg)) = (in_process, from_ioreg) else {
            return;
        };
        // `ioreg` adds its own bookkeeping keys (IOObjectClass, IORegistryEntryChildren, ...).
        for (key, value) in &in_process {
            assert!(from_ioreg.contains_key(key), "ioreg has no {key}");
            if ["CycleCount", "DesignCycleCount9C", "CurrentCapacity", "ExternalConnected", "IsCharging", "AdapterDetails"]
                .contains(&key.as_str())
            {
                assert_eq!(Some(value), from_ioreg.get(key), "{key}");
            }
        }
        let (ours, theirs) = (wattage_from(Some(&in_process), None, None), wattage_from(Some(&from_ioreg), None, None));
        println!("in-process: {ours:#?}\nioreg: {theirs:#?}");
        assert_eq!(
            (ours.is_plugged_in, ours.is_charging, ours.battery_level, ours.battery_health_percent, ours.cycle_count),
            (theirs.is_plugged_in, theirs.is_charging, theirs.battery_level, theirs.battery_health_percent, theirs.cycle_count)
        );
        assert_eq!(ours.voltage.is_some(), theirs.voltage.is_some());
        assert_eq!(ours.battery_watts.is_some(), theirs.battery_watts.is_some());
    }
}
