//! HID++ 1.0 / 2.0 protocol packet builders and parsers for Logitech devices
//! (BLE, Logi Bolt, Unifying, LIGHTSPEED, USB).

use serde::{Deserialize, Serialize};

pub const LOGITECH_VENDOR_ID: u16 = 0x046D;
pub const BOLT_RECEIVER_PRODUCT_ID: u16 = 0xC548;
pub const UNIFYING_RECEIVER_PRODUCT_ID: u16 = 0xC52B;
pub const LIGHTSPEED_RECEIVER_PRODUCT_IDS: &[u16] =
    &[0xC539, 0xC53A, 0xC53F, 0xC541, 0xC545, 0xC547, 0xC54D];
pub const G515_WIRED_PRODUCT_ID: u16 = 0xC355;

pub const SHORT_REPORT_ID: u8 = 0x10;
pub const LONG_REPORT_ID: u8 = 0x11;
pub const SHORT_REPORT_LENGTH: usize = 7;
pub const LONG_REPORT_LENGTH: usize = 20;

/// HID++ 1.0 sub-ID for reading a long (16-byte) receiver register.
pub const READ_LONG_REGISTER: u8 = 0x83;

/// The software identifier nibble packets are built with. The request/reply exchange replaces it
/// with a different one for every request it sends (see `with_software_id`), so this value only
/// appears in packets that haven't been sent yet, in recorded traces, and in the replies the
/// exchange hands back.
pub const SOFTWARE_ID: u8 = 0x0A;

// HID++ 2.0 Feature IDs
pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
pub const FEATURE_REPROG_CONTROLS_V4: u16 = 0x1B04;
pub const FEATURE_SMART_SHIFT: u16 = 0x2110;
pub const FEATURE_SMART_SHIFT_ENHANCED: u16 = 0x2111;
pub const FEATURE_HI_RES_WHEEL: u16 = 0x2121;
pub const FEATURE_THUMBWHEEL: u16 = 0x2150;
pub const FEATURE_ADJUSTABLE_DPI: u16 = 0x2201;

// Common MX Master Control IDs (CIDs) for feature 0x1B04
pub const CID_MIDDLE_BUTTON: u16 = 0x0052;
pub const CID_BACK_BUTTON: u16 = 0x0053;
pub const CID_FORWARD_BUTTON: u16 = 0x0056;
pub const CID_GESTURE_THUMB_BUTTON: u16 = 0x00C3;
pub const CID_MODE_SHIFT_BUTTON: u16 = 0x00C4;
/// MX Master 4 haptic sense panel under the thumb.
pub const CID_HAPTIC_PANEL_BUTTON: u16 = 0x01A0;

/// Receiver generations keep their pairing records in different HID++ 1.0 registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverFamily {
    /// Unifying and LIGHTSPEED: pairing info at `0x20 + slot - 1`, name at `0x40 + slot - 1`.
    Unifying,
    /// Logi Bolt: pairing info at `0x50 + slot`, name at `0x60 + slot` (page `0x01`).
    Bolt,
}

/// HID++ 1.0 device kind from a receiver pairing record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairedKind {
    Keyboard = 0x01,
    Mouse = 0x02,
    Numpad = 0x03,
    Presenter = 0x04,
    RemoteControl = 0x07,
    Trackball = 0x08,
    Touchpad = 0x09,
    Unknown = 0xFF,
}

impl PairedKind {
    pub fn from_nibble(byte: u8) -> Self {
        match byte & 0x0F {
            0x01 => Self::Keyboard,
            0x02 => Self::Mouse,
            0x03 => Self::Numpad,
            0x04 => Self::Presenter,
            0x07 => Self::RemoteControl,
            0x08 => Self::Trackball,
            0x09 => Self::Touchpad,
            _ => Self::Unknown,
        }
    }

    pub fn is_pointing_device(self) -> bool {
        matches!(self, Self::Mouse | Self::Trackball | Self::Touchpad)
    }

    pub fn is_keyboard(self) -> bool {
        self == Self::Keyboard
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub name: String,
    pub kind: PairedKind,
}

/// HID++ 2.0 `DeviceName.getDeviceType` (feature `0x0005`, function `0x02`) values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard = 0,
    RemoteControl = 1,
    Numpad = 2,
    Mouse = 3,
    Touchpad = 4,
    Trackball = 5,
    Presenter = 6,
    Receiver = 7,
    Unknown = 0xFF,
}

impl DeviceKind {
    pub fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::Keyboard,
            1 => Self::RemoteControl,
            2 => Self::Numpad,
            3 => Self::Mouse,
            4 => Self::Touchpad,
            5 => Self::Trackball,
            6 => Self::Presenter,
            7 => Self::Receiver,
            _ => Self::Unknown,
        }
    }

    pub fn is_pointing_device(self) -> bool {
        matches!(self, Self::Mouse | Self::Trackball | Self::Touchpad)
    }

    pub fn is_keyboard(self) -> bool {
        self == Self::Keyboard
    }
}

/// HID++ 1.0 register `0x00` write that turns on a receiver's wireless link notifications (`0x41`).
pub const ENABLE_RECEIVER_NOTIFICATIONS: [u8; SHORT_REPORT_LENGTH] =
    [SHORT_REPORT_ID, 0xFF, 0x80, 0x00, 0x00, 0x01, 0x00];

