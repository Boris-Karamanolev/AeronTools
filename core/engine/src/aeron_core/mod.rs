//! `AeronCore`, the engine both apps share: its state, construction, snapshots, telemetry,
//! preferences and shutdown. Its other methods are split by area: `displays`, `caffeine`
//! (keep-awake), `accessories`, `game_mode` and `alerts`.

mod accessories;
mod alerts;
mod caffeine;
mod displays;
mod game_mode;

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use aeron_protocols::models::{
    AppPreferences, AppSnapshot, CaffeineState, GameModeState, PlatformCapabilities,
    ThermalSnapshot, WattageSnapshot,
};

use crate::accessories_cell::AccessoriesCell;
use crate::battery_alerts;
use crate::hid_devices::HidManager;
use crate::keep_awake::KeepAwake;
use crate::preferences::{self, load_preferences, save_preferences, PrefsSaveState};
use crate::watcher::{self, WatchWake};
use crate::PlatformBackend;
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
use crate::fallback;
#[cfg(target_os = "linux")]
use crate::linux;
#[cfg(target_os = "macos")]
use crate::macos;
#[cfg(target_os = "windows")]
use crate::windows;

pub(crate) use caffeine::now_ms;

const TELEMETRY_CACHE_TTL: Duration = Duration::from_millis(1500);

fn create_platform_backend() -> Box<dyn PlatformBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacosBackend::new())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux::LinuxBackend::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(windows::WindowsBackend::new())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Box::new(fallback::FallbackBackend::new())
    }
}

pub(crate) struct InnerState {
    pub(crate) backend: Box<dyn PlatformBackend>,
    /// What keep-awake should be. `caffeine` is what was last applied through the backend.
    pub(crate) keep_awake: KeepAwake,
    pub(crate) caffeine: CaffeineState,
    pub(crate) preferences: AppPreferences,
    pub(crate) cached_telemetry: Option<(Instant, WattageSnapshot, ThermalSnapshot)>,
    /// Reading Game Mode runs a helper process (gamepolicyctl, reg, gamemoded) on every platform.
    pub(crate) cached_game_mode: Option<(Instant, GameModeState)>,
    /// The menu-bar app keeps brightness schedules and auto-off.
    /// The engine still performs the DDC write when asked, and does not toggle the panel itself.
    pub(crate) drive_display_policy: bool,
}

/// Thread-safe application core shared by both the Tauri desktop app and `aeron-daemon`.
///
/// `hid` and `hid_snapshot` live behind separate locks from `inner` so slow 300ms USB/HID
/// accessory scans NEVER stall display brightness/volume slider drags.
#[derive(Clone)]
pub struct AeronCore {
    pub(crate) inner: Arc<Mutex<InnerState>>,
    pub(crate) hid: Arc<Mutex<HidManager>>,
    pub(crate) hid_snapshot: Arc<AccessoriesCell>,
    pub(crate) prefs_saver: Arc<(Mutex<PrefsSaveState>, Condvar)>,
    /// Wakes the hardware watcher so HID probes stay on the thread that created the IOHIDManager.
    pub(crate) watch: Arc<(Mutex<WatchWake>, Condvar)>,
    /// Which accessories were already warned about this discharge.
    pub(crate) battery_alerts: Arc<Mutex<battery_alerts::BatteryAlerts>>,
}

impl Default for AeronCore {
    fn default() -> Self {
        Self::new()
    }
}

impl AeronCore {
    pub fn new() -> Self {
        Self::build(true)
    }

    /// Menu-bar process. HID input runs here. Display policy stays in Swift.
    pub fn for_menu_bar() -> Self {
        Self::build(false)
    }

    fn build(drive_display_policy: bool) -> Self {
        let mut backend = create_platform_backend();
        let mut hid_mgr = HidManager::new();
        let (razer_ports, satechi_ports) = backend.read_dock_layouts();
        hid_mgr.set_dock_layouts(razer_ports, satechi_ports);
        // HID enumeration is started on the watcher thread. Doing it here would
        // pin IOHIDManager to this thread and crash the next scan.
        let initial_hid_snapshot = hid_mgr.snapshot();

        let preferences = load_preferences();
        if drive_display_policy && preferences.auto_turn_off_builtin {
            backend.apply_auto_turn_off_preference(true);
        }

        let inner = Arc::new(Mutex::new(InnerState {
            backend,
            keep_awake: KeepAwake::default(),
            caffeine: CaffeineState {
                is_active: false,
                ends_at_ms: None,
                is_automatic: false,
                is_manual: false,
            },
            preferences,
            cached_telemetry: None,
            cached_game_mode: None,
            drive_display_policy,
        }));
        let hid = Arc::new(Mutex::new(hid_mgr));
        let hid_snapshot = Arc::new(AccessoriesCell::new(initial_hid_snapshot));

        let prefs_saver = preferences::start_saver();
        let watch = watcher::start(&inner, &hid, &hid_snapshot, drive_display_policy);

        Self {
            inner,
            hid,
            hid_snapshot,
            prefs_saver,
            watch,
            battery_alerts: Arc::default(),
        }
    }

