//! The session thread and the report pump: spawning and stopping a session, its event loop,
//! link notifications, and handing input effects to the host.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aeron_protocols::hidpp::{self, SOFTWARE_ID};
use hidapi::HidDevice;
use tracing::debug;

use super::apply::{apply, perform_write, release};
use super::discovery::discover;
use super::telemetry::{absorb_telemetry, poll_battery};
use super::{DeviceRuntime, DeviceWrite, Interest};
use crate::hid_devices::ChangeHook;
use crate::hid_input::InputEffect;
use crate::hid_transport::HidTransport;
use crate::host_actions;

/// Battery isn't reported on its own reliably, so it is read on a timer.
const BATTERY_REFRESH: Duration = Duration::from_secs(60);
/// A device that didn't finish setting up is asked again this often. Waking on a receiver brings a
/// link notification first, so this only backs that up.
const DISCOVER_RETRY: Duration = Duration::from_secs(30);
/// Smooth scrolling steps once per frame while it runs.
const SMOOTH_FRAME: Duration = Duration::from_millis(8);

enum Event {
    Report(Vec<u8>),
    /// A write was queued, live state changed, or the session is stopping.
    Wake,
}

pub struct PathSession {
    pub path: String,
    pub interest: Interest,
    pub runtime: Arc<Mutex<DeviceRuntime>>,
    stop: Arc<AtomicBool>,
    events: Sender<Event>,
    thread: Option<JoinHandle<()>>,
}

impl PathSession {
    pub fn spawn(
        path: String,
        interest: Interest,
        device: HidDevice,
        reports: HidDevice,
        runtime: DeviceRuntime,
        on_change: Option<ChangeHook>,
    ) -> Self {
        let runtime = Arc::new(Mutex::new(runtime));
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

        let thread_runtime = Arc::clone(&runtime);
        let thread_stop = Arc::clone(&stop);
        let thread_path = path.clone();
        let thread = thread::Builder::new()
            .name(format!("aeron-hid-{label}"))
            .spawn(move || reader(thread_path, device, thread_runtime, thread_stop, inbox, on_change))
            .ok();
        Self {
            path,
            interest,
            runtime,
            stop,
            events,
            thread,
        }
    }

    /// Lets the session act on a queued write or changed live state now.
    pub fn wake(&self) {
        let _ = self.events.send(Event::Wake);
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Blocks on the report handle and forwards each report to the session.
fn pump(dev: HidDevice, events: Sender<Event>, stop: Arc<AtomicBool>) {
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

/// Replies to this app's own requests. The session reads them on its command handle; the copy the
/// report handle also receives is not a device event.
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
        // HID++ 2.0 error: feature, function | software ID, error code.
        0xFF => norm[4] & 0x0F == SOFTWARE_ID,
        _ => norm[3] & 0x0F == SOFTWARE_ID,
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
    if parts.is_empty() {
        "hid".into()
    } else {
        parts.join("-")
    }
}

fn reader(
    path: String,
    dev: HidDevice,
    runtime: Arc<Mutex<DeviceRuntime>>,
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
    {
        let Ok(mut live) = runtime.lock() else {
            return;
        };
        start(&dev, &mut live);
    }
    changed();
    let mut last_battery = Instant::now();
    let mut last_discover = Instant::now();
    let mut smoothing = false;
    while !stop.load(Ordering::Relaxed) {
        let needs_discover = runtime.lock().ok().is_some_and(|live| {
            live.mx.as_ref().is_some_and(|mx| mx.features.reprog.is_none() && mx.features.wheel.is_none())
                || live.keyboard.as_ref().is_some_and(|keyboard| keyboard.reprog.is_none() && !keyboard.actions.is_empty())
                || live.g_mouse.as_ref().is_some_and(|mouse| mouse.spy.is_none() && mouse.wants_spy())
        });
        if needs_discover && last_discover.elapsed() >= DISCOVER_RETRY {
            last_discover = Instant::now();
            if let Ok(mut live) = runtime.lock() {
                discover(&dev, &mut live);
                absorb_telemetry(&dev, &mut live);
                apply(&dev, &mut live);
            }
            changed();
        }
        // Sleep until a report, a queued write or the next timed job.
        let timeout = if smoothing {
            SMOOTH_FRAME
        } else {
            let mut due = last_battery + BATTERY_REFRESH;
            if needs_discover {
                due = due.min(last_discover + DISCOVER_RETRY);
            }
            due.saturating_duration_since(Instant::now())
        };
        let report = match inbox.recv_timeout(timeout) {
            Ok(Event::Report(report)) => Some(report),
            Ok(Event::Wake) | Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let report = report.filter(|report| !is_own_reply(report));
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        let mut effects = Vec::new();
        let mut toggle_wheel = false;
        let mut writes = Vec::new();
        let mut relink = false;
        {
            let Ok(mut live) = runtime.lock() else {
                break;
            };
            if let Some(report) = report.as_deref() {
                relink |= note_link_event(&mut live, report);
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
                    DeviceWrite::KeyboardReadBacklight.queue_into(&mut live.pending);
                }
            }
            if live.mx.as_ref().is_some_and(|mx| mx.dirty)
                || live.keyboard.as_ref().is_some_and(|keyboard| keyboard.dirty)
                || live.g_mouse.as_ref().is_some_and(|mouse| mouse.dirty)
            {
                writes.push(DeviceWrite::Reapply);
            }
            writes.append(&mut live.pending);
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
        let mut state_changed = false;
        if !writes.is_empty() {
            let Ok(mut live) = runtime.lock() else {
                break;
            };
            for write in writes {
                perform_write(&dev, &mut live, write);
            }
            state_changed = true;
        }
        if relink {
            if let Ok(mut live) = runtime.lock() {
                discover(&dev, &mut live);
                absorb_telemetry(&dev, &mut live);
                apply(&dev, &mut live);
            }
            state_changed = true;
        }
        dispatch(&effects);
        if last_battery.elapsed() >= BATTERY_REFRESH {
            last_battery = Instant::now();
            if let Ok(mut live) = runtime.lock() {
                poll_battery(&dev, &mut live);
                absorb_telemetry(&dev, &mut live);
            }
            state_changed = true;
        }
        if state_changed {
            changed();
        }
    }
    if let Ok(mut live) = runtime.lock() {
        release(&dev, &mut live);
    }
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

const RECEIVER_NOTIFICATIONS: [u8; 7] = [0x10, 0xFF, 0x80, 0x00, 0x00, 0x01, 0x00];

/// The session's first contact: link notifications on, then discovery, telemetry and the
/// settings the app wants on the device.
pub(super) fn start(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    let _ = dev.write(&RECEIVER_NOTIFICATIONS);
    discover(dev, live);
    absorb_telemetry(dev, live);
    apply(dev, live);
}
