//! Logitech G mouse and keyboard setting writes, shared by the device manager (when no input
//! session runs) and the input session. Each takes the caller's request/reply exchange.

use std::collections::HashMap;

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g::{self, TriggerSettings};
use aeron_protocols::logitech_keyboard::{self, RgbEffect, RgbLighting};

use crate::hid_transport::HidTransport;

/// A G keyboard has one lighting zone.
const G_LIGHTING_ZONE: u8 = 0;

/// The manager's `hidpp_request` or the session's `exchange`.
pub(crate) type Request = fn(&dyn HidTransport, &[u8; 20]) -> Option<Vec<u8>>;

fn resolve(dev: &dyn HidTransport, request: Request, index: u8, feature_id: u16) -> Option<u8> {
    hidpp::resolve_feature(index, feature_id, |packet| request(dev, packet))
}

/// Host mode makes the mouse take the app's settings; leaving it hands the mouse back to its
/// onboard profile. False if the mouse has no onboard profiles.
pub(crate) fn set_g_host_mode(dev: &dyn HidTransport, request: Request, index: u8, host: bool) -> bool {
    let Some(feature) = resolve(dev, request, index, logitech_g::FEATURE_ONBOARD_PROFILES) else {
        return false;
    };
    let mode = if host { 0x02 } else { 0x01 };
    let _ = request(dev, &hidpp::make_long_packet(index, feature, 1, SOFTWARE_ID, &[mode]));
    true
}

pub(crate) fn write_g_dpi(dev: &dyn HidTransport, request: Request, index: u8, dpi: u16, lift_off: u8) {
    if let Some(feature) = resolve(dev, request, index, logitech_g::FEATURE_EXTENDED_DPI) {
        let params = logitech_g::set_sensor_dpi_params(dpi, lift_off);
        let _ = request(dev, &hidpp::make_long_packet(index, feature, 6, SOFTWARE_ID, &params));
    }
}

pub(crate) fn write_g_report_rate(dev: &dyn HidTransport, request: Request, index: u8, hz: u16) {
    let Some(rate) = logitech_g::report_rate_index(hz) else {
        return;
    };
    if let Some(feature) = resolve(dev, request, index, logitech_g::FEATURE_EXTENDED_REPORT_RATE) {
        let _ = request(dev, &hidpp::make_long_packet(index, feature, 3, SOFTWARE_ID, &[rate]));
    }
}

pub(crate) fn write_g_triggers(dev: &dyn HidTransport, request: Request, index: u8, triggers: TriggerSettings) {
    let Some(feature) = resolve(dev, request, index, logitech_g::FEATURE_ANALOG_TRIGGERS) else {
        return;
    };
    for key in [0u8, 1u8] {
        let params = logitech_g::set_trigger_params(key, triggers);
        let _ = request(dev, &hidpp::make_long_packet(index, feature, 1, SOFTWARE_ID, &params));
    }
}

/// The effects a G keyboard lists for its one lighting zone, with each one's index there, in the
/// keyboard's order. Off, which the app doesn't offer, is left out of the list. `None` if the
/// keyboard didn't say.
pub(crate) fn read_g_keyboard_effects(
    dev: &dyn HidTransport,
    request: Request,
    index: u8,
    rgb_feature: u8,
) -> Option<(HashMap<RgbEffect, u8>, Vec<RgbEffect>)> {
    let zone_packet = hidpp::make_long_packet(index, rgb_feature, 0, SOFTWARE_ID, &[G_LIGHTING_ZONE, 0xFF, 0x00]);
    let zone = request(dev, &zone_packet)?;
    if hidpp::is_error_response(&zone) || zone.len() <= 8 {
        return None;
    }
    let mut indices = HashMap::new();
    let mut offered = Vec::new();
    for slot in 0..zone[8].min(32) {
        let packet = hidpp::make_long_packet(index, rgb_feature, 0, SOFTWARE_ID, &[G_LIGHTING_ZONE, slot, 0x00]);
        let Some((effect_index, effect)) =
            request(dev, &packet).and_then(|reply| logitech_keyboard::parse_rgb_zone_effect(&reply))
        else {
            continue;
        };
        indices.insert(effect, effect_index);
        if effect.is_offered() && !offered.contains(&effect) {
            offered.push(effect);
        }
    }
    (!indices.is_empty()).then_some((indices, offered))
}

