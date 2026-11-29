//! HID++ requests on a Logitech handle: the 1.0 register and 2.0 long-packet exchanges, feature
//! lookup, and the receiver pairing-record and device identity queries.

use crate::hid_devices::*;

impl HidManager {
    /// Sends a 7-byte HID++ 1.0 receiver register packet and waits for the matching reply.
    pub(super) fn hidpp_short_request(dev: &dyn HidTransport, packet: &[u8; 7]) -> Option<Vec<u8>> {
        dev.write(packet).ok()?;
        let mut buf = [0u8; 64];
        for _ in 0..8 {
            let n = dev.read_timeout(&mut buf, 120).ok()?;
            if n == 0 {
                return None;
            }
            let Some(norm) = hidpp::normalize_report(&buf[..n]) else {
                continue;
            };
            if norm.len() < 5 || norm[1] != packet[1] {
                continue;
            }
            // HID++ 1.0 error (0x8F) or HID++ 2.0 error (0xFF)
            if (norm[2] == 0x8F || norm[2] == 0xFF)
                && norm[3] == packet[2]
                && norm[4] == packet[3]
            {
                return None;
            }
            let is_long_reg = packet[2] == hidpp::READ_LONG_REGISTER;
            if norm[2] == packet[2]
                && norm[3] == packet[3]
                && (!is_long_reg || norm[4] == packet[4])
            {
                return Some(norm);
            }
        }
        None
    }

    /// Sends a 20-byte HID++ 2.0 long packet and matches the reply strictly on index, feature, and function|swID.
    pub(in crate::hid_devices) fn hidpp_request(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
        dev.write(packet).ok()?;
        let mut buf = [0u8; 64];
        for _ in 0..8 {
            let n = dev.read_timeout(&mut buf, 180).ok()?;
            if n == 0 {
                return None;
            }
            let Some(norm) = hidpp::normalize_report(&buf[..n]) else {
                continue;
            };
            if norm.len() < 5 || norm[1] != packet[1] {
                continue;
            }
            if (norm[2] == 0xFF || norm[2] == 0x8F)
                && norm[3] == packet[2]
                && norm[4] == packet[3]
            {
                return None;
            }
            if norm[2] == packet[2] && norm[3] == packet[3] {
                return Some(norm);
            }
        }
        None
    }

    /// Reads the receiver's HID++ 1.0 pairing record for `slot`. Works even while the device sleeps!
    pub(super) fn query_receiver_paired_device(
        dev: &dyn HidTransport,
        slot: u8,
        family: ReceiverFamily,
    ) -> Option<PairedDevice> {
        match family {
            ReceiverFamily::Unifying => {
                let slot_offset = slot.checked_sub(1)?;
                let info = Self::hidpp_short_request(
                    dev,
                    &hidpp::receiver_register_read_packet(0x20u8.wrapping_add(slot_offset), 0x00),
                )?;
                let name = Self::hidpp_short_request(
                    dev,
                    &hidpp::receiver_register_read_packet(0x40u8.wrapping_add(slot_offset), 0x00),
                )?;
                if info.len() <= 11 {
                    return None;
                }
                hidpp::parse_paired_device(info[4 + 7], &name, 5)
            }
            ReceiverFamily::Bolt => {
                let info = Self::hidpp_short_request(
                    dev,
                    &hidpp::receiver_register_read_packet(0x50u8.wrapping_add(slot), 0x00),
                )?;
                let name = Self::hidpp_short_request(
                    dev,
                    &hidpp::receiver_register_read_packet(0x60u8.wrapping_add(slot), 0x01),
                )?;
                if info.len() <= 5 {
                    return None;
                }
                hidpp::parse_paired_device(info[4 + 1], &name, 6)
            }
        }
    }

    pub(in crate::hid_devices) fn resolve_feature(dev: &dyn HidTransport, device_idx: u8, feature_id: u16) -> Option<u8> {
        let req = hidpp::get_feature_index_packet(device_idx, feature_id);
        let reply = Self::hidpp_request(dev, &req)?;
        hidpp::parse_feature_index_reply(&reply)
    }

    /// Queries the marketing name and `DeviceKind` of an awake HID++ 2.0 device via feature `0x0005`.
    pub(super) fn query_hidpp_identity(
        dev: &dyn HidTransport,
        device_idx: u8,
        name_feature_idx: u8,
    ) -> (Option<String>, DeviceKind) {
        let name = (|| {
            let len_pkt =
                hidpp::make_long_packet(device_idx, name_feature_idx, 0, hidpp::SOFTWARE_ID, &[]);
            let len_rep = Self::hidpp_request(dev, &len_pkt)?;
            if hidpp::is_error_response(&len_rep) || len_rep.len() < 5 {
                return None;
            }
            let total_len = (len_rep[4] as usize).min(64);
            if total_len == 0 {
                return None;
            }
            let mut bytes = Vec::with_capacity(total_len);
            while bytes.len() < total_len {
                let offset = bytes.len() as u8;
                let chunk_pkt = hidpp::make_long_packet(
                    device_idx,
                    name_feature_idx,
                    1,
                    hidpp::SOFTWARE_ID,
                    &[offset],
                );
                let chunk_rep = Self::hidpp_request(dev, &chunk_pkt)?;
                if hidpp::is_error_response(&chunk_rep) || chunk_rep.len() < 5 {
                    break;
                }
                let remaining = total_len - bytes.len();
                let avail = (chunk_rep.len() - 4).min(remaining);
                bytes.extend_from_slice(&chunk_rep[4..4 + avail]);
            }
            let s = String::from_utf8_lossy(&bytes)
                .trim_matches('\0')
                .trim()
                .to_string();
            (!s.is_empty()).then_some(s)
        })();

        let kind_pkt =
            hidpp::make_long_packet(device_idx, name_feature_idx, 2, hidpp::SOFTWARE_ID, &[]);
        let kind = Self::hidpp_request(dev, &kind_pkt)
            .filter(|rep| !hidpp::is_error_response(rep) && rep.len() >= 5)
            .map(|rep| DeviceKind::from_u8(rep[4]))
            .unwrap_or(DeviceKind::Unknown);

        (name, kind)
    }
}
