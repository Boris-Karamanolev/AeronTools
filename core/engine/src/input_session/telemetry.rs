//! Telemetry read back from devices: battery, DPI and SmartShift, the keyboard's backlight, host
//! and Fn state, a G mouse's DPI and report rate, and a G keyboard's Game Mode.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g;
use aeron_protocols::logitech_keyboard;

use super::discovery::resolve;
use super::exchange::{exchange, exchange_patient};
use super::DeviceRuntime;
use crate::hid_input::{BatteryLive, GKeyboardLive, KeyboardLive};
use crate::hid_transport::HidTransport;

fn poll_battery(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        read_battery(dev, mx.device_index, &mut mx.battery);
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        read_battery(dev, keyboard.device_index, &mut keyboard.battery);
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        read_battery(dev, mouse.device_index, &mut mouse.battery);
    }
}

fn read_battery(dev: &dyn HidTransport, index: u8, battery: &mut BatteryLive) {
    let mut read = |feature: Option<u8>, unified: bool| {
        let feature = feature?;
        let packet = if unified {
            hidpp::get_unified_battery_status_packet(index, feature)
        } else {
            hidpp::get_legacy_battery_status_packet(index, feature)
        };
        let reading = hidpp::parse_battery_reply(&exchange(dev, &packet)?, feature, unified)?;
        battery.percent = Some(reading.percentage);
        battery.is_charging = reading.is_charging;
        Some(())
    };
    if read(battery.unified, true).is_none() {
        read(battery.legacy, false);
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
    if let Some(keyboard) = live.g_keyboard.as_mut() {
        read_game_mode(dev, keyboard);
    }
}

/// Asks a G keyboard for its Game Mode state. The keyboard reports each press of the key on its
/// own; this catches one made while nobody listened: before the session started, or while the
/// keyboard was out of reach.
fn read_game_mode(dev: &dyn HidTransport, keyboard: &mut GKeyboardLive) {
    let index = keyboard.device_index;
    if keyboard.game_mode_feature.is_none() {
        // A keyboard that was asleep when the session started hasn't answered for it yet.
        keyboard.game_mode_feature = resolve(dev, index, logitech_keyboard::FEATURE_GAME_MODE);
    }
    let Some(feature) = keyboard.game_mode_feature else {
        return;
    };
    let packet = hidpp::make_long_packet(index, feature, 2, SOFTWARE_ID, &[]);
    if let Some(on) = exchange(dev, &packet)
        .filter(|reply| !hidpp::is_error_response(reply))
        .as_deref()
        .and_then(logitech_keyboard::parse_game_mode_state)
    {
        keyboard.game_mode_on = Some(on);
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
        keyboard.backlight_feature =
            hidpp::resolve_feature(keyboard.device_index, logitech_keyboard::FEATURE_BACKLIGHT, |packet| {
                exchange_patient(dev, packet)
            });
    }
    keyboard.backlight_feature
}
