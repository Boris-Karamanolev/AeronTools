//! Logitech HID++ devices: discovery behind Bolt, Unifying and LIGHTSPEED receivers or direct,
//! MX Master and MX keyboard settings, and Logitech G mice and keyboards.

use super::*;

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
    pub(super) fn hidpp_request(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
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

    pub(super) fn resolve_feature(dev: &dyn HidTransport, device_idx: u8, feature_id: u16) -> Option<u8> {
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

    pub(super) fn probe_logitech_device(
        &mut self,
        pid: u16,
        bus_type: BusType,
        path: &str,
        product_name: &str,
        seen: &mut ScanSeen,
    ) {
        if let Some(interest) = self.session_interest(path) {
            if let Some(index) = interest.mx {
                seen.mx_master = true;
                self.mx_master_path = Some((path.to_string(), index));
            }
            if let Some(index) = interest.keyboard {
                seen.mx_keyboard = true;
                self.mx_keyboard_path = Some((path.to_string(), index));
            }
            if let Some(index) = interest.g_mouse {
                seen.logitech_g_mouse = true;
                self.logitech_g_mouse_path = Some((path.to_string(), index));
            }
            return;
        }
        let Some(dev) = self.open_path(path) else {
            return;
        };
        // No input session hears this device's link changes or battery, so ask again later.
        self.needs_recheck = true;

        // Register 0x00 bit 8: wireless connect/disconnect notifications (HID++ 1.0 0x41). Only the
        // macOS input sessions listen for them, and the setting sticks, so write it once per receiver.
        #[cfg(target_os = "macos")]
        if (pid == hidpp::BOLT_RECEIVER_PRODUCT_ID
            || pid == hidpp::UNIFYING_RECEIVER_PRODUCT_ID
            || hidpp::LIGHTSPEED_RECEIVER_PRODUCT_IDS.contains(&pid))
            && self.receiver_notifications.insert(path.to_string())
        {
            let _ = dev.write(&[0x10, 0xFF, 0x80, 0x00, 0x00, 0x01, 0x00]);
        }
        self.probe_logitech_on(&dev, pid, bus_type, path, product_name, seen);
    }

    /// Reads every device on an open Logitech handle: each receiver slot, or the device itself.
    pub(super) fn probe_logitech_on(
        &mut self,
        dev: &dyn HidTransport,
        pid: u16,
        bus_type: BusType,
        path: &str,
        product_name: &str,
        seen: &mut ScanSeen,
    ) {
        let is_bolt = pid == hidpp::BOLT_RECEIVER_PRODUCT_ID;
        let is_unifying = pid == hidpp::UNIFYING_RECEIVER_PRODUCT_ID;
        let is_lightspeed = hidpp::LIGHTSPEED_RECEIVER_PRODUCT_IDS.contains(&pid);
        let is_receiver = is_bolt || is_unifying || is_lightspeed;

        let connection = if is_bolt {
            AccessoryConnection::LogiBolt
        } else if is_unifying {
            AccessoryConnection::Unifying
        } else if is_lightspeed {
            AccessoryConnection::Lightspeed
        } else if matches!(bus_type, BusType::Bluetooth) {
            AccessoryConnection::BluetoothLe
        } else {
            AccessoryConnection::UsbWired
        };

        let receiver_family = if is_bolt {
            Some(ReceiverFamily::Bolt)
        } else if is_unifying || is_lightspeed {
            Some(ReceiverFamily::Unifying)
        } else {
            None
        };

        // LIGHTSPEED receivers host a single device in slot 1; Bolt/Unifying host up to 6 slots.
        let indices: Vec<u8> = if is_lightspeed {
            vec![1]
        } else if is_bolt || is_unifying {
            vec![1, 2, 3, 4, 5, 6]
        } else {
            vec![0xFF]
        };

        for dev_idx in indices {
            let paired = receiver_family
                .and_then(|family| Self::query_receiver_paired_device(dev, dev_idx, family));

            // On Bolt/Unifying multi-slot receivers, skip empty slots immediately without slow HID++ 2.0 timeouts.
            if (is_bolt || is_unifying) && paired.is_none() {
                continue;
            }

            let name_fidx = Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_DEVICE_NAME);

            // If neither pairing record nor live HID++ 2.0 responded, nothing is on this slot.
            if paired.is_none() && name_fidx.is_none() {
                continue;
            }

            let (live_name, live_kind) = match name_fidx {
                Some(fidx) => Self::query_hidpp_identity(dev, dev_idx, fidx),
                None => (None, DeviceKind::Unknown),
            };

            let resolved_name = live_name
                .filter(|n| !n.is_empty())
                .or_else(|| paired.as_ref().map(|p| p.name.clone()))
                .or_else(|| {
                    let trimmed = product_name.trim();
                    if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("USB Receiver") {
                        Some(trimmed.to_string())
                    } else {
                        None
                    }
                });

            let is_awake = name_fidx.is_some();

            // Sleeping paired device on receiver: mark connected immediately with its pairing name & connection,
            // preserving any previously queried battery / settings until it wakes.
            if !is_awake {
                if let Some(ref p) = paired {
                    let lower = p.name.to_ascii_lowercase();
                    if is_lightspeed {
                        if p.kind.is_keyboard()
                            || lower.contains("g515")
                            || lower.contains("g915")
                            || lower.contains("tkl")
                            || lower.contains("keyboard")
                        {
                            seen.logitech_g_keyboard = true;
                            // Asleep: it comes back on its onboard lighting, so prime it again then.
                            self.g_keyboard_primed = false;
                            self.logitech_g_keyboard_path = Some((path.to_string(), dev_idx));
                            self.state.logitech_g_keyboard.connected = true;
                            self.state.logitech_g_keyboard.name = p.name.clone();
                            self.state.logitech_g_keyboard.connection = Some(connection);
                        } else if p.kind.is_pointing_device() {
                            seen.logitech_g_mouse = true;
                            self.g_mouse_primed = false;
                            self.logitech_g_mouse_path = Some((path.to_string(), dev_idx));
                            self.state.logitech_g_mouse.connected = true;
                            self.state.logitech_g_mouse.name = p.name.clone();
                            self.state.logitech_g_mouse.connection = Some(connection);
                        }
                    } else if p.kind.is_keyboard() || is_mx_keyboard_name(&lower) {
                        seen.mx_keyboard = true;
                        self.mx_keyboard_path = Some((path.to_string(), dev_idx));
                        self.state.mx_keyboard.connected = true;
                        self.state.mx_keyboard.name = p.name.clone();
                        self.state.mx_keyboard.connection = Some(connection);
                    } else if p.kind.is_pointing_device() || is_mx_master_name(&lower) {
                        seen.mx_master = true;
                        self.mx_master_path = Some((path.to_string(), dev_idx));
                        self.state.mx_master.connected = true;
                        self.state.mx_master.name = p.name.clone();
                        self.state.mx_master.connection = Some(connection);
                    }
                }
                continue;
            }

            // Awake HID++ 2.0 device: read battery & device-specific capabilities.
            let battery = Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_UNIFIED_BATTERY)
                .and_then(|fidx| {
                    let pkt = hidpp::get_unified_battery_status_packet(dev_idx, fidx);
                    let rep = Self::hidpp_request(dev, &pkt)?;
                    hidpp::parse_battery_reply(&rep, fidx, true)
                })
                .or_else(|| {
                    Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_BATTERY_STATUS)
                        .and_then(|fidx| {
                            let pkt = hidpp::get_legacy_battery_status_packet(dev_idx, fidx);
                            let rep = Self::hidpp_request(dev, &pkt)?;
                            hidpp::parse_battery_reply(&rep, fidx, false)
                        })
                });

            let is_keyboard_kind = live_kind.is_keyboard()
                || paired.as_ref().is_some_and(|p| p.kind.is_keyboard());
            let is_pointing_kind = live_kind.is_pointing_device()
                || paired.as_ref().is_some_and(|p| p.kind.is_pointing_device());
            let lower_name = resolved_name
                .as_deref()
                .unwrap_or("")
                .to_ascii_lowercase();

            // 1. MX Master (SmartShift / SmartShift Enhanced)
            if let Some(smart_idx) = Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_SMART_SHIFT_ENHANCED)
                .or_else(|| Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_SMART_SHIFT))
            {
                let is_enhanced = Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_SMART_SHIFT_ENHANCED)
                    .is_some();
                seen.mx_master = true;
                self.mx_master_path = Some((path.to_string(), dev_idx));
                self.state.mx_master.connected = true;
                if let Some(name) = resolved_name {
                    self.state.mx_master.name = name;
                }
                self.state.mx_master.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.mx_master.battery_percent = Some(b.percentage);
                    self.state.mx_master.is_charging = b.is_charging;
                }
                if let Some(dpi_idx) =
                    Self::resolve_feature(dev, dev_idx, hidpp::FEATURE_ADJUSTABLE_DPI)
                {
                    let pkt = hidpp::get_sensor_dpi_packet(dev_idx, dpi_idx, 0);
                    if !self.stored.mx_dpi {
                        if let Some(rep) = Self::hidpp_request(dev, &pkt) {
                            if let Some(dpi) = hidpp::parse_sensor_dpi_reply(&rep, dpi_idx) {
                                self.state.mx_master.dpi = dpi;
                            }
                        }
                    }
                }
                let ss_pkt = hidpp::get_smart_shift_packet(dev_idx, smart_idx, is_enhanced);
                if !self.stored.mx_smart_shift {
                    if let Some(rep) = Self::hidpp_request(dev, &ss_pkt) {
                        if let Some(ss) = hidpp::parse_smart_shift_reply(&rep, smart_idx) {
                            self.state.mx_master.wheel_mode = ss.wheel_mode;
                            self.state.mx_master.smart_shift_enabled = ss.smart_shift_enabled;
                            self.state.mx_master.smart_shift_threshold = ss.threshold;
                        }
                    }
                }
                continue;
            }

            if is_mx_master_name(&lower_name) {
                seen.mx_master = true;
                self.mx_master_path = Some((path.to_string(), dev_idx));
                self.state.mx_master.connected = true;
                if let Some(name) = resolved_name.clone() {
                    self.state.mx_master.name = name;
                }
                self.state.mx_master.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.mx_master.battery_percent = Some(b.percentage);
                    self.state.mx_master.is_charging = b.is_charging;
                }
                continue;
            }

            // 2. Logitech G Mouse (Extended DPI 0x2202 or pointing device on LIGHTSPEED receiver)
            let ext_dpi_idx =
                Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_EXTENDED_DPI);
            if ext_dpi_idx.is_some() || (is_lightspeed && is_pointing_kind) {
                seen.logitech_g_mouse = true;
                self.logitech_g_mouse_path = Some((path.to_string(), dev_idx));
                self.state.logitech_g_mouse.connected = true;
                if let Some(name) = resolved_name {
                    self.state.logitech_g_mouse.name = name;
                }
                self.state.logitech_g_mouse.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.logitech_g_mouse.battery_percent = Some(b.percentage);
                    self.state.logitech_g_mouse.is_charging = b.is_charging;
                }
                if let Some(dpi_idx) = ext_dpi_idx {
                    let pkt = hidpp::make_long_packet(
                        dev_idx,
                        dpi_idx,
                        5,
                        hidpp::SOFTWARE_ID,
                        &[0x00],
                    );
                    if !self.stored.g_dpi {
                        if let Some(rep) = Self::hidpp_request(dev, &pkt) {
                            if let Some(s) = logitech_g::parse_sensor_dpi(&rep) {
                                self.state.logitech_g_mouse.dpi = s.dpi;
                                self.state.logitech_g_mouse.lift_off_distance = s.lift_off_distance;
                            }
                        }
                    }
                }
                if let Some(rr_idx) =
                    Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_EXTENDED_REPORT_RATE)
                {
                    let list_pkt =
                        hidpp::make_long_packet(dev_idx, rr_idx, 1, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &list_pkt) {
                        let rates = logitech_g::parse_supported_report_rates(&rep);
                        if !rates.is_empty() {
                            self.state.logitech_g_mouse.supported_report_rates = rates;
                        }
                    }
                    let get_pkt =
                        hidpp::make_long_packet(dev_idx, rr_idx, 2, hidpp::SOFTWARE_ID, &[]);
                    if !self.stored.g_report_rate {
                        if let Some(rep) = Self::hidpp_request(dev, &get_pkt) {
                            if let Some(hz) = logitech_g::parse_report_rate(&rep) {
                                self.state.logitech_g_mouse.report_rate_hz = hz;
                            }
                        }
                    }
                }
                if let Some(trig_idx) =
                    Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_ANALOG_TRIGGERS)
                {
                    let get_pkt =
                        hidpp::make_long_packet(dev_idx, trig_idx, 0, hidpp::SOFTWARE_ID, &[0x00]);
                    if let Some(rep) = Self::hidpp_request(dev, &get_pkt) {
                        // Function 0 is getInfo (limits), not the current trigger levels.
                        let _ = logitech_g::parse_trigger_limits(&rep);
                    }
                }
                if self.state.logitech_g_mouse.triggers.is_none() {
                    self.state.logitech_g_mouse.triggers = Some(TriggerSettings::default());
                }
                self.prime_g_mouse(dev, dev_idx);
                continue;
            }

            // 3. Logitech G Keyboard (RGB Effects 0x8071, wired G515 0xC355, or keyboard on LIGHTSPEED)
            let rgb_idx =
                Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_RGB_EFFECTS);
            if rgb_idx.is_some()
                || pid == hidpp::G515_WIRED_PRODUCT_ID
                || (is_lightspeed && (is_keyboard_kind || lower_name.contains("g515")))
            {
                seen.logitech_g_keyboard = true;
                self.logitech_g_keyboard_path = Some((path.to_string(), dev_idx));
                self.state.logitech_g_keyboard.connected = true;
                if let Some(name) = resolved_name {
                    self.state.logitech_g_keyboard.name = name;
                }
                self.state.logitech_g_keyboard.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.logitech_g_keyboard.battery_percent = Some(b.percentage);
                    self.state.logitech_g_keyboard.is_charging = b.is_charging;
                }
                if let Some(br_idx) = Self::resolve_feature(
                    dev,
                    dev_idx,
                    logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL,
                ) {
                    let info_pkt =
                        hidpp::make_long_packet(dev_idx, br_idx, 0, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &info_pkt) {
                        if let Some(max) = logitech_keyboard::parse_brightness_level(&rep) {
                            if max > 0 {
                                self.state.logitech_g_keyboard.max_brightness = max;
                            }
                        }
                    }
                    let pkt =
                        hidpp::make_long_packet(dev_idx, br_idx, 1, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &pkt) {
                        if let Some(level) = logitech_keyboard::parse_brightness_level(&rep) {
                            if !self.stored.g_lighting {
                                self.state.logitech_g_keyboard.brightness = level;
                            }
                        }
                    }
                }
                if let Some(r_idx) = rgb_idx {
                    let zone_pkt = hidpp::make_long_packet(
                        dev_idx,
                        r_idx,
                        0,
                        hidpp::SOFTWARE_ID,
                        &[0x00, 0xFF, 0x00],
                    );
                    if let Some(zone) = Self::hidpp_request(dev, &zone_pkt) {
                        if !hidpp::is_error_response(&zone) && zone.len() > 8 {
                            let count = zone[8].min(32);
                            let mut indices = HashMap::new();
                            let mut found = Vec::new();
                            for effect_slot in 0..count {
                                let epkt = hidpp::make_long_packet(
                                    dev_idx,
                                    r_idx,
                                    0,
                                    hidpp::SOFTWARE_ID,
                                    &[0x00, effect_slot, 0x00],
                                );
                                if let Some(rep) = Self::hidpp_request(dev, &epkt) {
                                    if let Some((idx, eff)) =
                                        logitech_keyboard::parse_rgb_zone_effect(&rep)
                                    {
                                        indices.insert(eff, idx);
                                        if !found.contains(&eff) {
                                            found.push(eff);
                                        }
                                    }
                                }
                            }
                            if !found.is_empty() {
                                self.g_keyboard_effect_indices = indices;
                                self.state.logitech_g_keyboard.supported_effects = found;
                            }
                        }
                    }
                }
                if let Some(gm_idx) =
                    Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_GAME_MODE)
                {
                    let pkt =
                        hidpp::make_long_packet(dev_idx, gm_idx, 2, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &pkt) {
                        if let Some(on) = logitech_keyboard::parse_game_mode_state(&rep) {
                            self.state.logitech_g_keyboard.game_mode_on = on;
                        }
                    }
                }
                self.prime_g_keyboard(dev, dev_idx);
                continue;
            }

            // 4. MX Keyboard (Backlight 0x1982, Fn Inversion 0x40A3, or keyboard on Bolt/Unifying/BLE)
            let bl_idx =
                Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_BACKLIGHT);
            let fn_idx =
                Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_FN_INVERSION);
            if bl_idx.is_some()
                || fn_idx.is_some()
                || is_keyboard_kind
                || is_mx_keyboard_name(&lower_name)
            {
                seen.mx_keyboard = true;
                self.mx_keyboard_path = Some((path.to_string(), dev_idx));
                self.state.mx_keyboard.connected = true;
                if let Some(name) = resolved_name {
                    self.state.mx_keyboard.name = name;
                }
                self.state.mx_keyboard.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.mx_keyboard.battery_percent = Some(b.percentage);
                    self.state.mx_keyboard.is_charging = b.is_charging;
                }
                if let Some(bl_idx) = bl_idx {
                    let pkt =
                        hidpp::make_long_packet(dev_idx, bl_idx, 0, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &pkt) {
                        if let Some(cfg) = logitech_keyboard::parse_backlight_config(&rep) {
                            self.mx_backlight = Some(cfg);
                            self.state.mx_keyboard.backlight_available = true;
                            self.state.mx_keyboard.backlight_enabled = cfg.is_enabled;
                            self.state.mx_keyboard.automatic_brightness =
                                cfg.is_automatic_brightness();
                            self.state.mx_keyboard.battery_saving = cfg.is_battery_saving();
                            self.state.mx_keyboard.backlight_level = cfg.level;
                            let effects = cfg.supported_effects();
                            if !effects.is_empty() {
                                self.state.mx_keyboard.supported_effects = effects;
                            }
                            self.state.mx_keyboard.duration_seconds = cfg.duration_seconds();
                        }
                    }
                    let eff_pkt =
                        hidpp::make_long_packet(dev_idx, bl_idx, 2, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &eff_pkt) {
                        if let Some(eff) = logitech_keyboard::parse_backlight_effect(&rep) {
                            self.state.mx_keyboard.backlight_effect = eff;
                        }
                    }
                }
                if let Some(host_idx) =
                    Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_CHANGE_HOST)
                {
                    let hpkt =
                        hidpp::make_long_packet(dev_idx, host_idx, 0, hidpp::SOFTWARE_ID, &[]);
                    if let Some(rep) = Self::hidpp_request(dev, &hpkt) {
                        self.state.mx_keyboard.current_host =
                            logitech_keyboard::parse_current_host(&rep);
                    }
                }
                if let Some(fn_idx) = fn_idx {
                    let host = self.state.mx_keyboard.current_host.unwrap_or(0);
                    let fpkt =
                        hidpp::make_long_packet(dev_idx, fn_idx, 0, hidpp::SOFTWARE_ID, &[host]);
                    if let Some(rep) = Self::hidpp_request(dev, &fpkt) {
                        if let Some(inv) = logitech_keyboard::parse_fn_inversion(&rep, host) {
                            self.state.mx_keyboard.fn_inversion = Some(inv);
                        }
                    }
                }
                continue;
            }

            // 5. Fallback for pointing devices on Bolt/Unifying/BLE without SmartShift queried
            if is_pointing_kind && !is_receiver {
                seen.mx_master = true;
                self.mx_master_path = Some((path.to_string(), dev_idx));
                self.state.mx_master.connected = true;
                if let Some(name) = resolved_name {
                    self.state.mx_master.name = name;
                }
                self.state.mx_master.connection = Some(connection);
                if let Some(b) = battery {
                    self.state.mx_master.battery_percent = Some(b.percentage);
                    self.state.mx_master.is_charging = b.is_charging;
                }
            }
        }
    }

    pub fn set_mx_master_dpi(&mut self, dpi: u16) {
        let clamped = hidpp::clamp_mx_dpi(
            dpi,
            self.state.mx_master.min_dpi,
            self.state.mx_master.max_dpi,
            self.state.mx_master.dpi_step,
        );
        self.state.mx_master.dpi = clamped;
        self.stored.mx_dpi = true;
        if let Some((ref path, dev_idx)) = self.mx_master_path.clone() {
            if self.session_interest(path).is_some() {
                let path = path.clone();
                if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
                    if let Ok(mut live) = session.runtime.lock() {
                        if let Some(mx) = live.mx.as_mut() {
                            mx.dpi = clamped;
                            mx.reapply_dpi = true;
                        }
                        live.pending.push(DeviceWrite::MxDpi(clamped));
                    }
                    session.wake();
                }
                accessory_store::save(&self.state, &self.stored);
                return;
            }
            if let Some(dev) = self.open_path(path) {
                if let Some(fidx) =
                    Self::resolve_feature(&dev, dev_idx, hidpp::FEATURE_ADJUSTABLE_DPI)
                {
                    let pkt = hidpp::set_sensor_dpi_packet(dev_idx, fidx, clamped, 0);
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
            }
        }
    }

    pub fn set_mx_master_smart_shift(
        &mut self,
        wheel_mode: MxWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) {
        let clamped = hidpp::clamp_smart_shift_threshold(threshold);
        self.stored.mx_smart_shift = true;
        self.state.mx_master.wheel_mode = wheel_mode;
        self.state.mx_master.smart_shift_enabled = smart_shift_enabled;
        self.state.mx_master.smart_shift_threshold = clamped;
        if let Some((ref path, dev_idx)) = self.mx_master_path.clone() {
            if self.session_interest(path).is_some() {
                let path = path.clone();
                if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
                    if let Ok(mut live) = session.runtime.lock() {
                        if let Some(mx) = live.mx.as_mut() {
                            mx.wheel_mode = wheel_mode;
                            mx.smart_shift_enabled = smart_shift_enabled;
                            mx.smart_shift_threshold = clamped;
                            mx.reapply_smart_shift = true;
                        }
                        live.pending.push(DeviceWrite::MxSmartShift {
                            mode: wheel_mode,
                            enabled: smart_shift_enabled,
                            threshold: clamped,
                        });
                    }
                    session.wake();
                }
                accessory_store::save(&self.state, &self.stored);
                return;
            }
            if let Some(dev) = self.open_path(path) {
                let enhanced =
                    Self::resolve_feature(&dev, dev_idx, hidpp::FEATURE_SMART_SHIFT_ENHANCED);
                let (fidx, is_enhanced) = match enhanced {
                    Some(idx) => (Some(idx), true),
                    None => (
                        Self::resolve_feature(&dev, dev_idx, hidpp::FEATURE_SMART_SHIFT),
                        false,
                    ),
                };
                if let Some(fidx) = fidx {
                    let pkt = hidpp::set_smart_shift_packet(
                        dev_idx,
                        fidx,
                        is_enhanced,
                        wheel_mode,
                        smart_shift_enabled,
                        clamped,
                    );
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
            }
        }
    }

    pub fn set_mx_master_options(&mut self, opts: MxMasterOptions) {
        let mx = &mut self.state.mx_master;
        mx.standard_vertical_scroll = opts.standard_vertical_scroll;
        mx.smooth_scrolling = opts.smooth_scrolling;
        mx.scroll_speed_multiplier = opts.scroll_speed_multiplier.clamp(0.5, 3.0);
        mx.thumbwheel_action = opts.thumbwheel_action;
        mx.invert_thumbwheel = opts.invert_thumbwheel;
        mx.middle_button_action = opts.middle_button_action;
        mx.back_button_action = opts.back_button_action;
        mx.forward_button_action = opts.forward_button_action;
        mx.gesture_button_action = opts.gesture_button_action;
        mx.mode_shift_button_action = opts.mode_shift_button_action;
        mx.haptic_panel_button_action = opts.haptic_panel_button_action;
        mx.gestures_enabled = opts.gestures_enabled;
        mx.gesture_up_action = opts.gesture_up_action;
        mx.gesture_down_action = opts.gesture_down_action;
        mx.gesture_left_action = opts.gesture_left_action;
        mx.gesture_right_action = opts.gesture_right_action;
        mx.saves_to_mouse = opts.saves_to_mouse;
        if let Some((path, _)) = self.mx_master_path.clone() {
            if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
                if let Ok(mut live) = session.runtime.lock() {
                    if let Some(mx) = live.mx.as_mut() {
                        mx.apply_options(opts);
                    }
                }
                session.wake();
            }
        }
        accessory_store::save(&self.state, &self.stored);
    }

    pub fn set_logitech_g_dpi(&mut self, dpi: u16) {
        let clamped = dpi.clamp(
            self.state.logitech_g_mouse.min_dpi,
            self.state.logitech_g_mouse.max_dpi,
        );
        self.state.logitech_g_mouse.dpi = clamped;
        self.stored.g_dpi = true;
        let lod = self.state.logitech_g_mouse.lift_off_distance;
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.dpi = clamped;
                    }
                });
                self.enqueue(path, DeviceWrite::GDpi { dpi: clamped, lod });
                accessory_store::save(&self.state, &self.stored);
                return;
            }
            accessory_store::save(&self.state, &self.stored);
            if let Some(dev) = self.open_path(path) {
                if let Some(fidx) =
                    Self::resolve_feature(&dev, dev_idx, logitech_g::FEATURE_EXTENDED_DPI)
                {
                    let params = logitech_g::set_sensor_dpi_params(clamped, lod);
                    let pkt = hidpp::make_long_packet(
                        dev_idx,
                        fidx,
                        6,
                        hidpp::SOFTWARE_ID,
                        &params,
                    );
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
            }
        }
    }

    pub fn set_logitech_g_report_rate(&mut self, hz: u16) {
        let Some(idx) = logitech_g::report_rate_index(hz) else {
            return;
        };
        self.state.logitech_g_mouse.report_rate_hz = hz;
        self.stored.g_report_rate = true;
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.report_rate_hz = hz;
                    }
                });
                self.enqueue(path, DeviceWrite::GReportRate(hz));
                return;
            }
            if let Some(dev) = self.open_path(path) {
                if let Some(fidx) =
                    Self::resolve_feature(&dev, dev_idx, logitech_g::FEATURE_EXTENDED_REPORT_RATE)
                {
                    let pkt = hidpp::make_long_packet(
                        dev_idx,
                        fidx,
                        3,
                        hidpp::SOFTWARE_ID,
                        &[idx],
                    );
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
            }
        }
    }

    pub fn set_logitech_g_triggers(&mut self, triggers: TriggerSettings) {
        self.state.logitech_g_mouse.triggers = Some(triggers);
        self.stored.g_triggers = true;
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.triggers = triggers;
                    }
                });
                self.enqueue(path, DeviceWrite::GTriggers(triggers));
                return;
            }
            if let Some(dev) = self.open_path(path) {
                if let Some(fidx) =
                    Self::resolve_feature(&dev, dev_idx, logitech_g::FEATURE_ANALOG_TRIGGERS)
                {
                    for key in [0u8, 1u8] {
                        let params = logitech_g::set_trigger_params(key, triggers);
                        let pkt = hidpp::make_long_packet(
                            dev_idx,
                            fidx,
                            1,
                            hidpp::SOFTWARE_ID,
                            &params,
                        );
                        let _ = Self::hidpp_request(&dev, &pkt);
                    }
                }
            }
        }
    }

    pub fn set_logitech_g_options(
        &mut self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
        saves_to_onboard_profile: bool,
    ) {
        self.state.logitech_g_mouse.back_button_action = back_button;
        self.state.logitech_g_mouse.forward_button_action = forward_button;
        self.state.logitech_g_mouse.saves_to_onboard_profile = saves_to_onboard_profile;
        if let Some((path, _)) = self.logitech_g_mouse_path.clone() {
            if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
                if let Ok(mut live) = session.runtime.lock() {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.back = back_button;
                        mouse.forward = forward_button;
                        mouse.saves_profile = saves_to_onboard_profile;
                        mouse.profile_dirty = true;
                        mouse.dirty = true;
                    }
                }
                session.wake();
            }
        }
        accessory_store::save(&self.state, &self.stored);
    }

    pub fn set_mx_keyboard_backlight(
        &mut self,
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: u16,
        effect: BacklightEffect,
    ) {
        let level = level.clamp(1, 7);
        let duration_seconds = duration_seconds.clamp(5, 600);
        let kb = &self.state.mx_keyboard;
        let duration_changed = kb.duration_seconds != duration_seconds;
        let config_changed = kb.backlight_enabled != enabled
            || kb.automatic_brightness != auto_brightness
            || kb.battery_saving != battery_saving
            || kb.backlight_level != level
            || duration_changed;
        let effect_changed = kb.backlight_effect != effect;
        self.state.mx_keyboard.backlight_enabled = enabled;
        self.state.mx_keyboard.automatic_brightness = auto_brightness;
        self.state.mx_keyboard.battery_saving = battery_saving;
        self.state.mx_keyboard.backlight_level = level;
        self.state.mx_keyboard.duration_seconds = duration_seconds;
        self.state.mx_keyboard.backlight_effect = effect;
        let Some((ref path, dev_idx)) = self.mx_keyboard_path.clone() else {
            return;
        };
        if self.session_interest(path).is_some() {
            self.update_live(path, |live| {
                if let Some(keyboard) = live.keyboard.as_mut() {
                    if let Some(cfg) = keyboard.backlight.as_mut() {
                        cfg.is_enabled = enabled;
                        cfg.level = level;
                        if duration_changed {
                            cfg.set_duration_seconds(duration_seconds);
                        }
                        cfg.set_automatic_brightness(auto_brightness);
                        cfg.set_battery_saving(battery_saving);
                    }
                    if effect_changed {
                        keyboard.backlight_effect = Some(effect);
                    }
                }
            });
            if config_changed {
                self.enqueue(
                    path,
                    DeviceWrite::KeyboardBacklightConfig {
                        enabled,
                        auto_brightness,
                        battery_saving,
                        level,
                        duration_seconds: duration_changed.then_some(duration_seconds),
                    },
                );
            }
            if effect_changed {
                self.enqueue(path, DeviceWrite::KeyboardBacklightEffect(effect));
            }
            return;
        }
        let Some(dev) = self.open_path(path) else {
            return;
        };
        let Some(fidx) = Self::resolve_feature(&dev, dev_idx, logitech_keyboard::FEATURE_BACKLIGHT) else {
            return;
        };
        if self.mx_backlight.is_none() {
            let read = hidpp::make_long_packet(dev_idx, fidx, 0, hidpp::SOFTWARE_ID, &[]);
            if let Some(rep) = Self::hidpp_request(&dev, &read) {
                self.mx_backlight = logitech_keyboard::parse_backlight_config(&rep);
            }
        }
        if config_changed {
            // Never write placeholders over settings the keyboard hasn't reported yet.
            if let Some(mut cfg) = self.mx_backlight {
                cfg.is_enabled = enabled;
                cfg.level = level;
                if duration_changed {
                    cfg.set_duration_seconds(duration_seconds);
                }
                cfg.set_automatic_brightness(auto_brightness);
                cfg.set_battery_saving(battery_saving);
                let params = logitech_keyboard::set_backlight_config_params(&cfg);
                let pkt = hidpp::make_long_packet(dev_idx, fidx, 1, hidpp::SOFTWARE_ID, &params);
                if Self::hidpp_request(&dev, &pkt).is_some() {
                    self.mx_backlight = Some(cfg);
                }
            }
        }
        if effect_changed {
            let eff_pkt = hidpp::make_long_packet(dev_idx, fidx, 3, hidpp::SOFTWARE_ID, &[effect as u8]);
            let _ = Self::hidpp_request(&dev, &eff_pkt);
        }
    }

    pub fn set_mx_keyboard_fn_inversion(&mut self, standard_fn: bool) {
        self.state.mx_keyboard.fn_inversion = Some(standard_fn);
        if let Some((ref path, dev_idx)) = self.mx_keyboard_path.clone() {
            if self.session_interest(path).is_some() {
                let host = self.state.mx_keyboard.current_host.unwrap_or(0);
                self.update_live(path, |live| {
                    if let Some(keyboard) = live.keyboard.as_mut() {
                        keyboard.fn_standard = Some(standard_fn);
                    }
                });
                self.enqueue(path, DeviceWrite::KeyboardFn { standard: standard_fn, host });
                accessory_store::save(&self.state, &self.stored);
                return;
            }
            if let Some(dev) = self.open_path(path) {
                if let Some(fidx) =
                    Self::resolve_feature(&dev, dev_idx, logitech_keyboard::FEATURE_FN_INVERSION)
                {
                    let host = self.state.mx_keyboard.current_host.unwrap_or(0);
                    let pkt = hidpp::make_long_packet(
                        dev_idx,
                        fidx,
                        1,
                        hidpp::SOFTWARE_ID,
                        &[host, u8::from(standard_fn)],
                    );
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
            }
        }
    }

    pub fn set_mx_keyboard_key_action(&mut self, position: u8, action: AccessoryButtonAction) {
        if action == AccessoryButtonAction::SystemDefault {
            self.state.mx_keyboard.key_actions.remove(&position);
        } else {
            self.state.mx_keyboard.key_actions.insert(position, action);
        }
        if let Some((path, _)) = self.mx_keyboard_path.clone() {
            if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
                if let Ok(mut live) = session.runtime.lock() {
                    if let Some(keyboard) = live.keyboard.as_mut() {
                        if action == AccessoryButtonAction::SystemDefault {
                            keyboard.actions.remove(&position);
                        } else {
                            keyboard.actions.insert(position, action);
                        }
                        keyboard.dirty = true;
                    }
                }
                session.wake();
            }
        }
        accessory_store::save(&self.state, &self.stored);
    }

    pub fn set_g_keyboard_lighting(&mut self, brightness: u16, lighting: RgbLighting) {
        // Re-send the effect when it changed, or when it was picked again (brightness unchanged):
        // that's how the user takes lighting back after the keyboard fell back to onboard. Not on
        // brightness drags, which would restart animated effects every tick.
        let resend_effect = self.state.logitech_g_keyboard.lighting != lighting
            || self.state.logitech_g_keyboard.brightness == brightness;
        self.state.logitech_g_keyboard.brightness = brightness;
        self.state.logitech_g_keyboard.lighting = lighting;
        self.stored.g_lighting = true;
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.logitech_g_keyboard_path.clone() {
            if let Some(dev) = self.open_path(path) {
                if let Some(br_idx) = Self::resolve_feature(
                    &dev,
                    dev_idx,
                    logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL,
                ) {
                    let params = logitech_keyboard::set_brightness_params(brightness);
                    let pkt = hidpp::make_long_packet(
                        dev_idx,
                        br_idx,
                        2,
                        hidpp::SOFTWARE_ID,
                        &params,
                    );
                    let _ = Self::hidpp_request(&dev, &pkt);
                }
                if resend_effect {
                    if let Some(rgb_idx) =
                        Self::resolve_feature(&dev, dev_idx, logitech_keyboard::FEATURE_RGB_EFFECTS)
                    {
                        // Take host lighting control (same as G HUB & LogitechG515Connector.swift)
                        let host_ctrl = hidpp::make_long_packet(
                            dev_idx,
                            rgb_idx,
                            5,
                            hidpp::SOFTWARE_ID,
                            &[0x01, 0x03, 0x05],
                        );
                        let _ = Self::hidpp_request(&dev, &host_ctrl);

                        if let Some(&effect_index) = self.g_keyboard_effect_indices.get(&lighting.effect)
                        {
                            let params =
                                logitech_keyboard::set_rgb_effect_params(0, effect_index, &lighting);
                            let pkt = hidpp::make_long_packet(
                                dev_idx,
                                rgb_idx,
                                1,
                                hidpp::SOFTWARE_ID,
                                &params,
                            );
                            let _ = Self::hidpp_request(&dev, &pkt);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn prime_g_mouse(&mut self, dev: &dyn HidTransport, dev_idx: u8) {
        if self.g_mouse_primed {
            return;
        }
        self.g_mouse_primed = true;
        if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_ONBOARD_PROFILES) {
            let packet = hidpp::make_long_packet(dev_idx, feature, 1, hidpp::SOFTWARE_ID, &[0x02]);
            let _ = Self::hidpp_request(dev, &packet);
            self.g_mouse_hosted = true;
        }
        let triggers = self
            .state
            .logitech_g_mouse
            .triggers
            .unwrap_or_default();
        if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_ANALOG_TRIGGERS) {
            for key in [0u8, 1u8] {
                let params = logitech_g::set_trigger_params(key, triggers);
                let packet = hidpp::make_long_packet(dev_idx, feature, 1, hidpp::SOFTWARE_ID, &params);
                let _ = Self::hidpp_request(dev, &packet);
            }
        }
        if self.stored.g_dpi {
            if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_EXTENDED_DPI) {
                let params = logitech_g::set_sensor_dpi_params(
                    self.state.logitech_g_mouse.dpi,
                    self.state.logitech_g_mouse.lift_off_distance,
                );
                let packet = hidpp::make_long_packet(dev_idx, feature, 6, hidpp::SOFTWARE_ID, &params);
                let _ = Self::hidpp_request(dev, &packet);
            }
        }
        if self.stored.g_report_rate {
            if let Some(index) = logitech_g::report_rate_index(self.state.logitech_g_mouse.report_rate_hz) {
                if let Some(feature) =
                    Self::resolve_feature(dev, dev_idx, logitech_g::FEATURE_EXTENDED_REPORT_RATE)
                {
                    let packet = hidpp::make_long_packet(dev_idx, feature, 3, hidpp::SOFTWARE_ID, &[index]);
                    let _ = Self::hidpp_request(dev, &packet);
                }
            }
        }
    }

    pub(super) fn prime_g_keyboard(&mut self, dev: &dyn HidTransport, dev_idx: u8) {
        if self.g_keyboard_primed || !self.stored.g_lighting {
            self.g_keyboard_primed = true;
            return;
        }
        self.g_keyboard_primed = true;
        let lighting = self.state.logitech_g_keyboard.lighting;
        let brightness = self.state.logitech_g_keyboard.brightness;
        if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL)
        {
            let params = logitech_keyboard::set_brightness_params(brightness);
            let packet = hidpp::make_long_packet(dev_idx, feature, 2, hidpp::SOFTWARE_ID, &params);
            let _ = Self::hidpp_request(dev, &packet);
        }
        if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_RGB_EFFECTS) {
            let host = hidpp::make_long_packet(dev_idx, feature, 5, hidpp::SOFTWARE_ID, &[0x01, 0x03, 0x05]);
            let _ = Self::hidpp_request(dev, &host);
            if let Some(&effect_index) = self.g_keyboard_effect_indices.get(&lighting.effect) {
                let params = logitech_keyboard::set_rgb_effect_params(0, effect_index, &lighting);
                let packet = hidpp::make_long_packet(dev_idx, feature, 1, hidpp::SOFTWARE_ID, &params);
                let _ = Self::hidpp_request(dev, &packet);
            }
        }
    }
}

