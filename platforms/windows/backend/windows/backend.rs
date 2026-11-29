//! The `PlatformBackend` impl for Windows. Display writes and keep-awake are handled here; the
//! display list, thermals, power and Game Mode come from their own files.

use aeron_protocols::models::{GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot};
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

use super::game_mode::write_game_mode_enabled;
use super::power::read_system_power_status;
use super::WindowsBackend;
use crate::{DisplayList, PlatformBackend};

impl PlatformBackend for WindowsBackend {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn refresh_displays(&mut self) {
        self.ddc_queue.ask_again();
        self.read_displays();
    }

    fn displays(&self) -> &DisplayList {
        &self.displays
    }

    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }

    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        let index = display_id.strip_prefix("win-").and_then(|s| s.parse::<usize>().ok());
        if let Some(index) = index {
            self.ddc_queue.enqueue(index, (), vcp, value);
        }
    }

    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        let index = display_id.strip_prefix("win-").and_then(|s| s.parse::<usize>().ok());
        if let Some(index) = index {
            let range = self.displays.range(display_id, vcp);
            self.ddc_queue.enqueue_level(index, (), vcp, level, range);
        }
    }

    fn display_under_pointer(&self) -> Option<String> {
        self.pointer_display()
    }

    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        let flags = if active {
            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
        } else {
            ES_CONTINUOUS
        };
        let prev = unsafe { SetThreadExecutionState(flags) };
        if prev == 0 {
            return Err("SetThreadExecutionState failed".into());
        }
        Ok(())
    }

    /// Reports the hottest ACPI thermal zone as the CPU temperature. Zones sit on or near the
    /// processor on most machines, though the firmware decides what each one measures.
    ///
    /// GPU, battery and fan readings stay empty: Windows doesn't expose them to user-mode code
    /// without a kernel driver (the kind LibreHardwareMonitor installs).
    fn read_thermals(&self) -> ThermalSnapshot {
        self.read_zone_thermals()
    }

    fn read_wattage(&self) -> WattageSnapshot {
        read_system_power_status()
    }

    fn read_game_mode(&self) -> GameModeState {
        self.game_mode_state()
    }

    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String> {
        self.game_mode_policy = policy;
        write_game_mode_enabled(policy != GameModePolicy::ForcedOff)?;
        Ok(self.read_game_mode())
    }
}
