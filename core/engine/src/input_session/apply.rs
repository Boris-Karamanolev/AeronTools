//! Sending settings to a device: queued writes, re-applying what the app wants after discovery,
//! diversions and remaps, and handing everything back when the session stops.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::collections::{HashMap, HashSet};

use aeron_protocols::hidpp::{
    self, ControlInfo, SOFTWARE_ID, CID_BACK_BUTTON, CID_FORWARD_BUTTON, CID_GESTURE_THUMB_BUTTON,
    CID_HAPTIC_PANEL_BUTTON, CID_MIDDLE_BUTTON, CID_MODE_SHIFT_BUTTON,
};
use aeron_protocols::logitech_g::{self, TriggerSettings, SIDE_BUTTON_BACK, SIDE_BUTTON_FORWARD};
use aeron_protocols::logitech_keyboard;
use aeron_protocols::models::AccessoryButtonAction;

use super::discovery::resolve;
use super::exchange::{exchange, exchange_patient};
use super::g_profile::save_g_profile;
use super::telemetry::{backlight_feature, read_backlight};
use super::{DeviceRuntime, DeviceWrite};
use crate::hid_input::{
    button_diversions, diverts_thumbwheel, diverts_wheel, GMouseLive, KeyboardLive, MxLive,
};
use crate::hid_transport::HidTransport;

pub(super) fn perform_write(dev: &dyn HidTransport, live: &mut DeviceRuntime, write: DeviceWrite) {
    match write {
        DeviceWrite::Reapply => apply(dev, live),
        DeviceWrite::MxDpi(dpi) => {
            let Some(mx) = live.mx.as_ref() else {
                return;
            };
            let Some(feature) = mx.features.dpi else {
                return;
            };
            let packet = hidpp::set_sensor_dpi_packet(mx.device_index, feature, dpi, 0);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::MxSmartShift {
            mode,
            enabled,
            threshold,
        } => {
            let Some(mx) = live.mx.as_ref() else {
                return;
            };
            let Some(feature) = mx.features.smart else {
                return;
            };
            let packet = hidpp::set_smart_shift_packet(
                mx.device_index,
                feature,
                mx.features.smart_enhanced,
                mode,
                enabled,
                threshold,
            );
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::KeyboardBacklightConfig {
            enabled,
            auto_brightness,
            battery_saving,
            level,
            duration_seconds,
        } => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            let Some(feature) = backlight_feature(dev, keyboard) else {
                return;
            };
            if keyboard.backlight.is_none() {
                read_backlight(dev, keyboard, feature);
            }
            // Never write placeholders over settings the keyboard hasn't reported yet.
            let Some(mut config) = keyboard.backlight else {
                return;
            };
            config.is_enabled = enabled;
            config.level = level;
            config.set_automatic_brightness(auto_brightness);
            config.set_battery_saving(battery_saving);
            if let Some(seconds) = duration_seconds {
                config.set_duration_seconds(seconds);
            }
            let params = logitech_keyboard::set_backlight_config_params(&config);
            let packet = hidpp::make_long_packet(keyboard.device_index, feature, 1, SOFTWARE_ID, &params);
            if exchange_patient(dev, &packet).is_some() {
                keyboard.backlight = Some(config);
            }
            // Show what the keyboard actually uses.
            read_backlight(dev, keyboard, feature);
        }
        DeviceWrite::KeyboardBacklightEffect(effect) => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            let Some(feature) = backlight_feature(dev, keyboard) else {
                return;
            };
            let packet =
                hidpp::make_long_packet(keyboard.device_index, feature, 3, SOFTWARE_ID, &[effect as u8]);
            if exchange_patient(dev, &packet).is_some() {
                keyboard.backlight_effect = Some(effect);
            }
            read_backlight(dev, keyboard, feature);
        }
        DeviceWrite::KeyboardReadBacklight => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            if let Some(feature) = backlight_feature(dev, keyboard) {
                read_backlight(dev, keyboard, feature);
            }
        }
        DeviceWrite::KeyboardFn { standard, host } => {
            let Some(keyboard) = live.keyboard.as_ref() else {
                return;
            };
            let Some(feature) = resolve(
                dev,
                keyboard.device_index,
                logitech_keyboard::FEATURE_FN_INVERSION,
            ) else {
                return;
            };
            let packet = hidpp::make_long_packet(
                keyboard.device_index,
                feature,
                1,
                SOFTWARE_ID,
                &[host, u8::from(standard)],
            );
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GDpi { dpi, lod } => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.dpi = dpi;
            mouse.lift_off = lod;
            mouse.reapply_dpi = true;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_DPI) else {
                return;
            };
            let params = logitech_g::set_sensor_dpi_params(dpi, lod);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 6, SOFTWARE_ID, &params);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GReportRate(hz) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.report_rate_hz = hz;
            mouse.reapply_rate = true;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(index) = logitech_g::report_rate_index(hz) else {
                return;
            };
            let Some(feature) = resolve(
                dev,
                mouse.device_index,
                logitech_g::FEATURE_EXTENDED_REPORT_RATE,
            ) else {
                return;
            };
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 3, SOFTWARE_ID, &[index]);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GTriggers(triggers) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.triggers = triggers;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_ANALOG_TRIGGERS)
            else {
                return;
            };
            for key in [0u8, 1u8] {
                let params = logitech_g::set_trigger_params(key, triggers);
                let packet =
                    hidpp::make_long_packet(mouse.device_index, feature, 1, SOFTWARE_ID, &params);
                let _ = exchange(dev, &packet);
            }
        }
    }
}