pub(crate) fn write_g_keyboard_brightness(
    dev: &dyn HidTransport,
    request: Request,
    index: u8,
    brightness_feature: u8,
    brightness: u16,
) {
    let params = logitech_keyboard::set_brightness_params(brightness);
    let _ = request(dev, &hidpp::make_long_packet(index, brightness_feature, 2, SOFTWARE_ID, &params));
}

/// Sends the effect (RGB Effects function 1) at `level` percent of its brightness, and nothing
/// else, as G HUB does on a colour change. Nothing, if the keyboard doesn't list the effect. Host
/// control is taken separately, once (`take_g_lighting_control`).
pub(crate) fn write_g_keyboard_effect(
    dev: &dyn HidTransport,
    request: Request,
    index: u8,
    rgb_feature: u8,
    effect_indices: &HashMap<RgbEffect, u8>,
    lighting: &RgbLighting,
    level: u8,
) {
    let lighting = lighting.offered();
    let Some(&effect_index) = effect_indices.get(&lighting.effect) else {
        return;
    };
    let params = logitech_keyboard::set_rgb_effect_params(G_LIGHTING_ZONE, effect_index, &lighting, level);
    let _ = request(dev, &hidpp::make_long_packet(index, rgb_feature, 1, SOFTWARE_ID, &params));
}

/// Takes the lighting from the keyboard's onboard profile, as G HUB does at start-up: reads the
/// software-control flags and sets them only if the host doesn't hold the lighting already.
pub(crate) fn take_g_lighting_control(dev: &dyn HidTransport, request: Request, index: u8, rgb_feature: u8) {
    let read = hidpp::make_long_packet(index, rgb_feature, 5, SOFTWARE_ID, &logitech_keyboard::LIGHTING_CONTROL_READ);
    let held = request(dev, &read).is_some_and(|reply| logitech_keyboard::is_host_lighting_control(&reply));
    tracing::debug!(held, "G keyboard: taking lighting control");
    if !held {
        write_g_lighting_control(dev, request, index, rgb_feature, logitech_keyboard::LIGHTING_TAKE_OVER);
    }
}

/// Turns the lighting off after the keyboard has been idle a while, as G HUB does: the Off
/// effect (or Fixed black, if the keyboard lists no Off), then the lights-off power mode.
pub(crate) fn write_g_keyboard_lights_off(
    dev: &dyn HidTransport,
    request: Request,
    index: u8,
    rgb_feature: u8,
    effect_indices: &HashMap<RgbEffect, u8>,
) {
    let off = [RgbEffect::Off, RgbEffect::Fixed]
        .into_iter()
        .find_map(|effect| effect_indices.get(&effect).map(|&slot| (effect, slot)));
    if let Some((effect, slot)) = off {
        let black = RgbLighting { effect, color: logitech_keyboard::RgbColor { red: 0, green: 0, blue: 0 }, speed: 0 };
        let params = logitech_keyboard::set_rgb_effect_params(G_LIGHTING_ZONE, slot, &black, 100);
        let _ = request(dev, &hidpp::make_long_packet(index, rgb_feature, 1, SOFTWARE_ID, &params));
    }
    write_g_lighting_power(dev, request, index, rgb_feature, false);
}

/// RGB Effects function 8: the lighting's normal power mode, or lights-off.
pub(crate) fn write_g_lighting_power(dev: &dyn HidTransport, request: Request, index: u8, rgb_feature: u8, on: bool) {
    let params = if on { logitech_keyboard::LIGHTING_POWER_ON } else { logitech_keyboard::LIGHTING_POWER_OFF };
    let _ = request(dev, &hidpp::make_long_packet(index, rgb_feature, 8, SOFTWARE_ID, &params));
}

/// RGB Effects function 5 with `params`: taking the lighting, or answering an activity event.
pub(crate) fn write_g_lighting_control(dev: &dyn HidTransport, request: Request, index: u8, rgb_feature: u8, params: [u8; 3]) {
    let _ = request(dev, &hidpp::make_long_packet(index, rgb_feature, 5, SOFTWARE_ID, &params));
}
