//! One session per HID path, on two handles. A pump thread blocks on the first until the device
//! sends a report. The session thread owns the second, sends commands on it and reads their
//! replies there. It sleeps until a report, a queued write, or a timed job is due, so an idle
//! device costs no wakeups.

// Input sessions run only on macOS. The device manager compiles their types everywhere so its
// setters read the same on every platform; elsewhere they are never started.
#![cfg_attr(not(target_os = "macos"), allow(dead_code, unused_imports))]

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aeron_protocols::hidpp::{
    self, ControlInfo, MxWheelMode, SOFTWARE_ID, CID_BACK_BUTTON, CID_FORWARD_BUTTON,
    CID_GESTURE_THUMB_BUTTON, CID_HAPTIC_PANEL_BUTTON, CID_MIDDLE_BUTTON, CID_MODE_SHIFT_BUTTON,
};
use aeron_protocols::logitech_g::{self, TriggerSettings, SIDE_BUTTON_BACK, SIDE_BUTTON_FORWARD};
use aeron_protocols::logitech_keyboard::{self, BacklightEffect};
use aeron_protocols::models::AccessoryButtonAction;
use hidapi::HidDevice;

use crate::hid_transport::HidTransport;
use tracing::debug;

use crate::hid_devices::ChangeHook;
use crate::hid_input::{
    button_diversions, diverts_thumbwheel, diverts_wheel, GMouseLive, InputEffect, KeyboardLive,
    MxLive,
};
use crate::host_actions;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interest {
    pub mx: Option<u8>,
    pub keyboard: Option<u8>,
    pub g_mouse: Option<u8>,
}

pub enum DeviceWrite {
    Reapply,
    MxDpi(u16),
    MxSmartShift {
        mode: MxWheelMode,
        enabled: bool,
        threshold: u8,
    },
    /// Backlight function 1. `duration_seconds` is `None` unless the timeout itself changed, so a
    /// level change doesn't overwrite the keyboard's separate typing and charging timeouts.
    KeyboardBacklightConfig {
        enabled: bool,
        auto_brightness: bool,
        battery_saving: bool,
        level: u8,
        duration_seconds: Option<u16>,
    },
    /// Backlight function 3. Sent on its own: re-sending it restarts animated effects.
    KeyboardBacklightEffect(BacklightEffect),
    /// Re-read the backlight after the keyboard reported a change made on it.
    KeyboardReadBacklight,
    KeyboardFn {
        standard: bool,
        host: u8,
    },
    GDpi { dpi: u16, lod: u8 },
    GReportRate(u16),
    GTriggers(TriggerSettings),
}

pub struct DeviceRuntime {
    pub mx: Option<MxLive>,
    pub keyboard: Option<KeyboardLive>,
    pub g_mouse: Option<GMouseLive>,
    pub pending: Vec<DeviceWrite>,
}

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

impl DeviceWrite {
    /// Queues `self`, dropping an older queued write it supersedes so a burst of slider changes
    /// sends only the newest value.
    pub fn queue_into(self, pending: &mut Vec<DeviceWrite>) {
        match self {
            DeviceWrite::KeyboardBacklightConfig {
                enabled,
                auto_brightness,
                battery_saving,
                level,
                duration_seconds,
            } => {
                let mut duration = duration_seconds;
                pending.retain(|write| match write {
                    DeviceWrite::KeyboardBacklightConfig {
                        duration_seconds: older,
                        ..
                    } => {
                        duration = duration.or(*older);
                        false
                    }
                    _ => true,
                });
                pending.push(DeviceWrite::KeyboardBacklightConfig {
                    enabled,
                    auto_brightness,
                    battery_saving,
                    level,
                    duration_seconds: duration,
                });
            }
            DeviceWrite::KeyboardBacklightEffect(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::KeyboardBacklightEffect(_)));
                pending.push(self);
            }
            DeviceWrite::KeyboardReadBacklight => {
                if !pending.iter().any(|write| matches!(write, DeviceWrite::KeyboardReadBacklight)) {
                    pending.push(self);
                }
            }
            DeviceWrite::KeyboardFn { .. } => {
                pending.retain(|write| !matches!(write, DeviceWrite::KeyboardFn { .. }));
                pending.push(self);
            }
            DeviceWrite::MxDpi(_) => {
                pending.retain(|write| !matches!(write, DeviceWrite::MxDpi(_)));
                pending.push(self);
            }
            other => pending.push(other),
        }
    }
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
fn is_own_reply(report: &[u8]) -> bool {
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
fn note_link_event(live: &mut DeviceRuntime, report: &[u8]) -> bool {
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
fn start(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    let _ = dev.write(&RECEIVER_NOTIFICATIONS);
    discover(dev, live);
    absorb_telemetry(dev, live);
    apply(dev, live);
}

fn gained(before: Option<u8>, after: Option<u8>) -> bool {
    before.is_none() && after.is_some()
}

fn discover(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        let index = mx.device_index;
        let before = mx.features;
        mx.features.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4);
        mx.features.wheel = resolve(dev, index, hidpp::FEATURE_HI_RES_WHEEL);
        mx.features.thumb = resolve(dev, index, hidpp::FEATURE_THUMBWHEEL);
        mx.features.dpi = resolve(dev, index, hidpp::FEATURE_ADJUSTABLE_DPI);
        mx.features.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        mx.features.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(enhanced) = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT_ENHANCED) {
            mx.features.smart = Some(enhanced);
            mx.features.smart_enhanced = true;
        } else if mx.features.smart.is_none() || before.smart_enhanced {
            mx.features.smart = resolve(dev, index, hidpp::FEATURE_SMART_SHIFT);
            mx.features.smart_enhanced = false;
        }
        if gained(before.reprog, mx.features.reprog)
            || gained(before.wheel, mx.features.wheel)
            || gained(before.thumb, mx.features.thumb)
            || gained(before.dpi, mx.features.dpi)
            || gained(before.smart, mx.features.smart)
            || gained(before.battery_unified, mx.features.battery_unified)
            || gained(before.battery_legacy, mx.features.battery_legacy)
        {
            mx.dirty = true;
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        let index = keyboard.device_index;
        let before_reprog = keyboard.reprog;
        let before_unified = keyboard.battery_unified;
        let before_legacy = keyboard.battery_legacy;
        keyboard.reprog = resolve(dev, index, hidpp::FEATURE_REPROG_CONTROLS_V4);
        keyboard.backlight_feature =
            resolve(dev, index, logitech_keyboard::FEATURE_BACKLIGHT).or(keyboard.backlight_feature);
        keyboard.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        keyboard.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(feature) = keyboard.reprog {
            if keyboard.keys.is_empty() {
                keyboard.keys = read_key_controls(dev, index, feature);
            }
        }
        if gained(before_reprog, keyboard.reprog)
            || gained(before_unified, keyboard.battery_unified)
            || gained(before_legacy, keyboard.battery_legacy)
        {
            keyboard.dirty = true;
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        let index = mouse.device_index;
        let before_spy = mouse.spy;
        let before_unified = mouse.battery_unified;
        let before_legacy = mouse.battery_legacy;
        mouse.spy = resolve(dev, index, logitech_g::FEATURE_MOUSE_BUTTON_SPY);
        mouse.battery_unified = resolve(dev, index, hidpp::FEATURE_UNIFIED_BATTERY);
        mouse.battery_legacy = resolve(dev, index, hidpp::FEATURE_BATTERY_STATUS);
        if let Some(feature) = mouse.spy {
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
            if let Some(reply) = exchange(dev, &packet) {
                if reply.len() > 4 {
                    mouse.button_count = reply[4];
                }
            }
        }
        if gained(before_spy, mouse.spy)
            || gained(before_unified, mouse.battery_unified)
            || gained(before_legacy, mouse.battery_legacy)
        {
            mouse.dirty = true;
        }
    }
}

fn read_key_controls(dev: &dyn HidTransport, device_index: u8, feature: u8) -> Vec<hidpp::KeyControl> {
    let count_packet = hidpp::make_long_packet(device_index, feature, 0, SOFTWARE_ID, &[]);
    let Some(count_reply) = exchange(dev, &count_packet) else {
        return Vec::new();
    };
    if count_reply.len() < 5 || hidpp::is_error_response(&count_reply) {
        return Vec::new();
    }
    let mut keys = Vec::new();
    for control_index in 0..count_reply[4] {
        let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &[control_index]);
        let Some(reply) = exchange(dev, &packet) else {
            continue;
        };
        if let Some(control) = hidpp::parse_key_control(&reply) {
            if (1..=12).contains(&control.f_key_position) {
                keys.push(control);
            }
        }
    }
    keys
}

