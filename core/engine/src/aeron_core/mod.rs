//! `AeronCore`, the engine both apps share: its state, construction, snapshots, telemetry,
//! preferences and shutdown. Its other methods are split by area: `displays`, `caffeine`
//! (keep-awake), `accessories`, `game_mode` and `alerts`.

mod accessories;
mod alerts;
mod caffeine;
mod displays;
mod game_mode;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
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
use crate::preferences::{self, PrefsSaveState};
use crate::watcher::{self, WatchWake};
use crate::PlatformBackend;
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
}

pub(crate) struct InnerState {
    pub(crate) backend: Box<dyn PlatformBackend>,
    /// What keep-awake should be. `caffeine` is what was last applied through the backend.
    pub(crate) keep_awake: KeepAwake,
    pub(crate) caffeine: CaffeineState,
    pub(crate) preferences: AppPreferences,
    pub(crate) cached_telemetry: Option<(Instant, WattageSnapshot, ThermalSnapshot)>,
    /// Reading Game Mode runs a helper process (gamepolicyctl) on macOS.
    pub(crate) cached_game_mode: Option<(Instant, GameModeState)>,
    /// Whether the engine remembers each monitor's levels in the preferences. The menu-bar app
    /// keeps its own display state, and asks the engine only for the DDC write.
    pub(crate) drive_display_policy: bool,
}

/// Thread-safe application core shared by both the Tauri desktop app and `aeron-daemon`.
///
/// Three locks keep slow accessory I/O away from the UI:
///
/// - `inner` holds the displays and preferences. No accessory code takes it, so an accessory scan
///   or write never stalls a display brightness or volume slider.
/// - `hid` holds the device manager. The watcher keeps it for a whole accessory scan, and a scan
///   asks each device without an input session over HID, at up to a second per unanswered
///   request. An accessory setter takes `hid` too, so it can wait for a scan that is running, and
///   for a device with no input session it does its own device write under `hid`.
/// - `hid_snapshot` is the published copy. Reading the accessories takes only this, never `hid`.
///
/// An input session (macOS) talks to its device on its own thread, holding neither `hid` nor the
/// lock on the state it shares with the manager. A setter for a device with a session only
/// queues the write, and neither it nor the snapshot waits for that device, however slowly it
/// answers. A scan doesn't wait for a session it stops, either.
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
        let backend = create_platform_backend();
        let mut hid_mgr = HidManager::new();
        let (razer_ports, satechi_ports) = watcher::scan_host_docks();
        hid_mgr.set_dock_layouts(razer_ports, satechi_ports);
        Self::assemble(backend, hid_mgr, preferences::preferences_path(), drive_display_policy, true)
    }

    /// An engine over `backend` that keeps its preferences in `preferences_file` and leaves the
    /// machine alone: no HID or dock scans and no device notifications.
    #[cfg(test)]
    pub(crate) fn for_tests(backend: Box<dyn PlatformBackend>, preferences_file: PathBuf) -> Self {
        Self::assemble(backend, HidManager::for_tests(), Some(preferences_file), true, false)
    }

    /// `live_hardware` is false only in tests: the watcher then never scans.
    fn assemble(
        backend: Box<dyn PlatformBackend>,
        hid_mgr: HidManager,
        preferences_file: Option<PathBuf>,
        drive_display_policy: bool,
        live_hardware: bool,
    ) -> Self {
        // HID enumeration is started on the watcher thread. Doing it here would
        // pin IOHIDManager to this thread and crash the next scan.
        let initial_hid_snapshot = hid_mgr.snapshot();

        let inner = Arc::new(Mutex::new(InnerState {
            backend,
            keep_awake: KeepAwake::default(),
            caffeine: CaffeineState {
                is_active: false,
                ends_at_ms: None,
                is_automatic: false,
                is_manual: false,
            },
            preferences: preferences::load_from(preferences_file.as_deref()),
            cached_telemetry: None,
            cached_game_mode: None,
            drive_display_policy,
        }));
        let hid = Arc::new(Mutex::new(hid_mgr));
        let hid_snapshot = Arc::new(AccessoriesCell::new(initial_hid_snapshot));

        let prefs_saver = preferences::start_saver(preferences_file);
        let watch = watcher::start(&inner, &hid, &hid_snapshot, live_hardware);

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

        let displays = guard.backend.displays().all().to_vec();
        let builtin_display = guard.backend.builtin_display_state();
        let game_mode = Self::game_mode(&mut guard);

        let (wattage, thermals) = Self::read_telemetry(&mut guard);

        let platform = guard.backend.platform_name().to_string();
        let caffeine = guard.caffeine.clone();
        let preferences = guard.preferences.clone();
        drop(guard);

        let accessories = self.hid_snapshot.get();

        AppSnapshot {
            is_steamos: platform == "steamos",
            platform,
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

    /// Reads the displays again and rescans accessories and docks. Waits for the scan.
    pub fn refresh_all(&self) {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.refresh_displays();
            guard.cached_telemetry = None;
        }
        self.request_hid_refresh(false);
    }

    /// The saved preferences, without the cost of a full snapshot.
    pub fn preferences(&self) -> AppPreferences {
        self.inner.lock().expect("AeronCore mutex poisoned").preferences.clone()
    }

    /// Replaces the preferences and saves them at once.
    pub fn update_preferences(&self, prefs: AppPreferences) {
        self.apply_preferences(prefs.clone());
        if let Ok(saver) = self.prefs_saver.0.lock() {
            saver.save(&prefs);
        }
    }

    /// Replaces the preferences. The file is written shortly after, so a slider dragged through
    /// many values writes once.
    pub fn set_preferences(&self, prefs: AppPreferences) {
        self.apply_preferences(prefs.clone());
        self.schedule_preferences_save(prefs);
    }

    fn apply_preferences(&self, prefs: AppPreferences) {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        guard.preferences = prefs;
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
                guard.save(&prefs);
            }
            guard.shutdown = true;
            cvar.notify_all();
        }
        if let Ok(mut hid) = self.hid.lock() {
            hid.shutdown();
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.keep_awake = KeepAwake::default();
            if guard.caffeine.is_active {
                let _ = guard.backend.set_caffeine_active(false);
                guard.caffeine.is_active = false;
            }
        }
    }

    /// Power and temperatures, read at most once per `TELEMETRY_CACHE_TTL`. A UI that only shows
    /// sensors calls this instead of `snapshot`, which also reads Game Mode.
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
