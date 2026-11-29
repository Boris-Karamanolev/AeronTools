//! Logitech settings: the `set_*` methods for MX and G devices, through the input session when
//! there is one, and priming a G mouse or keyboard with the stored settings when it appears.

use crate::hid_devices::*;

impl HidManager {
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
