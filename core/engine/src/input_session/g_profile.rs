//! Saving a Logitech G mouse's settings into its onboard profile, with a verified write.

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::collections::HashMap;

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g::{self, SIDE_BUTTON_BACK, SIDE_BUTTON_FORWARD};
use aeron_protocols::models::AccessoryButtonAction;

use super::discovery::resolve;
use super::exchange::exchange;
use crate::hid_input::GMouseLive;
use crate::hid_transport::HidTransport;

/// Remapped G-mouse buttons send a key; elsewhere, and for "system default", the stock button.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn g_binding(action: AccessoryButtonAction, button: usize) -> [u8; 4] {
    #[cfg(target_os = "macos")]
    if action != AccessoryButtonAction::SystemDefault {
        if let Some((usage, modifiers)) = crate::input_perform::hid_key_binding(action) {
            return logitech_g::key_binding(usage, modifiers);
        }
    }
    logitech_g::mouse_button_binding(button)
}

/// Patches the active profile with the side-button bindings and the settings the user chose.
pub(super) fn save_g_profile(dev: &dyn HidTransport, mouse: &GMouseLive) -> bool {
    let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_ONBOARD_PROFILES) else {
        return false;
    };
    let info_packet = hidpp::make_long_packet(mouse.device_index, feature, 0, SOFTWARE_ID, &[]);
    let Some(info_reply) = exchange(dev, &info_packet) else {
        return false;
    };
    let Some(info) = logitech_g::parse_onboard_profiles_info(&info_reply) else {
        return false;
    };
    if info.profile_format != logitech_g::SUPPORTED_PROFILE_FORMAT {
        return false;
    }
    let mut directory = Vec::new();
    for offset in [0usize, 16] {
        let params = logitech_g::read_memory_params(0, offset);
        let packet = hidpp::make_long_packet(mouse.device_index, feature, 5, SOFTWARE_ID, &params);
        let Some(reply) = exchange(dev, &packet) else {
            return false;
        };
        if reply.len() < 20 {
            return false;
        }
        directory.extend_from_slice(&reply[4..20]);
    }
    let Some(sector) = logitech_g::first_enabled_profile_sector(&directory) else {
        return false;
    };
    let Some(original) = read_profile_sector(dev, mouse.device_index, feature, sector, info.sector_size)
    else {
        return false;
    };
    let mut bindings = HashMap::new();
    bindings.insert(SIDE_BUTTON_BACK, g_binding(mouse.back, SIDE_BUTTON_BACK));
    bindings.insert(SIDE_BUTTON_FORWARD, g_binding(mouse.forward, SIDE_BUTTON_FORWARD));
    // The profile holds what the user set up on the mouse or in G HUB. Only the settings chosen
    // in this app go into it, and trigger settings only into a mouse that has analog triggers:
    // on any other, those bytes mean something else.
    let has_triggers = mouse.reapply_triggers
        && resolve(dev, mouse.device_index, logitech_g::FEATURE_ANALOG_TRIGGERS).is_some();
    let patch = logitech_g::ProfilePatch {
        dpi: mouse.reapply_dpi.then_some(mouse.dpi),
        report_rate_hz: mouse.reapply_rate.then_some(mouse.report_rate_hz),
        triggers: has_triggers.then_some(mouse.triggers),
        button_bindings: bindings,
    };
    let Some(patched) = logitech_g::patched_profile_sector(&original, &patch) else {
        return false;
    };
    if patched == original {
        return true;
    }
    let verified = write_profile_sector(dev, mouse.device_index, feature, sector, &patched)
        && read_profile_sector(dev, mouse.device_index, feature, sector, info.sector_size)
            .is_some_and(|read_back| read_back == patched);
    if !verified {
        // A half-written sector fails its CRC and can't be patched again, so put the original back.
        let _ = write_profile_sector(dev, mouse.device_index, feature, sector, &original);
    }
    verified
}

fn read_profile_sector(
    dev: &dyn HidTransport,
    index: u8,
    feature: u8,
    sector: u16,
    size: usize,
) -> Option<Vec<u8>> {
    let mut chunks = Vec::new();
    for offset in logitech_g::sector_read_offsets(size) {
        let params = logitech_g::read_memory_params(sector, offset);
        let packet = hidpp::make_long_packet(index, feature, 5, SOFTWARE_ID, &params);
        let reply = exchange(dev, &packet)?;
        if reply.len() < 20 {
            return None;
        }
        chunks.push(reply[4..20].to_vec());
    }
    logitech_g::assemble_sector(&chunks, size)
}

fn write_profile_sector(
    dev: &dyn HidTransport,
    index: u8,
    feature: u8,
    sector: u16,
    data: &[u8],
) -> bool {
    let start = logitech_g::write_memory_start_params(sector, data.len());
    let packet = hidpp::make_long_packet(index, feature, 6, SOFTWARE_ID, &start);
    if exchange(dev, &packet).is_none() {
        return false;
    }
    for chunk in data.chunks(16) {
        if exchange(dev, &hidpp::make_long_packet(index, feature, 7, SOFTWARE_ID, chunk)).is_none() {
            return false;
        }
    }
    let end = hidpp::make_long_packet(index, feature, 8, SOFTWARE_ID, &[]);
    exchange(dev, &end).is_some()
}
