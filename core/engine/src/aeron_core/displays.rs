//! `AeronCore` display controls: brightness, volume, mute and input for external displays,
//! DDC/CI reads, and the built-in screen.

use aeron_protocols::ddc::{self, VcpValue};
use aeron_protocols::models::{AppSnapshot, BuiltinDisplayState};

use super::AeronCore;
use crate::DdcReader;

impl AeronCore {
    pub fn set_display_brightness(
        &self,
        display_id: &str,
        level: f32,
    ) -> Result<AppSnapshot, String> {
        let prefs_to_save = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_brightness(display_id, level)?;
            // The menu-bar app remembers per-monitor levels itself, under its own monitor keys.
            let remembered = guard.drive_display_policy.then(|| {
                guard
                    .backend
                    .displays()
                    .into_iter()
                    .find(|d| d.id == display_id)
            });
            if let Some(d) = remembered.flatten() {
                guard
                    .preferences
                    .monitor_settings
                    .entry(d.settings_key)
                    .or_default()
                    .brightness = Some(level.clamp(0.0, 1.0));
                Some(guard.preferences.clone())
            } else {
                None
            }
        };
        if let Some(prefs) = prefs_to_save {
            self.schedule_preferences_save(prefs);
        }
        Ok(self.snapshot())
    }

    pub fn step_all_brightness(&self, delta: f32) -> Result<AppSnapshot, String> {
        self.step_brightness_of(delta, false)
    }

    /// The brightness shortcut: steps the display under the pointer when the preference asks for it
    /// and the platform can tell which one that is, otherwise every display.
    pub fn step_brightness(&self, delta: f32) -> Result<AppSnapshot, String> {
        self.step_brightness_of(delta, true)
    }

    fn step_brightness_of(&self, delta: f32, follow_pointer: bool) -> Result<AppSnapshot, String> {
        let updates: Vec<(String, f32)> = {
            let guard = self.inner.lock().expect("AeronCore mutex poisoned");
            let target = (follow_pointer && guard.preferences.media_keys_control_pointer_display)
                .then(|| guard.backend.display_under_pointer())
                .flatten();
            guard
                .backend
                .displays()
                .into_iter()
                .filter(|d| target.as_ref().is_none_or(|id| &d.id == id))
                .map(|d| (d.id, (d.brightness + delta).clamp(0.0, 1.0)))
                .collect()
        };
        for (id, level) in updates {
            let _ = self.set_display_brightness(&id, level);
        }
        Ok(self.snapshot())
    }

    pub fn set_display_volume(
        &self,
        display_id: &str,
        level: f32,
    ) -> Result<AppSnapshot, String> {
        let prefs_to_save = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_volume(display_id, level)?;
            // The menu-bar app remembers per-monitor levels itself, under its own monitor keys.
            let remembered = guard.drive_display_policy.then(|| {
                guard
                    .backend
                    .displays()
                    .into_iter()
                    .find(|d| d.id == display_id)
            });
            if let Some(d) = remembered.flatten() {
                guard
                    .preferences
                    .monitor_settings
                    .entry(d.settings_key)
                    .or_default()
                    .volume = Some(level.clamp(0.0, 1.0));
                Some(guard.preferences.clone())
            } else {
                None
            }
        };
        if let Some(prefs) = prefs_to_save {
            self.schedule_preferences_save(prefs);
        }
        Ok(self.snapshot())
    }

    pub fn set_display_muted(&self, display_id: &str, muted: bool) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_muted(display_id, muted)?;
        }
        Ok(self.snapshot())
    }

    pub fn set_display_input(
        &self,
        display_id: &str,
        input_code: u8,
    ) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_input(display_id, input_code)?;
        }
        Ok(self.snapshot())
    }

    fn ddc_reader(&self, display_id: &str) -> Option<Box<dyn DdcReader>> {
        self.inner.lock().expect("AeronCore mutex poisoned").backend.ddc_reader(display_id)
    }

    /// Whether the display answers DDC/CI.
    pub fn display_has_ddc(&self, display_id: &str) -> bool {
        self.ddc_reader(display_id).is_some()
    }

    /// Reads one DDC/CI value (VCP code) from the display.
    pub fn read_display_vcp(&self, display_id: &str, vcp: u8) -> Option<VcpValue> {
        self.ddc_reader(display_id)?.read(vcp)
    }

    /// The input sources the display lists in its capabilities string. Takes a few seconds.
    pub fn display_input_sources(&self, display_id: &str) -> Option<Vec<u8>> {
        let capabilities = self.ddc_reader(display_id)?.capabilities()?;
        Some(ddc::input_sources_from_capabilities(&capabilities))
    }

    /// Turns the built-in screen off (only with an external monitor active) or back on, and returns
    /// its state. The panel's ID and brightness are kept across launches, so a screen left off by a
    /// crash still comes back.
    pub fn switch_builtin_display(&self, enabled: bool) -> Result<BuiltinDisplayState, String> {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        guard.backend.switch_builtin_display(enabled)?;
        Ok(guard.backend.builtin_display_state())
    }

    /// The built-in screen's state: whether there is one, whether it's off, and whether it can be.
    pub fn builtin_display_state(&self) -> BuiltinDisplayState {
        self.inner.lock().expect("AeronCore mutex poisoned").backend.builtin_display_state()
    }

    pub fn set_builtin_display_enabled(&self, enabled: bool) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_builtin_display_enabled(enabled)?;
        }
        Ok(self.snapshot())
    }

    pub fn toggle_builtin_display(&self) -> Result<AppSnapshot, String> {
        let should_enable = {
            let guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.builtin_display_state().is_turned_off
        };
        self.set_builtin_display_enabled(should_enable)
    }
}
