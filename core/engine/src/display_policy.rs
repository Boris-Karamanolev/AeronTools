//! Display decisions shared by every platform: when the built-in screen goes off or on, which
//! levels a newly connected monitor gets, and what brightness automation wants.
//!
//! These are pure functions of what the platform observed. The platform makes the OS calls: the
//! Mac app watches the screens through CoreGraphics and switches the built-in one through the engine.

use aeron_protocols::models::{AppPreferences, BrightnessAutomation};

/// Whether `minute_of_day` (0..1440) is in the night window, which may wrap past midnight.
/// Equal start times mean there is no night.
pub fn is_night(minute_of_day: u16, night_start: u16, day_start: u16) -> bool {
    if night_start == day_start {
        false
    } else if night_start < day_start {
        minute_of_day >= night_start && minute_of_day < day_start
    } else {
        minute_of_day >= night_start || minute_of_day < day_start
    }
}

/// What the platform knows about the screens right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreScreenObservation"))]
pub struct ScreenObservation {
    /// The Mac has a built-in screen (a MacBook, not a Mac mini).
    pub builtin_present: bool,
    /// The built-in screen is turned off.
    pub builtin_off: bool,
    /// Real external monitors connected now: no virtual displays and no placeholder macOS adds
    /// after the last unplug.
    pub external_count: u32,
    /// The external count at the previous observation.
    pub previous_external_count: u32,
    /// A display event just reported a real external monitor being added.
    pub external_added: bool,
    /// The monitors seen while the built-in screen was on, recorded so a placeholder display can't
    /// keep it off: whether any were recorded, and whether any is still active.
    pub known_externals_recorded: bool,
    pub any_known_external_active: bool,
    /// The app's own virtual display (Wireless Display) is up. It keeps the built-in screen off on
    /// purpose.
    pub virtual_display_active: bool,
    /// A turn-off or turn-on is still settling.
    pub transitioning: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreBuiltinAction"))]
pub enum BuiltinAction {
    Keep,
    TurnOff,
    TurnOn,
}

/// When to turn the built-in screen off or back on.
///
/// - **On:** when it is off and every monitor seen while it was on is gone. Unplugging the last
///   monitor makes macOS add a placeholder display, so counting displays would keep the screen
///   off and leave the user with no screen at all.
/// - **Off:** with auto-off enabled, when the first monitor arrives or a monitor is plugged in.
pub fn builtin_action(observation: &ScreenObservation, auto_turn_off: bool) -> BuiltinAction {
    let o = observation;
    if !o.builtin_present {
        return BuiltinAction::Keep;
    }
    if o.builtin_off {
        // A switch in progress hasn't shown up yet: the panel turned on a moment ago still reads as off.
        if o.transitioning {
            return BuiltinAction::Keep;
        }
        let all_known_gone = o.known_externals_recorded && !o.any_known_external_active;
        if all_known_gone && !o.virtual_display_active {
            return BuiltinAction::TurnOn;
        }
        return BuiltinAction::Keep;
    }
    let monitor_arrived = o.previous_external_count == 0 || o.external_added;
    if auto_turn_off && !o.transitioning && o.external_count > 0 && monitor_arrived {
        return BuiltinAction::TurnOff;
    }
    BuiltinAction::Keep
}

/// Where a level for a newly connected monitor comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "CoreInitialLevel"))]
pub enum InitialLevel {
    /// Send this level to the monitor.
    Set { level: f32 },
    /// Read the monitor's own value over DDC/CI.
    ReadFromMonitor,
    /// Leave it as it is.
    Keep,
}

/// A connected monitor's brightness: what automation wants, then the level saved for it, then
/// what the monitor reports. Displays with native brightness (Apple displays) report their own.
pub fn initial_brightness(automation: Option<f32>, saved: Option<f32>, native: bool, has_ddc: bool) -> InitialLevel {
    if let Some(level) = automation {
        InitialLevel::Set { level }
    } else if native {
        InitialLevel::Keep
    } else if let Some(level) = saved {
        InitialLevel::Set { level }
    } else if has_ddc {
        InitialLevel::ReadFromMonitor
    } else {
        InitialLevel::Keep
    }
}

/// A connected monitor's volume: the saved level, else what the monitor reports. Only over DDC/CI.
pub fn initial_volume(saved: Option<f32>, has_ddc: bool) -> InitialLevel {
    match (has_ddc, saved) {
        (false, _) => InitialLevel::Keep,
        (true, Some(level)) => InitialLevel::Set { level },
        (true, None) => InitialLevel::ReadFromMonitor,
    }
}

/// The level brightness automation wants now, or None when it is off or has nothing to follow.
/// `builtin_level` is the built-in screen's brightness while it is on.
pub fn automation_level(prefs: &AppPreferences, builtin_level: Option<f32>, minute_of_day: u16) -> Option<f32> {
    match prefs.brightness_automation {
        BrightnessAutomation::Off => None,
        BrightnessAutomation::MatchMacBook => builtin_level,
        BrightnessAutomation::Schedule => Some(scheduled_level(prefs, minute_of_day)),
    }
}

fn scheduled_level(prefs: &AppPreferences, minute_of_day: u16) -> f32 {
    if is_night(minute_of_day, prefs.schedule_night_start, prefs.schedule_day_start) {
        prefs.schedule_night_brightness
    } else {
        prefs.schedule_day_brightness
    }
}

/// What automation last applied, so it only acts on a change.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record), uniffi(name = "CoreAutomationMemory"))]
pub struct AutomationMemory {
    pub last_matched: Option<f32>,
    pub last_was_night: Option<bool>,
}

/// The level to apply to every external monitor now, if any. Following the built-in screen applies
/// every change of at least 1%. The schedule acts only at day/night transitions, so a manual
/// adjustment in between sticks.
pub fn automation_step(
    prefs: &AppPreferences,
    memory: &mut AutomationMemory,
    builtin_level: Option<f32>,
    minute_of_day: u16,
    has_externals: bool,
) -> Option<f32> {
    if !has_externals {
        return None;
    }
    match prefs.brightness_automation {
        BrightnessAutomation::Off => None,
        BrightnessAutomation::MatchMacBook => {
            let level = builtin_level?;
            if memory.last_matched.is_some_and(|last| (last - level).abs() < 0.01) {
                return None;
            }
            memory.last_matched = Some(level);
            Some(level)
        }
        BrightnessAutomation::Schedule => {
            let night = is_night(minute_of_day, prefs.schedule_night_start, prefs.schedule_day_start);
            if memory.last_was_night == Some(night) {
                return None;
            }
            memory.last_was_night = Some(night);
            Some(scheduled_level(prefs, minute_of_day))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overnight_window_wraps_past_midnight() {
        let (night, day) = (21 * 60, 7 * 60);
        assert!(is_night(22 * 60, night, day));
        assert!(is_night(0, night, day));
        assert!(is_night(6 * 60 + 59, night, day));
        assert!(!is_night(7 * 60, night, day));
        assert!(!is_night(14 * 60, night, day));
        assert!(is_night(21 * 60, night, day));
    }

    #[test]
    fn same_day_window_stays_within_the_day() {
        let (night, day) = (60, 6 * 60);
        assert!(!is_night(0, night, day));
        assert!(is_night(3 * 60, night, day));
        assert!(!is_night(6 * 60, night, day));
        assert!(!is_night(23 * 60, night, day));
        assert!(!is_night(12 * 60, 9 * 60, 9 * 60));
    }

    fn observed(builtin_off: bool) -> ScreenObservation {
        ScreenObservation { builtin_present: true, builtin_off, ..Default::default() }
    }

    #[test]
    fn turns_the_screen_off_when_a_monitor_arrives() {
        let first = ScreenObservation { external_count: 1, ..observed(false) };
        assert_eq!(builtin_action(&first, true), BuiltinAction::TurnOff);
        assert_eq!(builtin_action(&first, false), BuiltinAction::Keep);
        let second = ScreenObservation { external_count: 2, previous_external_count: 1, external_added: true, ..observed(false) };
        assert_eq!(builtin_action(&second, true), BuiltinAction::TurnOff);
        let unchanged = ScreenObservation { external_count: 1, previous_external_count: 1, ..observed(false) };
        assert_eq!(builtin_action(&unchanged, true), BuiltinAction::Keep);
        let settling = ScreenObservation { transitioning: true, ..first };
        assert_eq!(builtin_action(&settling, true), BuiltinAction::Keep);
        let no_panel = ScreenObservation { builtin_present: false, ..first };
        assert_eq!(builtin_action(&no_panel, true), BuiltinAction::Keep);
    }

    #[test]
    fn turns_the_screen_back_on_once_every_known_monitor_is_gone() {
        // A placeholder display still counts as one external.
        let gone = ScreenObservation { external_count: 1, known_externals_recorded: true, ..observed(true) };
        assert_eq!(builtin_action(&gone, true), BuiltinAction::TurnOn);
        let still_there = ScreenObservation { any_known_external_active: true, ..gone };
        assert_eq!(builtin_action(&still_there, true), BuiltinAction::Keep);
        let streaming = ScreenObservation { virtual_display_active: true, ..gone };
        assert_eq!(builtin_action(&streaming, true), BuiltinAction::Keep);
        // Nothing recorded yet (e.g. right after launch): don't guess.
        assert_eq!(builtin_action(&observed(true), true), BuiltinAction::Keep);
    }

    #[test]
    fn does_not_ask_again_while_a_switch_is_settling() {
        // Turned on a moment ago, the panel still reads as off: asking to turn it on again looped forever.
        let settling = ScreenObservation {
            external_count: 1,
            known_externals_recorded: true,
            transitioning: true,
            ..observed(true)
        };
        assert_eq!(builtin_action(&settling, true), BuiltinAction::Keep);
    }

    #[test]
    fn picks_initial_levels() {
        assert_eq!(initial_brightness(Some(0.3), Some(0.8), false, true), InitialLevel::Set { level: 0.3 });
        assert_eq!(initial_brightness(None, Some(0.8), false, true), InitialLevel::Set { level: 0.8 });
        assert_eq!(initial_brightness(None, Some(0.8), true, false), InitialLevel::Keep);
        assert_eq!(initial_brightness(None, None, false, true), InitialLevel::ReadFromMonitor);
        assert_eq!(initial_brightness(None, None, false, false), InitialLevel::Keep);
        assert_eq!(initial_volume(Some(0.4), true), InitialLevel::Set { level: 0.4 });
        assert_eq!(initial_volume(None, true), InitialLevel::ReadFromMonitor);
        assert_eq!(initial_volume(Some(0.4), false), InitialLevel::Keep);
    }

    #[test]
    fn automation_acts_only_on_change() {
        let mut prefs = AppPreferences {
            brightness_automation: BrightnessAutomation::MatchMacBook,
            ..Default::default()
        };
        let mut memory = AutomationMemory::default();
        assert_eq!(automation_step(&prefs, &mut memory, Some(0.5), 0, true), Some(0.5));
        assert_eq!(automation_step(&prefs, &mut memory, Some(0.505), 0, true), None);
        assert_eq!(automation_step(&prefs, &mut memory, Some(0.6), 0, true), Some(0.6));
        assert_eq!(automation_step(&prefs, &mut memory, Some(0.9), 0, false), None);

        prefs.brightness_automation = BrightnessAutomation::Schedule;
        prefs.schedule_night_start = 21 * 60;
        prefs.schedule_day_start = 7 * 60;
        prefs.schedule_day_brightness = 0.8;
        prefs.schedule_night_brightness = 0.2;
        let mut memory = AutomationMemory::default();
        assert_eq!(automation_step(&prefs, &mut memory, None, 12 * 60, true), Some(0.8));
        assert_eq!(automation_step(&prefs, &mut memory, None, 13 * 60, true), None);
        assert_eq!(automation_step(&prefs, &mut memory, None, 22 * 60, true), Some(0.2));
        assert_eq!(automation_level(&prefs, None, 22 * 60), Some(0.2));

        prefs.brightness_automation = BrightnessAutomation::Off;
        assert_eq!(automation_level(&prefs, Some(0.5), 0), None);
    }
}