fn perform_write(dev: &dyn HidTransport, live: &mut DeviceRuntime, write: DeviceWrite) {
    match write {
        DeviceWrite::Reapply => apply(dev, live),
        DeviceWrite::MxDpi(dpi) => {
            let Some(mx) = live.mx.as_ref() else {
                return;
            };
            let Some(feature) = mx.features.dpi else {
                return;
            };
            let packet = hidpp::set_sensor_dpi_packet(mx.device_index, feature, dpi, 0);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::MxSmartShift {
            mode,
            enabled,
            threshold,
        } => {
            let Some(mx) = live.mx.as_ref() else {
                return;
            };
            let Some(feature) = mx.features.smart else {
                return;
            };
            let packet = hidpp::set_smart_shift_packet(
                mx.device_index,
                feature,
                mx.features.smart_enhanced,
                mode,
                enabled,
                threshold,
            );
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::KeyboardBacklightConfig {
            enabled,
            auto_brightness,
            battery_saving,
            level,
            duration_seconds,
        } => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            let Some(feature) = backlight_feature(dev, keyboard) else {
                return;
            };
            if keyboard.backlight.is_none() {
                read_backlight(dev, keyboard, feature);
            }
            // Never write placeholders over settings the keyboard hasn't reported yet.
            let Some(mut config) = keyboard.backlight else {
                return;
            };
            config.is_enabled = enabled;
            config.level = level;
            config.set_automatic_brightness(auto_brightness);
            config.set_battery_saving(battery_saving);
            if let Some(seconds) = duration_seconds {
                config.set_duration_seconds(seconds);
            }
            let params = logitech_keyboard::set_backlight_config_params(&config);
            let packet = hidpp::make_long_packet(keyboard.device_index, feature, 1, SOFTWARE_ID, &params);
            if exchange_patient(dev, &packet).is_some() {
                keyboard.backlight = Some(config);
            }
            // Show what the keyboard actually uses.
            read_backlight(dev, keyboard, feature);
        }
        DeviceWrite::KeyboardBacklightEffect(effect) => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            let Some(feature) = backlight_feature(dev, keyboard) else {
                return;
            };
            let packet =
                hidpp::make_long_packet(keyboard.device_index, feature, 3, SOFTWARE_ID, &[effect as u8]);
            if exchange_patient(dev, &packet).is_some() {
                keyboard.backlight_effect = Some(effect);
            }
            read_backlight(dev, keyboard, feature);
        }
        DeviceWrite::KeyboardReadBacklight => {
            let Some(keyboard) = live.keyboard.as_mut() else {
                return;
            };
            if let Some(feature) = backlight_feature(dev, keyboard) {
                read_backlight(dev, keyboard, feature);
            }
        }
        DeviceWrite::KeyboardFn { standard, host } => {
            let Some(keyboard) = live.keyboard.as_ref() else {
                return;
            };
            let Some(feature) = resolve(
                dev,
                keyboard.device_index,
                logitech_keyboard::FEATURE_FN_INVERSION,
            ) else {
                return;
            };
            let packet = hidpp::make_long_packet(
                keyboard.device_index,
                feature,
                1,
                SOFTWARE_ID,
                &[host, u8::from(standard)],
            );
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GDpi { dpi, lod } => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.dpi = dpi;
            mouse.lift_off = lod;
            mouse.reapply_dpi = true;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_DPI) else {
                return;
            };
            let params = logitech_g::set_sensor_dpi_params(dpi, lod);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 6, SOFTWARE_ID, &params);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GReportRate(hz) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.report_rate_hz = hz;
            mouse.reapply_rate = true;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(index) = logitech_g::report_rate_index(hz) else {
                return;
            };
            let Some(feature) = resolve(
                dev,
                mouse.device_index,
                logitech_g::FEATURE_EXTENDED_REPORT_RATE,
            ) else {
                return;
            };
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 3, SOFTWARE_ID, &[index]);
            let _ = exchange(dev, &packet);
        }
        DeviceWrite::GTriggers(triggers) => {
            let Some(mouse) = live.g_mouse.as_mut() else {
                return;
            };
            mouse.triggers = triggers;
            mouse.profile_dirty = true;
            set_host_mode(dev, mouse.device_index, true);
            let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_ANALOG_TRIGGERS)
            else {
                return;
            };
            for key in [0u8, 1u8] {
                let params = logitech_g::set_trigger_params(key, triggers);
                let packet =
                    hidpp::make_long_packet(mouse.device_index, feature, 1, SOFTWARE_ID, &params);
                let _ = exchange(dev, &packet);
            }
        }
    }
}

