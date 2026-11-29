//! Decides whether the system is kept awake: by hand (optionally until a set time) or by a rule.
//! The engine applies the result through the platform backend. Rules are Mac-only
//! (`PlatformCapabilities::supports_caffeine_rules`), and the Mac app reports the facts they
//! need, since it owns display state and Wireless Display.

use aeron_protocols::models::{AppPreferences, CaffeineState};

/// Facts the keep-awake rules depend on, as last reported by the app.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeepAwakeConditions {
    pub external_display_connected: bool,
    pub on_power_adapter: bool,
    pub wireless_display_streaming: bool,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct KeepAwake {
    manual: bool,
    ends_at_ms: Option<u64>,
    conditions: KeepAwakeConditions,
}

impl KeepAwake {
    /// Turns manual keep-awake on, until turned off or for `duration_seconds`.
    pub(crate) fn start(&mut self, now_ms: u64, duration_seconds: Option<u64>) {
        self.manual = true;
        self.ends_at_ms = duration_seconds.map(|secs| now_ms.saturating_add(secs.saturating_mul(1000)));
    }

    pub(crate) fn stop(&mut self) {
        self.manual = false;
        self.ends_at_ms = None;
    }

    pub(crate) fn is_manual(&self) -> bool {
        self.manual
    }

    pub(crate) fn set_conditions(&mut self, conditions: KeepAwakeConditions) {
        self.conditions = conditions;
    }

    /// When the timed keep-awake ends, if one is running.
    pub(crate) fn deadline_ms(&self) -> Option<u64> {
        self.manual.then_some(self.ends_at_ms).flatten()
    }

    /// The state right now. Ends a timed keep-awake whose time is up.
    pub(crate) fn evaluate(&mut self, prefs: &AppPreferences, rules_supported: bool, now_ms: u64) -> CaffeineState {
        if self.deadline_ms().is_some_and(|end| now_ms >= end) {
            self.stop();
        }
        let c = self.conditions;
        let is_automatic = rules_supported
            && ((prefs.caffeine_with_external_display && c.external_display_connected)
                || (prefs.caffeine_on_power_adapter && c.on_power_adapter)
                || (prefs.caffeine_while_streaming && c.wireless_display_streaming));
        CaffeineState {
            is_active: self.manual || is_automatic,
            ends_at_ms: self.deadline_ms(),
            is_automatic,
            is_manual: self.manual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs() -> AppPreferences {
        AppPreferences {
            caffeine_with_external_display: true,
            caffeine_on_power_adapter: false,
            caffeine_while_streaming: true,
            ..AppPreferences::default()
        }
    }

    #[test]
    fn manual_keep_awake_runs_until_stopped() {
        let mut keep = KeepAwake::default();
        keep.start(1_000, None);
        let state = keep.evaluate(&prefs(), true, 10_000_000);
        assert!(state.is_active && state.is_manual && !state.is_automatic);
        assert_eq!(state.ends_at_ms, None);
        keep.stop();
        assert!(!keep.evaluate(&prefs(), true, 10_000_000).is_active);
    }

    #[test]
    fn timed_keep_awake_ends_on_time() {
        let mut keep = KeepAwake::default();
        keep.start(1_000, Some(60));
        assert_eq!(keep.deadline_ms(), Some(61_000));
        let before = keep.evaluate(&prefs(), true, 60_999);
        assert!(before.is_active);
        assert_eq!(before.ends_at_ms, Some(61_000));
        let after = keep.evaluate(&prefs(), true, 61_000);
        assert!(!after.is_active && !after.is_manual);
        assert_eq!(after.ends_at_ms, None);
        assert_eq!(keep.deadline_ms(), None);
    }

    #[test]
    fn rules_follow_their_preference_and_fact() {
        let mut keep = KeepAwake::default();
        keep.set_conditions(KeepAwakeConditions {
            external_display_connected: true,
            ..Default::default()
        });
        let state = keep.evaluate(&prefs(), true, 0);
        assert!(state.is_active && state.is_automatic && !state.is_manual);

        // The power adapter rule is off in these preferences.
        keep.set_conditions(KeepAwakeConditions {
            on_power_adapter: true,
            ..Default::default()
        });
        assert!(!keep.evaluate(&prefs(), true, 0).is_active);

        keep.set_conditions(KeepAwakeConditions {
            wireless_display_streaming: true,
            ..Default::default()
        });
        assert!(keep.evaluate(&prefs(), true, 0).is_automatic);
    }

    #[test]
    fn rules_do_nothing_where_unsupported() {
        let mut keep = KeepAwake::default();
        keep.set_conditions(KeepAwakeConditions {
            external_display_connected: true,
            on_power_adapter: true,
            wireless_display_streaming: true,
        });
        let state = keep.evaluate(&prefs(), false, 0);
        assert!(!state.is_active && !state.is_automatic);
    }

    #[test]
    fn a_rule_keeps_the_mac_awake_after_a_timer_ends() {
        let mut keep = KeepAwake::default();
        keep.set_conditions(KeepAwakeConditions {
            external_display_connected: true,
            ..Default::default()
        });
        keep.start(0, Some(1));
        let state = keep.evaluate(&prefs(), true, 5_000);
        assert!(state.is_active && state.is_automatic && !state.is_manual);
    }
}
