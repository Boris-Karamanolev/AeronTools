//! Logitech settings: the `set_*` methods for MX and G devices, through the input session when
//! there is one, and priming a G mouse or keyboard with the stored settings when it appears.

use super::writes;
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
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.mx_master_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, move |live| {
                    if let Some(mx) = live.mx.as_mut() {
                        mx.dpi = clamped;
                        mx.reapply_dpi = true;
                    }
                });
                self.enqueue(path, DeviceWrite::MxDpi(clamped));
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
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.mx_master_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, move |live| {
                    if let Some(mx) = live.mx.as_mut() {
                        mx.wheel_mode = wheel_mode;
                        mx.smart_shift_enabled = smart_shift_enabled;
                        mx.smart_shift_threshold = clamped;
                        mx.reapply_smart_shift = true;
                    }
                });
                self.enqueue(
                    path,
                    DeviceWrite::MxSmartShift {
                        mode: wheel_mode,
                        enabled: smart_shift_enabled,
                        threshold: clamped,
                    },
                );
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
        self.state.mx_master.options = MxMasterOptions {
            scroll_speed_multiplier: opts.scroll_speed_multiplier.clamp(0.5, 3.0),
            ..opts.clone()
        };
        if let Some((path, _)) = self.mx_master_path.clone() {
            self.update_live(&path, move |live| {
                if let Some(mx) = live.mx.as_mut() {
                    mx.apply_options(opts.clone());
                }
            });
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
        accessory_store::save(&self.state, &self.stored);
        let lod = self.state.logitech_g_mouse.lift_off_distance;
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, move |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.dpi = clamped;
                        mouse.reapply_dpi = true;
                    }
                });
                self.enqueue(path, DeviceWrite::GDpi { dpi: clamped, lod });
                return;
            }
            if let Some(dev) = self.open_path(path) {
                writes::write_g_dpi(&dev, Self::hidpp_request, dev_idx, clamped, lod);
            }
        }
    }

    pub fn set_logitech_g_report_rate(&mut self, hz: u16) {
        if logitech_g::report_rate_index(hz).is_none() {
            return;
        }
        self.state.logitech_g_mouse.report_rate_hz = hz;
        self.stored.g_report_rate = true;
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, move |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.report_rate_hz = hz;
                        mouse.reapply_rate = true;
                    }
                });
                self.enqueue(path, DeviceWrite::GReportRate(hz));
                return;
            }
            if let Some(dev) = self.open_path(path) {
                writes::write_g_report_rate(&dev, Self::hidpp_request, dev_idx, hz);
            }
        }
    }

    pub fn set_logitech_g_triggers(&mut self, triggers: TriggerSettings) {
        self.state.logitech_g_mouse.triggers = Some(triggers);
        self.stored.g_triggers = true;
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.logitech_g_mouse_path.clone() {
            if self.session_interest(path).is_some() {
                self.update_live(path, move |live| {
                    if let Some(mouse) = live.g_mouse.as_mut() {
                        mouse.triggers = triggers;
                        mouse.reapply_triggers = true;
                    }
                });
                self.enqueue(path, DeviceWrite::GTriggers(triggers));
                return;
            }
            if let Some(dev) = self.open_path(path) {
                writes::write_g_triggers(&dev, Self::hidpp_request, dev_idx, triggers);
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
            self.update_live(&path, move |live| {
                if let Some(mouse) = live.g_mouse.as_mut() {
                    mouse.back = back_button;
                    mouse.forward = forward_button;
                    mouse.saves_profile = saves_to_onboard_profile;
                    mouse.profile_dirty = true;
                    mouse.dirty = true;
                }
            });
        }
        accessory_store::save(&self.state, &self.stored);
    }

    /// Reads the keyboard's live state from the session on `path`, if there is one.
    fn live_keyboard<R>(&self, path: &str, read: impl FnOnce(&crate::hid_input::KeyboardLive) -> R) -> Option<R> {
        let session = self.sessions.iter().find(|session| session.path == path)?;
        let live = session.state.live();
        live.keyboard.as_ref().map(read)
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
        // A change is one from what the snapshot shows: with a session, its live reading of the
        // keyboard. `self.state` is only refreshed by a scan, and a scan leaves a path alone once
        // a session owns it, so it misses what the keyboard changed itself and everything about a
        // keyboard that was asleep at the first scan.
        let kb = self.snapshot().mx_keyboard;
        // What the session hasn't read from the keyboard yet can't be called unchanged.
        let (config_known, effect_known) = match &self.mx_keyboard_path {
            Some((path, _)) if self.session_interest(path).is_some() => self
                .live_keyboard(path, |keyboard| (keyboard.backlight.is_some(), keyboard.backlight_effect.is_some()))
                .unwrap_or((false, false)),
            _ => (true, true),
        };
        let duration_changed = kb.duration_seconds != duration_seconds;
        let config_changed = !config_known
            || kb.backlight_enabled != enabled
            || kb.automatic_brightness != auto_brightness
            || kb.battery_saving != battery_saving
            || kb.backlight_level != level
            || duration_changed;
        let effect_changed = !effect_known || kb.backlight_effect != effect;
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
            self.update_live(path, move |live| {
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
        accessory_store::save(&self.state, &self.stored);
        if let Some((ref path, dev_idx)) = self.mx_keyboard_path.clone() {
            if self.session_interest(path).is_some() {
                // The host the session last read: the keyboard may have been switched to another
                // since the scan that filled `self.state`.
                let host = self
                    .live_keyboard(path, |keyboard| keyboard.current_host)
                    .flatten()
                    .or(self.state.mx_keyboard.current_host)
                    .unwrap_or(0);
                self.update_live(path, move |live| {
                    if let Some(keyboard) = live.keyboard.as_mut() {
                        keyboard.fn_standard = Some(standard_fn);
                    }
                });
                self.enqueue(path, DeviceWrite::KeyboardFn { standard: standard_fn, host });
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
            self.update_live(&path, move |live| {
                if let Some(keyboard) = live.keyboard.as_mut() {
                    if action == AccessoryButtonAction::SystemDefault {
                        keyboard.actions.remove(&position);
                    } else {
                        keyboard.actions.insert(position, action);
                    }
                    keyboard.dirty = true;
                }
            });
        }
        accessory_store::save(&self.state, &self.stored);
    }

    pub fn set_g_keyboard_lighting(&mut self, brightness: u16, lighting: RgbLighting) {
        let lighting = lighting.offered();
        // Re-send the effect when it changed, or when it was picked again (brightness unchanged):
        // that's how the user takes lighting back after the keyboard fell back to onboard. Not on
        // brightness drags, which would restart animated effects every tick.
        let lighting_changed = self.state.logitech_g_keyboard.lighting != lighting;
        let brightness_changed = self.state.logitech_g_keyboard.brightness != brightness;
        let picked_again = !lighting_changed && !brightness_changed;
        let resend_effect = lighting_changed || !brightness_changed;
        self.state.logitech_g_keyboard.brightness = brightness;
        self.state.logitech_g_keyboard.lighting = lighting;
        self.stored.g_lighting = true;
        accessory_store::save(&self.state, &self.stored);
        let Some((ref path, dev_idx)) = self.logitech_g_keyboard_path.clone() else {
            return;
        };
        if self.follows_g_keyboard(path, dev_idx) {
            // The session keeps this lighting on the keyboard from now on, and sends it.
            let chosen = GLighting { brightness, lighting };
            self.update_live(path, move |live| {
                if let Some(keyboard) = live.g_keyboard.as_mut() {
                    keyboard.chosen = Some(chosen);
                    // Picking the same lighting again also takes it back if the keyboard dropped
                    // it (the take-over only reads the keyboard if it didn't). A colour drag
                    // sends just the effect, as G HUB does.
                    keyboard.lighting_held &= !picked_again;
                }
            });
            let write = DeviceWrite::GKeyboardLighting {
                brightness: brightness_changed || picked_again,
                effect: resend_effect,
                activity: None,
            };
            self.enqueue(path, write);
            return;
        }
        if let Some(dev) = self.open_path(path) {
            self.write_g_keyboard_lighting(&dev, dev_idx, brightness, &lighting, resend_effect);
        }
    }

    /// A session follows the G keyboard at `dev_idx` on `path`, and keeps its lighting.
    pub(super) fn follows_g_keyboard(&self, path: &str, dev_idx: u8) -> bool {
        self.session_interest(path)
            .is_some_and(|interest| interest.g_keyboard == Some(dev_idx))
    }

    /// Writes the brightness and, with `send_effect`, takes host lighting control (if the
    /// keyboard doesn't report it held already) and sends the effect. Only while no session
    /// follows the keyboard, so nothing answers its activity events.
    fn write_g_keyboard_lighting(
        &self,
        dev: &dyn HidTransport,
        dev_idx: u8,
        brightness: u16,
        lighting: &RgbLighting,
        send_effect: bool,
    ) {
        if let Some(feature) =
            Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL)
        {
            writes::write_g_keyboard_brightness(dev, Self::hidpp_request, dev_idx, feature, brightness);
        }
        if !send_effect {
            return;
        }
        if let Some(feature) = Self::resolve_feature(dev, dev_idx, logitech_keyboard::FEATURE_RGB_EFFECTS) {
            let indices = &self.g_keyboard_effect_indices;
            writes::take_g_lighting_control(dev, Self::hidpp_request, dev_idx, feature);
            writes::write_g_keyboard_effect(dev, Self::hidpp_request, dev_idx, feature, indices, lighting, 100);
        }
    }

    pub(super) fn prime_g_mouse(&mut self, dev: &dyn HidTransport, dev_idx: u8) {
        if self.g_mouse_primed {
            return;
        }
        self.g_mouse_primed = true;
        if writes::set_g_host_mode(dev, Self::hidpp_request, dev_idx, true) {
            self.g_mouse_hosted = true;
        }
        // Only what the user chose in this app. Anything else is the mouse's own, or G HUB's.
        let mouse = &self.state.logitech_g_mouse;
        if let Some(triggers) = mouse.triggers.filter(|_| self.stored.g_triggers) {
            writes::write_g_triggers(dev, Self::hidpp_request, dev_idx, triggers);
        }
        if self.stored.g_dpi {
            writes::write_g_dpi(dev, Self::hidpp_request, dev_idx, mouse.dpi, mouse.lift_off_distance);
        }
        if self.stored.g_report_rate {
            writes::write_g_report_rate(dev, Self::hidpp_request, dev_idx, mouse.report_rate_hz);
        }
    }

    pub(super) fn prime_g_keyboard(&mut self, dev: &dyn HidTransport, dev_idx: u8) {
        if self.g_keyboard_primed || !self.stored.g_lighting {
            self.g_keyboard_primed = true;
            return;
        }
        self.g_keyboard_primed = true;
        // A session following the keyboard sends it, merged with any lighting write it already
        // has queued, so the two handles never interleave lighting writes.
        if let Some((path, _)) = self
            .logitech_g_keyboard_path
            .clone()
            .filter(|(path, index)| *index == dev_idx && self.follows_g_keyboard(path, dev_idx))
        {
            self.enqueue(&path, DeviceWrite::GKeyboardLighting { brightness: true, effect: true, activity: None });
            return;
        }
        let keyboard = &self.state.logitech_g_keyboard;
        self.write_g_keyboard_lighting(dev, dev_idx, keyboard.brightness, &keyboard.lighting, true);
    }
}