fn apply(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        if mx.dirty {
            apply_mx(dev, mx);
            mx.dirty = false;
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        if keyboard.dirty {
            apply_keyboard(dev, keyboard, false);
            keyboard.dirty = false;
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        if mouse.dirty {
            apply_g_mouse(dev, mouse, false);
            mouse.dirty = false;
        }
    }
}

fn release(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        release_mx(dev, mx);
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        apply_keyboard(dev, keyboard, true);
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        apply_g_mouse(dev, mouse, true);
    }
}

fn apply_mx(dev: &dyn HidTransport, mx: &MxLive) {
    let index = mx.device_index;
    if let Some(feature) = mx.features.wheel {
        let packet = hidpp::set_wheel_mode_packet(index, feature, diverts_wheel(&mx.options));
        let _ = exchange(dev, &packet);
    }
    if let Some(feature) = mx.features.thumb {
        let packet = hidpp::set_thumbwheel_reporting_packet(
            index,
            feature,
            diverts_thumbwheel(&mx.options),
        );
        let _ = exchange(dev, &packet);
    }
    if let Some(feature) = mx.features.reprog {
        for control in button_diversions(&mx.options) {
            send_control(dev, index, feature, control.cid, control.diverted, control.raw_xy);
        }
        save_mx_remaps(dev, mx);
    }
    if mx.reapply_dpi {
        if let Some(feature) = mx.features.dpi {
            let packet = hidpp::set_sensor_dpi_packet(index, feature, mx.dpi, 0);
            let _ = exchange(dev, &packet);
        }
    }
    if mx.reapply_smart_shift {
        if let Some(feature) = mx.features.smart {
            let packet = hidpp::set_smart_shift_packet(
                index,
                feature,
                mx.features.smart_enhanced,
                mx.wheel_mode,
                mx.smart_shift_enabled,
                mx.smart_shift_threshold,
            );
            let _ = exchange(dev, &packet);
        }
    }
}

fn release_mx(dev: &dyn HidTransport, mx: &MxLive) {
    let index = mx.device_index;
    if let Some(feature) = mx.features.wheel {
        let _ = exchange(dev, &hidpp::set_wheel_mode_packet(index, feature, false));
    }
    if let Some(feature) = mx.features.thumb {
        let _ = exchange(dev, &hidpp::set_thumbwheel_reporting_packet(index, feature, false));
    }
    if let Some(feature) = mx.features.reprog {
        for control in button_diversions(&mx.options) {
            send_control(dev, index, feature, control.cid, false, false);
        }
    }
}

fn send_control(dev: &dyn HidTransport, device_index: u8, feature: u8, cid: u16, diverted: bool, raw_xy: bool) {
    let packet = hidpp::set_control_reporting_packet(device_index, feature, cid, diverted, raw_xy);
    let reply = exchange(dev, &packet);
    // `exchange` returns None for an error reply as well as a timeout; fall back on either, like the old app.
    if diverted && raw_xy && reply.is_none() {
        let fallback = hidpp::set_control_reporting_packet(device_index, feature, cid, true, false);
        let _ = exchange(dev, &fallback);
    }
}

fn apply_keyboard(dev: &dyn HidTransport, keyboard: &mut KeyboardLive, release_all: bool) {
    let Some(feature) = keyboard.reprog else {
        return;
    };
    let wanted: Vec<(u16, bool)> = keyboard
        .keys
        .iter()
        .filter(|key| key.divertable)
        .map(|key| {
            let diverted = !release_all && keyboard.actions.contains_key(&key.f_key_position);
            (key.cid, diverted)
        })
        .collect();
    for (cid, diverted) in wanted {
        if !diverted && !keyboard.diverted.contains(&cid) {
            continue;
        }
        let packet = hidpp::set_control_reporting_packet(
            keyboard.device_index,
            feature,
            cid,
            diverted,
            false,
        );
        if exchange(dev, &packet).is_some() {
            if diverted {
                keyboard.diverted.insert(cid);
            } else {
                keyboard.diverted.remove(&cid);
            }
        }
    }
}

fn apply_g_mouse(dev: &dyn HidTransport, mouse: &mut GMouseLive, release_all: bool) {
    if release_all {
        release_g_buttons(dev, mouse, true);
        set_host_mode(dev, mouse.device_index, false);
        return;
    }
    set_host_mode(dev, mouse.device_index, true);
    write_g_triggers(dev, mouse.device_index, mouse.triggers);
    if mouse.reapply_dpi {
        if let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_DPI) {
            let params = logitech_g::set_sensor_dpi_params(mouse.dpi, mouse.lift_off);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 6, SOFTWARE_ID, &params);
            let _ = exchange(dev, &packet);
        }
    }
    if mouse.reapply_rate {
        if let Some(rate_index) = logitech_g::report_rate_index(mouse.report_rate_hz) {
            if let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_EXTENDED_REPORT_RATE) {
                let packet = hidpp::make_long_packet(mouse.device_index, feature, 3, SOFTWARE_ID, &[rate_index]);
                let _ = exchange(dev, &packet);
            }
        }
    }
    release_g_buttons(dev, mouse, false);
    if mouse.saves_profile && mouse.profile_dirty {
        if save_g_profile(dev, mouse) {
            mouse.profile_dirty = false;
        }
    }
}

