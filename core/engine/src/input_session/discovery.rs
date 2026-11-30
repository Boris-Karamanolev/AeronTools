//! Discovery: resolving each device's HID++ feature indices and reading its key controls.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g;
use aeron_protocols::logitech_keyboard;

use super::exchange::exchange;
use super::DeviceRuntime;
use crate::hid_input::BatteryLive;
use crate::hid_transport::HidTransport;

fn gained(before: Option<u8>, after: Option<u8>) -> bool {
    before.is_none() && after.is_some()
}

/// Discovery runs again whenever a device links up, and a device still waking can miss a lookup.
/// A feature's index is fixed by the firmware, so an index already known is kept when a lookup
/// gets no answer: forgetting the wheel's would drop its scroll events while it is still diverted.
pub(super) fn discover(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        let index = mx.device_index;
        let before = mx.features;
        mx.features.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4).or(before.reprog);
        mx.features.wheel = resolve(dev, index, hidpp::FEATURE_HI_RES_WHEEL).or(before.wheel);
        mx.features.thumb = resolve(dev, index, hidpp::FEATURE_THUMBWHEEL).or(before.thumb);
        mx.features.dpi = resolve(dev, index, hidpp::FEATURE_ADJUSTABLE_DPI).or(before.dpi);
        let battery_gained = resolve_battery(dev, index, &mut mx.battery);
        if let Some(enhanced) = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT_ENHANCED) {
            mx.features.smart = Some(enhanced);
            mx.features.smart_enhanced = true;
        } else if before.smart.is_none() {
            // Only a mouse with no SmartShift index yet is asked for the older feature.
            if let Some(plain) = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT) {
                mx.features.smart = Some(plain);
                mx.features.smart_enhanced = false;
            }
        }
        if gained(before.reprog, mx.features.reprog)
            || gained(before.wheel, mx.features.wheel)
            || gained(before.thumb, mx.features.thumb)
            || gained(before.dpi, mx.features.dpi)
            || gained(before.smart, mx.features.smart)
            || battery_gained
        {
            mx.dirty = true;
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        let index = keyboard.device_index;
        let before_reprog = keyboard.reprog;
        keyboard.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4).or(before_reprog);
        keyboard.backlight_feature =
            resolve(dev, index, logitech_keyboard::FEATURE_BACKLIGHT).or(keyboard.backlight_feature);
        let battery_gained = resolve_battery(dev, index, &mut keyboard.battery);
        if let Some(feature) = keyboard.reprog {
            if keyboard.keys.is_empty() {
                keyboard.keys = read_key_controls(dev, index, feature);
            }
        }
        if gained(before_reprog, keyboard.reprog) || battery_gained {
            keyboard.dirty = true;
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        let index = mouse.device_index;
        let before_spy = mouse.spy;
        mouse.spy = resolve(dev, index, logitech_g::FEATURE_MOUSE_BUTTON_SPY).or(before_spy);
        let battery_gained = resolve_battery(dev, index, &mut mouse.battery);
        if let Some(feature) = mouse.spy {
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
            if let Some(reply) = exchange(dev, &packet) {
                if reply.len() > 4 {
                    mouse.button_count = reply[4];
                }
            }
        }
        if gained(before_spy, mouse.spy) || battery_gained {
            mouse.dirty = true;
        }
    }
    if let Some(keyboard) = live.g_keyboard.as_mut() {
        let index = keyboard.device_index;
        keyboard.game_mode_feature =
            resolve(dev, index, logitech_keyboard::FEATURE_GAME_MODE).or(keyboard.game_mode_feature);
        // Known before the keyboard asks for its lighting, so the request is recognized.
        keyboard.rgb_feature = resolve(dev, index, logitech_keyboard::FEATURE_RGB_EFFECTS).or(keyboard.rgb_feature);
    }
}

/// Looks up the battery features. True if one answered that hadn't before.
fn resolve_battery(dev: &dyn HidTransport, index: u8, battery: &mut BatteryLive) -> bool {
    let before = *battery;
    battery.unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY).or(before.unified);
    battery.legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS).or(before.legacy);
    gained(before.unified, battery.unified) || gained(before.legacy, battery.legacy)
}

fn read_key_controls(dev: &dyn HidTransport, device_index: u8, feature: u8) -> Vec<hidpp::KeyControl> {
    read_control_replies(dev, device_index, feature)
        .iter()
        .filter_map(|reply| hidpp::parse_key_control(reply))
        .filter(|control| (1..=12).contains(&control.f_key_position))
        .collect()
}

/// Reprogrammable Controls `getControlInfo` for every control the device lists, as raw replies.
pub(super) fn read_control_replies(dev: &dyn HidTransport, device_index: u8, feature: u8) -> Vec<Vec<u8>> {
    let count_packet = hidpp::make_long_packet(device_index, feature, 0, SOFTWARE_ID, &[]);
    let Some(count_reply) = exchange(dev, &count_packet) else {
        return Vec::new();
    };
    if count_reply.len() < 5 || hidpp::is_error_response(&count_reply) {
        return Vec::new();
    }
    (0..count_reply[4])
        .filter_map(|control| {
            exchange(dev, &hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &[control]))
        })
        .collect()
}

pub(super) fn resolve(dev: &dyn HidTransport, device_index: u8, feature_id: u16) -> Option<u8> {
    hidpp::resolve_feature(device_index, feature_id, |packet| exchange(dev, packet))
}
