//! The free `#[uniffi::export]` functions: version and preference helpers, DDC input source
//! names, and the display policy decisions. None of them touches hardware.

use aeron_platform::display_policy::{AutomationMemory, BuiltinAction, InitialLevel, ScreenObservation};
use aeron_protocols::models::AppPreferences;

use crate::CoreAutomationStep;

// MARK: - Free helpers (no hardware side-effects; ideal for version checks & tests)

#[uniffi::export]
pub fn aeron_engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[uniffi::export]
pub fn aeron_default_preferences() -> AppPreferences {
    AppPreferences::default()
}

/// The saved preferences, read from disk without starting an engine. The app reads them at
/// launch, before the engine (which opens HID devices) is up.
#[uniffi::export]
pub fn aeron_load_preferences() -> AppPreferences {
    aeron_platform::load_preferences()
}

/// Writes the preferences file at once, without an engine. Once an engine runs, change
/// preferences through `AeronEngine::set_preferences` so its copy stays current.
#[uniffi::export]
pub fn aeron_save_preferences(prefs: AppPreferences) {
    aeron_platform::save_preferences(&prefs);
}

/// The MCCS name of a display input source (VCP 0x60 value), e.g. "HDMI 1".
#[uniffi::export]
pub fn ddc_input_source_name(code: u8) -> String {
    aeron_protocols::ddc::input_source_name(code)
}

/// Inputs to offer when a monitor doesn't list its own.
#[uniffi::export]
pub fn ddc_common_input_sources() -> Vec<u8> {
    aeron_protocols::ddc::COMMON_INPUT_SOURCES.to_vec()
}

/// Whether to turn the built-in screen off or back on.
#[uniffi::export]
pub fn display_builtin_action(observation: ScreenObservation, auto_turn_off: bool) -> BuiltinAction {
    aeron_platform::display_policy::builtin_action(&observation, auto_turn_off)
}

/// A newly connected monitor's brightness: automation, then its saved level, then its own.
#[uniffi::export]
pub fn display_initial_brightness(automation: Option<f32>, saved: Option<f32>, native: bool, has_ddc: bool) -> InitialLevel {
    aeron_platform::display_policy::initial_brightness(automation, saved, native, has_ddc)
}

/// The level brightness automation wants now given these settings, or nil when it's off.
#[uniffi::export]
pub fn display_automation_level(prefs: AppPreferences, builtin_level: Option<f32>, minute_of_day: u16) -> Option<f32> {
    aeron_platform::display_policy::automation_level(&prefs, builtin_level, minute_of_day)
}

/// Brightness automation's next step. It acts only on a change: following the built-in screen on
/// every 1% move, the schedule at day/night transitions.
#[uniffi::export]
pub fn display_automation_step(
    prefs: AppPreferences,
    mut memory: AutomationMemory,
    builtin_level: Option<f32>,
    minute_of_day: u16,
    has_externals: bool,
) -> CoreAutomationStep {
    let level = aeron_platform::display_policy::automation_step(&prefs, &mut memory, builtin_level, minute_of_day, has_externals);
    CoreAutomationStep { level, memory }
}

/// A newly connected monitor's volume: its saved level, else its own.
#[uniffi::export]
pub fn display_initial_volume(saved: Option<f32>, has_ddc: bool) -> InitialLevel {
    aeron_platform::display_policy::initial_volume(saved, has_ddc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_version_matches_workspace() {
        assert!(!aeron_engine_version().is_empty());
    }
}
