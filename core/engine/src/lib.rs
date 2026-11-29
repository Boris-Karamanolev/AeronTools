//! Unified cross-platform hardware controller (`AeronCore`) combining OS backends
//! (macOS, Linux/SteamOS, and Windows) with `hidapi` peripheral management and settings persistence.

pub mod battery_alerts;
pub mod display_policy;
mod device_events;
pub mod hid_devices;
mod net_link;
mod accessory_store;
mod hid_input;
mod hid_transport;
pub mod host_actions;
mod input_session;
pub mod keep_awake;

#[cfg(target_os = "macos")]
#[path = "../../../platforms/macos/backend/input_perform.rs"]
mod input_perform;

#[cfg(target_os = "macos")]
#[path = "../../../platforms/macos/backend/macos/mod.rs"]
pub mod macos;
#[cfg(target_os = "macos")]
#[path = "../../../platforms/macos/backend/macos_dock.rs"]
pub mod macos_dock;
#[cfg(target_os = "linux")]
#[path = "../../../platforms/linux/backend/linux/mod.rs"]
pub mod linux;
#[cfg(target_os = "windows")]
#[path = "../../../platforms/windows/backend/windows/mod.rs"]
pub mod windows;
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub mod fallback;

use std::fs;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aeron_protocols::ddc::{self, VcpValue};
use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::{BacklightEffect, RgbLighting};
use aeron_protocols::models::{
    AccessoriesSnapshot, AccessoryButtonAction, AppPreferences, AppSnapshot, BuiltinDisplayState,
    CaffeineState, ExternalDisplayInfo, GameModePolicy, GameModeState, MxMasterOptions,
    PlatformCapabilities,
    ThermalSnapshot, WattageSnapshot,
};
use aeron_protocols::razer_chroma::RazerLighting;
use hid_devices::HidManager;
use keep_awake::{KeepAwake, KeepAwakeConditions};
use tracing::warn;

const TELEMETRY_CACHE_TTL: Duration = Duration::from_millis(1500);
const GAME_MODE_CACHE_TTL: Duration = Duration::from_secs(10);

/// Reads DDC/CI values from one external display. It works without the engine lock: a value takes
/// tens of milliseconds to read and a capabilities string several seconds.
pub trait DdcReader: Send {
    fn read(&self, vcp: u8) -> Option<VcpValue>;
    /// The MCCS capabilities string, which lists the inputs and controls the monitor supports.
    fn capabilities(&self) -> Option<String>;
}

pub trait PlatformBackend: Send {
    fn platform_name(&self) -> &'static str;
    fn is_steamos(&self) -> bool;
    fn refresh_displays(&mut self) -> Vec<ExternalDisplayInfo>;
    fn displays(&self) -> Vec<ExternalDisplayInfo>;
    fn set_display_brightness(&mut self, display_id: &str, level: f32) -> Result<(), String>;
    fn set_display_volume(&mut self, display_id: &str, level: f32) -> Result<(), String>;
    fn set_display_muted(&mut self, display_id: &str, muted: bool) -> Result<(), String>;
    fn set_display_input(&mut self, display_id: &str, input_code: u8) -> Result<(), String>;
    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String>;
    fn read_thermals(&self) -> ThermalSnapshot;
    fn read_wattage(&self) -> WattageSnapshot;
    fn read_game_mode(&self) -> GameModeState;
    fn set_game_mode_policy(&mut self, policy: GameModePolicy) -> Result<GameModeState, String>;
    fn read_dock_layouts(&self) -> (DockLayout, DockLayout);
    fn builtin_display_state(&self) -> BuiltinDisplayState {
        BuiltinDisplayState::default()
    }
    fn set_builtin_display_enabled(&mut self, _enabled: bool) -> Result<(), String> {
        Err("Built-in display control is not supported on this platform".to_string())
    }
    fn apply_auto_turn_off_preference(&mut self, _auto_turn_off_builtin: bool) {}
    fn poll_display_topology(&mut self, _auto_turn_off_builtin: bool) {}
    /// The id of the external display under the pointer, where the platform can tell.
    fn display_under_pointer(&self) -> Option<String> {
        None
    }
    /// A DDC/CI reader for the display, if it has one.
    fn ddc_reader(&mut self, _display_id: &str) -> Option<Box<dyn DdcReader>> {
        None
    }
}

