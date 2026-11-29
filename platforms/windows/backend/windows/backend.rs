//! The `PlatformBackend` impl for Windows. Display writes and keep-awake are handled here; the
//! display list, thermals, power, Game Mode and docks come from their own files.

use aeron_protocols::ddc;
use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::models::{
    ExternalDisplayInfo, GameModePolicy, GameModeState, ThermalSnapshot, WattageSnapshot,
};
use windows_sys::Win32::System::Power::{
    SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
};

use super::docks::scan_windows_usb_docks;
use super::game_mode::write_game_mode_enabled;
use super::power::read_system_power_status;
use super::WindowsBackend;
use crate::PlatformBackend;

impl PlatformBackend for WindowsBackend {
    fn platform_name(&self) -> &'static str {
        "windows"
    }

    fn is_steamos(&self) -> bool {
        false
    }

    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo> {
        self.read_displays()
    }

    fn display_under_pointer(&self) -> Option<String> {
        self.pointer_display()
    }

    fn displays(&self) -> Vec<ExternalDisplayInfo> {
        self.cached_displays.clone()
    }

    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let max = self.vcp_max_brightness.get(&idx).copied().unwrap_or(100);
            let val = (clamped * max as f32).round() as u32;
            self.ddc_queue.enqueue(idx, ddc::vcp::BRIGHTNESS, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.brightness = clamped;
        }
        Ok(())
    }

    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String> {
        let clamped = level.clamp(0.0, 1.0);
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let max = self.vcp_max_volume.get(&idx).copied().unwrap_or(100);
            let val = (clamped * max as f32).round() as u32;
            self.ddc_queue
                .enqueue(idx, ddc::vcp::AUDIO_SPEAKER_VOLUME, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.volume = clamped;
        }
        Ok(())
    }

    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String> {
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            let val = if muted { 1 } else { 2 };
            self.ddc_queue.enqueue(idx, ddc::vcp::AUDIO_MUTE, val);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.is_muted = muted;
        }
        Ok(())
    }

    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String> {
        if let Some(idx) = display_id
            .strip_prefix("win-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            self.ddc_queue
                .enqueue(idx, ddc::vcp::INPUT_SOURCE, input_code as u32);
        }
        if let Some(d) = self.cached_displays.iter_mut().find(|d| d.id == display_id) {
            d.current_input = Some(input_code);
        }
        Ok(())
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

    fn read_dock_layouts(&self) -> (DockLayout, DockLayout) {
        scan_windows_usb_docks()
    }
}
