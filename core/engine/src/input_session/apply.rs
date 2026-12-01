//! Sending settings to a device: queued writes, re-applying what the app wants after discovery,
//! diversions and remaps, and handing everything back when the session stops.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use aeron_protocols::hidpp::{
    self, ControlInfo, SOFTWARE_ID, CID_BACK_BUTTON, CID_FORWARD_BUTTON, CID_GESTURE_THUMB_BUTTON,
    CID_HAPTIC_PANEL_BUTTON, CID_MIDDLE_BUTTON, CID_MODE_SHIFT_BUTTON,
};
use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::{self, SIDE_BUTTON_BACK, SIDE_BUTTON_FORWARD};
use aeron_protocols::logitech_keyboard;
use aeron_protocols::models::AccessoryButtonAction;

use super::discovery::{read_control_replies, resolve};
use super::exchange::{exchange, exchange_patient};
use super::g_profile::save_g_profile;
use super::telemetry::{backlight_feature, read_backlight};
use super::{DeviceRuntime, DeviceWrite};
use crate::hid_devices::logitech::writes::{
    read_g_keyboard_effects, set_g_host_mode, write_g_dpi, write_g_keyboard_brightness,
    take_g_lighting_control, write_g_keyboard_effect, write_g_keyboard_lights_off, write_g_lighting_control,
    write_g_lighting_power, write_g_report_rate,
    write_g_triggers,
};
use crate::hid_input::{
    button_diversions, diverts_thumbwheel, diverts_wheel, GKeyboardLive, GMouseLive, KeyboardLive,
    MxLive,
};
use crate::hid_transport::HidTransport;

pub(super) fn perform_write(dev: &dyn HidTransport, live: &mut DeviceRuntime, write: DeviceWrite) {
    match write {
        DeviceWrite::Reapply => apply(dev, live),
        DeviceWrite::MxDpi(dpi) => {
            if let Some(mx) = live.mx.as_ref() {
                write_mx_dpi(dev, mx, dpi);
            }
        }
        DeviceWrite::MxSmartShift {
            mode,
            enabled,
            threshold,
        } => {
            if let Some(mx) = live.mx.as_ref() {
                write_mx_smart_shift(dev, mx, mode, enabled, threshold);
            }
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
            set_g_host_mode(dev, exchange, mouse.device_index, true);
            write_g_dpi(dev, exchange, mouse.device_index, dpi, lod);
        }
        DeviceWrite::GReportRate(hz) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.report_rate_hz = hz;
            mouse.reapply_rate = true;
            mouse.profile_dirty = true;
            set_g_host_mode(dev, exchange, mouse.device_index, true);
            write_g_report_rate(dev, exchange, mouse.device_index, hz);
        }
        DeviceWrite::GTriggers(triggers) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.triggers = triggers;
            mouse.reapply_triggers = true;
            mouse.profile_dirty = true;
            set_g_host_mode(dev, exchange, mouse.device_index, true);
            write_g_triggers(dev, exchange, mouse.device_index, triggers);
        }
        DeviceWrite::GKeyboardLighting { brightness, effect, activity } => {
            if let Some(keyboard) = live.g_keyboard.as_mut() {
                write_g_keyboard_lighting(dev, keyboard, brightness, effect, activity);
            }
        }
        DeviceWrite::GKeyboardLightsOff => {
            let Some(keyboard) = live.g_keyboard.as_mut() else {
                return;
            };
            if let (true, Some(feature)) = (keyboard.lights_off, keyboard.rgb_feature) {
                tracing::debug!("G keyboard: idle, turning the lighting off");
                write_g_keyboard_lights_off(dev, exchange_patient, keyboard.device_index, feature, &keyboard.effect_indices);
            }
        }
    }
}

