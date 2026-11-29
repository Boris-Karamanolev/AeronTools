//! Telemetry read back from devices: battery, DPI and SmartShift, the keyboard's backlight, host
//! and Fn state, and a G mouse's DPI and report rate.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g;
use aeron_protocols::logitech_keyboard;

use super::discovery::resolve;
use super::exchange::{exchange, exchange_patient};
use super::DeviceRuntime;
use crate::hid_input::KeyboardLive;
use crate::hid_transport::HidTransport;

pub(super) fn poll_battery(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        read_battery(
            dev,
            mx.device_index,
            mx.features.battery_unified,
            mx.features.battery_legacy,
            &mut mx.battery_percent,
            &mut mx.is_charging,
        );
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        read_battery(
            dev,
            keyboard.device_index,
            keyboard.battery_unified,
            keyboard.battery_legacy,
            &mut keyboard.battery_percent,
            &mut keyboard.is_charging,
        );
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        read_battery(
            dev,
            mouse.device_index,
            mouse.battery_unified,
            mouse.battery_legacy,
            &mut mouse.battery_percent,
            &mut mouse.is_charging,
        );
    }
}

fn read_battery(
    dev: &dyn HidTransport,
    index: u8,
    unified: Option<u8>,
    legacy: Option<u8>,
    percent: &mut Option<u8>,
    charging: &mut bool,
) {
    if let Some(feature) = unified {
        let packet = hidpp::get_unified_battery_status_packet(index, feature);
        if let Some(reply) = exchange(dev, &packet) {
            if let Some(reading) = hidpp::parse_battery_reply(&reply, feature, true) {
                *percent = Some(reading.percentage);
                *charging = reading.is_charging;
                return;
            }
        }
    }
    if let Some(feature) = legacy {
        let packet = hidpp::get_legacy_battery_status_packet(index, feature);
        if let Some(reply) = exchange(dev, &packet) {
            if let Some(reading) = hidpp::parse_battery_reply(&reply, feature, false) {
                *percent = Some(reading.percentage);
                *charging = reading.is_charging;
            }
        }
    }
}

pub(super) fn absorb_telemetry(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    poll_battery(dev, live);
    if let Some(mx) = live.mx.as_mut() {
        let index = mx.device_index;
        if !mx.reapply_dpi {
            if let Some(feature) = mx.features.dpi {
                let packet = hidpp::get_sensor_dpi_packet(index, feature, 0);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(dpi) = hidpp::parse_sensor_dpi_reply(&reply, feature) {
                        mx.dpi = dpi;
                    }
                }
            }
        }
        if !mx.reapply_smart_shift {
            if let Some(feature) = mx.features.smart {
                let packet = hidpp::get_smart_shift_packet(index, feature, mx.features.smart_enhanced);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(reading) = hidpp::parse_smart_shift_reply(&reply, feature) {
                        mx.wheel_mode = reading.wheel_mode;
                        mx.smart_shift_enabled = reading.smart_shift_enabled;
                        mx.smart_shift_threshold = reading.threshold;
                    }
                }
            }
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        let index = keyboard.device_index;
        if let Some(feature) = backlight_feature(dev, keyboard) {
            read_backlight(dev, keyboard, feature);
        }
        if let Some(feature) = resolve(dev, index, logitech_keyboard::FEATURE_CHANGE_HOST) {
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
            if let Some(reply) = exchange(dev, &packet) {
                keyboard.current_host = logitech_keyboard::parse_current_host(&reply);
            }
        }
        if let Some(feature) = resolve(dev, index, logitech_keyboard::FEATURE_FN_INVERSION) {
            let host = keyboard.current_host.unwrap_or(0);
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[host]);
            if let Some(reply) = exchange(dev, &packet) {
                keyboard.fn_standard = logitech_keyboard::parse_fn_inversion(&reply, host);
            }
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        let index = mouse.device_index;
        if !mouse.reapply_dpi {
            if let Some(feature) = resolve(dev, index, logitech_g::FEATURE_EXTENDED_DPI) {
                let packet = hidpp::make_long_packet(index, feature, 5, SOFTWARE_ID, &[0x00]);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(sensor) = logitech_g::parse_sensor_dpi(&reply) {
                        mouse.dpi = sensor.dpi;
                        mouse.lift_off = sensor.lift_off_distance;
                    }
                }
            }
        }
        if !mouse.reapply_rate {
            if let Some(feature) = resolve(dev, index, logitech_g::FEATURE_EXTENDED_REPORT_RATE) {
                let packet = hidpp::make_long_packet(index, feature, 2, SOFTWARE_ID, &[]);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(hz) = logitech_g::parse_report_rate(&reply) {
                        mouse.report_rate_hz = hz;
                    }
                }
            }
        }
    }
}

pub(super) fn read_backlight(dev: &dyn HidTransport, keyboard: &mut KeyboardLive, feature: u8) {
    let packet = hidpp::make_long_packet(keyboard.device_index, feature, 0, SOFTWARE_ID, &[]);
    if let Some(config) = exchange(dev, &packet)
        .as_deref()
        .and_then(logitech_keyboard::parse_backlight_config)
    {
        keyboard.backlight = Some(config);
    }
    let effect = hidpp::make_long_packet(keyboard.device_index, feature, 2, SOFTWARE_ID, &[]);
    if let Some(effect) = exchange(dev, &effect)
        .as_deref()
        .and_then(logitech_keyboard::parse_backlight_effect)
    {
        keyboard.backlight_effect = Some(effect);
    }
}

/// The cached Backlight feature index, looked up (patiently) only when the link didn't have it.
pub(super) fn backlight_feature(dev: &dyn HidTransport, keyboard: &mut KeyboardLive) -> Option<u8> {
    if keyboard.backlight_feature.is_none() {
        let packet = hidpp::get_feature_index_packet(keyboard.device_index, logitech_keyboard::FEATURE_BACKLIGHT);
        keyboard.backlight_feature =
            exchange_patient(dev, &packet).and_then(|reply| hidpp::parse_feature_index_reply(&reply));
    }
    keyboard.backlight_feature
}
