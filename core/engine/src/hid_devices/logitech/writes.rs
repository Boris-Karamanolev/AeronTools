//! Logitech G mouse setting writes, shared by the device manager (when no input session runs) and
//! the input session. Each takes the caller's request/reply exchange.

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use aeron_protocols::logitech_g::{self, TriggerSettings};

use crate::hid_transport::HidTransport;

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
