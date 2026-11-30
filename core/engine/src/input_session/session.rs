//! The session thread and the report pump: spawning and stopping a session, its event loop,
//! link notifications, a G keyboard's Game Mode key and lighting, and handing input effects to the
//! host.
//!
//! The session thread never holds the shared state's lock while it talks to the device: every
//! device step goes through `SessionState::with_device` (see `shared`).

// Only macOS sessions divert input. Elsewhere a session just follows a G keyboard's Game Mode key
// and lighting, and the rest is compiled so the device manager's setters read the same everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aeron_protocols::hidpp;
use tracing::debug;

use super::apply::{apply, perform_write, release};
use super::discovery::discover;
use super::telemetry::absorb_telemetry;
use super::{DeviceRuntime, DeviceWrite, Interest, SessionState};
use crate::aeron_core::now_ms;
use crate::hid_devices::ChangeHook;
use crate::hid_input::InputEffect;
use crate::hid_transport::HidTransport;
use crate::host_actions;

/// Battery isn't reported on its own reliably, so it is read on a timer, together with the rest
/// of the telemetry.
const TELEMETRY_REFRESH: Duration = Duration::from_secs(60);
/// A device that didn't finish setting up is asked again this often. Waking on a receiver brings a
/// link notification first, so this only backs that up.
const DISCOVER_RETRY: Duration = Duration::from_secs(30);
/// Smooth scrolling steps once per frame while it runs.
const SMOOTH_FRAME: Duration = Duration::from_millis(8);

enum Event {
    Report(Vec<u8>),
    /// The G keyboard was typed on. Only that a key report came; what it says is never kept.
    KeyActivity,
    /// A write was queued, live state changed, or the session is stopping.
    Wake,
}

pub struct PathSession {
    pub path: String,
    pub interest: Interest,
    pub state: Arc<SessionState>,
    stop: Arc<AtomicBool>,
    events: Sender<Event>,
    thread: Option<JoinHandle<()>>,
}

impl PathSession {
    /// `device` sends commands and reads their replies; `reports` only reads. `after` holds the
    /// threads of retired sessions on the same path: this one waits for them before it touches
    /// the device, so their hand-back can't undo what it sets up.
    pub fn spawn(
        path: String,
        interest: Interest,
        device: impl HidTransport + Send + 'static,
        reports: impl HidTransport + Send + 'static,
        runtime: DeviceRuntime,
        on_change: Option<ChangeHook>,
        after: Vec<JoinHandle<()>>,
    ) -> Self {
        let state = Arc::new(SessionState::new(runtime));
        let stop = Arc::new(AtomicBool::new(false));
        let (events, inbox) = mpsc::channel();
        let label = interest_label(&interest);

        let pump_events = events.clone();
        let pump_stop = Arc::clone(&stop);
        // Not joined: it may be blocked in a read until the device sends something or goes away.
        // It ends then, once it sees the session is gone.
        let _ = thread::Builder::new()
            .name(format!("aeron-hid-read-{label}"))
            .spawn(move || pump(reports, pump_events, pump_stop));

        let thread_state = Arc::clone(&state);
        let thread_stop = Arc::clone(&stop);
        let thread_path = path.clone();
        let thread = thread::Builder::new()
            .name(format!("aeron-hid-{label}"))
            .spawn(move || {
                for earlier in after {
                    let _ = earlier.join();
                }
                reader(thread_path, device, thread_state, thread_stop, inbox, on_change)
            })
            .ok();
        Self {
            path,
            interest,
            state,
            stop,
            events,
            thread,
        }
    }

    /// Watches the G keyboard's own key reports on `keys`, a read-only handle on its keyboard
    /// collection, so the session can put the chosen lighting back when the keyboard is typed on
    /// after a pause (see `GKeyboardLive::key_activity`). The handle belongs to this session: its
    /// pump ends once the session has stopped.
    ///
    /// `shares_hidpp` is set when the keyboard collection is on the session's own path (a
    /// keyboard connected by Bluetooth): HID++ reports arrive on it too and aren't key presses.
    pub fn watch_keys(&self, keys: impl HidTransport + Send + 'static, shares_hidpp: bool) {
        let events = self.events.clone();
        let stop = Arc::clone(&self.stop);
        let label = interest_label(&self.interest);
        // Not joined, like the report pump: it may be blocked until the next key press.
        let _ = thread::Builder::new()
            .name(format!("aeron-hid-keys-{label}"))
            .spawn(move || key_pump(keys, events, stop, shares_hidpp));
    }

