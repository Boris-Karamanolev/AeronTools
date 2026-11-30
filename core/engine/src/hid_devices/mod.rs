//! Cross-platform HID device discovery and communication via `hidapi`.
//! Speaks Logitech HID++ 1.0/2.0 (Unifying, Logi Bolt, LIGHTSPEED, USB, BLE),
//! Keychron 4K (receiver, USB cable, BLE), and Razer Chroma protocols across macOS, Linux, and Windows.
//!
//! This file holds the manager, the device scan and the published snapshot. Each vendor's
//! discovery and settings live in its own file: `logitech`, `keychron_mouse` and `razer`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::thread::{JoinHandle, ThreadId};
use std::time::{Duration, Instant};

use aeron_protocols::dock_topology::DockLayout;
use aeron_protocols::hidpp::{self, DeviceKind, MxWheelMode, PairedDevice, ReceiverFamily};
use aeron_protocols::keychron::{self, KeychronSettingsBlock};
use aeron_protocols::logitech_g::{self, TriggerSettings};
use aeron_protocols::logitech_keyboard::{
    self, BacklightConfig, BacklightEffect, RgbEffect, RgbLighting,
};
use aeron_protocols::models::{
    AccessoriesSnapshot, AccessoryButtonAction, AccessoryConnection, KeychronM3MiniState,
    LogitechGKeyboardState, LogitechGMouseState, MxKeyboardKey, MxKeyboardState, MxMasterOptions,
    MxMasterState,
    MxThumbwheelAction, RazerDockState, SatechiHubState, default_rgb_lighting,
};
use aeron_protocols::razer_chroma::{self, RazerLighting, ReplyStatus};
use hidapi::{BusType, HidApi, HidDevice};
use tracing::{debug, warn};

use crate::accessory_store;
use crate::hid_transport::HidTransport;
use crate::hid_input::{GKeyboardLive, GLighting, GMouseLive, KeyboardLive, MxLive};
use crate::input_session::{DeviceRuntime, DeviceWrite, Interest, PathSession};

mod keychron_mouse;
pub(crate) mod logitech;
mod razer;
#[cfg(test)]
mod g_keyboard_tests;
// Sessions that own a device run only on macOS, so that is where their threads are tested.
#[cfg(all(test, target_os = "macos"))]
mod session_lock_tests;

use keychron_mouse::KeychronLink;

pub struct HidManager {
    api: Option<HidApi>,
    /// Thread that created the IOHIDManager. macOS pins that manager to the
    /// thread's run loop; enumerating elsewhere is a PAC trap in CFRunLoopAddSource.
    api_thread: Option<ThreadId>,
    state: AccessoriesSnapshot,
    mx_master_path: Option<(String, u8)>,
    mx_keyboard_path: Option<(String, u8)>,
    logitech_g_mouse_path: Option<(String, u8)>,
    logitech_g_keyboard_path: Option<(String, u8)>,
    /// The G keyboard's keyboard collection, which its session reads key presses from.
    g_keyboard_keys: Option<KeysPath>,
    g_keyboard_effect_indices: HashMap<RgbEffect, u8>,
    keychron_path: Option<(String, bool)>,
    keychron_settings_block: Option<KeychronSettingsBlock>,
    /// Open Keychron receiver / cable handles, kept open so the reports the receiver and mouse send
    /// on their own (link changes, DPI button, charging) are buffered between scans.
    keychron_links: HashMap<String, KeychronLink>,
    /// Set for a scan the user or a wake asked for; such a scan re-reads every device.
    forced_scan: bool,
    razer_dock_path: Option<String>,
    sessions: Vec<PathSession>,
    /// Sessions told to stop that may still be handing their device back, by path. They are not
    /// waited for under the `hid` lock: a later session on the same path waits for them itself.
    retiring: Vec<(String, JoinHandle<()>)>,
    stored: accessory_store::Stored,
    mx_backlight: Option<BacklightConfig>,
    g_mouse_primed: bool,
    g_keyboard_primed: bool,
    /// Receivers that were asked for link notifications (register 0x00).
    receiver_notifications: HashSet<String>,
    /// The G mouse was put in host mode (onboard profiles off) and must be handed back on quit.
    /// Unlike `g_mouse_primed`, a sleeping mouse doesn't clear it: it may still be in host mode.
    g_mouse_hosted: bool,
    /// Settings the Keychron mouse didn't take (it was dozing), retried on the next scan.
    keychron_pending_write: Option<(String, KeychronSettingsBlock)>,
    /// The last scan found a device that only answers when asked: a wireless one behind a receiver
    /// with no input session, whose sleep, wake and battery raise no OS event.
    needs_recheck: bool,
    /// Called when an input session changes what the snapshot shows, so it is published right away.
    change_hook: Option<ChangeHook>,
}

