//! The `PlatformBackend` impl for Linux and SteamOS. Display writes and keep-awake are handled
//! here; thermals, wattage and Game Mode come from their own files.

use std::process::{Command, Stdio};

use aeron_protocols::models::{GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot};

use super::power::read_power_supply_wattage;
use super::thermals::read_hwmon_thermals;
use super::LinuxBackend;
use crate::{DisplayList, PlatformBackend};

impl PlatformBackend for LinuxBackend {
    fn platform_name(&self) -> &'static str {
        if self.is_steamos {
            "steamos"
        } else {
            "linux"
        }
    }

    fn refresh_displays(&mut self) {
        self.ddc_queue.forget_sent();
        self.ddc_queue.ask_again();
        self.read_ddc_displays();
    }

    fn displays(&self) -> &DisplayList {
        &self.displays
    }

    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }

    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        if let Some(bus) = self.bus_for_display(display_id) {
            self.ddc_queue.enqueue(bus, (), vcp, value);
        }
    }

    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        if let Some(bus) = self.bus_for_display(display_id) {
            let range = self.displays.range(display_id, vcp);
            self.ddc_queue.enqueue_level(bus, (), vcp, level, range);
        }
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
}