    /// Lets the session act on a queued write or changed live state now.
    pub fn wake(&self) {
        let _ = self.events.send(Event::Wake);
    }

    /// Tells the session to stop and returns at once. The thread finishes the device step it is
    /// in, hands the device back and ends; join the handle to wait for that.
    pub fn retire(mut self) -> Option<JoinHandle<()>> {
        self.stop.store(true, Ordering::Relaxed);
        self.wake();
        self.thread.take()
    }

    /// Stops the session and waits until it has handed the device back. This can take as long as
    /// the device step in progress; don't call it where a setter may be waiting.
    pub fn stop(self) {
        if let Some(thread) = self.retire() {
            let _ = thread.join();
        }
    }
}

/// Blocks on the report handle and forwards each report to the session.
fn pump(dev: impl HidTransport, events: Sender<Event>, stop: Arc<AtomicBool>) {
    let mut buf = [0u8; 64];
    let mut backoff = Duration::from_millis(50);
    while !stop.load(Ordering::Relaxed) {
        match dev.read_timeout(&mut buf, -1) {
            Ok(0) => {}
            Ok(n) => {
                backoff = Duration::from_millis(50);
                if stop.load(Ordering::Relaxed) || events.send(Event::Report(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            // Unplugged: the next device scan stops the session. Until then, retry slowly.
            Err(_) => {
                thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(2));
            }
        }
    }
}

/// Blocks on the keyboard collection and tells the session each time a report arrives. Nothing
/// of the report is passed on or logged: it holds what the user typed.
fn key_pump(keys: impl HidTransport, events: Sender<Event>, stop: Arc<AtomicBool>, shares_hidpp: bool) {
    let mut buf = [0u8; 64];
    let mut seen_key = false;
    debug!(shares_hidpp, "G keyboard key reports: listening");
    while !stop.load(Ordering::Relaxed) {
        match keys.read_timeout(&mut buf, -1) {
            Ok(0) => {}
            Ok(n) => {
                if shares_hidpp && hidpp::normalize_report(&buf[..n]).is_some() {
                    continue;
                }
                if !seen_key {
                    seen_key = true;
                    debug!("G keyboard key reports: first one received");
                }
                if stop.load(Ordering::Relaxed) || events.send(Event::KeyActivity).is_err() {
                    break;
                }
            }
            // Unplugged, or a handle the system won't let this app read (Windows keeps keyboards
            // to itself). The other lighting triggers still work, and a new session opens the
            // collection again.
            Err(err) => {
                debug!("G keyboard key reports stopped: {err}");
                break;
            }
        }
    }
}

/// Replies to a host's requests. This app's requests carry software IDs 1 to 15, and the session
/// reads their replies on its command handle; the copy the report handle also receives is not a
/// device event. Events carry software ID 0.
pub(super) fn is_own_reply(report: &[u8]) -> bool {
    let Some(norm) = hidpp::normalize_report(report) else {
        return false;
    };
    if norm.len() < 5 {
        return false;
    }
    match norm[2] {
        // HID++ 1.0 register replies and errors.
        0x80..=0x83 | 0x8F => true,
        // HID++ 1.0 notifications (link changes and the like). Their fourth byte is data, not a
        // function and software ID, and no device has this many features.
        0x40..=0x7F => false,
        // HID++ 2.0 error: feature, function | software ID, error code.
        0xFF => norm[4] & 0x0F != 0,
        _ => norm[3] & 0x0F != 0,
    }
}

fn interest_label(interest: &Interest) -> String {
    let mut parts = Vec::new();
    if interest.mx.is_some() {
        parts.push("mx");
    }
    if interest.keyboard.is_some() {
        parts.push("keys");
    }
    if interest.g_mouse.is_some() {
        parts.push("g");
    }
    if interest.g_keyboard.is_some() {
        parts.push("gkeys");
    }
    if parts.is_empty() {
        "hid".into()
    } else {
        parts.join("-")
    }
}

fn reader(
    path: String,
    dev: impl HidTransport,
    state: Arc<SessionState>,
    stop: Arc<AtomicBool>,
    inbox: Receiver<Event>,
    on_change: Option<ChangeHook>,
) {
    debug!("HID input loop started for {path}");
    // Republishes the snapshot after work that can change what it shows.
    let changed = || {
        if let Some(hook) = &on_change {
            hook();
        }
    };
    state.with_device(|live| start(&dev, live));
    changed();
    let mut last_telemetry = Instant::now();
    let mut last_discover = Instant::now();
    let mut smoothing = false;
    while !stop.load(Ordering::Relaxed) {
        let needs_discover = {
            let live = state.live();
            live.mx.as_ref().is_some_and(|mx| mx.features.reprog.is_none() && mx.features.wheel.is_none())
                || live.keyboard.as_ref().is_some_and(|keyboard| keyboard.reprog.is_none() && !keyboard.actions.is_empty())
                || live.g_mouse.as_ref().is_some_and(|mouse| mouse.spy.is_none() && mouse.wants_spy())
        };
        if needs_discover && last_discover.elapsed() >= DISCOVER_RETRY {
            last_discover = Instant::now();
            state.with_device(|live| {
                discover(&dev, live);
                absorb_telemetry(&dev, live);
                apply(&dev, live);
            });
            changed();
        }
        // Sleep until a report, a queued write or the next timed job.
        let timeout = if smoothing {
            SMOOTH_FRAME
        } else {
            let mut due = last_telemetry + TELEMETRY_REFRESH;
            if needs_discover {
                due = due.min(last_discover + DISCOVER_RETRY);
            }
            due.saturating_duration_since(Instant::now())
        };
        let mut key_activity = false;
        let report = match inbox.recv_timeout(timeout) {
            Ok(Event::Report(report)) => Some(report),
            Ok(Event::KeyActivity) => {
                key_activity = true;
                None
            }
            Ok(Event::Wake) | Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some(report) = report.as_deref() {
            tracing::trace!(report = ?&report[..report.len().min(8)], own = is_own_reply(report), "session report");
        }
        let report = report.filter(|report| !is_own_reply(report));
        let now_ms = now_ms();
        let mut effects = Vec::new();
        let mut toggle_wheel = false;
        let mut writes = Vec::new();
        let mut relink = false;
        // The Game Mode key was pressed: the snapshot to publish again.
        let mut game_mode_changed = false;
        // The G keyboard's lighting to put back.
        let mut g_lighting = None;
        {
            // No device I/O in this block: it only handles the report and collects the writes.
            let mut shared = state.lock();
            let shared = &mut *shared;
            let live = &mut shared.live;
            if let Some(report) = report.as_deref() {
                relink |= note_link_event(live, report);
            }
            let sign = scroll_sign(
                live.mx
                    .as_ref()
                    .is_some_and(|mx| mx.options.standard_vertical_scroll),
            );
            if let Some(report) = report.as_deref() {
                if let Some(mx) = live.mx.as_mut() {
                    for effect in mx.handle_report(report, now_ms, sign) {
                        if matches!(effect, InputEffect::ToggleWheel) {
                            toggle_wheel = true;
                        } else {
                            effects.push(effect);
                        }
                    }
                }
                if let Some(keyboard) = live.keyboard.as_mut() {
                    effects.extend(keyboard.handle_report(report));
                }
                if let Some(mouse) = live.g_mouse.as_mut() {
                    effects.extend(mouse.handle_report(report));
                }
                if let Some(keyboard) = live.g_keyboard.as_mut() {
                    let outcome = keyboard.handle_report(report, Instant::now());
                    game_mode_changed |= outcome.game_mode_changed;
                    if outcome.reapply_effect {
                        g_lighting = Some(DeviceWrite::GKeyboardLighting {
                            brightness: false,
                            effect: true,
                            idle: outcome.idle,
                        });
                    }
                }
            }
            // Typed on after a pause, the keyboard has reloaded its onboard lighting.
            if key_activity && live.g_keyboard.as_mut().is_some_and(|keyboard| keyboard.key_activity(Instant::now())) {
                debug!("G keyboard: typed on after a pause, putting the lighting back");
                g_lighting = Some(DeviceWrite::GKeyboardLighting { brightness: false, effect: true, idle: false });
            }
            // Back from sleep or out of range, the keyboard shows its onboard lighting.
            if live.g_keyboard.as_mut().is_some_and(|keyboard| keyboard.take_relinked(Instant::now())) {
                g_lighting = Some(DeviceWrite::GKeyboardLighting { brightness: true, effect: true, idle: false });
            }
            smoothing = false;
            if let Some(mx) = live.mx.as_mut() {
                if let Some(effect) = mx.step_smooth() {
                    effects.push(effect);
                    smoothing = true;
                }
            }
            if let Some(keyboard) = live.keyboard.as_mut() {
                if std::mem::take(&mut keyboard.backlight_changed) {
                    DeviceWrite::KeyboardReadBacklight.queue_into(&mut shared.pending);
                }
            }
            if live.mx.as_ref().is_some_and(|mx| mx.dirty)
                || live.keyboard.as_ref().is_some_and(|keyboard| keyboard.dirty)
                || live.g_mouse.as_ref().is_some_and(|mouse| mouse.dirty)
            {
                writes.push(DeviceWrite::Reapply);
            }
            writes.append(&mut shared.pending);
            if let Some(write) = g_lighting {
                // Merged with a lighting write the manager queued, so the lighting goes once.
                write.queue_into(&mut writes);
            }
            if toggle_wheel {
                if let Some(mx) = live.mx.as_mut() {
                    let mode = mx.toggle_wheel();
                    writes.push(DeviceWrite::MxSmartShift {
                        mode,
                        enabled: mx.smart_shift_enabled,
                        threshold: mx.smart_shift_threshold,
                    });
                }
            }
        }
        // First, before any device I/O: a queued write or setting a device up again can take a
        // second, and the button press or scroll in this report must not wait for it.
        dispatch(&effects);
        let mut state_changed = game_mode_changed;
        if !writes.is_empty() {
            state.with_device(|live| {
                for write in writes {
                    perform_write(&dev, live, write);
                }
            });
            state_changed = true;
        }
        if relink {
            state.with_device(|live| {
                discover(&dev, live);
                absorb_telemetry(&dev, live);
                apply(&dev, live);
            });
            state_changed = true;
        }
        if last_telemetry.elapsed() >= TELEMETRY_REFRESH {
            last_telemetry = Instant::now();
            state.with_device(|live| absorb_telemetry(&dev, live));
            state_changed = true;
        }
        if state_changed {
            changed();
        }
    }
    state.with_device(|live| release(&dev, live));
    debug!("HID input loop stopped for {path}");
}

/// Handles a receiver link notification. True if the device it names linked up and must be set
/// up again.
pub(super) fn note_link_event(live: &mut DeviceRuntime, report: &[u8]) -> bool {
    let Some((index, up)) = hidpp::receiver_link_event(report) else {
        return false;
    };
    let mut relink = false;
    // Only the device that linked: a keyboard waking on the same Bolt receiver must not
    // re-run the mouse's diversions and profile read.
    if let Some(mx) = live.mx.as_mut().filter(|mx| mx.device_index == index) {
        mx.dirty |= up;
        relink |= up;
    }
    if let Some(keyboard) = live.keyboard.as_mut().filter(|k| k.device_index == index) {
        keyboard.dirty |= up;
        relink |= up;
    }
    if let Some(mouse) = live.g_mouse.as_mut().filter(|m| m.device_index == index) {
        // A power-cycled mouse has dropped spy reporting and its button map either way.
        mouse.link_changed();
        if up {
            mouse.dirty = true;
            mouse.profile_dirty = true;
            relink = true;
        }
    }
    // Game Mode may have been switched while the keyboard was out of reach; setting it up again
    // reads it back. It comes back on its onboard lighting, too.
    if let Some(keyboard) = live.g_keyboard.as_mut().filter(|keyboard| keyboard.device_index == index) {
        keyboard.relinked |= up;
        relink |= up;
    }
    relink
}

fn scroll_sign(standard: bool) -> f64 {
    #[cfg(target_os = "macos")]
    {
        crate::input_perform::scroll_sign(standard)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if standard { 1.0 } else { -1.0 }
    }
}

fn dispatch(effects: &[InputEffect]) {
    for effect in effects {
        match effect {
            InputEffect::Host(token) => host_actions::emit(token),
            InputEffect::ToggleWheel => {}
            other => {
                #[cfg(target_os = "macos")]
                crate::input_perform::perform(other);
                #[cfg(not(target_os = "macos"))]
                let _ = other;
            }
        }
    }
}

/// The session's first contact: link notifications on, then discovery, telemetry and the
/// settings the app wants on the device.
pub(super) fn start(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    let _ = dev.write(&hidpp::ENABLE_RECEIVER_NOTIFICATIONS);
    discover(dev, live);
    absorb_telemetry(dev, live);
    apply(dev, live);
}