pub type ChangeHook = Arc<dyn Fn() + Send + Sync>;

/// How often the devices behind `needs_recheck` are asked again. Opening a settings page or a
/// wake still rescans at once.
const ACCESSORY_RECHECK: Duration = Duration::from_secs(60);

impl Default for HidManager {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    // Set on the thread whose run loop hidapi's global IOHIDManager is scheduled on.
    static OWNS_HIDAPI: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Keeps the thread that first initialized hidapi alive. On macOS hidapi schedules its global
/// IOHIDManager on that thread's run loop and never unschedules it, so if the thread exits, the
/// next device added during any later enumeration is scheduled on a freed run loop and crashes.
pub(crate) fn park_if_hidapi_owner() {
    if OWNS_HIDAPI.with(|owns| owns.get()) {
        loop {
            std::thread::park();
        }
    }
}

#[derive(Default)]
struct ScanSeen {
    mx_master: bool,
    mx_keyboard: bool,
    logitech_g_mouse: bool,
    logitech_g_keyboard: bool,
    /// How good the path the G keyboard was taken on is, when it was seen on more than one.
    g_keyboard_rank: Option<GKeyboardRank>,
    keychron: bool,
    razer_dock_hid: bool,
}

/// What makes one path to a G keyboard better than another, best first: the keyboard answers
/// there; a session already follows it there; it is a receiver's. A keyboard reachable over its
/// receiver and Bluetooth at once is then kept on one path whatever order the system lists the
/// two in, and its session isn't restarted on the other one scan after scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct GKeyboardRank {
    pub awake: bool,
    pub followed: bool,
    pub receiver: bool,
}

/// A keyboard collection (usage page 0x0001, usage 0x0006) a scan listed on a Logitech device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyboardCollection {
    pub product_id: u16,
    pub serial: String,
    pub path: String,
}

/// Where a G keyboard's key presses can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeysPath {
    pub path: String,
    /// The keyboard collection is on the HID++ path itself, as on a keyboard connected by
    /// Bluetooth; on a receiver it is a path of its own.
    pub shares_hidpp: bool,
}

/// The keyboard collection that carries the key presses of the G keyboard on `hidpp_path`: on that
/// same path, or else on the same device (product ID and serial number), like a receiver's
/// keyboard interface beside its HID++ one.
///
/// A receiver's key reports don't say which of its keyboards they come from, so on a receiver
/// with more than one keyboard, any of them typing counts. That only sends the lighting again,
/// which is cheap and changes nothing on the keyboard.
pub(crate) fn g_keyboard_keys(
    hidpp_path: &str,
    product_id: u16,
    serial: &str,
    keyboards: &[KeyboardCollection],
) -> Option<KeysPath> {
    if keyboards.iter().any(|keyboard| keyboard.path == hidpp_path) {
        return Some(KeysPath { path: hidpp_path.to_string(), shares_hidpp: true });
    }
    keyboards
        .iter()
        .find(|keyboard| keyboard.product_id == product_id && keyboard.serial == serial)
        .map(|keyboard| KeysPath { path: keyboard.path.clone(), shares_hidpp: false })
}

impl HidManager {
    pub fn new() -> Self {
        let mut state = default_accessories_snapshot();
        let stored = accessory_store::apply(&mut state);
        Self::with_state(state, stored)
    }

