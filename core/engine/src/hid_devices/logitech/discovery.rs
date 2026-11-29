//! Logitech discovery: probing a receiver's slots or a direct device, and recording what each
//! one is (MX Master, MX keyboard, G mouse, G keyboard) with its current settings.

use crate::hid_devices::*;

impl HidManager {
    pub(in crate::hid_devices) fn probe_logitech_device(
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
