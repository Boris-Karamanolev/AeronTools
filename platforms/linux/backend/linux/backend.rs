//! The `PlatformBackend` impl for Linux and SteamOS. Display writes and keep-awake are handled
//! here; thermals, wattage, Game Mode and docks come from their own files.

use std::process::{Command, Stdio};

use aeron_protocols::ddc;
use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::models::{
    ExternalDisplayInfo, GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot,
};

use super::displays::write_builtin_backlight;
use super::docks::scan_sysfs_usb_docks;
use super::power::read_power_supply_wattage;
use super::thermals::read_hwmon_thermals;
use super::LinuxBackend;
use crate::PlatformBackend;

impl PlatformBackend for LinuxBackend {
    fn platform_name(&self) -> &'static str {
        if self.is_steamos {
            "steamos"
        } else {
            "linux"
        }
    }

    fn is_steamos(&self) -> bool {
        self.is_steamos
    }

    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo> {
        self.ddc_queue.clear_cache();
        self.cached_displays = self.read_ddc_displays();
        self.cached_displays.clone()
    }

    fn displays(&self) -> Vec<ExternalDisplayInfo> {
        self.cached_displays.clone()
    }

    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if display_id.starts_with("backlight:") {
            let name = display_id.trim_start_matches("backlight:");
            write_builtin_backlight(name, clamped)?;
        } else if let Some(bus) = self.bus_for_display(display_id) {
            let val = (clamped * 100.0).round() as u16;
            self.ddc_queue.enqueue(bus, ddc::vcp::BRIGHTNESS, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.brightness = clamped;
        }
        Ok(())
    }

    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(bus) = self.bus_for_display(display_id) {
            let val = (clamped * 100.0).round() as u16;
            self.ddc_queue
                .enqueue(bus, ddc::vcp::AUDIO_SPEAKER_VOLUME, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.volume = clamped;
        }
        Ok(())
    }

    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String> {
        if let Some(bus) = self.bus_for_display(display_id) {
            let val = if muted { 1 } else { 2 };
            self.ddc_queue.enqueue(bus, ddc::vcp::AUDIO_MUTE, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.is_muted = muted;
        }
        Ok(())
    }

    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String> {
        if let Some(bus) = self.bus_for_display(display_id) {
            self.ddc_queue
                .enqueue(bus, ddc::vcp::INPUT_SOURCE, input_code as u16);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.current_input = Some(input_code);
        }
        Ok(())
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        if active {
            if self.inhibit_child.is_none() {
                let child = Command::new("systemd-inhibit")
                    .args([
                        "--what=idle:sleep",
                        "--who=AeronTools",
                        "--why=Caffeine active",
                        "sleep",
                        "infinity",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed to start systemd-inhibit: {e}"))?;
                self.inhibit_child = Some(child);
            }
        } else if let Some(mut child) = self.inhibit_child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(())
    }

    fn read_thermals(&self) -> ThermalSnapshot {
        read_hwmon_thermals()
    }

    fn read_wattage(&self) -> WattageSnapshot {
        read_power_supply_wattage()
    }

    fn read_game_mode(&self) -> GameModeState {
        self.game_mode_state()
    }

    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String> {
        self.game_mode_policy = policy;
        Ok(self.read_game_mode())
    }

    fn read_dock_layouts(&self) -> (DockLayout, DockLayout) {
        scan_sysfs_usb_docks()
    }
}
