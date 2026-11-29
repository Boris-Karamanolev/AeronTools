//! Discovery: resolving each device's HID++ feature indices and reading its key controls.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g;
use aeron_protocols::logitech_keyboard;

use super::exchange::exchange;
use super::DeviceRuntime;
use crate::hid_transport::HidTransport;

fn gained(before: Option<u8>, after: Option<u8>) -> bool {
    before.is_none() && after.is_some()
}

pub(super) fn discover(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        let index = mx.device_index;
        let before = mx.features;
        mx.features.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4);
        mx.features.wheel = resolve(dev, index, hidpp::FEATURE_HI_RES_WHEEL);
        mx.features.thumb = resolve(dev, index, hidpp::FEATURE_THUMBWHEEL);
        mx.features.dpi = resolve(dev, index, hidpp::FEATURE_ADJUSTABLE_DPI);
        mx.features.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        mx.features.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(enhanced) = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT_ENHANCED) {
            mx.features.smart = Some(enhanced);
            mx.features.smart_enhanced = true;
        } else if mx.features.smart.is_none() || before.smart_enhanced {
            mx.features.smart = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT);
            mx.features.smart_enhanced = false;
        }
        if gained(before.reprog, mx.features.reprog)
            || gained(before.wheel, mx.features.wheel)
            || gained(before.thumb, mx.features.thumb)
            || gained(before.dpi, mx.features.dpi)
            || gained(before.smart, mx.features.smart)
            || gained(before.battery_unified, mx.features.battery_unified)
            || gained(before.battery_legacy, mx.features.battery_legacy)
        {
            mx.dirty = true;
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        let index = keyboard.device_index;
        let before_reprog = keyboard.reprog;
        let before_unified = keyboard.battery_unified;
        let before_legacy = keyboard.battery_legacy;
        keyboard.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4);
        keyboard.backlight_feature =
            resolve(dev, index, logitech_keyboard::FEATURE_BACKLIGHT).or(keyboard.backlight_feature);
        keyboard.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        keyboard.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(feature) = keyboard.reprog {
            if keyboard.keys.is_empty() {
                keyboard.keys = read_key_controls(dev, index, feature);
            }
        }
        if gained(before_reprog, keyboard.reprog)
            || gained(before_unified, keyboard.battery_unified)
            || gained(before_legacy, keyboard.battery_legacy)
        {
            keyboard.dirty = true;
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        let index = mouse.device_index;
        let before_spy = mouse.spy;
        let before_unified = mouse.battery_unified;
        let before_legacy = mouse.battery_legacy;
        mouse.spy = resolve(dev, index, logitech_g::FEATURE_MOUSE_BUTTON_SPY);
        mouse.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        mouse.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(feature) = mouse.spy {
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
            if let Some(reply) = exchange(dev, &packet) {
                if reply.len() > 4 {
                    mouse.button_count = reply[4];
                }
            }
        }
        if gained(before_spy, mouse.spy)
            || gained(before_unified, mouse.battery_unified)
            || gained(before_legacy, mouse.battery_legacy)
        {
            mouse.dirty = true;
        }
    }
}

fn read_key_controls(dev: &dyn HidTransport, device_index: u8, feature: u8) -> Vec<hidpp::KeyControl> {
    let count_packet = hidpp::make_long_packet(device_index, feature, 0, SOFTWARE_ID, &[]);
    let Some(count_reply) = exchange(dev, &count_packet) else {
        return Vec::new();
    };
    if count_reply.len() < 5 || hidpp::is_error_response(&count_reply) {
        return Vec::new();
    }
    let mut keys = Vec::new();
    for control_index in 0..count_reply[4] {
        let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &[control_index]);
        let Some(reply) = exchange(dev, &packet) else {
            continue;
        };
        if let Some(control) = hidpp::parse_key_control(&reply) {
            if (1..=12).contains(&control.f_key_position) {
                keys.push(control);
            }
        }
    }
    keys
}

pub(super) fn resolve(dev: &dyn HidTransport, device_index: u8, feature_id: u16) -> Option<u8> {
    let packet = hidpp::get_feature_index_packet(device_index, feature_id);
    let reply = exchange(dev, &packet)?;
    hidpp::parse_feature_index_reply(&reply)
}
