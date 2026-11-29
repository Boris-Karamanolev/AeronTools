//! The `AeronEngine` object Swift holds: construction, snapshots, displays, Game Mode and
//! preferences. Keep-awake and accessory methods are in `keep_awake` and `accessories`.

mod accessories;
mod keep_awake;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use aeron_platform::AeronCore;

use crate::{
    AeronEngineError, CoreAccessoriesSnapshot, CoreAppPreferences, CoreAppSnapshot, CoreBuiltinDisplayState,
    CoreCaffeineState, CoreGameModePolicy, CoreGameModeState, CoreLowBatteryAlert, CoreTelemetry,
    CoreVcpValue, EXPORTED_HOST_ACTION, KEEP_HOST_ACTION_EXPORT,
};

/// Thread-safe UniFFI wrapper around `aeron_platform::AeronCore`.
#[derive(uniffi::Object)]
pub struct AeronEngine {
    core: AeronCore,
}

#[uniffi::export]
impl AeronEngine {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        EXPORTED_HOST_ACTION.store(KEEP_HOST_ACTION_EXPORT as *mut (), Ordering::Relaxed);
        Arc::new(Self {
            core: AeronCore::for_menu_bar(),
        })
    }

    pub fn snapshot(&self) -> CoreAppSnapshot {
        self.core.snapshot().into()
    }

    /// Accessory state only. `snapshot` also reads displays and sensors.
    /// Power and temperatures only, for the sensor cards and menu bar stats.
    pub fn telemetry(&self) -> CoreTelemetry {
        let (wattage, thermals) = self.core.telemetry();
        CoreTelemetry {
            wattage: wattage.into(),
            thermals: thermals.into(),
        }
    }

    pub fn accessories_snapshot(&self) -> CoreAccessoriesSnapshot {
        self.core.accessories_snapshot().into()
    }

    /// Blocks until accessory state is newer than version `seen` and returns the new version.
    /// Pass 0 for the current version at once. Call it on a dedicated thread, never the main one.
    pub fn wait_for_accessories_change(&self, seen: u64) -> u64 {
        self.core.wait_for_accessories_change(seen)
    }

    pub fn snapshot_json(&self) -> Result<String, AeronEngineError> {
        serde_json::to_string(&self.core.snapshot())
            .map_err(|err| AeronEngineError::OperationFailed {
                message: err.to_string(),
            })
    }

    pub fn refresh_all(&self) -> CoreAppSnapshot {
        self.core.refresh_all().into()
    }

    pub fn refresh_accessories_and_docks(&self) {
        self.core.refresh_accessories_and_docks();
    }

    pub fn system_did_wake(&self) {
        self.core.system_did_wake();
    }

    pub fn set_display_brightness(
        &self,
        display_id: String,
        level: f32,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_brightness(&display_id, level)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn step_all_brightness(&self, delta: f32) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .step_all_brightness(delta)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_volume(
        &self,
        display_id: String,
        level: f32,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_volume(&display_id, level)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_muted(
        &self,
        display_id: String,
        muted: bool,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_muted(&display_id, muted)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_display_input(
        &self,
        display_id: String,
        input_code: u8,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_display_input(&display_id, input_code)
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Turns the built-in screen off (only with an external monitor active) or back on. Quick: it
    /// doesn't refresh the displays, so it can run on the main thread.
    pub fn switch_builtin_display(&self, enabled: bool) -> Result<CoreBuiltinDisplayState, AeronEngineError> {
        self.core
            .switch_builtin_display(enabled)
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Whether there is a built-in screen, whether it's off, and whether it can be turned off.
    pub fn builtin_display_state(&self) -> CoreBuiltinDisplayState {
        self.core.builtin_display_state().into()
    }

    pub fn set_builtin_display_enabled(
        &self,
        enabled: bool,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_builtin_display_enabled(enabled)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_builtin_display(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_builtin_display()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_caffeine(
        &self,
        active: bool,
        duration_seconds: Option<u64>,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_caffeine(active, duration_seconds)
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_caffeine(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_caffeine()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn set_game_mode_policy(
        &self,
        policy: CoreGameModePolicy,
    ) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .set_game_mode_policy(policy.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    /// Whether the display answers DDC/CI. Blocks briefly; call off the main thread.
    pub fn display_has_ddc(&self, display_id: String) -> bool {
        self.core.display_has_ddc(&display_id)
    }

    /// Reads one DDC/CI value. Blocks for tens of milliseconds; call off the main thread.
    pub fn read_display_vcp(&self, display_id: String, vcp: u8) -> Option<CoreVcpValue> {
        self.core
            .read_display_vcp(&display_id, vcp)
            .map(|value| CoreVcpValue { current: value.current, max: value.max })
    }

    /// The inputs the display lists. Takes a few seconds; call off the main thread and cache it.
    pub fn display_input_sources(&self, display_id: String) -> Option<Vec<u8>> {
        self.core.display_input_sources(&display_id)
    }

    /// Low-battery notifications due now. Call after each accessories change and show them.
    pub fn take_low_battery_alerts(&self) -> Vec<CoreLowBatteryAlert> {
        self.core
            .take_low_battery_alerts()
            .into_iter()
            .map(|alert| CoreLowBatteryAlert {
                id: alert.id.to_string(),
                title: alert.title(),
                body: alert.body(),
            })
            .collect()
    }

    /// Game Mode alone, without a full snapshot. `refresh` skips the short cache.
    pub fn game_mode(&self, refresh: bool) -> CoreGameModeState {
        self.core.game_mode_state(refresh).into()
    }

    pub fn set_game_mode(&self, policy: CoreGameModePolicy) -> Result<CoreGameModeState, AeronEngineError> {
        self.core
            .set_game_mode(policy.into())
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn toggle_game_mode_forced(&self) -> Result<CoreAppSnapshot, AeronEngineError> {
        self.core
            .toggle_game_mode_forced()
            .map(Into::into)
            .map_err(Into::into)
    }

    pub fn update_preferences(&self, prefs: CoreAppPreferences) -> CoreAppSnapshot {
        self.core.update_preferences(prefs.into()).into()
    }

    pub fn preferences(&self) -> CoreAppPreferences {
        self.core.preferences().into()
    }

    /// Replaces the preferences and returns the keep-awake state they lead to. The file is
    /// written shortly after, so a dragged slider writes once.
    pub fn set_preferences(&self, prefs: CoreAppPreferences) -> CoreCaffeineState {
        self.core.set_preferences(prefs.into());
        self.core.keep_awake_state().into()
    }

    pub fn prepare_for_termination(&self) {
        self.core.prepare_for_termination();
    }
}
