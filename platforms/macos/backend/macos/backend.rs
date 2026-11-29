//! The `PlatformBackend` impl for macOS. Displays and DDC are handled here; thermals, wattage and
//! Game Mode come from their own files.

use aeron_protocols::ddc;
use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::models::{
    BuiltinDisplayState, ExternalDisplayInfo, GameModePolicy, GameModeState, InputSourceOption,
    ThermalSnapshot, WattageSnapshot,
};
use tracing::info;

use super::displays::{discover_macos_display_names, is_display_active, parse_cg_id};
use super::ffi::*;
use super::game_mode::{parse_game_mode_status, run_gamepolicyctl};
use super::MacosBackend;
use crate::display_policy::{self, BuiltinAction};
use crate::{DdcReader, PlatformBackend};

impl PlatformBackend for MacosBackend {
    fn platform_name(&self) -> &'static str {
        "macos"
    }

    fn is_steamos(&self) -> bool {
        false
    }

    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo> {
        if let Some(builtin) = self.find_builtin_display_id() {
            self.builtin_display_id = Some(builtin);
        }

        self.rediscover_av_services();
        self.ddc_queue.clear_cache();
        let display_names = discover_macos_display_names();
        let external_ids = self.external_display_ids();

        let mut out = Vec::new();
        for &id in &external_ids {
            let identity = ddc::MonitorIdentity {
                vendor: unsafe { CGDisplayVendorNumber(id) },
                model: unsafe { CGDisplayModelNumber(id) },
                serial: unsafe { CGDisplaySerialNumber(id) },
            };

            let name = display_names
                .get(&(identity.vendor, identity.model))
                .cloned()
                .unwrap_or_else(|| format!("External Display ({:04X})", identity.model));

            let svc = self.av_service_for(id);
            let has_hw = svc.is_some();
            let brightness = svc
                .and_then(|s| self.ddc_read(s, ddc::vcp::BRIGHTNESS))
                .map(|v| {
                    if v.max > 0 {
                        (v.current as f32 / v.max as f32).clamp(0.0, 1.0)
                    } else {
                        0.75
                    }
                })
                .unwrap_or(0.75);
            let volume = svc
                .and_then(|s| self.ddc_read(s, ddc::vcp::AUDIO_SPEAKER_VOLUME))
                .map(|v| {
                    if v.max > 0 {
                        (v.current as f32 / v.max as f32).clamp(0.0, 1.0)
                    } else {
                        0.5
                    }
                })
                .unwrap_or(0.5);
            let current_input = svc
                .and_then(|s| self.ddc_read(s, ddc::vcp::INPUT_SOURCE))
                .map(|v| v.current as u8);

            let input_sources = vec![0x0F, 0x10, 0x11, 0x12, 0x1B]
                .into_iter()
                .map(|code| InputSourceOption {
                    code,
                    name: ddc::input_source_name(code),
                })
                .collect();

            out.push(ExternalDisplayInfo {
                id: format!("cg-{id}"),
                settings_key: identity.key(),
                name,
                brightness,
                volume,
                is_muted: false,
                input_sources,
                current_input,
                has_hardware_control: has_hw,
                is_builtin: false,
                is_enabled: true,
            });
        }

        if let Some(panel_id) = self.saved_panel_id.or(self.builtin_display_id) {
            self.is_builtin_turned_off = !is_display_active(panel_id);
        }
        if !self.is_builtin_turned_off || self.real_external_ids.is_empty() {
            self.real_external_ids = external_ids.clone();
        }
        self.last_seen_external_ids = external_ids.clone();
        self.previous_external_count = external_ids.len();

        self.cached_displays = out.clone();
        out
    }

    fn builtin_display_state(&self) -> BuiltinDisplayState {
        // The menu-bar app asks before any display refresh has found the panel, so look for it here.
        let panel = self
            .saved_panel_id
            .or(self.builtin_display_id)
            .or_else(|| self.find_builtin_display_id());
        let present = panel.is_some();
        let is_turned_off = if let Some(panel_id) = panel
        {
            !is_display_active(panel_id)
        } else {
            self.is_builtin_turned_off
        };
        let can_turn_off = present && !self.cached_displays.is_empty();
        BuiltinDisplayState {
            present,
            is_turned_off,
            can_turn_off,
        }
    }

    fn switch_builtin_display(&mut self, enabled: bool) -> Result<(), String> {
        if enabled {
            self.turn_on_builtin_display()
        } else {
            self.turn_off_builtin_display()
        }
    }

    fn set_builtin_display_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let res = if enabled {
            self.turn_on_builtin_display()
        } else {
            self.turn_off_builtin_display()
        };
        self.refresh_displays();
        res
    }

    fn apply_auto_turn_off_preference(&mut self, auto_turn_off_builtin: bool) {
        if auto_turn_off_builtin {
            let has_externals = !self.external_display_ids().is_empty();
            if has_externals && !self.builtin_display_state().is_turned_off {
                let _ = self.turn_off_builtin_display();
                self.refresh_displays();
            }
        } else if self.builtin_display_state().is_turned_off {
            let _ = self.turn_on_builtin_display();
            self.refresh_displays();
        }
    }

    fn poll_display_topology(&mut self, auto_turn_off_builtin: bool) {
        if self.builtin_display_id.is_none() {
            self.builtin_display_id = self.find_builtin_display_id();
        }
        let externals = self.external_display_ids();
        let changed = externals != self.last_seen_external_ids;
        match display_policy::builtin_action(&self.screen_observation(&externals), auto_turn_off_builtin) {
            BuiltinAction::TurnOn => {
                info!("All external displays disconnected; restoring built-in display");
                let _ = self.turn_on_builtin_display();
                self.refresh_displays();
            }
            BuiltinAction::TurnOff => {
                info!("External monitor connected; automatically turning off built-in display");
                self.refresh_displays();
                let _ = self.turn_off_builtin_display();
                self.refresh_displays();
            }
            BuiltinAction::Keep if changed => {
                self.refresh_displays();
            }
            BuiltinAction::Keep => {}
        }
    }

    fn displays(&self) -> Vec<ExternalDisplayInfo> {
        self.cached_displays.clone()
    }

    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(cg_id) = parse_cg_id(display_id) {
            let is_builtin = unsafe { CGDisplayIsBuiltin(cg_id) } != 0;
            if is_builtin {
                if let Some(set_fn) = self.fns.ds_set_brightness {
                    unsafe {
                        let _ = set_fn(cg_id, clamped);
                    }
                }
            } else if let Some(svc) = self.av_service_for_write(cg_id) {
                let val = (clamped * 100.0).round() as u16;
                self.ddc_queue.enqueue(cg_id, svc, ddc::vcp::BRIGHTNESS, val);
            }
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.brightness = clamped;
        }
        Ok(())
    }

    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(cg_id) = parse_cg_id(display_id) {
            if let Some(svc) = self.av_service_for_write(cg_id) {
                let val = (clamped * 100.0).round() as u16;
                self.ddc_queue
                    .enqueue(cg_id, svc, ddc::vcp::AUDIO_SPEAKER_VOLUME, val);
            }
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.volume = clamped;
        }
        Ok(())
    }

    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String> {
        if let Some(cg_id) = parse_cg_id(display_id) {
            if let Some(svc) = self.av_service_for_write(cg_id) {
                self.ddc_queue
                    .enqueue(cg_id, svc, ddc::vcp::AUDIO_MUTE, if muted { 1 } else { 2 });
            }
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.is_muted = muted;
        }
        Ok(())
    }

    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String> {
        if let Some(cg_id) = parse_cg_id(display_id) {
            if let Some(svc) = self.av_service_for_write(cg_id) {
                self.ddc_queue
                    .enqueue(cg_id, svc, ddc::vcp::INPUT_SOURCE, input_code as u16);
            }
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.current_input = Some(input_code);
        }
        Ok(())
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        if !active {
            if let Some(id) = self.keep_awake_assertion.take() {
                unsafe { IOPMAssertionRelease(id) };
            }
            return Ok(());
        }
        if self.keep_awake_assertion.is_some() {
            return Ok(());
        }
        // Preventing display sleep also prevents idle system sleep.
        let (kind, name) = unsafe {
            (
                CFStringCreateWithCString(std::ptr::null(), c"PreventUserIdleDisplaySleep".as_ptr(), K_CF_STRING_ENCODING_UTF8),
                CFStringCreateWithCString(std::ptr::null(), c"Aeron Tools Caffeine".as_ptr(), K_CF_STRING_ENCODING_UTF8),
            )
        };
        if kind.is_null() || name.is_null() {
            return Err("Failed to create the keep-awake assertion".into());
        }
        let mut id: u32 = 0;
        let result = unsafe { IOPMAssertionCreateWithName(kind, IOPM_ASSERTION_LEVEL_ON, name, &mut id) };
        unsafe {
            CFRelease(kind);
            CFRelease(name);
        }
        if result != 0 {
            return Err(format!("Failed to create the keep-awake assertion: {result:#x}"));
        }
        self.keep_awake_assertion = Some(id);
        Ok(())
    }

    fn read_thermals(&self) -> ThermalSnapshot {
        self.thermal_snapshot()
    }

    fn read_wattage(&self) -> WattageSnapshot {
        self.wattage_snapshot()
    }

    fn read_game_mode(&self) -> GameModeState {
        let status = run_gamepolicyctl(&["game-mode", "status"])
            .and_then(|(_, output)| parse_game_mode_status(&output));
        GameModeState {
            supported: status.is_some(),
            is_active: status.is_some_and(|(active, _)| active),
            policy: status.map_or(self.game_mode_policy, |(_, policy)| policy),
            backend_name: "macOS Game Mode".into(),
        }
    }

    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String> {
        let arg = match policy {
            GameModePolicy::Automatic => "auto",
            GameModePolicy::ForcedOn => "on",
            GameModePolicy::ForcedOff => "off",
        };
        match run_gamepolicyctl(&["game-mode", "set", arg]) {
            Some((true, _)) => {
                self.game_mode_policy = policy;
                Ok(self.read_game_mode())
            }
            _ => Err("Unable to set Game Mode".into()),
        }
    }

    fn read_dock_layouts(&self) -> (DockLayout, DockLayout) {
        crate::macos_dock::scan_macos_usb_docks()
    }

    fn ddc_reader(&mut self, display_id: &str) -> Option<Box<dyn DdcReader>> {
        let id = parse_cg_id(display_id)?;
        let service = self.av_service_for_write(id)?;
        let reader = self.ddc_reader_for(service)?;
        Some(Box::new(reader))
    }
}
