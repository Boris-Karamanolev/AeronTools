//! The `AeronEngine` object Swift holds: construction, telemetry, displays, Game Mode and
//! preferences. Keep-awake and accessory methods are in `keep_awake` and `accessories`.

mod accessories;
mod keep_awake;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use aeron_platform::AeronCore;

use aeron_protocols::ddc::VcpValue;
use aeron_protocols::models::{AccessoriesSnapshot, AppPreferences, BuiltinDisplayState, CaffeineState, GameModePolicy, GameModeState};

use crate::{
    AeronEngineError, CoreLowBatteryAlert, CoreTelemetry, EXPORTED_HOST_ACTION, KEEP_HOST_ACTION_EXPORT,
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
        start_file_log();
        EXPORTED_HOST_ACTION.store(KEEP_HOST_ACTION_EXPORT as *mut (), Ordering::Relaxed);
        Arc::new(Self {
            core: AeronCore::for_menu_bar(),
        })
    }

    /// Power and temperatures only, for the sensor cards and menu bar stats.
    pub fn telemetry(&self) -> CoreTelemetry {
        let (wattage, thermals) = self.core.telemetry();
        CoreTelemetry { wattage, thermals }
    }

    /// Accessory state: a cheap read of what the hardware watcher last published.
    pub fn accessories_snapshot(&self) -> AccessoriesSnapshot {
        self.core.accessories_snapshot()
    }

    /// Blocks until accessory state is newer than version `seen` and returns the new version.
    /// Pass 0 for the current version at once. Call it on a dedicated thread, never the main one.
    pub fn wait_for_accessories_change(&self, seen: u64) -> u64 {
        self.core.wait_for_accessories_change(seen)
    }

    pub fn refresh_accessories_and_docks(&self) {
        self.core.refresh_accessories_and_docks();
    }

    pub fn system_did_wake(&self) {
        self.core.system_did_wake();
    }

    // The display setters queue a DDC/CI write and return at once.

    pub fn set_display_brightness(&self, display_id: String, level: f32) {
        self.core.set_display_brightness(&display_id, level);
    }

    pub fn set_display_volume(&self, display_id: String, level: f32) {
        self.core.set_display_volume(&display_id, level);
    }

    pub fn set_display_muted(&self, display_id: String, muted: bool) {
        self.core.set_display_muted(&display_id, muted);
    }

    pub fn set_display_input(&self, display_id: String, input_code: u8) {
        self.core.set_display_input(&display_id, input_code);
    }

    /// Turns the built-in screen off (only with an external monitor active) or back on. Quick: it
    /// doesn't refresh the displays, so it can run on the main thread.
    pub fn switch_builtin_display(&self, enabled: bool) -> Result<BuiltinDisplayState, AeronEngineError> {
        self.core
            .switch_builtin_display(enabled)
            .map_err(Into::into)
    }

    /// Whether there is a built-in screen, whether it's off, and whether it can be turned off.
    pub fn builtin_display_state(&self) -> BuiltinDisplayState {
        self.core.builtin_display_state()
    }

    /// Whether the display answers DDC/CI. Blocks briefly; call off the main thread.
    pub fn display_has_ddc(&self, display_id: String) -> bool {
        self.core.display_has_ddc(&display_id)
    }

    /// Reads one DDC/CI value. Blocks for tens of milliseconds; call off the main thread. Level
    /// writes are scaled to the maximum read here, so read a level before setting it where possible.
    pub fn read_display_vcp(&self, display_id: String, vcp: u8) -> Option<VcpValue> {
        self.core.read_display_vcp(&display_id, vcp)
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

    /// Game Mode state. `refresh` skips the short cache.
    pub fn game_mode(&self, refresh: bool) -> GameModeState {
        self.core.game_mode_state(refresh)
    }

    pub fn set_game_mode(&self, policy: GameModePolicy) -> Result<GameModeState, AeronEngineError> {
        self.core
            .set_game_mode(policy)
            .map_err(Into::into)
    }

    /// Replaces the preferences and returns the keep-awake state they lead to. The file is
    /// written shortly after, so a dragged slider writes once.
    pub fn set_preferences(&self, prefs: AppPreferences) -> CaffeineState {
        self.core.set_preferences(prefs);
        self.core.keep_awake_state()
    }

    pub fn prepare_for_termination(&self) {
        self.core.prepare_for_termination();
    }
}

/// For diagnosing device behaviour on a user's machine: with `AERON_LOG_FILE` set at launch (for
/// example `open --env AERON_LOG_FILE=/tmp/aeron.log "/Applications/Aeron Tools.app"`), the
/// engine writes its log to that file. `AERON_LOG` sets the filter; the default is the engine's
/// debug output. Off otherwise.
fn start_file_log() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let Ok(path) = std::env::var("AERON_LOG_FILE") else {
            return;
        };
        let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else {
            return;
        };
        let filter = tracing_subscriber::EnvFilter::try_from_env("AERON_LOG")
            .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("aeron_platform=debug"));
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(std::sync::Mutex::new(file))
            .try_init();
    });
}

