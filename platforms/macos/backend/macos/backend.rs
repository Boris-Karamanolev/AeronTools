//! The `PlatformBackend` impl for macOS. Displays and DDC are handled here; thermals, wattage and
//! Game Mode come from their own files.

use aeron_protocols::ddc;
use aeron_protocols::models::{
    BuiltinDisplayState, ExternalDisplayInfo, GameModePolicy, GameModeState, ThermalSnapshot,
    WattageSnapshot,
};

use super::ddc::RetainedCF;
use super::displays::{discover_macos_display_names, is_display_active, monitor_identity, parse_cg_id};
use super::ffi::*;
use super::game_mode::{parse_game_mode_status, run_gamepolicyctl};
use super::MacosBackend;
use crate::display_list::common_input_sources;
use crate::{DdcReader, DisplayList, PlatformBackend};

impl PlatformBackend for MacosBackend {
    fn platform_name(&self) -> &'static str {
        "macos"
    }

    fn refresh_displays(&mut self) {
        if let Some(builtin) = self.find_builtin_display_id() {
            self.builtin_display_id = Some(builtin);
        }

        self.rediscover_av_services();
        self.ddc_queue.forget_sent();
        self.ddc_queue.ask_again();
        self.displays.clear();
        let display_names = discover_macos_display_names();

        for id in self.external_display_ids() {
            let identity = monitor_identity(id);
            let monitor_key = identity.key();
            let name = display_names
                .get(&(identity.vendor, identity.model))
                .cloned()
                .unwrap_or_else(|| format!("External Display ({:04X})", identity.model));

            let svc = self.av_service_for(id);
            let brightness = self.read_level(svc, &monitor_key, ddc::vcp::BRIGHTNESS).unwrap_or(0.75);
            let volume = self.read_level(svc, &monitor_key, ddc::vcp::AUDIO_SPEAKER_VOLUME).unwrap_or(0.5);
            let current_input = svc
                .and_then(|s| self.ddc_read(s, ddc::vcp::INPUT_SOURCE))
                .map(|v| v.current as u8);

            self.displays.push(ExternalDisplayInfo {
                id: format!("cg-{id}"),
                settings_key: monitor_key,
                name,
                brightness,
                volume,
                is_muted: false,
                input_sources: common_input_sources(),
                current_input,
                has_hardware_control: svc.is_some(),
                is_builtin: false,
                is_enabled: true,
            });
        }
    }

    fn displays(&self) -> &DisplayList {
        &self.displays
    }

    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }

    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        let Some(id) = parse_cg_id(display_id) else {
            return;
        };
        if let Some(service) = self.av_service_for_write(id).and_then(RetainedCF::retain) {
            self.ddc_queue.enqueue(id, service, vcp, value);
        }
    }

    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        let Some(id) = parse_cg_id(display_id) else {
            return;
        };
        let range = self.displays.range(&self.monitor_key(display_id), vcp);
        if let Some(service) = self.av_service_for_write(id).and_then(RetainedCF::retain) {
            self.ddc_queue.enqueue_level(id, service, vcp, level, range);
        }
    }

    /// macOS can give a display ID to a different monitor later, so the range goes by the monitor.
    fn monitor_key(&self, display_id: &str) -> String {
        match parse_cg_id(display_id) {
            Some(id) => monitor_identity(id).key(),
            None => display_id.to_string(),
        }
    }

    fn builtin_display_state(&self) -> BuiltinDisplayState {
        // The menu-bar app asks before any display refresh has found the panel, so look for it here.
        let panel = self
            .saved_panel_id
            .or(self.builtin_display_id)
            .or_else(|| self.find_builtin_display_id());
        let present = panel.is_some();
        BuiltinDisplayState {
            present,
            is_turned_off: panel.is_some_and(|id| !is_display_active(id)),
            can_turn_off: present && !self.displays.all().is_empty(),
        }
    }

    fn switch_builtin_display(&mut self, enabled: bool) -> Result<(), String> {
        if enabled {
            self.turn_on_builtin_display()
        } else {
            self.turn_off_builtin_display()
        }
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

    fn ddc_reader(&mut self, display_id: &str) -> Option<Box<dyn DdcReader>> {
        let id = parse_cg_id(display_id)?;
        let service = self.av_service_for_write(id)?;
        let reader = self.ddc_reader_for(service)?;
        Some(Box::new(reader))
    }
}