fn release_g_buttons(dev: &dyn HidTransport, mouse: &mut GMouseLive, hand_back: bool) {
    let Some(feature) = mouse.spy else {
        return;
    };
    let count = mouse.button_count.max(1) as usize;
    let mut silenced = HashSet::new();
    if !hand_back {
        if mouse.back != AccessoryButtonAction::SystemDefault {
            silenced.insert(SIDE_BUTTON_BACK);
        }
        if mouse.forward != AccessoryButtonAction::SystemDefault {
            silenced.insert(SIDE_BUTTON_FORWARD);
        }
    }
    if silenced.is_empty() {
        if mouse.spying {
            let map = logitech_g::button_map(count, &silenced);
            let packet = hidpp::make_long_packet(mouse.device_index, feature, 4, SOFTWARE_ID, &map);
            let _ = exchange(dev, &packet);
            let stop = hidpp::make_long_packet(mouse.device_index, feature, 2, SOFTWARE_ID, &[]);
            let _ = exchange(dev, &stop);
            mouse.spying = false;
        }
        return;
    }
    if !mouse.spying {
        let start = hidpp::make_long_packet(mouse.device_index, feature, 1, SOFTWARE_ID, &[]);
        mouse.spying = exchange(dev, &start).is_some_and(|reply| !hidpp::is_error_response(&reply));
    }
    if mouse.spying {
        let map = logitech_g::button_map(count, &silenced);
        let packet = hidpp::make_long_packet(mouse.device_index, feature, 4, SOFTWARE_ID, &map);
        let _ = exchange(dev, &packet);
    }
}

fn poll_battery(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    if let Some(mx) = live.mx.as_mut() {
        read_battery(
            dev,
            mx.device_index,
            mx.features.battery_unified,
            mx.features.battery_legacy,
            &mut mx.battery_percent,
            &mut mx.is_charging,
        );
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        read_battery(
            dev,
            keyboard.device_index,
            keyboard.battery_unified,
            keyboard.battery_legacy,
            &mut keyboard.battery_percent,
            &mut keyboard.is_charging,
        );
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        read_battery(
            dev,
            mouse.device_index,
            mouse.battery_unified,
            mouse.battery_legacy,
            &mut mouse.battery_percent,
            &mut mouse.is_charging,
        );
    }
}

fn read_battery(
    dev: &dyn HidTransport,
    index: u8,
    unified: Option<u8>,
    legacy: Option<u8>,
    percent: &mut Option<u8>,
    charging: &mut bool,
) {
    if let Some(feature) = unified {
        let packet = hidpp::get_unified_battery_status_packet(index, feature);
        if let Some(reply) = exchange(dev, &packet) {
            if let Some(reading) = hidpp::parse_battery_reply(&reply, feature, true) {
                *percent = Some(reading.percentage);
                *charging = reading.is_charging;
                return;
            }
        }
    }
    if let Some(feature) = legacy {
        let packet = hidpp::get_legacy_battery_status_packet(index, feature);
        if let Some(reply) = exchange(dev, &packet) {
            if let Some(reading) = hidpp::parse_battery_reply(&reply, feature, false) {
                *percent = Some(reading.percentage);
                *charging = reading.is_charging;
            }
        }
    }
}

fn absorb_telemetry(dev: &dyn HidTransport, live: &mut DeviceRuntime) {
    poll_battery(dev, live);
    if let Some(mx) = live.mx.as_mut() {
        let index = mx.device_index;
        if !mx.reapply_dpi {
            if let Some(feature) = mx.features.dpi {
                let packet = hidpp::get_sensor_dpi_packet(index, feature, 0);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(dpi) = hidpp::parse_sensor_dpi_reply(&reply, feature) {
                        mx.dpi = dpi;
                    }
                }
            }
        }
        if !mx.reapply_smart_shift {
            if let Some(feature) = mx.features.smart {
                let packet = hidpp::get_smart_shift_packet(index, feature, mx.features.smart_enhanced);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(reading) = hidpp::parse_smart_shift_reply(&reply, feature) {
                        mx.wheel_mode = reading.wheel_mode;
                        mx.smart_shift_enabled = reading.smart_shift_enabled;
                        mx.smart_shift_threshold = reading.threshold;
                    }
                }
            }
        }
    }
    if let Some(keyboard) = live.keyboard.as_mut() {
        let index = keyboard.device_index;
        if let Some(feature) = backlight_feature(dev, keyboard) {
            read_backlight(dev, keyboard, feature);
        }
        if let Some(feature) = resolve(dev, index, logitech_keyboard::FEATURE_CHANGE_HOST) {
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
            if let Some(reply) = exchange(dev, &packet) {
                keyboard.current_host = logitech_keyboard::parse_current_host(&reply);
            }
        }
        if let Some(feature) = resolve(dev, index, logitech_keyboard::FEATURE_FN_INVERSION) {
            let host = keyboard.current_host.unwrap_or(0);
            let packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[host]);
            if let Some(reply) = exchange(dev, &packet) {
                keyboard.fn_standard = logitech_keyboard::parse_fn_inversion(&reply, host);
            }
        }
    }
    if let Some(mouse) = live.g_mouse.as_mut() {
        let index = mouse.device_index;
        if !mouse.reapply_dpi {
            if let Some(feature) = resolve(dev, index, logitech_g::FEATURE_EXTENDED_DPI) {
                let packet = hidpp::make_long_packet(index, feature, 5, SOFTWARE_ID, &[0x00]);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(sensor) = logitech_g::parse_sensor_dpi(&reply) {
                        mouse.dpi = sensor.dpi;
                        mouse.lift_off = sensor.lift_off_distance;
                    }
                }
            }
        }
        if !mouse.reapply_rate {
            if let Some(feature) = resolve(dev, index, logitech_g::FEATURE_EXTENDED_REPORT_RATE) {
                let packet = hidpp::make_long_packet(index, feature, 2, SOFTWARE_ID, &[]);
                if let Some(reply) = exchange(dev, &packet) {
                    if let Some(hz) = logitech_g::parse_report_rate(&reply) {
                        mouse.report_rate_hz = hz;
                    }
                }
            }
        }
    }
}

fn read_backlight(dev: &dyn HidTransport, keyboard: &mut KeyboardLive, feature: u8) {
    let packet = hidpp::make_long_packet(keyboard.device_index, feature, 0, SOFTWARE_ID, &[]);
    if let Some(config) = exchange(dev, &packet)
        .as_deref()
        .and_then(logitech_keyboard::parse_backlight_config)
    {
        keyboard.backlight = Some(config);
    }
    let effect = hidpp::make_long_packet(keyboard.device_index, feature, 2, SOFTWARE_ID, &[]);
    if let Some(effect) = exchange(dev, &effect)
        .as_deref()
        .and_then(logitech_keyboard::parse_backlight_effect)
    {
        keyboard.backlight_effect = Some(effect);
    }
}