pub(super) fn apply(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        if mx.dirty {
            apply_mx(dev, mx);
            mx.dirty = false;
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        if keyboard.dirty {
            apply_keyboard(dev, keyboard, false);
            keyboard.dirty = false;
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        if mouse.dirty {
            apply_g_mouse(dev, mouse, false);
            mouse.dirty = false;
        }
    }
}

pub(super) fn release(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        release_mx(dev, mx);
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        apply_keyboard(dev, keyboard, true);
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        apply_g_mouse(dev, mouse, true);
    }
}

fn apply_mx(dev: &dyn HidTransport, mx: &MxLive) {
    let index = mx.device_index;
    if let Some(feature) = mx.features.wheel {
        let packet = hidpp::set_wheel_mode_packet(index, feature, diverts_wheel(&mx.options));
        let _ = exchange(dev, &packet);
    }
    if let Some(feature) = mx.features.thumb {
        let packet = hidpp::set_thumbwheel_reporting_packet(
            index,
            feature,
            diverts_thumbwheel(&mx.options),
        );
        let _ = exchange(dev, &packet);
    }
    if let Some(feature) = mx.features.reprog {
        for control in button_diversions(&mx.options) {
            send_control(dev, index, feature, control.cid, control.diverted, control.raw_xy);
        }
        save_mx_remaps(dev, mx);
    }
    if mx.reapply_dpi {
        if let Some(feature) = mx.features.dpi {
            let packet = hidpp::set_sensor_dpi_packet(index, feature, mx.dpi, 0);
            let _ = exchange(dev, &packet);
        }
    }
    if mx.reapply_smart_shift {
        if let Some(feature) = mx.features.smart {
            let packet = hidpp::set_smart_shift_packet(
                index,
                feature,
                mx.features.smart_enhanced,
                mx.wheel_mode,
                mx.smart_shift_enabled,
                mx.smart_shift_threshold,
            );
            let _ = exchange(dev, &packet);
        }
    }
}

fn release_mx(dev: &dyn HidTransport, mx: &MxLive) {
    let index = mx.device_index;
    if let Some(feature) = mx.features.wheel {
        let _ = exchange(dev, &hidpp::set_wheel_mode_packet(index, feature, false));
    }
    if let Some(feature) = mx.features.thumb {
        let _ = exchange(dev, &hidpp::set_thumbwheel_reporting_packet(index, feature, false));
    }
    if let Some(feature) = mx.features.reprog {
        for control in button_diversions(&mx.options) {
            send_control(dev, index, feature, control.cid, false, false);
        }
    }
}