    /// A manager that starts from the defaults rather than the user's saved settings.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self::with_state(default_accessories_snapshot(), accessory_store::Stored::default())
    }

    fn with_state(state: AccessoriesSnapshot, stored: accessory_store::Stored) -> Self {
        Self {
            api: None,
            api_thread: None,
            state,
            mx_master_path: None,
            mx_keyboard_path: None,
            logitech_g_mouse_path: None,
            logitech_g_keyboard_path: None,
            g_keyboard_keys: None,
            g_keyboard_effect_indices: HashMap::new(),
            keychron_path: None,
            keychron_settings_block: None,
            keychron_links: HashMap::new(),
            forced_scan: false,
            razer_dock_path: None,
            sessions: Vec::new(),
            retiring: Vec::new(),
            stored,
            mx_backlight: None,
            g_mouse_primed: false,
            g_keyboard_primed: false,
            receiver_notifications: HashSet::new(),
            g_mouse_hosted: false,
            keychron_pending_write: None,
            needs_recheck: false,
            change_hook: None,
        }
    }

    pub fn set_change_hook(&mut self, hook: ChangeHook) {
        self.change_hook = Some(hook);
    }

    /// How long the watcher may wait before scanning again with no OS event, if it must at all.
    pub fn recheck_interval(&self) -> Option<Duration> {
        self.needs_recheck.then_some(ACCESSORY_RECHECK)
    }

    /// A dock with an Ethernet port is attached, so its link state is worth following.
    pub fn has_dock_ethernet(&self) -> bool {
        self.state.razer_dock.ports.ethernet_interface.is_some()
            || self.state.satechi_hub.ports.ethernet_interface.is_some()
    }

    /// Re-reads the dock Ethernet link state after a network change, without rescanning devices.
    pub fn refresh_link_state(&mut self) {
        for layout in [&mut self.state.razer_dock.ports, &mut self.state.satechi_hub.ports] {
            layout.ethernet_link_active = layout
                .ethernet_interface
                .as_deref()
                .and_then(crate::net_link::link_active);
        }
    }

    /// Never waits for a device: a session that is talking to its device shows the values from
    /// before that step, plus any setter changes since.
    pub fn snapshot(&self) -> AccessoriesSnapshot {
        let mut snap = self.state.clone();
        for session in &self.sessions {
            let live = session.state.live();
            if let Some(mx) = &live.mx {
                snap.mx_master.dpi = mx.dpi;
                snap.mx_master.wheel_mode = mx.wheel_mode;
                snap.mx_master.smart_shift_enabled = mx.smart_shift_enabled;
                snap.mx_master.smart_shift_threshold = mx.smart_shift_threshold;
                if let Some(percent) = mx.battery.percent {
                    snap.mx_master.battery_percent = Some(percent);
                    snap.mx_master.is_charging = mx.battery.is_charging;
                }
                snap.mx_master.options = mx.options.clone();
            }
            if let Some(keyboard) = &live.keyboard {
                snap.mx_keyboard.key_actions = keyboard.actions.clone();
                if let Some(percent) = keyboard.battery.percent {
                    snap.mx_keyboard.battery_percent = Some(percent);
                    snap.mx_keyboard.is_charging = keyboard.battery.is_charging;
                }
                snap.mx_keyboard.backlight_available = keyboard.backlight.is_some();
                let mut keys: Vec<MxKeyboardKey> = keyboard
                    .keys
                    .iter()
                    .map(|key| MxKeyboardKey {
                        position: key.f_key_position,
                        task_id: key.task,
                        divertable: key.divertable,
                    })
                    .collect();
                keys.sort_by_key(|key| key.position);
                keys.dedup_by_key(|key| key.position);
                snap.mx_keyboard.keys = keys;
                if let Some(cfg) = &keyboard.backlight {
                    snap.mx_keyboard.backlight_enabled = cfg.is_enabled;
                    snap.mx_keyboard.automatic_brightness = cfg.is_automatic_brightness();
                    snap.mx_keyboard.battery_saving = cfg.is_battery_saving();
                    snap.mx_keyboard.backlight_level = cfg.level;
                    snap.mx_keyboard.duration_seconds = cfg.duration_seconds();
                    let effects = cfg.supported_effects();
                    if !effects.is_empty() {
                        snap.mx_keyboard.supported_effects = effects;
                    }
                }
                if let Some(effect) = keyboard.backlight_effect {
                    snap.mx_keyboard.backlight_effect = effect;
                }
                if let Some(standard) = keyboard.fn_standard {
                    snap.mx_keyboard.fn_inversion = Some(standard);
                }
                if let Some(host) = keyboard.current_host {
                    snap.mx_keyboard.current_host = Some(host);
                }
            }
            if let Some(mouse) = &live.g_mouse {
                snap.logitech_g_mouse.back_button_action = mouse.back;
                snap.logitech_g_mouse.forward_button_action = mouse.forward;
                snap.logitech_g_mouse.dpi = mouse.dpi;
                snap.logitech_g_mouse.lift_off_distance = mouse.lift_off;
                snap.logitech_g_mouse.report_rate_hz = mouse.report_rate_hz;
                snap.logitech_g_mouse.triggers = Some(mouse.triggers);
                snap.logitech_g_mouse.saves_to_onboard_profile = mouse.saves_profile;
                if let Some(percent) = mouse.battery.percent {
                    snap.logitech_g_mouse.battery_percent = Some(percent);
                    snap.logitech_g_mouse.is_charging = mouse.battery.is_charging;
                }
            }
            if let Some(on) = live.g_keyboard.as_ref().and_then(|keyboard| keyboard.game_mode_on) {
                snap.logitech_g_keyboard.game_mode_on = on;
            }
        }
        snap
    }

    pub fn shutdown(&mut self) {
        let sessions = std::mem::take(&mut self.sessions);
        for session in sessions {
            session.stop();
        }
        for (_, thread) in std::mem::take(&mut self.retiring) {
            let _ = thread.join();
        }
        // macOS sessions hand the G mouse back on stop. Elsewhere no session owns it, so leave host mode
        // here; otherwise the mouse ignores its onboard profile (and G HUB) until it's power-cycled.
        #[cfg(not(target_os = "macos"))]
        if self.g_mouse_hosted {
            if let Some((path, dev_idx)) = self.logitech_g_mouse_path.clone() {
                if let Some(dev) = self.open_path(&path) {
                    logitech::writes::set_g_host_mode(&dev, Self::hidpp_request, dev_idx, false);
                }
            }
        }
    }

    pub fn set_dock_layouts(&mut self, razer: DockLayout, satechi: DockLayout) {
        self.state.razer_dock.ports = razer;
        self.state.razer_dock.connected =
            self.state.razer_dock.ports.is_present || self.razer_dock_path.is_some();
        if self.state.razer_dock.serial_number.is_none() {
            self.state.razer_dock.serial_number = self.state.razer_dock.ports.serial_number.clone();
        }
        self.state.satechi_hub.connected = satechi.is_present;
        self.state.satechi_hub.ports = satechi;
        self.refresh_link_state();
    }

    /// Creates the HID manager on the calling thread, or refuses to enumerate
    /// if this thread is not the one that created it.
    fn prepare_api(&mut self) -> bool {
        let current = std::thread::current().id();
        if self.api.is_none() {
            match HidApi::new() {
                Ok(api) => {
                    // hidapi seizes devices on macOS by default; open them shared so the system keeps their input.
                    #[cfg(target_os = "macos")]
                    api.set_open_exclusive(false);
                    self.api = Some(api);
                    self.api_thread = Some(current);
                    OWNS_HIDAPI.with(|owns| owns.set(true));
                }
                Err(err) => {
                    warn!("hidapi initialization failed: {err}");
                    return false;
                }
            }
        }
        self.api_thread == Some(current)
    }

    /// Re-enumerates HID devices and queries telemetry for any connected supported accessories.
    /// Paired wireless devices whose receiver is present stay `connected = true` even while asleep,
    /// preserving their last-read battery and feature state until they wake again or are unplugged.
    ///
    /// `force` is set when the user or a wake asked for the scan. Periodic scans skip requests that
    /// would wake a sleeping wireless mouse (and keep the Mac from idling).
    /// `woke` marks the forced scan that follows a system wake.
    pub fn refresh(&mut self, force: bool, woke: bool) {
        self.forced_scan = force;
        if woke {
            // The devices may have power-cycled back to their onboard settings while asleep.
            self.g_mouse_primed = false;
            self.g_keyboard_primed = false;
        }
        if force {
            // Reopen the Keychron handles: a replug or resume can reuse the same path.
            self.keychron_links.clear();
        }
        if !self.prepare_api() {
            return;
        }
        let Some(api) = self.api.as_mut() else {
            return;
        };
        if let Err(err) = api.refresh_devices() {
            warn!("hidapi refresh_devices failed: {err}");
            return;
        }

        self.needs_recheck = false;
        self.mx_master_path = None;
        self.mx_keyboard_path = None;
        self.logitech_g_mouse_path = None;
        self.logitech_g_keyboard_path = None;
        self.keychron_path = None;
        self.razer_dock_path = None;

        let infos: Vec<_> = api
            .device_list()
            .map(|d| {
                (
                    d.vendor_id(),
                    d.product_id(),
                    d.usage_page(),
                    d.usage(),
                    d.interface_number(),
                    d.bus_type(),
                    d.path().to_string_lossy().into_owned(),
                    d.product_string().unwrap_or_default().to_string(),
                    d.serial_number().unwrap_or_default().to_string(),
                )
            })
            .collect();

        let mut seen = ScanSeen::default();
        let mut seen_logitech_paths = HashSet::new();
        let mut seen_keychron_paths = HashSet::new();
        let mut seen_razer_paths = HashSet::new();
        let mut keychron_ble_present = false;
        // Each Logitech path's product ID and serial number, and the keyboard collections.
        let mut logitech_ids: HashMap<String, (u16, String)> = HashMap::new();
        let mut keyboards = Vec::new();

        for (vid, pid, usage_page, usage, iface, bus_type, path, product_name, serial) in infos {
            match vid {
                hidpp::LOGITECH_VENDOR_ID => {
                    logitech_ids
                        .entry(path.clone())
                        .or_insert_with(|| (pid, serial.clone()));
                    if usage_page == 0x0001 && usage == 0x0006 {
                        keyboards.push(KeyboardCollection {
                            product_id: pid,
                            serial: serial.clone(),
                            path: path.clone(),
                        });
                    }
                    // On macOS/Windows, HID++ vendor collections report usage_page 0xFF00 or 0xFF43.
                    // On Linux hidraw, usage_page can be 0 unless parsed from report descriptors,
                    // so also allow usage_page == 0 (preferring interface 2 for receivers).
                    let is_hidpp_collection = usage_page == 0xFF00
                        || usage_page == 0xFF43
                        || (cfg!(target_os = "linux")
                            && usage_page == 0
                            && (iface == 2 || iface < 0));
                    if is_hidpp_collection && seen_logitech_paths.insert(path.clone()) {
                        self.probe_logitech_device(
                            pid,
                            bus_type,
                            &path,
                            &product_name,
                            &mut seen,
                        );
                    }
                }
                keychron::VENDOR_ID
                    if pid == keychron::RECEIVER_PRODUCT_ID
                        || pid == keychron::M3_MINI_PRODUCT_ID =>
                {
                    if pid == keychron::M3_MINI_PRODUCT_ID && matches!(bus_type, BusType::Bluetooth) {
                        keychron_ble_present = true;
                    }
                    let matches_usage = (usage_page == keychron::USAGE_PAGE
                        && usage == keychron::USAGE)
                        || (cfg!(target_os = "linux") && usage_page == 0);
                    if matches_usage && seen_keychron_paths.insert(path.clone()) {
                        let routed = pid == keychron::RECEIVER_PRODUCT_ID;
                        // Prefer USB cable over receiver if both are attached simultaneously.
                        if !seen.keychron || !routed {
                            self.probe_keychron(&path, routed, &mut seen);
                        }
                    }
                }
                razer_chroma::VENDOR_ID if pid == razer_chroma::DOCK_CHROMA_PRODUCT_ID => {
                    let matches_usage = (usage_page == razer_chroma::USAGE_PAGE
                        && usage == razer_chroma::USAGE)
                        || (cfg!(target_os = "linux") && usage_page == 0);
                    if matches_usage
                        && seen_razer_paths.insert(path.clone())
                        && self.razer_dock_path.is_none()
                    {
                        self.probe_razer_dock(&path, &mut seen);
                    }
                }
                _ => {}
            }
        }

        // Bluetooth fallback for Keychron M3 Mini (protocol isn't carried over BLE, but connection is visible).
        if !seen.keychron && keychron_ble_present {
            seen.keychron = true;
            self.state.keychron_m3_mini.connected = true;
            self.state.keychron_m3_mini.connection = Some(AccessoryConnection::BluetoothLe);
            // The 4K protocol isn't carried over Bluetooth, so a battery level read earlier is stale.
            self.state.keychron_m3_mini.battery_percent = None;
            self.state.keychron_m3_mini.is_charging = false;
        }

        // Clear disconnected devices cleanly while keeping cached telemetry for still-connected sleeping devices.
        if !seen.mx_master {
            self.state.mx_master.connected = false;
            self.state.mx_master.connection = None;
            self.state.mx_master.battery_percent = None;
            self.state.mx_master.is_charging = false;
        }
        if !seen.mx_keyboard {
            self.state.mx_keyboard.connected = false;
            self.state.mx_keyboard.connection = None;
            self.state.mx_keyboard.battery_percent = None;
            self.state.mx_keyboard.is_charging = false;
        }
        if !seen.logitech_g_mouse {
            self.state.logitech_g_mouse.connected = false;
            self.state.logitech_g_mouse.connection = None;
            self.state.logitech_g_mouse.battery_percent = None;
            self.state.logitech_g_mouse.is_charging = false;
            self.g_mouse_primed = false;
            self.g_mouse_hosted = false;
        }
        // Found only asleep, on a path no session follows it on: it comes back on its onboard
        // lighting, so prime it again then. Decided once the scan has seen every path, since the
        // keyboard may answer on another one.
        if seen
            .g_keyboard_rank
            .is_some_and(|rank| !rank.awake && !rank.followed)
        {
            self.g_keyboard_primed = false;
        }
        self.g_keyboard_keys = self.logitech_g_keyboard_path.as_ref().and_then(|(path, _)| {
            let (product_id, serial) = logitech_ids.get(path)?;
            g_keyboard_keys(path, *product_id, serial, &keyboards)
        });
        if !seen.logitech_g_keyboard {
            self.g_keyboard_primed = false;
            self.state.logitech_g_keyboard.connected = false;
            self.state.logitech_g_keyboard.connection = None;
            self.state.logitech_g_keyboard.battery_percent = None;
            self.state.logitech_g_keyboard.is_charging = false;
            self.g_keyboard_effect_indices.clear();
        }
        if !seen.keychron {
            self.state.keychron_m3_mini.connected = false;
            self.state.keychron_m3_mini.connection = None;
            self.state.keychron_m3_mini.battery_percent = None;
            self.state.keychron_m3_mini.is_charging = false;
            self.keychron_settings_block = None;
            self.keychron_pending_write = None;
        }
        self.keychron_links
            .retain(|path, _| seen_keychron_paths.contains(path));
        // The receiver only says whether the mouse is linked when asked.
        self.needs_recheck |= !seen_keychron_paths.is_empty();
        self.receiver_notifications
            .retain(|path| seen_logitech_paths.contains(path));
        self.state.razer_dock.connected =
            seen.razer_dock_hid || self.state.razer_dock.ports.is_present;
        self.sync_sessions();
    }

    fn session_interest(&self, path: &str) -> Option<Interest> {
        self.sessions
            .iter()
            .find(|session| session.path == path)
            .map(|session| session.interest)
    }

    /// Updates a session's live state before its reader thread runs the write, so the snapshot taken
    /// right after a setter shows the new value instead of the old one until the next poll.
    ///
    /// Doesn't wait for the session's device I/O. A change made while the session is talking to
    /// the device is run a second time on that step's result, so `f` must set values, not toggle
    /// or count.
    fn update_live(
        &self,
        path: &str,
        f: impl Fn(&mut crate::input_session::DeviceRuntime) + Send + 'static,
    ) {
        if let Some(session) = self.sessions.iter().find(|session| session.path == path) {
            session.state.edit(f);
            session.wake();
        }
    }

    /// Doesn't wait for the session's device I/O either.
    fn enqueue(&self, path: &str, write: DeviceWrite) {
        let Some(session) = self.sessions.iter().find(|session| session.path == path) else {
            return;
        };
        session.state.enqueue(write);
        session.wake();
    }

    /// The one session each path calls for, with every device on it the app follows. Input is
    /// diverted only on macOS; a G keyboard is listened to everywhere.
    fn wanted_sessions(&self) -> Vec<(String, Interest)> {
        let mut wanted: Vec<(String, Interest)> = Vec::new();
        let mut add = |path: &str, fill: &dyn Fn(&mut Interest)| {
            if let Some((_, interest)) = wanted.iter_mut().find(|(existing, _)| existing == path) {
                fill(interest);
            } else {
                let mut interest = Interest::default();
                fill(&mut interest);
                wanted.push((path.to_string(), interest));
            }
        };
        #[cfg(target_os = "macos")]
        {
            if let Some((path, index)) = self.mx_master_path.clone() {
                add(&path, &|interest| interest.mx = Some(index));
            }
            if let Some((path, index)) = self.mx_keyboard_path.clone() {
                add(&path, &|interest| interest.keyboard = Some(index));
            }
            if let Some((path, index)) = self.logitech_g_mouse_path.clone() {
                add(&path, &|interest| interest.g_mouse = Some(index));
            }
        }
        // On the path's one session, also when another device shares the receiver: a path never
        // has two readers.
        if let Some((path, index)) = self.logitech_g_keyboard_path.clone() {
            add(&path, &|interest| interest.g_keyboard = Some(index));
        }
        wanted
    }

    /// Starts, restarts and stops sessions to match `wanted_sessions`.
    fn sync_sessions(&mut self) {
        let wanted = self.wanted_sessions();
        let stale: Vec<usize> = self
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| {
                !wanted
                    .iter()
                    .any(|(path, interest)| path == &session.path && interest == &session.interest)
            })
            .map(|(index, _)| index)
            .collect();
        // Stopping a session can take as long as the device exchanges it is in the middle of, and
        // this runs under the `hid` lock, so it is only told to stop here.
        self.retiring.retain(|(_, thread)| !thread.is_finished());
        for index in stale.into_iter().rev() {
            let session = self.sessions.remove(index);
            let path = session.path.clone();
            if let Some(thread) = session.retire() {
                self.retiring.push((path, thread));
            }
        }
        for (path, interest) in wanted {
            if self
                .sessions
                .iter()
                .any(|session| session.path == path && session.interest == interest)
            {
                continue;
            }
            self.start_session(path, interest);
        }
    }

    fn start_session(&mut self, path: String, interest: Interest) {
        // One handle only reads, so its thread can block until a report arrives. The other sends
        // commands and reads their replies. Each handle gets its own copy of every report.
        let (Some(device), Some(reports)) = (self.open_path(&path), self.open_path(&path)) else {
            return;
        };
        let runtime = DeviceRuntime {
            mx: interest.mx.map(|index| {
                MxLive::from_state(
                    index,
                    &self.state.mx_master,
                    self.stored.mx_dpi,
                    self.stored.mx_smart_shift,
                )
            }),
            keyboard: interest.keyboard.map(|index| {
                KeyboardLive::new(index, self.state.mx_keyboard.key_actions.clone())
            }),
            g_mouse: interest.g_mouse.map(|index| {
                let mut mouse = GMouseLive::new(
                    index,
                    self.state.logitech_g_mouse.back_button_action,
                    self.state.logitech_g_mouse.forward_button_action,
                );
                mouse.dpi = self.state.logitech_g_mouse.dpi;
                mouse.lift_off = self.state.logitech_g_mouse.lift_off_distance;
                mouse.report_rate_hz = self.state.logitech_g_mouse.report_rate_hz;
                mouse.triggers = self
                    .state
                    .logitech_g_mouse
                    .triggers
                    .unwrap_or_default();
                mouse.reapply_dpi = self.stored.g_dpi;
                mouse.reapply_rate = self.stored.g_report_rate;
                mouse.reapply_triggers = self.stored.g_triggers;
                mouse.saves_profile = self.state.logitech_g_mouse.saves_to_onboard_profile;
                mouse.profile_dirty = true;
                mouse
            }),
            g_keyboard: interest.g_keyboard.map(|index| {
                let mut keyboard = GKeyboardLive::new(index);
                let state = &self.state.logitech_g_keyboard;
                keyboard.chosen = self.stored.g_lighting.then_some(GLighting {
                    brightness: state.brightness,
                    lighting: state.lighting,
                });
                keyboard.effect_indices = self.g_keyboard_effect_indices.clone();
                keyboard
            }),
        };
        // The G keyboard's key presses, read beside its HID++ reports. Opened shared like every
        // handle here, so the system keeps the keys. macOS lets an app read a keyboard only with
        // Input Monitoring, and Windows not at all; without them the session keeps its other
        // triggers for the lighting.
        let keys = interest
            .g_keyboard
            .and_then(|_| self.g_keyboard_keys.clone())
            .and_then(|keys| {
                let api = self.api.as_ref()?;
                let cpath = std::ffi::CString::new(keys.path.as_str()).ok()?;
                match api.open_path(&cpath) {
                    Ok(dev) => Some((dev, keys.shares_hidpp)),
                    Err(err) => {
                        debug!("G keyboard key reports unavailable on {}: {err}", keys.path);
                        None
                    }
                }
            });
        // A session this one replaces may still be handing the device back. Its last writes must
        // land before this one's first, so the new thread waits for it.
        let mut after = Vec::new();
        let mut index = 0;
        while index < self.retiring.len() {
            if self.retiring[index].0 == path {
                after.push(self.retiring.remove(index).1);
            } else {
                index += 1;
            }
        }
        let session = PathSession::spawn(
            path,
            interest,
            device,
            reports,
            runtime,
            self.change_hook.clone(),
            after,
        );
        if let Some((keys, shares_hidpp)) = keys {
            session.watch_keys(keys, shares_hidpp);
        }
        self.sessions.push(session);
    }

    fn open_path(&self, path: &str) -> Option<HidDevice> {
        let api = self.api.as_ref()?;
        let cpath = std::ffi::CString::new(path).ok()?;
        match api.open_path(&cpath) {
            Ok(dev) => Some(dev),
            Err(err) => {
                warn!("hidapi open_path({path}) failed: {err}");
                None
            }
        }
    }
}