/// Sends the G keyboard the lighting the user chose: the brightness, and with `effect`, the
/// effect, as G HUB does (docs/G515_LIGHTING_PROTOCOL.md): lighting the session turned off is
/// turned back on; an activity event is answered first, and an inactive one gets the effect
/// dimmed; otherwise host lighting control is taken first if the session doesn't hold it.
/// Nothing if the user hasn't chosen any. Features and effects the keyboard hasn't been asked for
/// yet are asked for here, and kept.
fn write_g_keyboard_lighting(
    dev: &dyn HidTransport,
    keyboard: &mut GKeyboardLive,
    brightness: bool,
    effect: bool,
    activity: Option<bool>,
) {
    tracing::debug!(brightness, effect, ?activity, held = keyboard.lighting_held, chosen = ?keyboard.chosen, "G keyboard: writing lighting");
    let Some(chosen) = keyboard.chosen else {
        return;
    };
    let index = keyboard.device_index;
    if brightness {
        if keyboard.brightness_feature.is_none() {
            keyboard.brightness_feature = resolve(dev, index, logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL);
        }
        if let Some(feature) = keyboard.brightness_feature {
            write_g_keyboard_brightness(dev, exchange_patient, index, feature, chosen.brightness);
        }
    }
    if !effect {
        return;
    }
    if keyboard.rgb_feature.is_none() {
        keyboard.rgb_feature = resolve(dev, index, logitech_keyboard::FEATURE_RGB_EFFECTS);
    }
    let Some(feature) = keyboard.rgb_feature else {
        return;
    };
    if keyboard.effect_indices.is_empty() {
        if let Some((indices, _)) = read_g_keyboard_effects(dev, exchange, index, feature) {
            keyboard.effect_indices = indices;
        }
    }
    if std::mem::take(&mut keyboard.lights_off) {
        write_g_lighting_power(dev, exchange_patient, index, feature, true);
    }
    // Lighting changed in the app while the keyboard is idle shows in full, for a whole sleep
    // delay: picking a colour with the mouse mustn't turn the keyboard dark at once.
    if activity.is_none() && keyboard.idle_since.is_some() {
        keyboard.idle_since = Some(Instant::now());
    }
    match activity {
        Some(active) => {
            let answer = if active { logitech_keyboard::LIGHTING_ACTIVE } else { logitech_keyboard::LIGHTING_INACTIVE };
            write_g_lighting_control(dev, exchange_patient, index, feature, answer);
        }
        None if !keyboard.lighting_held => take_g_lighting_control(dev, exchange_patient, index, feature),
        None => {}
    }
    keyboard.lighting_held = true;
    let level = if activity == Some(false) { logitech_keyboard::IDLE_LIGHTING_LEVEL } else { 100 };
    write_g_keyboard_effect(dev, exchange_patient, index, feature, &keyboard.effect_indices, &chosen.lighting, level);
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
        write_mx_dpi(dev, mx, mx.dpi);
    }
    if mx.reapply_smart_shift {
        write_mx_smart_shift(dev, mx, mx.wheel_mode, mx.smart_shift_enabled, mx.smart_shift_threshold);
    }
}

fn write_mx_dpi(dev: &dyn HidTransport, mx: &MxLive, dpi: u16) {
    if let Some(feature) = mx.features.dpi {
        let _ = exchange(dev, &hidpp::set_sensor_dpi_packet(mx.device_index, feature, dpi, 0));
    }
}

fn write_mx_smart_shift(dev: &dyn HidTransport, mx: &MxLive, mode: MxWheelMode, enabled: bool, threshold: u8) {
    if let Some(feature) = mx.features.smart {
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
    // `exchange` returns None for an error reply as well as a timeout. Either way the control may not
    // report raw XY, so fall back to plain diversion.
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
        set_g_host_mode(dev, exchange, mouse.device_index, false);
        return;
    }
    set_g_host_mode(dev, exchange, mouse.device_index, true);
    // Only the settings the user chose in this app; the rest stay as the mouse has them.
    if mouse.reapply_triggers {
        write_g_triggers(dev, exchange, mouse.device_index, mouse.triggers);
    }
    if mouse.reapply_dpi {
        write_g_dpi(dev, exchange, mouse.device_index, mouse.dpi, mouse.lift_off);
    }
    if mouse.reapply_rate {
        write_g_report_rate(dev, exchange, mouse.device_index, mouse.report_rate_hz);
    }
    release_g_buttons(dev, mouse, false);
    if mouse.saves_profile && mouse.profile_dirty && save_g_profile(dev, mouse) {
        mouse.profile_dirty = false;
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
    read_control_replies(dev, index, feature)
        .iter()
        .filter_map(|reply| hidpp::parse_control_info(reply))
        .map(|info| (info.cid, info))
        .collect()
}