/// OS dock walk. Must not run while `AeronCore.inner` is held.
fn scan_host_docks() -> (DockLayout, DockLayout) {
    #[cfg(target_os = "macos")]
    {
        macos_dock::scan_macos_usb_docks()
    }
    #[cfg(target_os = "linux")]
    {
        linux::scan_sysfs_usb_docks()
    }
    #[cfg(target_os = "windows")]
    {
        windows::cached_dock_layouts()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        (DockLayout::empty_razer(), DockLayout::empty_satechi())
    }
}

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

struct InnerState {
    backend: Box<dyn PlatformBackend>,
    /// What keep-awake should be. `caffeine` is what was last applied through the backend.
    keep_awake: KeepAwake,
    caffeine: CaffeineState,
    preferences: AppPreferences,
    cached_telemetry: Option<(Instant, WattageSnapshot, ThermalSnapshot)>,
    /// Reading Game Mode runs a helper process (gamepolicyctl, reg, gamemoded) on every platform.
    cached_game_mode: Option<(Instant, GameModeState)>,
    /// The menu-bar app keeps brightness schedules and auto-off.
    /// The engine still performs the DDC write when asked, and does not toggle the panel itself.
    drive_display_policy: bool,
}

struct PrefsSaveState {
    pending: Option<AppPreferences>,
    last_change: Instant,
    shutdown: bool,
}

struct WatchWake {
    force_hid: bool,
    /// The forced scan follows a system wake: devices may have power-cycled and lost host settings.
    woke: bool,
    /// The OS reported a device arriving or leaving.
    devices_changed: bool,
    /// The OS reported a network link change.
    network_changed: bool,
    /// An input session changed what the accessories snapshot shows.
    republish: bool,
    replies: Vec<mpsc::Sender<()>>,
    shutdown: bool,
}

/// With no OS device notifications, scan this often as before.
const FALLBACK_SCAN: Duration = Duration::from_secs(4);
/// With no OS network notifications, re-read the dock Ethernet link this often while a dock has one.
const FALLBACK_LINK_CHECK: Duration = Duration::from_secs(5);
/// A hub or dock brings a burst of attach events; they're collected into one scan.
const DEVICE_SETTLE: Duration = Duration::from_millis(300);
/// The full app's display policy still watches the display topology on a timer.
const DISPLAY_POLICY_TICK: Duration = Duration::from_secs(1);

/// The published accessories snapshot. `version` grows with every change, so a UI can block in
/// `wait_for_accessories_change` instead of polling for one.
struct AccessoriesCell {
    state: Mutex<(AccessoriesSnapshot, u64)>,
    changed: Condvar,
}

impl AccessoriesCell {
    fn new(initial: AccessoriesSnapshot) -> Self {
        Self {
            state: Mutex::new((initial, 1)),
            changed: Condvar::new(),
        }
    }

    fn get(&self) -> AccessoriesSnapshot {
        self.state.lock().expect("accessories mutex poisoned").0.clone()
    }

    fn publish(&self, latest: AccessoriesSnapshot) {
        let mut guard = self.state.lock().expect("accessories mutex poisoned");
        if guard.0 != latest {
            guard.0 = latest;
            guard.1 += 1;
            self.changed.notify_all();
        }
    }

    /// Releases every waiter, e.g. before quitting.
    fn bump(&self) {
        let mut guard = self.state.lock().expect("accessories mutex poisoned");
        guard.1 += 1;
        self.changed.notify_all();
    }

    fn wait_change(&self, seen: u64) -> u64 {
        let guard = self.state.lock().expect("accessories mutex poisoned");
        let guard = self
            .changed
            .wait_while(guard, |state| state.1 <= seen)
            .expect("accessories mutex poisoned");
        guard.1
    }
}