pub(super) fn send_control(dev: &dyn HidTransport, device_index: u8, feature: u8, cid: u16, diverted: bool, raw_xy: bool) {
    let packet = hidpp::set_control_reporting_packet(device_index, feature, cid, diverted, raw_xy);
    let reply = exchange(dev, &packet);
    // `exchange` returns None for an error reply as well as a timeout; fall back on either, like the old app.
    if diverted && raw_xy && reply.is_none() {
        let fallback = hidpp::set_control_reporting_packet(device_index, feature, cid, true, false);
        let _ = exchange(dev, &fallback);
    }
}

fn apply_keyboard(dev: &dyn HidTransport, keyboard: &mut KeyboardLive, release_all: bool) {
    let Some(feature) = keyboard.reprog else {
        return;
    };
    let wanted: Vec<(u16, bool)> = keyboard
        .keys
        .iter()
        .filter(|key| key.divertable)
        .map(|key| {
            let diverted = !release_all && keyboard.actions.contains_key(&key.f_key_position);
            (key.cid, diverted)
        })
        .collect();
    for (cid, diverted) in wanted {
        if !diverted && !keyboard.diverted.contains(&cid) {
            continue;
        }
        let packet = hidpp::set_control_reporting_packet(
            keyboard.device_index,
            feature,
            cid,
            diverted,
            false,
        );
        if exchange(dev, &packet).is_some() {
            if diverted {
                keyboard.diverted.insert(cid);
            } else {
                keyboard.diverted.remove(&cid);
            }
        }
    }
}

fn apply_g_mouse(dev: &dyn HidTransport, mouse: &mut GMouseLive, release_all: bool) {
    if release_all {
        release_g_buttons(dev, mouse, true);
        set_host_mode(dev, mouse.device_index, false);
        return;
    }
    set_host_mode(dev, mouse.device_index, true);
    write_g_triggers(dev, mouse.device_index, mouse.triggers);
    if mouse.reapply_dpi {
        if let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_DPI) {
            let params = logitech_g::set_sensor_dpi_params(mouse.dpi, mouse.lift_off);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 6, SOFTWARE_ID, &params);
            let _ = exchange(dev, &packet);
        }
    }
    if mouse.reapply_rate {
        if let Some(rate_index) = logitech_g::report_rate_index(mouse.report_rate_hz) {
            if let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_REPORT_RATE) {
                let packet = hidpp::make_long_packet(mouse.device_index, feature, 3, SOFTWARE_ID, &[rate_index]);
                let _ = exchange(dev, &packet);
            }
        }
    }
    release_g_buttons(dev, mouse, false);
    if mouse.saves_profile && mouse.profile_dirty {
        if save_g_profile(dev, mouse) {
            mouse.profile_dirty = false;
        }
    }
}

fn release_g_buttons(dev: &dyn HidTransport, mouse: &mut GMouseLive, hand_back: bool) {
    let Some(feature) = mouse.spy else {
        return;
    };
    let count = mouse.button_count.max(1) as usize;
    let mut silenced = HashSet::new();
    if !hand_back {
        if mouse.back != AccessoryButtonAction::SystemDefault {
            silenced.insert(SIDE_BUTTON_BACK);
        }
        if mouse.forward != AccessoryButtonAction::SystemDefault {
            silenced.insert(SIDE_BUTTON_FORWARD);
        }
    }
    if silenced.is_empty() {
        if mouse.spying {
            let map = logitech_g::button_map(count, &silenced);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 4, SOFTWARE_ID, &map);
            let _ = exchange(dev, &packet);
            let stop = hidpp::make_long_packet(mouse.device_index, feature, 2, SOFTWARE_ID, &[]);
            let _ = exchange(dev, &stop);
            mouse.spying = false;
        }
        return;
    }
    if !mouse.spying {
        let start = hidpp::make_long_packet(mouse.device_index, feature, 1, SOFTWARE_ID, &[]);
        mouse.spying = exchange(dev, &start).is_some_and(|reply| !hidpp::is_error_response(&reply));
    }
    if mouse.spying {
        let map = logitech_g::button_map(count, &silenced);
        let packet = hidpp::make_long_packet(mouse.device_index, feature, 4, SOFTWARE_ID, &map);
        let _ = exchange(dev, &packet);
    }
}