fn is_mx_master_name(name: &str) -> bool {
    name.contains("mx master") || name.contains("mx mstr")
}

fn is_mx_keyboard_name(name: &str) -> bool {
    name.contains("mx mchncl")
        || name.contains("mx mechanical")
        || name.contains("mx keys mini")
        || name.contains("mx keys")
}

/// Discovery against the recorded traffic in `core/protocols/fixtures`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::hid_transport::replay::Replay;
    use aeron_protocols::trace::fixture;

    #[test]
    fn bolt_scan_reads_the_mx_master_in_slot_1() {
        let replay = Replay::new(fixture("mx_master_3s_bolt_scan"));
        let mut manager = HidManager::for_tests();
        let mut seen = ScanSeen::default();
        manager.probe_logitech_on(&replay, hidpp::BOLT_RECEIVER_PRODUCT_ID, BusType::Usb, "bolt", "USB Receiver", &mut seen);
        replay.assert_done();

        assert!(seen.mx_master);
        assert!(!seen.mx_keyboard && !seen.logitech_g_mouse && !seen.logitech_g_keyboard);
        assert_eq!(manager.mx_master_path, Some(("bolt".to_string(), 1)));
        let mx = &manager.state.mx_master;
        assert!(mx.connected);
        assert_eq!(mx.name, "MX Master 3S");
        assert_eq!(mx.connection, Some(AccessoryConnection::LogiBolt));
        assert_eq!(mx.battery_percent, Some(85));
        assert!(!mx.is_charging);
        assert_eq!(mx.dpi, 1600);
        assert_eq!(mx.wheel_mode, MxWheelMode::Ratchet);
        assert!(mx.smart_shift_enabled);
        assert_eq!(mx.smart_shift_threshold, 10);
    }

    #[test]
    fn lightspeed_scan_reads_the_g502_and_takes_host_mode() {
        let replay = Replay::new(fixture("g502_x_lightspeed_scan"));
        let mut manager = HidManager::for_tests();
        let mut seen = ScanSeen::default();
        manager.probe_logitech_on(&replay, 0xC547, BusType::Usb, "lightspeed", "USB Receiver", &mut seen);
        replay.assert_done();

        assert!(seen.logitech_g_mouse);
        assert_eq!(manager.logitech_g_mouse_path, Some(("lightspeed".to_string(), 1)));
        let mouse = &manager.state.logitech_g_mouse;
        assert!(mouse.connected);
        assert_eq!(mouse.name, "G502 X LIGHTSPEED");
        assert_eq!(mouse.connection, Some(AccessoryConnection::Lightspeed));
        assert_eq!(mouse.battery_percent, Some(64));
        assert!(mouse.is_charging);
        assert_eq!(mouse.dpi, 2400);
        assert_eq!(mouse.lift_off_distance, 2);
        assert_eq!(mouse.supported_report_rates, [125, 250, 500, 1000, 2000]);
        assert_eq!(mouse.report_rate_hz, 1000);
        assert_eq!(mouse.triggers, Some(TriggerSettings::default()));
        assert!(manager.g_mouse_primed);
        assert!(manager.g_mouse_hosted, "must be handed back on quit");
    }

    #[test]
    fn a_sleeping_mouse_is_kept_from_its_pairing_record() {
        // Slot 1's pairing record answers, but the mouse itself doesn't: it is asleep.
        let mut trace = fixture("mx_master_3s_bolt_scan");
        trace.exchanges.truncate(2);
        let replay = Replay::new(trace);
        replay.then(aeron_protocols::trace::Trace::parse("> 11 01 00 0A 00 05 00*14\n").unwrap());
        for slot in 2..=6u8 {
            replay.then(
                aeron_protocols::trace::Trace::parse(&format!(
                    "> 10 FF 83 B5 {:02X} 00 00\n< 10 FF 8F 83 B5 02 00\n",
                    0x50 + slot
                ))
                .unwrap(),
            );
        }
        let mut manager = HidManager::for_tests();
        manager.state.mx_master.battery_percent = Some(40);
        let mut seen = ScanSeen::default();
        manager.probe_logitech_on(&replay, hidpp::BOLT_RECEIVER_PRODUCT_ID, BusType::Usb, "bolt", "USB Receiver", &mut seen);
        replay.assert_done();

        assert!(seen.mx_master);
        let mx = &manager.state.mx_master;
        assert!(mx.connected);
        assert_eq!(mx.name, "MX Master 3S");
        assert_eq!(mx.battery_percent, Some(40), "the last reading stays while it sleeps");
    }

    #[test]
    fn requests_match_replies_on_device_feature_and_function() {
        let replay = Replay::new(
            aeron_protocols::trace::Trace::parse(
                "> 11 01 06 1A 00*16\n\
                 < 11 02 06 1A 32 00*15\n\
                 < 11 01 06 0A 00*16\n\
                 < 11 01 06 1A 55 08 00*14\n\
                 > 10 FF 83 B5 52 00 00\n\
                 < 11 FF 83 B5 51 02 00*14\n\
                 < 10 FF 8F 83 B5 02 00\n",
            )
            .unwrap(),
        );
        let reply = HidManager::hidpp_request(&replay, &hidpp::get_unified_battery_status_packet(1, 6)).unwrap();
        assert_eq!(reply[4], 0x55);
        // A long-register reply must be for the same sub-address; an error ends the wait.
        assert_eq!(HidManager::hidpp_short_request(&replay, &hidpp::receiver_register_read_packet(0x52, 0)), None);
        replay.assert_done();
    }
}