/// The cached Backlight feature index, looked up (patiently) only when the link didn't have it.
fn backlight_feature(dev: &dyn HidTransport, keyboard: &mut KeyboardLive) -> Option<u8> {
    if keyboard.backlight_feature.is_none() {
        let packet = hidpp::get_feature_index_packet(keyboard.device_index, logitech_keyboard::FEATURE_BACKLIGHT);
        keyboard.backlight_feature =
            exchange_patient(dev, &packet).and_then(|reply| hidpp::parse_feature_index_reply(&reply));
    }
    keyboard.backlight_feature
}

fn set_host_mode(dev: &dyn HidTransport, device_index: u8, host: bool) {
    let Some(feature) = resolve(dev, device_index, logitech_g::FEATURE_ONBOARD_PROFILES) else {
        return;
    };
    let mode = if host { 0x02 } else { 0x01 };
    let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &[mode]);
    let _ = exchange(dev, &packet);
}

fn write_g_triggers(dev: &dyn HidTransport, device_index: u8, triggers: TriggerSettings) {
    let Some(feature) = resolve(dev, device_index, logitech_g::FEATURE_ANALOG_TRIGGERS) else {
        return;
    };
    for key in [0u8, 1u8] {
        let params = logitech_g::set_trigger_params(key, triggers);
        let packet = hidpp::make_long_packet(device_index, feature, 1, SOFTWARE_ID, &params);
        let _ = exchange(dev, &packet);
    }
}

fn native_cid(action: AccessoryButtonAction) -> Option<u16> {
    match action {
        AccessoryButtonAction::NavigateBack => Some(CID_BACK_BUTTON),
        AccessoryButtonAction::NavigateForward => Some(CID_FORWARD_BUTTON),
        AccessoryButtonAction::ToggleWheelMode => Some(CID_MODE_SHIFT_BUTTON),
        AccessoryButtonAction::SystemDefault
        | AccessoryButtonAction::MissionControl
        | AccessoryButtonAction::AppExpose
        | AccessoryButtonAction::ShowDesktop
        | AccessoryButtonAction::Launchpad
        | AccessoryButtonAction::SpaceLeft
        | AccessoryButtonAction::SpaceRight
        | AccessoryButtonAction::PlayPause
        | AccessoryButtonAction::MutePointerDisplay
        | AccessoryButtonAction::ToggleBuiltinScreen
        | AccessoryButtonAction::ToggleCaffeine
        | AccessoryButtonAction::Copy
        | AccessoryButtonAction::Paste => None,
    }
}

fn save_mx_remaps(dev: &dyn HidTransport, mx: &MxLive) {
    let Some(feature) = mx.features.reprog else {
        return;
    };
    let infos = read_control_infos(dev, mx.device_index, feature);
    if infos.is_empty() {
        return;
    }
    let buttons = [
        (CID_MIDDLE_BUTTON, mx.options.middle_button_action),
        (CID_BACK_BUTTON, mx.options.back_button_action),
        (CID_FORWARD_BUTTON, mx.options.forward_button_action),
        (CID_GESTURE_THUMB_BUTTON, mx.options.gesture_button_action),
        (CID_MODE_SHIFT_BUTTON, mx.options.mode_shift_button_action),
        (CID_HAPTIC_PANEL_BUTTON, mx.options.haptic_panel_button_action),
    ];
    for (cid, action) in buttons {
        let Some(info) = infos.get(&cid).copied() else {
            continue;
        };
        let mut target = cid;
        if mx.options.saves_to_mouse {
            if let Some(native) = native_cid(action) {
                if let Some(native_info) = infos.get(&native).copied() {
                    if info.can_remap_to(native_info) {
                        target = native;
                    }
                }
            }
        }
        let get = hidpp::make_long_packet(
            mx.device_index,
            feature,
            2,
            SOFTWARE_ID,
            &[(cid >> 8) as u8, (cid & 0xFF) as u8],
        );
        let Some(reply) = exchange(dev, &get) else {
            continue;
        };
        let Some(current) = hidpp::parse_control_remap(&reply, cid) else {
            continue;
        };
        if current != target {
            let packet = hidpp::set_control_remap_packet(mx.device_index, feature, cid, target);
            let _ = exchange(dev, &packet);
        }
    }
}

fn read_control_infos(dev: &dyn HidTransport, index: u8, feature: u8) -> HashMap<u16, ControlInfo> {
    let mut infos = HashMap::new();
    let count_packet = hidpp::make_long_packet(index, feature, 0, SOFTWARE_ID, &[]);
    let Some(count_reply) = exchange(dev, &count_packet) else {
        return infos;
    };
    if count_reply.len() < 5 {
        return infos;
    }
    for slot in 0..count_reply[4] {
        let packet = hidpp::make_long_packet(index, feature, 1, SOFTWARE_ID, &[slot]);
        let Some(reply) = exchange(dev, &packet) else {
            continue;
        };
        if let Some(info) = hidpp::parse_control_info(&reply) {
            infos.insert(info.cid, info);
        }
    }
    infos
}

/// Remapped G-mouse buttons send a key; elsewhere, and for "system default", the stock button.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn g_binding(action: AccessoryButtonAction, button: usize) -> [u8; 4] {
    #[cfg(target_os = "macos")]
    if action != AccessoryButtonAction::SystemDefault {
        if let Some((usage, modifiers)) = crate::input_perform::hid_key_binding(action) {
            return logitech_g::key_binding(usage, modifiers);
        }
    }
    logitech_g::mouse_button_binding(button)
}