    /// Same watcher refresh as a manual rescan. Called when the Mac wakes.
    pub fn system_did_wake(&self) {
        self.request_hid_refresh(true);
    }

    fn schedule_preferences_save(&self, prefs: AppPreferences) {
        let (lock, cvar) = &*self.prefs_saver;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = Some(prefs);
            guard.last_change = Instant::now();
            cvar.notify_one();
        }
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let _ = Self::apply_keep_awake(&mut guard);

        let displays = guard.backend.displays();
        let builtin_display = guard.backend.builtin_display_state();
        let game_mode = Self::game_mode(&mut guard);

        let (wattage, thermals) = Self::read_telemetry(&mut guard);

        let platform = guard.backend.platform_name().to_string();
        let is_steamos = guard.backend.is_steamos();
        let caffeine = guard.caffeine.clone();
        let preferences = guard.preferences.clone();
        drop(guard);

        let accessories = self.hid_snapshot.get();

        AppSnapshot {
            platform,
            is_steamos,
            displays,
            builtin_display,
            accessories,
            wattage,
            thermals,
            caffeine,
            game_mode,
            preferences,
            capabilities: PlatformCapabilities::current(),
        }
    }

    pub fn refresh_all(&self) -> AppSnapshot {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.refresh_displays();
            guard.cached_telemetry = None;
        }
        self.request_hid_refresh(false);
        self.snapshot()
    }

    /// The saved preferences, without the cost of a full snapshot.
    pub fn preferences(&self) -> AppPreferences {
        self.inner.lock().expect("AeronCore mutex poisoned").preferences.clone()
    }

    /// Replaces the preferences and saves them at once.
    pub fn update_preferences(&self, prefs: AppPreferences) -> AppSnapshot {
        self.apply_preferences(prefs.clone());
        save_preferences(&prefs);
        self.snapshot()
    }

    /// Replaces the preferences without building a snapshot. The file is written shortly after,
    /// so a slider dragged through many values writes once.
    pub fn set_preferences(&self, prefs: AppPreferences) {
        self.apply_preferences(prefs.clone());
        self.schedule_preferences_save(prefs);
    }

    fn apply_preferences(&self, prefs: AppPreferences) {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let prev_auto = guard.preferences.auto_turn_off_builtin;
        let next_auto = prefs.auto_turn_off_builtin;
        guard.preferences = prefs;
        if prev_auto != next_auto && guard.drive_display_policy {
            guard.backend.apply_auto_turn_off_preference(next_auto);
        }
        // A keep-awake rule may have been turned on or off.
        let _ = Self::apply_keep_awake(&mut guard);
    }

    pub fn prepare_for_termination(&self) {
        {
            let (lock, cvar) = &*self.watch;
            if let Ok(mut guard) = lock.lock() {
                guard.shutdown = true;
                cvar.notify_all();
            }
        }
        self.hid_snapshot.bump();
        // Flush any pending debounced preferences to disk immediately
        let (lock, cvar) = &*self.prefs_saver;
        if let Ok(mut guard) = lock.lock() {
            if let Some(prefs) = guard.pending.take() {
                save_preferences(&prefs);
            }
            guard.shutdown = true;
            cvar.notify_all();
        }
        if let Ok(mut hid) = self.hid.lock() {
            hid.shutdown();
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.drive_display_policy && guard.backend.builtin_display_state().is_turned_off {
                let _ = guard.backend.set_builtin_display_enabled(true);
            }
            guard.keep_awake = KeepAwake::default();
            if guard.caffeine.is_active {
                let _ = guard.backend.set_caffeine_active(false);
                guard.caffeine.is_active = false;
            }
        }
    }

    /// Power and temperatures, read at most once per `TELEMETRY_CACHE_TTL`. A UI that only shows
    /// sensors calls this instead of `snapshot`, which also reads displays and Game Mode.
    pub fn telemetry(&self) -> (WattageSnapshot, ThermalSnapshot) {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        Self::read_telemetry(&mut guard)
    }

    fn read_telemetry(guard: &mut InnerState) -> (WattageSnapshot, ThermalSnapshot) {
        match &guard.cached_telemetry {
            Some((at, w, t)) if at.elapsed() < TELEMETRY_CACHE_TTL => (w.clone(), t.clone()),
            _ => {
                let w = guard.backend.read_wattage();
                let t = guard.backend.read_thermals();
                guard.cached_telemetry = Some((Instant::now(), w.clone(), t.clone()));
                (w, t)
            }
        }
    }
}
