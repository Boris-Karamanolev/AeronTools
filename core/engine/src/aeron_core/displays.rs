//! `AeronCore` display controls: brightness, volume, mute and input for external displays,
//! DDC/CI reads, and the built-in screen.

use aeron_protocols::ddc::{self, VcpValue};
use aeron_protocols::models::BuiltinDisplayState;

use super::AeronCore;
use crate::display_list::{self, DisplayChange};
use crate::DdcReader;

impl AeronCore {
    pub fn set_display_brightness(&self, display_id: &str, level: f32) {
        self.change_display(display_id, DisplayChange::Brightness(level));
    }

    pub fn set_display_volume(&self, display_id: &str, level: f32) {
        self.change_display(display_id, DisplayChange::Volume(level));
    }

    pub fn set_display_muted(&self, display_id: &str, muted: bool) {
        self.change_display(display_id, DisplayChange::Muted(muted));
    }

    pub fn set_display_input(&self, display_id: &str, input_code: u8) {
        self.change_display(display_id, DisplayChange::Input(input_code));
    }

    fn change_display(&self, display_id: &str, change: DisplayChange) {
        let prefs_to_save = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            let inner = &mut *guard;
            display_list::apply_change(inner.backend.as_mut(), display_id, change);
            // The menu-bar app remembers per-monitor levels itself, under its own monitor keys.
            let settings_key = inner
                .drive_display_policy
                .then(|| inner.backend.displays().all().iter().find(|d| d.id == display_id))
                .flatten()
                .map(|d| d.settings_key.clone());
            match (settings_key, change) {
                (Some(key), DisplayChange::Brightness(level)) => {
                    inner.preferences.monitor_settings.entry(key).or_default().brightness =
                        Some(level.clamp(0.0, 1.0));
                    Some(inner.preferences.clone())
                }
                (Some(key), DisplayChange::Volume(level)) => {
                    inner.preferences.monitor_settings.entry(key).or_default().volume =
                        Some(level.clamp(0.0, 1.0));
                    Some(inner.preferences.clone())
                }
                _ => None,
            }
        };
        if let Some(prefs) = prefs_to_save {
            self.schedule_preferences_save(prefs);
        }
    }

    /// The brightness shortcut: steps the display under the pointer when the preference asks for it
    /// and the platform can tell which one that is, otherwise every display.
    pub fn step_brightness(&self, delta: f32) {
        let updates: Vec<(String, f32)> = {
            let guard = self.inner.lock().expect("AeronCore mutex poisoned");
            let target = guard
                .preferences
                .media_keys_control_pointer_display
                .then(|| guard.backend.display_under_pointer())
                .flatten();
            guard
                .backend
                .displays()
                .all()
                .iter()
                .filter(|d| target.as_ref().is_none_or(|id| &d.id == id))
                .map(|d| (d.id.clone(), (d.brightness + delta).clamp(0.0, 1.0)))
                .collect()
        };
        for (id, level) in updates {
            self.set_display_brightness(&id, level);
        }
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
        let value = self.ddc_reader(display_id)?.read(vcp)?;
        // Level writes are scaled to the maximum the monitor reports here.
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let monitor_key = guard.backend.monitor_key(display_id);
        guard.backend.displays_mut().record_max(&monitor_key, vcp, value.max);
        Some(value)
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
}