fn set_host_mode(dev: &dyn HidTransport, device_index: u8, host: bool) {
    let Some(feature) = resolve(dev, device_index, logitech_g::FEATURE_ONBOARD_PROFILES) else {
        return;
    };
    let mode = if host { 0x02 } else { 0x01 };
    let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &[mode]);
    let _ = exchange(dev, &packet);
}

fn write_g_triggers(dev: &dyn HidTransport, device_index: u8, triggers: TriggerSettings) {
    let Some(feature) = resolve(dev, device_index, logitech_g::FEATURE_ANALOG_TRIGGERS) else {
        return;
    };
    for key in [0u8, 1u8] {
        let params = logitech_g::set_trigger_params(key, triggers);
        let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &params);
        let _ = exchange(dev, &packet);
    }
}

fn native_cid(action: AccessoryButtonAction) -> Option<u16> {
    match action {
        AccessoryButtonAction::NavigateBack => Some(CID_BACK_BUTTON),
        AccessoryButtonAction::NavigateForward => Some(CID_FORWARD_BUTTON),
        AccessoryButtonAction::ToggleWheelMode => Some(CID_MODE_SHIFT_BUTTON),
        AccessoryButtonAction::SystemDefault
        | AccessoryButtonAction::MissionControl
        | AccessoryButtonAction::AppExpose
        | AccessoryButtonAction::ShowDesktop
        | AccessoryButtonAction::Launchpad
        | AccessoryButtonAction::SpaceLeft
        | AccessoryButtonAction::SpaceRight
        | AccessoryButtonAction::PlayPause
        | AccessoryButtonAction::MutePointerDisplay
        | AccessoryButtonAction::ToggleBuiltinScreen
        | AccessoryButtonAction::ToggleCaffeine
        | AccessoryButtonAction::Copy
        | AccessoryButtonAction::Paste => None,
    }
}

fn save_mx_remaps(dev: &dyn HidTransport, mx: &MxLive) {
    let Some(feature) = mx.features.reprog else {
        return;
    };
    let infos = read_control_infos(dev, mx.device_index, feature);
    if infos.is_empty() {
        return;
    }
    let buttons = [
        (CID_MIDDLE_BUTTON, mx.options.middle_button_action),
        (CID_BACK_BUTTON, mx.options.back_button_action),
        (CID_FORWARD_BUTTON, mx.options.forward_button_action),
        (CID_GESTURE_THUMB_BUTTON, mx.options.gesture_button_action),
        (CID_MODE_SHIFT_BUTTON, mx.options.mode_shift_button_action),
        (CID_HAPTIC_PANEL_BUTTON, mx.options.haptic_panel_button_action),
    ];
    for (cid, action) in buttons {
        let Some(info) = infos.get(&cid).copied() else {
            continue;
        };
        let mut target = cid;
        if mx.options.saves_to_mouse {
            if let Some(native) = native_cid(action) {
                if let Some(native_info) = infos.get(&native).copied() {
                    if info.can_remap_to(native_info) {
                        target = native;
                    }
                }
            }
        }
        let get = hidpp::make_long_packet(
            mx.device_index,
            feature,
            2,
            SOFTWARE_ID,
            &[(cid >> 8) as u8, (cid & 0xFF) as u8],
        );
        let Some(reply) = exchange(dev, &get) else {
            continue;
        };
        let Some(current) = hidpp::parse_control_remap(&reply, cid) else {
            continue;
        };
        if current != target {
            let packet = hidpp::set_control_remap_packet(mx.device_index, feature, cid, target);
            let _ = exchange(dev, &packet);
        }
    }
}

fn read_control_infos(dev: &dyn HidTransport, index: u8, feature: u8) -> HashMap<u16, ControlInfo> {
    let mut infos = HashMap::new();
    let count_packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
    let Some(count_reply) = exchange(dev, &count_packet) else {
        return infos;
    };
    if count_reply.len() < 5 {
        return infos;
    }
    for slot in 0..count_reply[4] {
        let packet = hidpp::make_long_packet(index, feature, 1, SOFTWARE_ID, &[slot]);
        let Some(reply) = exchange(dev, &packet) else {
            continue;
        };
        if let Some(info) = hidpp::parse_control_info(&reply) {
            infos.insert(info.cid, info);
        }
    }
    infos
}
