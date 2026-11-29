//! `AeronCore` keep-awake (caffeine): manual on/off and timers, the rule conditions, and applying
//! the result through the backend.

use std::time::{SystemTime, UNIX_EPOCH};

use aeron_protocols::models::{AppSnapshot, CaffeineState, PlatformCapabilities};
use tracing::warn;

use super::{AeronCore, InnerState};
use crate::keep_awake::KeepAwakeConditions;

impl AeronCore {
    pub fn set_caffeine(
        &self,
        active: bool,
        duration_seconds: Option<u64>,
    ) -> Result<AppSnapshot, String> {
        self.set_keep_awake(active, duration_seconds)?;
        Ok(self.snapshot())
    }

    /// Turns manual keep-awake on or off; a rule that applies keeps it on.
    pub fn toggle_caffeine(&self) -> Result<AppSnapshot, String> {
        self.toggle_keep_awake()?;
        Ok(self.snapshot())
    }

    /// Keep-awake state, without the cost of a full snapshot. Ends a timer whose time is up.
    pub fn keep_awake_state(&self) -> CaffeineState {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let _ = Self::apply_keep_awake(&mut guard);
        guard.caffeine.clone()
    }

    /// Manual keep-awake: on until turned off, or for `duration_seconds`.
    pub fn set_keep_awake(&self, active: bool, duration_seconds: Option<u64>) -> Result<CaffeineState, String> {
        let state = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            let previous = guard.keep_awake.clone();
            if active {
                guard.keep_awake.start(now_ms(), duration_seconds);
            } else {
                guard.keep_awake.stop();
            }
            Self::apply_keep_awake(&mut guard).inspect_err(|_| guard.keep_awake = previous)?
        };
        // A timer ends on the watcher thread, which sleeps until then.
        self.nudge_watcher();
        Ok(state)
    }

    pub fn toggle_keep_awake(&self) -> Result<CaffeineState, String> {
        let manual = self.inner.lock().expect("AeronCore mutex poisoned").keep_awake.is_manual();
        self.set_keep_awake(!manual, None)
    }

    /// The facts the keep-awake rules need, reported by the app whenever one changes.
    pub fn set_keep_awake_conditions(&self, conditions: KeepAwakeConditions) -> Result<CaffeineState, String> {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        guard.keep_awake.set_conditions(conditions);
        Self::apply_keep_awake(&mut guard)
    }

    /// Works out what keep-awake should be now and holds or releases it through the backend.
    /// On failure the last applied state stays, and the next call tries again.
    pub(crate) fn apply_keep_awake(guard: &mut InnerState) -> Result<CaffeineState, String> {
        let rules = PlatformCapabilities::current().supports_caffeine_rules;
        let state = guard.keep_awake.evaluate(&guard.preferences, rules, now_ms());
        if state.is_active != guard.caffeine.is_active {
            if let Err(err) = guard.backend.set_caffeine_active(state.is_active) {
                warn!("Failed to change keep-awake: {err}");
                return Err(err);
            }
        }
        guard.caffeine = state.clone();
        Ok(state)
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
