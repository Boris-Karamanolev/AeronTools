//! The free `#[uniffi::export]` functions: version and preference helpers, DDC input source
//! names, and the display policy decisions. None of them touches hardware.

use aeron_protocols::models::AppPreferences;

use crate::{
    CoreAppPreferences, CoreAutomationMemory, CoreAutomationStep, CoreBuiltinAction,
    CoreInitialLevel, CoreScreenObservation,
};

// MARK: - Free helpers (no hardware side-effects; ideal for version checks & tests)

#[uniffi::export]
pub fn aeron_engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[uniffi::export]
pub fn aeron_default_preferences() -> CoreAppPreferences {
    AppPreferences::default().into()
}

/// The saved preferences, read from disk without starting an engine. The app reads them at
/// launch, before the engine (which opens HID devices) is up.
#[uniffi::export]
pub fn aeron_load_preferences() -> CoreAppPreferences {
    aeron_platform::load_preferences().into()
}

/// Writes the preferences file at once, without an engine. Once an engine runs, change
/// preferences through `AeronEngine::set_preferences` so its copy stays current.
#[uniffi::export]
pub fn aeron_save_preferences(prefs: CoreAppPreferences) {
    aeron_platform::save_preferences(&prefs.into());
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
pub fn display_builtin_action(observation: CoreScreenObservation, auto_turn_off: bool) -> CoreBuiltinAction {
    use aeron_platform::display_policy::{builtin_action, BuiltinAction, ScreenObservation};
    let o = observation;
    let decided = builtin_action(
        &ScreenObservation {
            builtin_present: o.builtin_present,
            builtin_off: o.builtin_off,
            external_count: o.external_count as usize,
            previous_external_count: o.previous_external_count as usize,
            external_added: o.external_added,
            known_externals_recorded: o.known_externals_recorded,
            any_known_external_active: o.any_known_external_active,
            virtual_display_active: o.virtual_display_active,
            transitioning: o.transitioning,
        },
        auto_turn_off,
    );
    match decided {
        BuiltinAction::Keep => CoreBuiltinAction::Keep,
        BuiltinAction::TurnOff => CoreBuiltinAction::TurnOff,
        BuiltinAction::TurnOn => CoreBuiltinAction::TurnOn,
    }
}

/// A newly connected monitor's brightness: automation, then its saved level, then its own.
#[uniffi::export]
pub fn display_initial_brightness(automation: Option<f32>, saved: Option<f32>, native: bool, has_ddc: bool) -> CoreInitialLevel {
    aeron_platform::display_policy::initial_brightness(automation, saved, native, has_ddc).into()
}

/// The level brightness automation wants now given these settings, or nil when it's off.
#[uniffi::export]
pub fn display_automation_level(prefs: CoreAppPreferences, builtin_level: Option<f32>, minute_of_day: u16) -> Option<f32> {
    aeron_platform::display_policy::automation_level(&prefs.into(), builtin_level, minute_of_day)
}

/// Brightness automation's next step. It acts only on a change: following the built-in screen on
/// every 1% move, the schedule at day/night transitions.
#[uniffi::export]
pub fn display_automation_step(
    prefs: CoreAppPreferences,
    memory: CoreAutomationMemory,
    builtin_level: Option<f32>,
    minute_of_day: u16,
    has_externals: bool,
) -> CoreAutomationStep {
    let mut kept = aeron_platform::display_policy::AutomationMemory {
        last_matched: memory.last_matched,
        last_was_night: memory.last_was_night,
    };
    let level = aeron_platform::display_policy::automation_step(&prefs.into(), &mut kept, builtin_level, minute_of_day, has_externals);
    CoreAutomationStep {
        level,
        memory: CoreAutomationMemory { last_matched: kept.last_matched, last_was_night: kept.last_was_night },
    }
}

/// A newly connected monitor's volume: its saved level, else its own.
#[uniffi::export]
pub fn display_initial_volume(saved: Option<f32>, has_ddc: bool) -> CoreInitialLevel {
    aeron_platform::display_policy::initial_volume(saved, has_ddc).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_version_matches_workspace() {
        assert!(!aeron_engine_version().is_empty());
    }
}