impl Drop for HidManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub fn default_accessories_snapshot() -> AccessoriesSnapshot {
    AccessoriesSnapshot {
        mx_master: MxMasterState {
            connected: false,
            name: "MX Master".into(),
            connection: None,
            battery_percent: None,
            is_charging: false,
            dpi: 1600,
            min_dpi: 200,
            max_dpi: 8000,
            dpi_step: 50,
            wheel_mode: MxWheelMode::Ratchet,
            smart_shift_enabled: true,
            smart_shift_threshold: 25,
            options: MxMasterOptions {
                standard_vertical_scroll: true,
                smooth_scrolling: true,
                scroll_speed_multiplier: 1.25,
                thumbwheel_action: MxThumbwheelAction::HorizontalScroll,
                invert_thumbwheel: false,
                middle_button_action: AccessoryButtonAction::SystemDefault,
                back_button_action: AccessoryButtonAction::NavigateBack,
                forward_button_action: AccessoryButtonAction::NavigateForward,
                gesture_button_action: AccessoryButtonAction::MissionControl,
                mode_shift_button_action: AccessoryButtonAction::SystemDefault,
                haptic_panel_button_action: AccessoryButtonAction::SystemDefault,
                gestures_enabled: true,
                gesture_up_action: AccessoryButtonAction::MissionControl,
                gesture_down_action: AccessoryButtonAction::AppExpose,
                gesture_left_action: AccessoryButtonAction::SpaceLeft,
                gesture_right_action: AccessoryButtonAction::SpaceRight,
                saves_to_mouse: true,
            },
        },
        mx_keyboard: MxKeyboardState {
            connected: false,
            name: "MX Keyboard".into(),
            connection: None,
            battery_percent: None,
            is_charging: false,
            backlight_enabled: true,
            automatic_brightness: true,
            battery_saving: false,
            backlight_level: 3,
            backlight_effect: BacklightEffect::StaticLight,
            supported_effects: BacklightEffect::ALL.to_vec(),
            duration_seconds: 60,
            fn_inversion: Some(false),
            current_host: None,
            key_actions: HashMap::new(),
            backlight_available: false,
            keys: Vec::new(),
        },
        logitech_g_mouse: LogitechGMouseState {
            connected: false,
            name: "G2 Superstrike".into(),
            connection: None,
            battery_percent: None,
            is_charging: false,
            dpi: 1600,
            min_dpi: 100,
            max_dpi: 44_000,
            report_rate_hz: 1000,
            supported_report_rates: vec![125, 250, 500, 1000, 2000, 4000, 8000],
            lift_off_distance: 1,
            triggers: Some(TriggerSettings::default()),
            back_button_action: AccessoryButtonAction::SystemDefault,
            forward_button_action: AccessoryButtonAction::SystemDefault,
            saves_to_onboard_profile: true,
        },
        logitech_g_keyboard: LogitechGKeyboardState {
            connected: false,
            name: "Logitech G515 TKL".into(),
            connection: None,
            battery_percent: None,
            is_charging: false,
            brightness: 100,
            max_brightness: 100,
            lighting: default_rgb_lighting(),
            // No Off: brightness turns the lighting off.
            supported_effects: vec![
                RgbEffect::Fixed,
                RgbEffect::Breathing,
                RgbEffect::ColorCycle,
                RgbEffect::ColorWave,
            ],
            game_mode_on: false,
        },
        keychron_m3_mini: KeychronM3MiniState {
            connected: false,
            name: "Keychron M3 Mini 4K".into(),
            connection: None,
            battery_percent: None,
            is_charging: false,
            dpi: 1600,
            report_rate_hz: 1000,
            max_report_rate_hz: 4000,
            lift_off_mm: 1,
            motion_sync: true,
            angle_snapping: false,
            back_button_action: AccessoryButtonAction::NavigateBack,
            forward_button_action: AccessoryButtonAction::NavigateForward,
        },
        razer_dock: RazerDockState {
            connected: false,
            name: "Razer Thunderbolt 4 Dock Chroma".into(),
            firmware: None,
            serial_number: None,
            brightness: None,
            lighting: None,
            ports: DockLayout::empty_razer(),
        },
        satechi_hub: SatechiHubState {
            connected: false,
            name: "Satechi Thunderbolt 4 Slim Hub Pro".into(),
            ports: DockLayout::empty_satechi(),
        },
    }
}