fn save_g_profile(dev: &dyn HidTransport, mouse: &GMouseLive) -> bool {
    let Some(feature) = resolve(dev, mouse.device_index, logitech_g::FEATURE_ONBOARD_PROFILES) else {
        return false;
    };
    let info_packet = hidpp::make_long_packet(mouse.device_index, feature, 0, SOFTWARE_ID, &[]);
    let Some(info_reply) = exchange(dev, &info_packet) else {
        return false;
    };
    let Some(info) = logitech_g::parse_onboard_profiles_info(&info_reply) else {
        return false;
    };
    if info.profile_format != logitech_g::SUPPORTED_PROFILE_FORMAT {
        return false;
    }
    let mut directory = Vec::new();
    for offset in [0usize, 16] {
        let params = logitech_g::read_memory_params(0, offset);
        let packet = hidpp::make_long_packet(mouse.device_index, feature, 5, SOFTWARE_ID, &params);
        let Some(reply) = exchange(dev, &packet) else {
            return false;
        };
        if reply.len() < 20 {
            return false;
        }
        directory.extend_from_slice(&reply[4..20]);
    }
    let Some(sector) = logitech_g::first_enabled_profile_sector(&directory) else {
        return false;
    };
    let Some(original) = read_profile_sector(dev, mouse.device_index, feature, sector, info.sector_size)
    else {
        return false;
    };
    let mut bindings = HashMap::new();
    bindings.insert(SIDE_BUTTON_BACK, g_binding(mouse.back, SIDE_BUTTON_BACK));
    bindings.insert(SIDE_BUTTON_FORWARD, g_binding(mouse.forward, SIDE_BUTTON_FORWARD));
    let patch = logitech_g::ProfilePatch {
        dpi: Some(mouse.dpi),
        report_rate_hz: Some(mouse.report_rate_hz),
        triggers: Some(mouse.triggers),
        button_bindings: bindings,
    };
    let Some(patched) = logitech_g::patched_profile_sector(&original, &patch) else {
        return false;
    };
    if patched == original {
        return true;
    }
    let verified = write_profile_sector(dev, mouse.device_index, feature, sector, &patched)
        && read_profile_sector(dev, mouse.device_index, feature, sector, info.sector_size)
            .is_some_and(|read_back| read_back == patched);
    if !verified {
        // A half-written sector fails its CRC and can't be patched again, so put the original back.
        let _ = write_profile_sector(dev, mouse.device_index, feature, sector, &original);
    }
    verified
}

fn read_profile_sector(
    dev: &dyn HidTransport,
    index: u8,
    feature: u8,
    sector: u16,
    size: usize,
) -> Option<Vec<u8>> {
    let mut chunks = Vec::new();
    for offset in logitech_g::sector_read_offsets(size) {
        let params = logitech_g::read_memory_params(sector, offset);
        let packet = hidpp::make_long_packet(index, feature, 5, SOFTWARE_ID, &params);
        let reply = exchange(dev, &packet)?;
        if reply.len() < 20 {
            return None;
        }
        chunks.push(reply[4..20].to_vec());
    }
    logitech_g::assemble_sector(&chunks, size)
}

fn write_profile_sector(
    dev: &dyn HidTransport,
    index: u8,
    feature: u8,
    sector: u16,
    data: &[u8],
) -> bool {
    let start = logitech_g::write_memory_start_params(sector, data.len());
    let packet = hidpp::make_long_packet(index, feature, 6, SOFTWARE_ID, &start);
    if exchange(dev, &packet).is_none() {
        return false;
    }
    for chunk in data.chunks(16) {
        if exchange(dev, &hidpp::make_long_packet(index, feature, 7, SOFTWARE_ID, chunk)).is_none() {
            return false;
        }
    }
    let end = hidpp::make_long_packet(index, feature, 8, SOFTWARE_ID, &[]);
    exchange(dev, &end).is_some()
}

fn resolve(dev: &dyn HidTransport, device_index: u8, feature_id: u16) -> Option<u8> {
    let packet = hidpp::get_feature_index_packet(device_index, feature_id);
    let reply = exchange(dev, &packet)?;
    hidpp::parse_feature_index_reply(&reply)
}

fn exchange(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, Duration::from_millis(180))
}

/// For writes the user asked for: a wireless keyboard dozing between keystrokes can take several
/// hundred milliseconds to answer through its receiver. The old app waited a second.
fn exchange_patient(dev: &dyn HidTransport, packet: &[u8; 20]) -> Option<Vec<u8>> {
    exchange_within(dev, packet, Duration::from_millis(1000))
}

/// Other reports read here (button presses, wheel motion) are dropped: the report handle has its
/// own copy, which the session handles.
fn exchange_within(dev: &dyn HidTransport, packet: &[u8; 20], wait: Duration) -> Option<Vec<u8>> {
    let mut buf = [0u8; 64];
    // This handle queues every report the device sends between commands. None of them is the
    // reply to a request not yet sent.
    while matches!(dev.read_timeout(&mut buf, 0), Ok(n) if n > 0) {}
    dev.write(packet).ok()?;
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        let n = dev.read_timeout(&mut buf, left.as_millis().max(1) as i32).ok()?;
        if n == 0 {
            return None;
        }
        let Some(norm) = hidpp::normalize_report(&buf[..n]) else {
            // Not this reply; the report handle has its own copy.
            continue;
        };
        if norm.len() < 5 || norm[1] != packet[1] {
            // Not this reply; the report handle has its own copy.
            continue;
        }
        if (norm[2] == 0xFF || norm[2] == 0x8F) && norm[3] == packet[2] && norm[4] == packet[3] {
            return None;
        }
        if norm[2] == packet[2] && norm[3] == packet[3] {
            return Some(norm);
        }
    }
}

#[cfg(test)]
mod reply_filter_tests {
    use super::is_own_reply;
    use aeron_protocols::hidpp::SOFTWARE_ID;