/// Builds a 7-byte HID++ 1.0 receiver long-register read (`0x83`, register `0xB5`).
pub fn receiver_register_read_packet(sub: u8, page: u8) -> [u8; SHORT_REPORT_LENGTH] {
    [SHORT_REPORT_ID, 0xFF, READ_LONG_REGISTER, 0xB5, sub, page, 0x00]
}

/// Parses a receiver pairing record from the info reply's kind byte and the name reply.
/// - Unifying/LIGHTSPEED: `kind_byte = info[4 + 7]`, `length_at = 5`
/// - Bolt: `kind_byte = info[4 + 1]`, `length_at = 6`
pub fn parse_paired_device(
    kind_byte: u8,
    name_reply: &[u8],
    length_at: usize,
) -> Option<PairedDevice> {
    if name_reply.len() <= length_at + 1 {
        return None;
    }
    let length = (name_reply[length_at] as usize).min(name_reply.len() - length_at - 1);
    if length == 0 {
        return None;
    }
    let raw = &name_reply[(length_at + 1)..(length_at + 1 + length)];
    let trimmed = raw
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .collect::<Vec<u8>>();
    let name = String::from_utf8_lossy(&trimmed).trim().to_string();
    if name.is_empty() {
        return None;
    }
    Some(PairedDevice {
        name,
        kind: PairedKind::from_nibble(kind_byte),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreWheelMode"))]
#[serde(rename_all = "camelCase")]
pub enum MxWheelMode {
    Ratchet,
    FreeSpin,
}

impl MxWheelMode {
    pub fn hidpp_value(self) -> u8 {
        match self {
            Self::FreeSpin => 0x01,
            Self::Ratchet => 0x02,
        }
    }

    pub fn from_hidpp(val: u8) -> Option<Self> {
        match val {
            0x01 => Some(Self::FreeSpin),
            0x02 => Some(Self::Ratchet),
            _ => None,
        }
    }
}

pub fn clamp_mx_dpi(raw: u16, min_dpi: u16, max_dpi: u16, step: u16) -> u16 {
    let clamped = raw.clamp(min_dpi, max_dpi);
    if step == 0 {
        return clamped;
    }
    let offset = clamped - min_dpi;
    let rounded = ((offset as f64 / step as f64).round() as u16) * step;
    (min_dpi + rounded).clamp(min_dpi, max_dpi)
}

pub fn clamp_smart_shift_threshold(raw: u8) -> u8 {
    raw.clamp(1, 50)
}

/// Builds a 20-byte HID++ 2.0 long request packet.
pub fn make_long_packet(
    device_index: u8,
    feature_index: u8,
    function_id: u8,
    sw_id: u8,
    params: &[u8],
) -> [u8; LONG_REPORT_LENGTH] {
    let mut packet = [0u8; LONG_REPORT_LENGTH];
    packet[0] = LONG_REPORT_ID;
    packet[1] = device_index;
    packet[2] = feature_index;
    packet[3] = ((function_id & 0x0F) << 4) | (sw_id & 0x0F);
    let copy_len = params.len().min(LONG_REPORT_LENGTH - 4);
    packet[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
    packet
}

/// Builds an `IRoot.getFeature(feature_id)` request (`0x0000`, function `0x00`).
pub fn get_feature_index_packet(device_index: u8, feature_id: u16) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(
        device_index,
        0x00,
        0x00,
        SOFTWARE_ID,
        &[(feature_id >> 8) as u8, (feature_id & 0xFF) as u8],
    )
}

pub fn get_unified_battery_status_packet(
    device_index: u8,
    feature_index: u8,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(device_index, feature_index, 0x01, SOFTWARE_ID, &[])
}

pub fn get_legacy_battery_status_packet(
    device_index: u8,
    feature_index: u8,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(device_index, feature_index, 0x00, SOFTWARE_ID, &[])
}

pub fn get_sensor_dpi_packet(
    device_index: u8,
    feature_index: u8,
    sensor_index: u8,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(device_index, feature_index, 0x02, SOFTWARE_ID, &[sensor_index])
}

pub fn set_sensor_dpi_packet(
    device_index: u8,
    feature_index: u8,
    dpi: u16,
    sensor_index: u8,
) -> [u8; LONG_REPORT_LENGTH] {
    let clamped = clamp_mx_dpi(dpi, 200, 8000, 50);
    make_long_packet(
        device_index,
        feature_index,
        0x03,
        SOFTWARE_ID,
        &[sensor_index, (clamped >> 8) as u8, (clamped & 0xFF) as u8],
    )
}

pub fn get_smart_shift_packet(
    device_index: u8,
    feature_index: u8,
    is_enhanced: bool,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(
        device_index,
        feature_index,
        if is_enhanced { 0x01 } else { 0x00 },
        SOFTWARE_ID,
        &[],
    )
}

pub fn set_smart_shift_packet(
    device_index: u8,
    feature_index: u8,
    is_enhanced: bool,
    wheel_mode: MxWheelMode,
    smart_shift_enabled: bool,
    threshold: u8,
) -> [u8; LONG_REPORT_LENGTH] {
    let clamped_threshold = clamp_smart_shift_threshold(threshold);
    let auto_disengage = if wheel_mode == MxWheelMode::Ratchet {
        if smart_shift_enabled {
            clamped_threshold
        } else {
            0xFF
        }
    } else {
        0x00
    };
    make_long_packet(
        device_index,
        feature_index,
        if is_enhanced { 0x02 } else { 0x01 },
        SOFTWARE_ID,
        &[wheel_mode.hidpp_value(), auto_disengage, 0x00],
    )
}

pub fn set_control_reporting_packet(
    device_index: u8,
    feature_index: u8,
    control_id: u16,
    diverted: bool,
    raw_xy: bool,
) -> [u8; LONG_REPORT_LENGTH] {
    let mut flags: u8 = 0x02 | 0x20;
    if diverted {
        flags |= 0x01;
    }
    if diverted && raw_xy {
        flags |= 0x10;
    }
    make_long_packet(
        device_index,
        feature_index,
        0x03,
        SOFTWARE_ID,
        &[(control_id >> 8) as u8, (control_id & 0xFF) as u8, flags],
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlInfo {
    pub cid: u16,
    pub flags: u8,
    pub group: u8,
    pub group_mask: u8,
}

impl ControlInfo {
    /// Whether this control can be remapped to `target`: it's the same control, or this one is
    /// remappable and its group mask has the bit of `target`'s group. Groups are 1 to 8, one per
    /// bit of the mask. The group comes from the device, so any other value matches no bit
    /// instead of overflowing the shift.
    pub fn can_remap_to(self, target: Self) -> bool {
        if target.cid == self.cid {
            return true;
        }
        let remappable = self.flags & 0x10 != 0;
        let group_bit = target
            .group
            .checked_sub(1)
            .and_then(|bit| 1u8.checked_shl(bit.into()))
            .unwrap_or(0);
        remappable && self.group_mask & group_bit != 0
    }
}

/// `getCidInfo` (function 1): `[4…5]` CID, `[8]` flags, `[10]` group, `[11]` group mask.
pub fn parse_control_info(reply: &[u8]) -> Option<ControlInfo> {
    let norm = normalize_report(reply)?;
    if norm.len() < 12 || is_error_response(&norm) {
        return None;
    }
    let cid = ((norm[4] as u16) << 8) | (norm[5] as u16);
    (cid != 0).then_some(ControlInfo {
        cid,
        flags: norm[8],
        group: norm[10],
        group_mask: norm[11],
    })
}

/// `getCidReporting` (function 2): `[7…8]` remap target. Zero means the control itself.
pub fn parse_control_remap(reply: &[u8], control_id: u16) -> Option<u16> {
    let norm = normalize_report(reply)?;
    if norm.len() < 9 || is_error_response(&norm) {
        return None;
    }
    let cid = ((norm[4] as u16) << 8) | (norm[5] as u16);
    if cid != control_id {
        return None;
    }
    let target = ((norm[7] as u16) << 8) | (norm[8] as u16);
    Some(if target == 0 { control_id } else { target })
}

/// HID++ 1.0 receiver notification `0x41` as `(device index, link up)`. The link is up when byte 4
/// does not have the disconnect bit.
pub fn receiver_link_event(report: &[u8]) -> Option<(u8, bool)> {
    let norm = normalize_report(report)?;
    (norm.len() > 4 && norm[2] == 0x41).then(|| (norm[1], norm[4] & 0x40 == 0))
}

pub fn set_control_remap_packet(
    device_index: u8,
    feature_index: u8,
    control_id: u16,
    target: u16,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(
        device_index,
        feature_index,
        0x03,
        SOFTWARE_ID,
        &[
            (control_id >> 8) as u8,
            (control_id & 0xFF) as u8,
            0x00,
            (target >> 8) as u8,
            (target & 0xFF) as u8,
        ],
    )
}

pub fn set_wheel_mode_packet(
    device_index: u8,
    feature_index: u8,
    diverted: bool,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(
        device_index,
        feature_index,
        0x02,
        SOFTWARE_ID,
        &[u8::from(diverted)],
    )
}

pub fn set_thumbwheel_reporting_packet(
    device_index: u8,
    feature_index: u8,
    diverted: bool,
) -> [u8; LONG_REPORT_LENGTH] {
    make_long_packet(
        device_index,
        feature_index,
        0x02,
        SOFTWARE_ID,
        &[u8::from(diverted), 0x00],
    )
}

/// Normalizes an incoming HID report (adds leading report ID if omitted on BLE).
pub fn normalize_report(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() {
        return None;
    }
    if bytes[0] == SHORT_REPORT_ID || bytes[0] == LONG_REPORT_ID {
        return (bytes.len() >= 7).then(|| bytes.to_vec());
    }
    if bytes.len() == 19 {
        let mut out = Vec::with_capacity(20);
        out.push(LONG_REPORT_ID);
        out.extend_from_slice(bytes);
        return Some(out);
    }
    if bytes.len() == 6 {
        let mut out = Vec::with_capacity(7);
        out.push(SHORT_REPORT_ID);
        out.extend_from_slice(bytes);
        return Some(out);
    }
    None
}

pub fn is_error_response(report: &[u8]) -> bool {
    match normalize_report(report) {
        Some(norm) => norm[2] == 0xFF || norm[2] == 0x8F,
        None => true,
    }
}

/// What an incoming report is to a request this app sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Another device's report, an event, or the answer to a different request.
    Unrelated,
    /// The device refused the request (HID++ 1.0 `0x8F` or 2.0 `0xFF`).
    Error,
    /// The answer, normalized.
    Answer(Vec<u8>),
}

/// Matches `report` against `request` on device index and the two bytes after it: feature index
/// and function | software ID for HID++ 2.0, sub-ID and register for 1.0. A long-register read
/// must also come back for the same sub-address. Two requests for the same feature and function
/// differ only in their software ID, so the caller must give each one its own.
pub fn classify_reply(request: &[u8], report: &[u8]) -> Reply {
    let Some(norm) = normalize_report(report) else {
        return Reply::Unrelated;
    };
    if norm.len() < 5 || norm[1] != request[1] {
        return Reply::Unrelated;
    }
    if (norm[2] == 0x8F || norm[2] == 0xFF) && norm[3] == request[2] && norm[4] == request[3] {
        return Reply::Error;
    }
    let long_register = request[0] == SHORT_REPORT_ID && request[2] == READ_LONG_REGISTER;
    if norm[2] == request[2] && norm[3] == request[3] && (!long_register || norm[4] == request[4]) {
        return Reply::Answer(norm);
    }
    Reply::Unrelated
}

/// True for a HID++ 2.0 feature request, whose fourth byte is function | software ID. HID++ 1.0
/// register requests have a sub-ID (`0x80`..) where the feature index would be, and no software ID.
pub fn carries_software_id(packet: &[u8]) -> bool {
    packet.len() >= 4 && matches!(packet[0], SHORT_REPORT_ID | LONG_REPORT_ID) && packet[2] < 0x80
}

/// `packet` tagged with `software_id` (1..=15), if it is a feature request; unchanged otherwise.
/// A device echoes the tag in its answer, which is how the answer to this request is told from a
/// late answer to an earlier one for the same feature and function.
pub fn with_software_id(packet: &[u8], software_id: u8) -> Vec<u8> {
    let mut tagged = packet.to_vec();
    if carries_software_id(packet) {
        tagged[3] = (tagged[3] & 0xF0) | (software_id & 0x0F);
    }
    tagged
}

/// The software ID a feature request or its answer carries.
pub fn software_id_of(packet: &[u8]) -> u8 {
    packet[3] & 0x0F
}

/// True if `written` is the recorded `request`, whatever software ID either carries.
pub fn same_request(recorded: &[u8], written: &[u8]) -> bool {
    if recorded == written {
        return true;
    }
    carries_software_id(recorded)
        && carries_software_id(written)
        && recorded.len() == written.len()
        && with_software_id(recorded, 0) == with_software_id(written, 0)
}

/// A recorded `report` as a device would send it had `request` carried `software_id`: the answer
/// or error for `request` echoes the new ID, and any other report is unchanged.
pub fn echo_software_id(request: &[u8], report: &[u8], software_id: u8) -> Vec<u8> {
    let mut echoed = report.to_vec();
    if !carries_software_id(request) {
        return echoed;
    }
    let at = match classify_reply(request, report) {
        Reply::Answer(_) => 3,
        Reply::Error => 4,
        Reply::Unrelated => return echoed,
    };
    // A report without its report ID (Bluetooth) is one byte shorter.
    let at = if matches!(report[0], SHORT_REPORT_ID | LONG_REPORT_ID) { at } else { at - 1 };
    echoed[at] = (echoed[at] & 0xF0) | (software_id & 0x0F);
    echoed
}

/// Looks up a feature's index through `request`, the caller's request/reply exchange.
pub fn resolve_feature(
    device_index: u8,
    feature_id: u16,
    request: impl FnOnce(&[u8; LONG_REPORT_LENGTH]) -> Option<Vec<u8>>,
) -> Option<u8> {
    let reply = request(&get_feature_index_packet(device_index, feature_id))?;
    parse_feature_index_reply(&reply)
}

pub fn parse_feature_index_reply(report: &[u8]) -> Option<u8> {
    let norm = normalize_report(report)?;
    if is_error_response(&norm) || norm[2] != 0x00 || (norm[3] >> 4) != 0x00 || norm.len() < 5 {
        return None;
    }
    let idx = norm[4];
    (idx != 0).then_some(idx)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryReading {
    pub percentage: u8,
    pub is_charging: bool,
}

pub fn parse_battery_reply(
    report: &[u8],
    expected_feature_index: u8,
    _is_unified_battery: bool,
) -> Option<BatteryReading> {
    let norm = normalize_report(report)?;
    if is_error_response(&norm) || norm[2] != expected_feature_index || norm.len() < 7 {
        return None;
    }
    let percentage = norm[4];
    if !(1..=100).contains(&percentage) {
        return None;
    }
    let status = norm[6];
    let is_charging = (1..=4).contains(&status);
    Some(BatteryReading {
        percentage,
        is_charging,
    })
}

pub fn parse_sensor_dpi_reply(report: &[u8], expected_feature_index: u8) -> Option<u16> {
    let norm = normalize_report(report)?;
    if is_error_response(&norm) || norm[2] != expected_feature_index || norm.len() < 7 {
        return None;
    }
    let dpi = ((norm[5] as u16) << 8) | (norm[6] as u16);
    (100..=16_000).contains(&dpi).then_some(dpi)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmartShiftReading {
    pub wheel_mode: MxWheelMode,
    pub smart_shift_enabled: bool,
    pub threshold: u8,
}

pub fn parse_smart_shift_reply(
    report: &[u8],
    expected_feature_index: u8,
) -> Option<SmartShiftReading> {
    let norm = normalize_report(report)?;
    if is_error_response(&norm) || norm[2] != expected_feature_index || norm.len() < 6 {
        return None;
    }
    let wheel_mode = MxWheelMode::from_hidpp(norm[4])?;
    let auto_disengage = norm[5];
    let enabled = (1..=254).contains(&auto_disengage);
    let threshold = if enabled {
        clamp_smart_shift_threshold(auto_disengage)
    } else {
        25
    };
    Some(SmartShiftReading {
        wheel_mode,
        smart_shift_enabled: enabled,
        threshold,
    })
}

pub fn parse_diverted_buttons_event(
    report: &[u8],
    expected_feature_index: u8,
) -> Option<Vec<u16>> {
    let norm = normalize_report(report)?;
    if is_error_response(&norm)
        || norm[2] != expected_feature_index
        || (norm[3] >> 4) != 0x00
        || norm.len() < 12
    {
        return None;
    }
    let mut cids = Vec::with_capacity(4);
    for slot in 0..4 {
        let cid = ((norm[4 + slot * 2] as u16) << 8) | (norm[5 + slot * 2] as u16);
        if cid != 0 {
            cids.push(cid);
        }
    }
    Some(cids)
}

fn is_event(norm: &[u8], feature_index: u8, function: u8) -> bool {
    norm[2] == feature_index && norm[3] == (function << 4)
}

fn read_i16(hi: u8, lo: u8) -> i16 {
    i16::from_be_bytes([hi, lo])
}

pub fn parse_wheel_movement_event(report: &[u8], expected_feature_index: u8) -> Option<i16> {
    let norm = normalize_report(report)?;
    if norm.len() < 7 || !is_event(&norm, expected_feature_index, 0) {
        return None;
    }
    Some(read_i16(norm[5], norm[6]))
}

pub fn parse_thumbwheel_event(report: &[u8], expected_feature_index: u8) -> Option<i16> {
    let norm = normalize_report(report)?;
    if norm.len() < 6 || !is_event(&norm, expected_feature_index, 0) {
        return None;
    }
    Some(read_i16(norm[4], norm[5]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyControl {
    pub cid: u16,
    pub task: u16,
    pub f_key_position: u8,
    pub divertable: bool,
}

/// Reprogrammable Controls V4 function 1: control info.
/// `[cid hi, cid lo, task hi, task lo, flags, F-key position, …]`.
pub fn parse_key_control(reply: &[u8]) -> Option<KeyControl> {
    let norm = normalize_report(reply)?;
    if norm.len() < 10 {
        return None;
    }
    let cid = ((norm[4] as u16) << 8) | (norm[5] as u16);
    if cid == 0 {
        return None;
    }
    Some(KeyControl {
        cid,
        task: ((norm[6] as u16) << 8) | (norm[7] as u16),
        f_key_position: norm[9],
        divertable: norm[8] & 0x20 != 0,
    })
}

pub fn parse_raw_xy_event(report: &[u8], expected_feature_index: u8) -> Option<(i16, i16)> {
    let norm = normalize_report(report)?;
    if norm.len() < 8 || !is_event(&norm, expected_feature_index, 0x01) {
        return None;
    }
    Some((read_i16(norm[4], norm[5]), read_i16(norm[6], norm[7])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_remaps_only_into_a_group_its_mask_has() {
        let control = |cid: u16, flags: u8, group: u8, group_mask: u8| ControlInfo { cid, flags, group, group_mask };
        let remappable = control(0x00C3, 0x10, 1, 0b1000_0101);

        // Groups 1, 3 and 8 are bits 0, 2 and 7 of the mask.
        for (group, allowed) in [(1, true), (2, false), (3, true), (7, false), (8, true)] {
            assert_eq!(remappable.can_remap_to(control(0x0050, 0, group, 0)), allowed, "group {group}");
        }
        // No group, and groups a mask has no bit for: a device can send any byte.
        for group in [0, 9, 16, 64, 255] {
            assert!(!remappable.can_remap_to(control(0x0050, 0, group, 0)), "group {group}");
            assert!(!control(0x00C3, 0x10, 1, 0xFF).can_remap_to(control(0x0050, 0, group, 0)), "group {group}");
        }
        // A control always maps to itself, and one that isn't remappable to nothing else.
        assert!(remappable.can_remap_to(control(0x00C3, 0, 200, 0)));
        assert!(!control(0x00C3, 0x00, 1, 0xFF).can_remap_to(control(0x0050, 0, 1, 0)));
    }

    #[test]
    fn control_info_from_a_device_with_an_out_of_range_group_does_not_panic() {
        let mut reply = [0u8; LONG_REPORT_LENGTH];
        reply[0] = LONG_REPORT_ID;
        reply[1] = 1;
        reply[2] = 0x08;
        reply[3] = 0x10 | SOFTWARE_ID;
        reply[5] = 0x50;
        reply[10] = 0xFF;
        let target = parse_control_info(&reply).unwrap();
        assert_eq!(target.group, 0xFF);
        let source = ControlInfo { cid: 0x00C3, flags: 0x10, group: 1, group_mask: 0xFF };
        assert!(!source.can_remap_to(target));
    }

    #[test]
    fn classifies_reports_against_the_request() {
        let request = get_unified_battery_status_packet(1, 6);
        let mut answer = [0u8; LONG_REPORT_LENGTH];
        answer[..5].copy_from_slice(&[LONG_REPORT_ID, 1, 6, request[3], 0x55]);
        assert_eq!(classify_reply(&request, &answer), Reply::Answer(answer.to_vec()));
        // Over Bluetooth the report ID is left out.
        assert_eq!(classify_reply(&request, &answer[1..]), Reply::Answer(answer.to_vec()));
        let mut other_device = answer;
        other_device[1] = 2;
        assert_eq!(classify_reply(&request, &other_device), Reply::Unrelated);
        let mut other_function = answer;
        other_function[3] = 0x0A;
        assert_eq!(classify_reply(&request, &other_function), Reply::Unrelated);
        let mut error = [0u8; LONG_REPORT_LENGTH];
        error[..6].copy_from_slice(&[LONG_REPORT_ID, 1, 0xFF, 6, request[3], 0x05]);
        assert_eq!(classify_reply(&request, &error), Reply::Error);

        // A long-register read is answered only by the same sub-address.
        let register = receiver_register_read_packet(0x52, 0);
        let mut slot_1 = [0u8; LONG_REPORT_LENGTH];
        slot_1[..5].copy_from_slice(&[LONG_REPORT_ID, 0xFF, READ_LONG_REGISTER, 0xB5, 0x51]);
        assert_eq!(classify_reply(&register, &slot_1), Reply::Unrelated);
        slot_1[4] = 0x52;
        assert_eq!(classify_reply(&register, &slot_1), Reply::Answer(slot_1.to_vec()));
        let refused = [SHORT_REPORT_ID, 0xFF, 0x8F, READ_LONG_REGISTER, 0xB5, 0x02, 0x00];
        assert_eq!(classify_reply(&register, &refused), Reply::Error);
    }

    #[test]
    fn a_software_id_tells_two_requests_for_the_same_function_apart() {
        // Two feature lookups: feature 0, function 0, and only the parameters differ.
        let first = with_software_id(&get_feature_index_packet(1, FEATURE_HI_RES_WHEEL), 3);
        let second = with_software_id(&get_feature_index_packet(1, FEATURE_THUMBWHEEL), 4);
        assert_eq!((software_id_of(&first), software_id_of(&second)), (3, 4));
        let mut late = [0u8; LONG_REPORT_LENGTH];
        late[..5].copy_from_slice(&[LONG_REPORT_ID, 1, 0, first[3], 0x0B]);
        assert_eq!(classify_reply(&first, &late), Reply::Answer(late.to_vec()));
        assert_eq!(classify_reply(&second, &late), Reply::Unrelated);
        let mut late_error = [0u8; LONG_REPORT_LENGTH];
        late_error[..6].copy_from_slice(&[LONG_REPORT_ID, 1, 0xFF, 0, first[3], 0x05]);
        assert_eq!(classify_reply(&second, &late_error), Reply::Unrelated);

        // Register requests carry no software ID and are left as they are.
        let register = receiver_register_read_packet(0x52, 0);
        assert!(!carries_software_id(&register));
        assert_eq!(with_software_id(&register, 7), register);
        assert_eq!(with_software_id(&ENABLE_RECEIVER_NOTIFICATIONS, 7), ENABLE_RECEIVER_NOTIFICATIONS);
    }

    #[test]
    fn a_recorded_exchange_matches_and_answers_whatever_the_software_id() {
        let recorded = get_unified_battery_status_packet(1, 6);
        let written = with_software_id(&recorded, 2);
        assert!(same_request(&recorded, &written));
        assert!(!same_request(&recorded, &with_software_id(&get_unified_battery_status_packet(1, 7), 2)));
        assert!(!same_request(&receiver_register_read_packet(0x52, 0), &receiver_register_read_packet(0x53, 0)));

        let mut answer = [0u8; LONG_REPORT_LENGTH];
        answer[..5].copy_from_slice(&[LONG_REPORT_ID, 1, 6, recorded[3], 0x55]);
        let echoed = echo_software_id(&recorded, &answer, 2);
        assert_eq!(classify_reply(&written, &echoed), Reply::Answer(echoed.clone()));
        assert_eq!(echo_software_id(&recorded, &answer[1..], 2), echoed[1..]);
        let mut error = [0u8; LONG_REPORT_LENGTH];
        error[..6].copy_from_slice(&[LONG_REPORT_ID, 1, 0xFF, 6, recorded[3], 0x05]);
        assert_eq!(classify_reply(&written, &echo_software_id(&recorded, &error, 2)), Reply::Error);
        // An event, and a late answer to another function, are not this request's to re-tag.
        let mut event = [0u8; LONG_REPORT_LENGTH];
        event[..4].copy_from_slice(&[LONG_REPORT_ID, 1, 8, 0x00]);
        assert_eq!(echo_software_id(&recorded, &event, 2), event);
        let mut other = answer;
        other[3] = 0x0A;
        assert_eq!(echo_software_id(&recorded, &other, 2), other);
    }

    #[test]
    fn parses_receiver_link_events_per_device() {
        // Slot 3 connected (bit 0x40 clear), then disconnected.
        let up = [SHORT_REPORT_ID, 0x03, 0x41, 0x04, 0x01, 0x10, 0x40];
        let down = [SHORT_REPORT_ID, 0x03, 0x41, 0x04, 0x41, 0x10, 0x40];
        assert_eq!(receiver_link_event(&up), Some((0x03, true)));
        assert_eq!(receiver_link_event(&down), Some((0x03, false)));
        assert_eq!(receiver_link_event(&[SHORT_REPORT_ID, 0x03, 0x40, 0, 0, 0, 0]), None);
    }

    #[test]
    fn builds_and_parses_hidpp_packets() {
        let pkt = set_sensor_dpi_packet(0x01, 0x0A, 1620, 0);
        assert_eq!(pkt[0], LONG_REPORT_ID);
        assert_eq!(pkt[1], 0x01);
        assert_eq!(pkt[2], 0x0A);
        assert_eq!(pkt[3], 0x3A);
        // 1620 rounds to 1600 (0x0640)
        assert_eq!(&pkt[4..7], &[0x00, 0x06, 0x40]);

        let batt_reply = [
            0x11, 0x01, 0x05, 0x1A, 82, 0x04, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let batt = parse_battery_reply(&batt_reply, 0x05, true).unwrap();
        assert_eq!(
            batt,
            BatteryReading {
                percentage: 82,
                is_charging: true
            }
        );
    }

    #[test]
    fn parses_lightspeed_and_bolt_pairing_records() {
        // Real captured replies from LIGHTSPEED receiver 0x046D:0xC547 with G515 LS TKL
        let info = [
            0x11, 0xFF, 0x83, 0xB5, 0x20, 0x07, 0x08, 0x40, 0xB4, 0x11, 0x00, 0x01, 0xB1, 0x00,
            0x00, 0x00, 0x00, 0x2C, 0x00, 0x00,
        ];
        let name = [
            0x11, 0xFF, 0x83, 0xB5, 0x40, 0x0B, 0x47, 0x35, 0x31, 0x35, 0x20, 0x4C, 0x53, 0x20,
            0x54, 0x4B, 0x4C, 0x00, 0x00, 0x00,
        ];
        let paired = parse_paired_device(info[4 + 7], &name, 5).unwrap();
        assert_eq!(paired.name, "G515 LS TKL");
        assert_eq!(paired.kind, PairedKind::Keyboard);

        // Bolt pairing record format: kind at info[5], name length at name[6]
        let bolt_name = [
            0x11, 0xFF, 0x83, 0xB5, 0x61, 0x01, 0x09, b'M', b'X', b' ', b'M', b'a', b's', b't',
            b'e', b'r', 0, 0, 0, 0,
        ];
        let bolt = parse_paired_device(0x02, &bolt_name, 6).unwrap();
        assert_eq!(bolt.name, "MX Master");
        assert_eq!(bolt.kind, PairedKind::Mouse);
    }
}

/// Packet builders and reply parsers against the recorded traffic in `fixtures/`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::trace::fixture;

    #[test]
    fn bolt_scan_pairing_records_and_empty_slots() {
        let trace = fixture("mx_master_3s_bolt_scan");
        let info = trace.reply_to(&receiver_register_read_packet(0x51, 0x00)).unwrap();
        let name = trace.reply_to(&receiver_register_read_packet(0x61, 0x01)).unwrap();
        let paired = parse_paired_device(info[4 + 1], name, 6).unwrap();
        assert_eq!(paired.name, "MX Master 3S");
        assert_eq!(paired.kind, PairedKind::Mouse);
        for slot in 2..=6 {
            let reply = trace.reply_to(&receiver_register_read_packet(0x50 + slot, 0x00)).unwrap();
            assert!(is_error_response(reply), "slot {slot}");
        }
    }

    #[test]
    fn mx_master_battery_dpi_and_smart_shift_reads() {
        let trace = fixture("mx_master_3s_bolt_scan");
        let index = |feature| parse_feature_index_reply(trace.reply_to(&get_feature_index_packet(1, feature)).unwrap());
        assert_eq!(index(FEATURE_DEVICE_NAME), Some(3));
        assert_eq!(index(FEATURE_UNIFIED_BATTERY), Some(6));
        assert_eq!(index(FEATURE_ADJUSTABLE_DPI), Some(9));
        assert_eq!(index(FEATURE_SMART_SHIFT_ENHANCED), Some(0x0A));

        let kind = trace.reply_to(&make_long_packet(1, 3, 2, SOFTWARE_ID, &[])).unwrap();
        assert_eq!(DeviceKind::from_u8(kind[4]), DeviceKind::Mouse);

        let battery = trace.reply_to(&get_unified_battery_status_packet(1, 6)).unwrap();
        assert_eq!(
            parse_battery_reply(battery, 6, true),
            Some(BatteryReading { percentage: 85, is_charging: false })
        );
        // A reply is only taken for the feature it was asked of.
        assert_eq!(parse_battery_reply(battery, 7, true), None);

        let dpi = trace.reply_to(&get_sensor_dpi_packet(1, 9, 0)).unwrap();
        assert_eq!(parse_sensor_dpi_reply(dpi, 9), Some(1600));

        let smart = trace.reply_to(&get_smart_shift_packet(1, 0x0A, true)).unwrap();
        assert_eq!(
            parse_smart_shift_reply(smart, 0x0A),
            Some(SmartShiftReading {
                wheel_mode: MxWheelMode::Ratchet,
                smart_shift_enabled: true,
                threshold: 10,
            })
        );
    }

    #[test]
    fn unsupported_feature_and_error_replies() {
        let trace = fixture("mx_master_3s_session_start");
        let legacy = trace.reply_to(&get_feature_index_packet(1, FEATURE_BATTERY_STATUS)).unwrap();
        assert_eq!(parse_feature_index_reply(legacy), None);
        assert!(!is_error_response(legacy));

        let haptic = set_control_reporting_packet(1, 0x08, CID_HAPTIC_PANEL_BUTTON, true, true);
        let error = trace.reply_to(&haptic).unwrap();
        assert!(is_error_response(error));
        assert_eq!(parse_control_info(error), None);
    }

    #[test]
    fn session_start_diversion_packets_match_the_recording() {
        let trace = fixture("mx_master_3s_session_start");
        for (cid, diverted, raw_xy) in [
            (CID_GESTURE_THUMB_BUTTON, true, true),
            (CID_MIDDLE_BUTTON, false, false),
            (CID_BACK_BUTTON, true, false),
            (CID_FORWARD_BUTTON, true, false),
            (CID_MODE_SHIFT_BUTTON, false, false),
            (CID_HAPTIC_PANEL_BUTTON, true, false),
        ] {
            let packet = set_control_reporting_packet(1, 0x08, cid, diverted, raw_xy);
            assert!(trace.reply_to(&packet).is_some(), "no recorded reply to CID {cid:04X}");
        }
        assert!(trace.reply_to(&set_wheel_mode_packet(1, 0x0B, true)).is_some());
        assert!(trace.reply_to(&set_thumbwheel_reporting_packet(1, 0x0C, false)).is_some());
    }

    #[test]
    fn control_table_and_remaps() {
        let trace = fixture("mx_master_3s_session_start");
        let infos: Vec<ControlInfo> = (0..7)
            .map(|slot| parse_control_info(trace.reply_to(&make_long_packet(1, 0x08, 1, SOFTWARE_ID, &[slot])).unwrap()).unwrap())
            .collect();
        let cids: Vec<u16> = infos.iter().map(|info| info.cid).collect();
        assert_eq!(cids, [0x50, 0x51, 0x52, 0x53, 0x56, 0xC3, 0xC4]);
        let (back, forward, gesture) = (infos[3], infos[4], infos[5]);
        assert!(back.can_remap_to(forward));
        assert!(back.can_remap_to(back));
        // Group 2 controls can't take a group 1 action.
        assert!(!gesture.can_remap_to(back));

        let get = |cid: u16| make_long_packet(1, 0x08, 2, SOFTWARE_ID, &[(cid >> 8) as u8, cid as u8]);
        assert_eq!(parse_control_remap(trace.reply_to(&get(CID_BACK_BUTTON)).unwrap(), CID_BACK_BUTTON), Some(CID_FORWARD_BUTTON));
        assert_eq!(parse_control_remap(trace.reply_to(&get(CID_FORWARD_BUTTON)).unwrap(), CID_FORWARD_BUTTON), Some(CID_FORWARD_BUTTON));
        // A reply about another control is not this control's remap.
        assert_eq!(parse_control_remap(trace.reply_to(&get(CID_BACK_BUTTON)).unwrap(), CID_FORWARD_BUTTON), None);
        let restore = set_control_remap_packet(1, 0x08, CID_BACK_BUTTON, CID_BACK_BUTTON);
        assert!(trace.reply_to(&restore).is_some());
    }

    #[test]
    fn events_the_mouse_sends_on_its_own() {
        let trace = fixture("mx_master_3s_session_start");
        let queued = trace.queued();
        assert_eq!(parse_diverted_buttons_event(queued[0], 0x08), Some(vec![CID_GESTURE_THUMB_BUTTON]));
        let thumb = trace.reports().into_iter().find(|r| r[2] == 0x0C && r[3] == 0x00).unwrap();
        assert_eq!(parse_thumbwheel_event(thumb, 0x0C), Some(5));
        assert_eq!(parse_wheel_movement_event(thumb, 0x0B), None);
    }

    #[test]
    fn bolt_link_notifications() {
        let trace = fixture("bolt_link_notifications");
        let events: Vec<_> = trace.reports().into_iter().map(receiver_link_event).collect();
        assert_eq!(events, [Some((2, false)), Some((2, true)), Some((1, true))]);
        // 0x41 notifications carry the device kind in the low nibble.
        assert_eq!(PairedKind::from_nibble(trace.reports()[1][4]), PairedKind::Keyboard);
        assert_eq!(PairedKind::from_nibble(trace.reports()[2][4]), PairedKind::Mouse);
    }

    #[test]
    fn lightspeed_pairing_record_and_chunked_name() {
        let trace = fixture("g502_x_lightspeed_scan");
        let info = trace.reply_to(&receiver_register_read_packet(0x20, 0x00)).unwrap();
        let name = trace.reply_to(&receiver_register_read_packet(0x40, 0x00)).unwrap();
        let paired = parse_paired_device(info[4 + 7], name, 5).unwrap();
        assert_eq!(paired.name, "G502 X LS");
        assert_eq!(paired.kind, PairedKind::Mouse);
        let count = trace.reply_to(&make_long_packet(1, 3, 0, SOFTWARE_ID, &[])).unwrap();
        assert_eq!(count[4], 17);
        let first = trace.reply_to(&make_long_packet(1, 3, 1, SOFTWARE_ID, &[0])).unwrap();
        let second = trace.reply_to(&make_long_packet(1, 3, 1, SOFTWARE_ID, &[16])).unwrap();
        assert_eq!(&first[4..20], b"G502 X LIGHTSPEE");
        assert_eq!(second[4], b'D');
        let battery = trace.reply_to(&get_unified_battery_status_packet(1, 6)).unwrap();
        assert_eq!(
            parse_battery_reply(battery, 6, true),
            Some(BatteryReading { percentage: 64, is_charging: true })
        );
    }
}