/// Thread-safe application core shared by both the Tauri desktop app and `aeron-daemon`.
///
/// `hid` and `hid_snapshot` live behind separate locks from `inner` so slow 300ms USB/HID
/// accessory scans NEVER stall display brightness/volume slider drags.
#[derive(Clone)]
pub struct AeronCore {
    inner: Arc<Mutex<InnerState>>,
    hid: Arc<Mutex<HidManager>>,
    hid_snapshot: Arc<AccessoriesCell>,
    prefs_saver: Arc<(Mutex<PrefsSaveState>, Condvar)>,
    /// Wakes the hardware watcher so HID probes stay on the thread that created the IOHIDManager.
    watch: Arc<(Mutex<WatchWake>, Condvar)>,
    /// Which accessories were already warned about this discharge.
    battery_alerts: Arc<Mutex<battery_alerts::BatteryAlerts>>,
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

        // Debounced background preferences writer so dragging monitor sliders does zero disk I/O.
        let prefs_saver = Arc::new((
            Mutex::new(PrefsSaveState {
                pending: None,
                last_change: Instant::now(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let saver_ref = Arc::downgrade(&prefs_saver);
        let _ = thread::Builder::new()
            .name("aeron-prefs-saver".into())
            .spawn(move || {
                loop {
                    let Some(arc) = saver_ref.upgrade() else {
                        break;
                    };
                    let (lock, cvar) = &*arc;
                    let to_save = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        while guard.pending.is_none() && !guard.shutdown {
                            guard = match cvar.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if guard.shutdown {
                            guard.pending.take()
                        } else {
                            let elapsed = guard.last_change.elapsed();
                            let debounce = Duration::from_millis(350);
                            if elapsed < debounce {
                                let _ = cvar.wait_timeout(guard, debounce - elapsed);
                                continue;
                            }
                            guard.pending.take()
                        }
                    };
                    if let Some(prefs) = to_save {
                        save_preferences(&prefs);
                    }
                    if lock.lock().map(|g| g.shutdown).unwrap_or(true) {
                        break;
                    }
                }
            });

        // Background hardware watcher. It sleeps until something happens:
        // - the OS reports a device attached or removed: rescan docks and HID accessories,
        // - the OS reports a network link change: re-read the dock Ethernet link,
        // - an input session changed device state: republish the snapshot,
        // - a rescan was requested (settings opened, system wake),
        // - a timed job is due: a keep-awake timer ending, devices that only answer when asked.
        // Scans run outside the `inner` lock.
        let watcher_inner = Arc::downgrade(&inner);
        let watcher_hid = Arc::downgrade(&hid);
        let watcher_hid_snap = Arc::downgrade(&hid_snapshot);
        let watch = Arc::new((
            Mutex::new(WatchWake {
                force_hid: false,
                woke: false,
                devices_changed: false,
                network_changed: false,
                republish: false,
                replies: Vec::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let watcher_wake = Arc::downgrade(&watch);

        let signal = {
            let watch = Arc::downgrade(&watch);
            move |set: &dyn Fn(&mut WatchWake)| {
                let Some(watch) = watch.upgrade() else {
                    return;
                };
                let (lock, cvar) = &*watch;
                if let Ok(mut guard) = lock.lock() {
                    set(&mut guard);
                    cvar.notify_one();
                };
            }
        };
        let session_signal = signal.clone();
        if let Ok(mut h) = hid.lock() {
            h.set_change_hook(Arc::new(move || session_signal(&|wake| wake.republish = true)));
        }
        let sources = device_events::start(Arc::new(move |change| match change {
            device_events::Change::Devices => signal(&|wake| wake.devices_changed = true),
            device_events::Change::Network => signal(&|wake| wake.network_changed = true),
        }));
        if !sources.devices {
            warn!("No device notifications on this system; scanning every {FALLBACK_SCAN:?}");
        }
        let display_tick = cfg!(target_os = "macos") && drive_display_policy;

        let (hid_ready_tx, hid_ready_rx) = mpsc::channel();
        let _ = thread::Builder::new()
            .name("aeron-hw-watcher".into())
            .spawn(move || {
                if let (Some(hid_arc), Some(snap_arc)) =
                    (watcher_hid.upgrade(), watcher_hid_snap.upgrade())
                {
                    if let Ok(mut h) = hid_arc.lock() {
                        h.refresh(true, false);
                        snap_arc.publish(h.snapshot());
                    }
                }
                let _ = hid_ready_tx.send(());

                let mut last_scan = Instant::now();
                let mut last_link_check = Instant::now();
                loop {
                    let (Some(inner_arc), Some(hid_arc), Some(snap_arc), Some(wake)) = (
                        watcher_inner.upgrade(),
                        watcher_hid.upgrade(),
                        watcher_hid_snap.upgrade(),
                        watcher_wake.upgrade(),
                    ) else {
                        break;
                    };

                    // When the next timed job is due, if any.
                    let (recheck, dock_ethernet) = match hid_arc.lock() {
                        Ok(h) => (h.recheck_interval(), h.has_dock_ethernet()),
                        Err(_) => break,
                    };
                    let caffeine_ends = inner_arc
                        .lock()
                        .ok()
                        .and_then(|guard| guard.keep_awake.deadline_ms());
                    let now = Instant::now();
                    let mut due: Option<Instant> = None;
                    let mut consider = |at: Instant| due = Some(due.map_or(at, |d| d.min(at)));
                    if !sources.devices {
                        consider(last_scan + FALLBACK_SCAN);
                    } else if let Some(interval) = recheck {
                        consider(last_scan + interval);
                    }
                    if !sources.network && dock_ethernet {
                        consider(last_link_check + FALLBACK_LINK_CHECK);
                    }
                    if let Some(ends_at) = caffeine_ends {
                        consider(now + Duration::from_millis(ends_at.saturating_sub(now_ms())));
                    }
                    if display_tick {
                        consider(now + DISPLAY_POLICY_TICK);
                    }

                    let (force, woke, devices_changed, network_changed, republish, replies) = {
                        drop((inner_arc, hid_arc, snap_arc));
                        let (lock, cvar) = &*wake;
                        let Ok(guard) = lock.lock() else {
                            break;
                        };
                        let pending = |g: &WatchWake| {
                            g.force_hid || g.shutdown || g.devices_changed || g.network_changed || g.republish
                        };
                        let guard = if pending(&guard) {
                            guard
                        } else {
                            let waited = match due {
                                Some(at) => cvar
                                    .wait_timeout_while(guard, at.saturating_duration_since(now), |g| !pending(g))
                                    .map(|(guard, _)| guard)
                                    .ok(),
                                None => cvar.wait_while(guard, |g| !pending(g)).ok(),
                            };
                            let Some(guard) = waited else {
                                break;
                            };
                            guard
                        };
                        // Let a burst of attach events settle into one scan, unless asked to scan now.
                        let mut guard = if guard.devices_changed && !guard.force_hid && !guard.shutdown {
                            match cvar.wait_timeout_while(guard, DEVICE_SETTLE, |g| !g.force_hid && !g.shutdown) {
                                Ok((guard, _)) => guard,
                                Err(_) => break,
                            }
                        } else {
                            guard
                        };
                        if guard.shutdown {
                            let replies = std::mem::take(&mut guard.replies);
                            drop(guard);
                            for reply in replies {
                                let _ = reply.send(());
                            }
                            break;
                        }
                        let taken = (
                            std::mem::take(&mut guard.force_hid),
                            std::mem::take(&mut guard.woke),
                            std::mem::take(&mut guard.devices_changed),
                            std::mem::take(&mut guard.network_changed),
                            std::mem::take(&mut guard.republish),
                            std::mem::take(&mut guard.replies),
                        );
                        drop(guard);
                        taken
                    };
                    let (Some(inner_arc), Some(hid_arc), Some(snap_arc)) = (
                        watcher_inner.upgrade(),
                        watcher_hid.upgrade(),
                        watcher_hid_snap.upgrade(),
                    ) else {
                        for reply in replies {
                            let _ = reply.send(());
                        }
                        break;
                    };

                    if let Ok(mut guard) = inner_arc.lock() {
                        // A timed keep-awake ends on time even while no UI is open.
                        let _ = AeronCore::apply_keep_awake(&mut guard);
                        // The menu-bar process doesn't watch displays: Swift owns display state there,
                        // and writes find their DDC service on demand.
                        if guard.drive_display_policy {
                            let auto_off = guard.preferences.auto_turn_off_builtin;
                            guard.backend.poll_display_topology(auto_off);
                        }
                    }

                    let now = Instant::now();
                    let scan = force
                        || devices_changed
                        || (!sources.devices && now >= last_scan + FALLBACK_SCAN)
                        || recheck.is_some_and(|interval| now >= last_scan + interval);
                    let link_check = network_changed
                        || (!sources.network && dock_ethernet && now >= last_link_check + FALLBACK_LINK_CHECK);

                    if scan {
                        // Dock walks and HID probes stay off `inner`. Windows shells out to
                        // PowerShell here; holding `inner` across that freezes brightness sliders.
                        let (razer, satechi) = scan_host_docks();
                        if let Ok(mut h) = hid_arc.lock() {
                            h.set_dock_layouts(razer, satechi);
                            h.refresh(force, woke);
                            snap_arc.publish(h.snapshot());
                        }
                        last_scan = Instant::now();
                        last_link_check = last_scan;
                    } else if link_check || republish {
                        if let Ok(mut h) = hid_arc.lock() {
                            if link_check {
                                h.refresh_link_state();
                                last_link_check = Instant::now();
                            }
                            snap_arc.publish(h.snapshot());
                        }
                    }
                    for reply in replies {
                        let _ = reply.send(());
                    }
                }
                // hidapi never tears down its IOHIDManager, which stays bound to this thread's
                // run loop. Exiting would free that run loop and crash a later engine's scan.
                hid_devices::park_if_hidapi_owner();
            });
        let _ = hid_ready_rx.recv_timeout(Duration::from_secs(3));

        Self {
            inner,
            hid,
            hid_snapshot,
            prefs_saver,
            watch,
            battery_alerts: Arc::default(),
        }
    }

    /// Asks the hardware watcher to re-probe HID and docks, and waits until that scan finishes.
    fn request_hid_refresh(&self, woke: bool) {
        let (tx, rx) = mpsc::channel();
        {
            let (lock, cvar) = &*self.watch;
            if let Ok(mut guard) = lock.lock() {
                guard.force_hid = true;
                guard.woke |= woke;
                guard.replies.push(tx);
                cvar.notify_one();
            }
        }
        let _ = rx.recv_timeout(Duration::from_secs(20));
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

    /// Accessory state only: a cheap read of what the hardware watcher last published.
    pub fn accessories_snapshot(&self) -> AccessoriesSnapshot {
        self.hid_snapshot.get()
    }

    /// Blocks until the accessories snapshot is newer than version `seen`, then returns its version.
    /// Pass 0 to get the current version at once. Lets a UI follow accessories without polling.
    pub fn wait_for_accessories_change(&self, seen: u64) -> u64 {
        self.hid_snapshot.wait_change(seen)
    }

    /// Lets the watcher recompute when its next timed job is due.
    fn nudge_watcher(&self) {
        let (lock, cvar) = &*self.watch;
        if lock.lock().is_ok() {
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

    /// Fast refresh of dock port topology and HID accessories without holding the display lock
    /// during slow USB/HID probing.
    pub fn refresh_accessories_and_docks(&self) {
        self.request_hid_refresh(false);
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

    pub fn set_display_brightness(
        &self,
        display_id: &str,
        level: f32,
    ) -> Result<AppSnapshot, String> {
        let prefs_to_save = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_brightness(display_id, level)?;
            // The menu-bar app remembers per-monitor levels itself, under its own monitor keys.
            let remembered = guard.drive_display_policy.then(|| {
                guard
                    .backend
                    .displays()
                    .into_iter()
                    .find(|d| d.id == display_id)
            });
            if let Some(d) = remembered.flatten() {
                guard
                    .preferences
                    .monitor_settings
                    .entry(d.settings_key)
                    .or_default()
                    .brightness = Some(level.clamp(0.0, 1.0));
                Some(guard.preferences.clone())
            } else {
                None
            }
        };
        if let Some(prefs) = prefs_to_save {
            self.schedule_preferences_save(prefs);
        }
        Ok(self.snapshot())
    }

    pub fn step_all_brightness(&self, delta: f32) -> Result<AppSnapshot, String> {
        self.step_brightness_of(delta, false)
    }

    /// The brightness shortcut: steps the display under the pointer when the preference asks for it
    /// and the platform can tell which one that is, otherwise every display.
    pub fn step_brightness(&self, delta: f32) -> Result<AppSnapshot, String> {
        self.step_brightness_of(delta, true)
    }

    fn step_brightness_of(&self, delta: f32, follow_pointer: bool) -> Result<AppSnapshot, String> {
        let updates: Vec<(String, f32)> = {
            let guard = self.inner.lock().expect("AeronCore mutex poisoned");
            let target = (follow_pointer && guard.preferences.media_keys_control_pointer_display)
                .then(|| guard.backend.display_under_pointer())
                .flatten();
            guard
                .backend
                .displays()
                .into_iter()
                .filter(|d| target.as_ref().is_none_or(|id| &d.id == id))
                .map(|d| (d.id, (d.brightness + delta).clamp(0.0, 1.0)))
                .collect()
        };
        for (id, level) in updates {
            let _ = self.set_display_brightness(&id, level);
        }
        Ok(self.snapshot())
    }

    pub fn set_display_volume(
        &self,
        display_id: &str,
        level: f32,
    ) -> Result<AppSnapshot, String> {
        let prefs_to_save = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_volume(display_id, level)?;
            // The menu-bar app remembers per-monitor levels itself, under its own monitor keys.
            let remembered = guard.drive_display_policy.then(|| {
                guard
                    .backend
                    .displays()
                    .into_iter()
                    .find(|d| d.id == display_id)
            });
            if let Some(d) = remembered.flatten() {
                guard
                    .preferences
                    .monitor_settings
                    .entry(d.settings_key)
                    .or_default()
                    .volume = Some(level.clamp(0.0, 1.0));
                Some(guard.preferences.clone())
            } else {
                None
            }
        };
        if let Some(prefs) = prefs_to_save {
            self.schedule_preferences_save(prefs);
        }
        Ok(self.snapshot())
    }

    pub fn set_display_muted(&self, display_id: &str, muted: bool) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_muted(display_id, muted)?;
        }
        Ok(self.snapshot())
    }

    pub fn set_display_input(
        &self,
        display_id: &str,
        input_code: u8,
    ) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_display_input(display_id, input_code)?;
        }
        Ok(self.snapshot())
    }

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

    pub fn set_game_mode_policy(&self, policy: GameModePolicy) -> Result<AppSnapshot, String> {
        self.set_game_mode(policy)?;
        Ok(self.snapshot())
    }

    /// Sets the Game Mode policy and returns the resulting state, without a full snapshot.
    pub fn set_game_mode(&self, policy: GameModePolicy) -> Result<GameModeState, String> {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        let state = guard.backend.set_game_mode_policy(policy)?;
        guard.cached_game_mode = Some((Instant::now(), state.clone()));
        Ok(state)
    }

    /// The Game Mode state. Reading it runs a helper process, so it is cached briefly unless
    /// `refresh` asks for a fresh read (e.g. when a menu opens).
    pub fn game_mode_state(&self, refresh: bool) -> GameModeState {
        let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
        if refresh {
            guard.cached_game_mode = None;
        }
        Self::game_mode(&mut guard)
    }

    pub fn toggle_game_mode_forced(&self) -> Result<AppSnapshot, String> {
        let current = {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            Self::game_mode(&mut guard).policy
        };
        let next = if current == GameModePolicy::ForcedOn {
            GameModePolicy::Automatic
        } else {
            GameModePolicy::ForcedOn
        };
        self.set_game_mode_policy(next)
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
        self.ddc_reader(display_id)?.read(vcp)
    }

    /// The input sources the display lists in its capabilities string. Takes a few seconds.
    pub fn display_input_sources(&self, display_id: &str) -> Option<Vec<u8>> {
        let capabilities = self.ddc_reader(display_id)?.capabilities()?;
        Some(ddc::input_sources_from_capabilities(&capabilities))
    }

    /// Low-battery notifications due now. Each app calls this after every accessories change and
    /// shows what it returns; each accessory is reported once per discharge.
    pub fn take_low_battery_alerts(&self) -> Vec<battery_alerts::LowBatteryAlert> {
        let prefs = self.preferences();
        let accessories = self.accessories_snapshot();
        self.battery_alerts.lock().expect("battery alerts mutex poisoned").check(
            &accessories,
            prefs.low_battery_alert_enabled,
            prefs.low_battery_threshold,
        )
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

    pub fn set_builtin_display_enabled(&self, enabled: bool) -> Result<AppSnapshot, String> {
        {
            let mut guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.set_builtin_display_enabled(enabled)?;
        }
        Ok(self.snapshot())
    }

    pub fn toggle_builtin_display(&self) -> Result<AppSnapshot, String> {
        let should_enable = {
            let guard = self.inner.lock().expect("AeronCore mutex poisoned");
            guard.backend.builtin_display_state().is_turned_off
        };
        self.set_builtin_display_enabled(should_enable)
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

    // MARK: - Accessory controls

    fn with_hid<F: FnOnce(&mut HidManager)>(&self, f: F) -> AppSnapshot {
        {
            let mut h = self.hid.lock().expect("hid mutex poisoned");
            f(&mut h);
            self.hid_snapshot.publish(h.snapshot());
        }
        self.snapshot()
    }

    pub fn set_mx_master_dpi(&self, dpi: u16) -> AppSnapshot {
        self.with_hid(|h| h.set_mx_master_dpi(dpi))
    }

    pub fn set_mx_master_smart_shift(
        &self,
        wheel_mode: MxWheelMode,
        smart_shift_enabled: bool,
        threshold: u8,
    ) -> AppSnapshot {
        self.with_hid(|h| {
            h.set_mx_master_smart_shift(wheel_mode, smart_shift_enabled, threshold);
        })
    }

    pub fn set_mx_master_options(&self, opts: MxMasterOptions) -> AppSnapshot {
        self.with_hid(|h| h.set_mx_master_options(opts))
    }

    pub fn set_logitech_g_dpi(&self, dpi: u16) -> AppSnapshot {
        self.with_hid(|h| h.set_logitech_g_dpi(dpi))
    }

    pub fn set_logitech_g_report_rate(&self, hz: u16) -> AppSnapshot {
        self.with_hid(|h| h.set_logitech_g_report_rate(hz))
    }

    pub fn set_logitech_g_triggers(&self, triggers: TriggerSettings) -> AppSnapshot {
        self.with_hid(|h| h.set_logitech_g_triggers(triggers))
    }

    pub fn set_logitech_g_options(
        &self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
        saves_to_onboard_profile: bool,
    ) -> AppSnapshot {
        self.with_hid(|h| {
            h.set_logitech_g_options(back_button, forward_button, saves_to_onboard_profile);
        })
    }

    pub fn set_mx_keyboard_backlight(
        &self,
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: u16,
        effect: BacklightEffect,
    ) -> AppSnapshot {
        self.with_hid(|h| {
            h.set_mx_keyboard_backlight(
                enabled,
                auto_brightness,
                battery_saving,
                level,
                duration_seconds,
                effect,
            );
        })
    }

    pub fn set_mx_keyboard_fn_inversion(&self, standard_fn: bool) -> AppSnapshot {
        self.with_hid(|h| h.set_mx_keyboard_fn_inversion(standard_fn))
    }

    pub fn set_mx_keyboard_key_action(
        &self,
        position: u8,
        action: AccessoryButtonAction,
    ) -> AppSnapshot {
        self.with_hid(|h| h.set_mx_keyboard_key_action(position, action))
    }

    pub fn set_g_keyboard_lighting(&self, brightness: u16, lighting: RgbLighting) -> AppSnapshot {
        self.with_hid(|h| h.set_g_keyboard_lighting(brightness, lighting))
    }

    pub fn set_keychron_settings(
        &self,
        active_stage: u8,
        dpi: u16,
        report_rate_hz: u16,
        lift_off_mm: u8,
        motion_sync: bool,
        angle_snapping: bool,
    ) -> AppSnapshot {
        self.with_hid(|h| {
            h.set_keychron_settings(
                active_stage,
                dpi,
                report_rate_hz,
                lift_off_mm,
                motion_sync,
                angle_snapping,
            );
        })
    }

    pub fn set_keychron_side_buttons(
        &self,
        back_button: AccessoryButtonAction,
        forward_button: AccessoryButtonAction,
    ) -> AppSnapshot {
        self.with_hid(|h| h.set_keychron_side_buttons(back_button, forward_button))
    }

    pub fn set_razer_dock_lighting(
        &self,
        brightness: Option<u8>,
        lighting: Option<RazerLighting>,
    ) -> AppSnapshot {
        self.with_hid(|h| h.set_razer_dock_lighting(brightness, lighting))
    }

    fn game_mode(guard: &mut InnerState) -> GameModeState {
        if let Some((at, state)) = &guard.cached_game_mode {
            if at.elapsed() < GAME_MODE_CACHE_TTL {
                return state.clone();
            }
        }
        let state = guard.backend.read_game_mode();
        guard.cached_game_mode = Some((Instant::now(), state.clone()));
        state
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

    /// Works out what keep-awake should be now and holds or releases it through the backend.
    /// On failure the last applied state stays, and the next call tries again.
    fn apply_keep_awake(guard: &mut InnerState) -> Result<CaffeineState, String> {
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

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn preferences_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("AeronTools").join("preferences.json"))
}

/// The preferences saved on disk, read without starting an engine.
pub fn load_preferences() -> AppPreferences {
    let Some(path) = preferences_path() else {
        return AppPreferences::default();
    };
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Writes the preferences file at once. A running engine keeps its own copy, so an app with an
/// engine changes preferences through it instead.
pub fn save_preferences(prefs: &AppPreferences) {
    let Some(path) = preferences_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(prefs) {
        Ok(json) => {
            if let Err(err) = fs::write(&path, json) {
                warn!("Failed saving preferences to {}: {err}", path.display());
            }
        }
        Err(err) => warn!("Failed serializing preferences: {err}"),
    }
}

#[cfg(test)]
mod accessories_cell_tests {
    use super::*;

    #[test]
    fn version_moves_only_when_the_snapshot_changes() {
        let cell = AccessoriesCell::new(hid_devices::default_accessories_snapshot());
        assert_eq!(cell.wait_change(0), 1);
        cell.publish(hid_devices::default_accessories_snapshot());
        assert_eq!(cell.wait_change(0), 1);
        let mut changed = hid_devices::default_accessories_snapshot();
        changed.mx_master.connected = !changed.mx_master.connected;
        cell.publish(changed);
        assert_eq!(cell.wait_change(1), 2);
    }

    #[test]
    fn a_waiter_wakes_on_publish() {
        let cell = Arc::new(AccessoriesCell::new(hid_devices::default_accessories_snapshot()));
        let waiter = {
            let cell = Arc::clone(&cell);
            thread::spawn(move || cell.wait_change(1))
        };
        thread::sleep(Duration::from_millis(50));
        let mut changed = hid_devices::default_accessories_snapshot();
        changed.mx_keyboard.connected = !changed.mx_keyboard.connected;
        cell.publish(changed);
        assert_eq!(waiter.join().unwrap(), 2);
    }
}