    #[test]
    fn drops_replies_to_this_app_and_keeps_device_events() {
        // Feature reply carrying this app's software ID.
        assert!(is_own_reply(&[0x11, 0x02, 0x08, 0x10 | SOFTWARE_ID, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        // Error reply to this app's request.
        assert!(is_own_reply(&[0x11, 0x02, 0xFF, 0x08, 0x10 | SOFTWARE_ID, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        // HID++ 1.0 register write reply.
        assert!(is_own_reply(&[0x10, 0xFF, 0x80, 0x00, 0x00, 0x00, 0x00]));
        // Diverted button event: software ID 0.
        assert!(!is_own_reply(&[0x11, 0x02, 0x08, 0x00, 0x00, 0x53, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        // Receiver link notification.
        assert!(!is_own_reply(&[0x10, 0x02, 0x41, 0x04, 0x61, 0x40, 0x00]));
    }
}

#[cfg(test)]
mod queue_tests {
    use super::DeviceWrite;
    use aeron_protocols::logitech_keyboard::BacklightEffect;

    fn config(level: u8, duration: Option<u16>) -> DeviceWrite {
        DeviceWrite::KeyboardBacklightConfig {
            enabled: true,
            auto_brightness: false,
            battery_saving: false,
            level,
            duration_seconds: duration,
        }
    }

    #[test]
    fn slider_burst_keeps_only_the_newest_level_and_any_duration_change() {
        let mut pending = Vec::new();
        config(2, Some(30)).queue_into(&mut pending);
        config(3, None).queue_into(&mut pending);
        DeviceWrite::KeyboardBacklightEffect(BacklightEffect::Breathing).queue_into(&mut pending);
        config(5, None).queue_into(&mut pending);
        DeviceWrite::KeyboardBacklightEffect(BacklightEffect::Waves).queue_into(&mut pending);
        assert_eq!(pending.len(), 2);
        assert!(matches!(
            pending[0],
            DeviceWrite::KeyboardBacklightConfig { level: 5, duration_seconds: Some(30), .. }
        ));
        assert!(matches!(pending[1], DeviceWrite::KeyboardBacklightEffect(BacklightEffect::Waves)));
    }

    #[test]
    fn other_writes_are_kept_in_order() {
        let mut pending = Vec::new();
        DeviceWrite::GReportRate(500).queue_into(&mut pending);
        DeviceWrite::GReportRate(1000).queue_into(&mut pending);
        assert_eq!(pending.len(), 2);
    }
}

/// The session's request/reply logic against the recorded traffic in `core/protocols/fixtures`.
#[cfg(test)]
mod replay_tests {
    use super::*;
    use crate::hid_devices::default_accessories_snapshot;
    use crate::hid_transport::replay::Replay;
    use aeron_protocols::logitech_keyboard::BacklightConfig;
    use aeron_protocols::trace::{fixture, Exchange, Incoming, Trace};

    fn runtime() -> DeviceRuntime {
        DeviceRuntime {
            mx: None,
            keyboard: None,
            g_mouse: None,
            pending: Vec::new(),
        }
    }

    fn mx_master(index: u8) -> MxLive {
        MxLive::from_state(index, &default_accessories_snapshot().mx_master, false, false)
    }

    #[test]
    fn mx_master_session_start() {
        let replay = Replay::new(fixture("mx_master_3s_session_start"));
        let mut live = runtime();
        live.mx = Some(mx_master(1));
        start(&replay, &mut live);
        replay.assert_done();

        let mx = live.mx.unwrap();
        assert_eq!(mx.features.reprog, Some(0x08));
        assert_eq!(mx.features.wheel, Some(0x0B));
        assert_eq!(mx.features.thumb, Some(0x0C));
        assert_eq!(mx.features.dpi, Some(0x09));
        assert_eq!(mx.features.battery_unified, Some(0x06));
        assert_eq!(mx.features.battery_legacy, None);
        assert_eq!(mx.features.smart, Some(0x0A));
        assert!(mx.features.smart_enhanced);
        assert_eq!(mx.battery_percent, Some(85));
        assert!(!mx.is_charging);
        assert_eq!(mx.dpi, 1750);
        assert_eq!(mx.wheel_mode, MxWheelMode::Ratchet);
        assert!(mx.smart_shift_enabled);
        assert_eq!(mx.smart_shift_threshold, 15);
        assert!(!mx.dirty, "applied");
    }

    #[test]
    fn report_handle_keeps_device_events_and_drops_this_apps_replies() {
        let trace = fixture("mx_master_3s_session_start");
        for exchange in &trace.exchanges {
            let reports: Vec<&[u8]> = exchange
                .replies
                .iter()
                .filter_map(|incoming| match incoming {
                    Incoming::Report(bytes) => Some(bytes.as_slice()),
                    Incoming::Error => None,
                })
                .collect();
            // In this recording the answer is the last report of each exchange; anything before
            // it, or queued before the first request, is the device speaking on its own.
            let answered = exchange.request.is_some();
            for (at, report) in reports.iter().enumerate() {
                let own = answered && at + 1 == reports.len();
                assert_eq!(is_own_reply(report), own, "trace line {}: {:02X?}", exchange.line, report);
            }
        }
    }

    #[test]
    fn bolt_link_notifications_set_up_only_the_device_that_linked() {
        let reports = fixture("bolt_link_notifications");
        let reports = reports.reports();
        let mut live = runtime();
        live.mx = Some(mx_master(1));
        live.keyboard = Some(KeyboardLive::new(2, HashMap::new()));
        live.mx.as_mut().unwrap().dirty = false;
        live.keyboard.as_mut().unwrap().dirty = false;

        assert!(!note_link_event(&mut live, reports[0]), "keyboard went to sleep");
        assert!(!live.keyboard.as_ref().unwrap().dirty);

        assert!(note_link_event(&mut live, reports[1]), "keyboard woke");
        assert!(live.keyboard.as_ref().unwrap().dirty);
        assert!(!live.mx.as_ref().unwrap().dirty, "the mouse on the same receiver is left alone");

        assert!(note_link_event(&mut live, reports[2]));
        assert!(live.mx.as_ref().unwrap().dirty);

        // Not a link notification.
        let event = [0x11, 0x01, 0x08, 0x00, 0x00, 0xC3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(!note_link_event(&mut live, &event));
    }

    #[test]
    fn a_g_mouse_losing_its_link_stops_spying() {
        let mut live = runtime();
        let mut mouse = GMouseLive::new(2, AccessoryButtonAction::NavigateBack, AccessoryButtonAction::SystemDefault);
        mouse.spying = true;
        mouse.dirty = false;
        mouse.profile_dirty = false;
        live.g_mouse = Some(mouse);
        let reports = fixture("bolt_link_notifications");
        assert!(!note_link_event(&mut live, reports.reports()[0]));
        let mouse = live.g_mouse.as_ref().unwrap();
        assert!(!mouse.spying);
        assert!(!mouse.dirty && !mouse.profile_dirty);
        assert!(note_link_event(&mut live, reports.reports()[1]));
        let mouse = live.g_mouse.as_ref().unwrap();
        assert!(mouse.dirty && mouse.profile_dirty);
    }

    #[test]
    fn mx_mechanical_backlight_write_keeps_the_timeouts() {
        let replay = Replay::new(fixture("mx_mechanical_backlight_config"));
        let mut live = runtime();
        live.keyboard = Some(KeyboardLive::new(2, HashMap::new()));
        perform_write(
            &replay,
            &mut live,
            DeviceWrite::KeyboardBacklightConfig {
                enabled: true,
                auto_brightness: false,
                battery_saving: true,
                level: 6,
                duration_seconds: None,
            },
        );
        replay.assert_done();

        let keyboard = live.keyboard.unwrap();
        assert_eq!(keyboard.backlight_feature, Some(0x0E));
        assert_eq!(
            keyboard.backlight,
            Some(BacklightConfig {
                is_enabled: true,
                options: 0x1C,
                supported: 0x1C,
                effects: 0x007D,
                level: 6,
                duration_away: 60,
                duration_typing: 6,
                duration_charging: 60,
            })
        );
        assert_eq!(keyboard.backlight_effect, Some(BacklightEffect::Contrast));
    }

    #[test]
    fn mx_mechanical_backlight_effect_is_read_back() {
        let replay = Replay::new(fixture("mx_mechanical_backlight_effect"));
        let mut live = runtime();
        let mut keyboard = KeyboardLive::new(2, HashMap::new());
        keyboard.backlight_feature = Some(0x0E);
        keyboard.backlight_effect = Some(BacklightEffect::Contrast);
        live.keyboard = Some(keyboard);
        perform_write(&replay, &mut live, DeviceWrite::KeyboardBacklightEffect(BacklightEffect::Breathing));
        replay.assert_done();
        let keyboard = live.keyboard.unwrap();
        assert_eq!(keyboard.backlight_effect, Some(BacklightEffect::Breathing));
        assert_eq!(keyboard.backlight.map(|config| config.level), Some(6));
    }

    #[test]
    fn backlight_write_waits_for_a_config_it_can_keep() {
        // The keyboard is asleep: the patient lookup finds the feature, the read gets no answer, so
        // nothing is written over settings the keyboard hasn't reported.
        let trace = Trace::parse(
            "> 11 02 00 0A 19 82 00*14\n\
             < 11 02 00 0A 0E 00 02 00*13\n\
             > 11 02 0E 0A 00*16\n\
             > 11 02 0E 2A 00*16\n",
        )
        .unwrap();
        let replay = Replay::new(trace);
        let mut live = runtime();
        live.keyboard = Some(KeyboardLive::new(2, HashMap::new()));
        perform_write(
            &replay,
            &mut live,
            DeviceWrite::KeyboardBacklightConfig {
                enabled: true,
                auto_brightness: true,
                battery_saving: false,
                level: 3,
                duration_seconds: Some(60),
            },
        );
        replay.assert_done();
        assert_eq!(live.keyboard.unwrap().backlight, None);
    }

    fn g502(index: u8) -> GMouseLive {
        let mut mouse = GMouseLive::new(index, AccessoryButtonAction::SystemDefault, AccessoryButtonAction::SystemDefault);
        mouse.dpi = 2400;
        mouse.report_rate_hz = 1000;
        mouse.triggers = TriggerSettings::default();
        mouse
    }

    #[test]
    fn g502_onboard_profile_save_writes_and_verifies() {
        let replay = Replay::new(fixture("g502_x_onboard_profile_save"));
        assert!(save_g_profile(&replay, &g502(1)));
        replay.assert_done();
    }

    #[test]
    fn g502_onboard_profile_save_puts_the_original_back_when_the_read_back_differs() {
        let recorded = fixture("g502_x_onboard_profile_save");
        let mut exchanges = recorded.exchanges.clone();
        // Corrupt the last piece of the read-back.
        let last = exchanges.last_mut().unwrap();
        let Incoming::Report(reply) = &mut last.replies[0] else { panic!() };
        reply[10] ^= 0xFF;

        // The original sector, as the first read returned it.
        let read = |offset: usize| {
            hidpp::make_long_packet(1, 0x0C, 5, SOFTWARE_ID, &logitech_g::read_memory_params(1, offset))
        };
        let chunks: Vec<Vec<u8>> = logitech_g::sector_read_offsets(255)
            .into_iter()
            .map(|offset| recorded.reply_to(&read(offset)).unwrap()[4..20].to_vec())
            .collect();
        let original = logitech_g::assemble_sector(&chunks, 255).unwrap();

        let ack = |function: u8| Incoming::Report(hidpp::make_long_packet(1, 0x0C, function, SOFTWARE_ID, &[]).to_vec());
        let mut restore = |function: u8, params: &[u8]| {
            exchanges.push(Exchange {
                request: Some(hidpp::make_long_packet(1, 0x0C, function, SOFTWARE_ID, params).to_vec()),
                replies: vec![ack(function)],
                line: 0,
            })
        };
        restore(6, &logitech_g::write_memory_start_params(1, original.len()));
        for chunk in original.chunks(16) {
            restore(7, chunk);
        }
        restore(8, &[]);

        let replay = Replay::new(Trace { exchanges });
        assert!(!save_g_profile(&replay, &g502(1)));
        replay.assert_done();
    }

    #[test]
    fn a_failed_raw_xy_diversion_falls_back_to_plain_diversion() {
        let error = "< 11 01 FF 08 3A 02 00*14\n";
        let trace = Trace::parse(&format!(
            "> 11 01 08 3A 01 A0 33 00*13\n{error}\
             > 11 01 08 3A 01 A0 23 00*13\n< 11 01 08 3A 01 A0 23 00*13\n"
        ))
        .unwrap();
        let replay = Replay::new(trace);
        send_control(&replay, 1, 0x08, CID_HAPTIC_PANEL_BUTTON, true, true);
        replay.assert_done();
    }

    #[test]
    fn exchange_skips_other_reports_and_stops_at_an_error_or_silence() {
        // A late answer to an earlier battery read is drained before the write, or it would be
        // taken for this one; a report from device 2 and an event on another feature are skipped;
        // then the answer.
        let replay = Replay::new(
            Trace::parse(
                "< 11 01 06 1A 32 00*15\n\
                 > 11 01 06 1A 00*16\n\
                 < 11 02 06 1A 32 00*15\n\
                 < 11 01 0C 00 00 03 00*14\n\
                 < 11 01 06 1A 55 08 00*14\n\
                 > 11 01 09 2A 00*16\n\
                 < 11 01 FF 09 2A 05 00*14\n\
                 > 11 01 0A 1A 00*16\n",
            )
            .unwrap(),
        );
        let reply = exchange(&replay, &hidpp::get_unified_battery_status_packet(1, 0x06)).unwrap();
        assert_eq!(reply[4], 0x55);
        assert_eq!(exchange(&replay, &hidpp::get_sensor_dpi_packet(1, 0x09, 0)), None, "error reply");
        assert_eq!(exchange(&replay, &hidpp::get_smart_shift_packet(1, 0x0A, true)), None, "no reply");
        replay.assert_done();
    }
}
