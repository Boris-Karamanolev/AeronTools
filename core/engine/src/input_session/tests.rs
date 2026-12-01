//! Unit tests: telling this app's own replies from device events, coalescing queued writes, and
//! what a setter and the snapshot see while the session is in a device step.

use aeron_protocols::hidpp::{MxWheelMode, SOFTWARE_ID};
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::BacklightEffect;

use super::session::is_own_reply;
use super::{DeviceRuntime, DeviceWrite, SessionState};
use crate::hid_devices::default_accessories_snapshot;
use crate::hid_input::MxLive;

#[test]
fn drops_replies_to_this_app_and_keeps_device_events() {
    // Feature reply carrying this app's software ID.
    assert!(is_own_reply(&[0x11, 0x02, 0x08, 0x10 | SOFTWARE_ID, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    // Error reply to this app's request.
    assert!(is_own_reply(&[0x11, 0x02, 0xFF, 0x08, 0x10 | SOFTWARE_ID, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    // The software ID changes with every request; any but 0 marks a reply.
    for software_id in 1..=15u8 {
        assert!(is_own_reply(&[0x11, 0x02, 0x08, 0x10 | software_id, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(is_own_reply(&[0x11, 0x02, 0xFF, 0x08, 0x10 | software_id, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    }
    // HID++ 1.0 register write reply.
    assert!(is_own_reply(&[0x10, 0xFF, 0x80, 0x00, 0x00, 0x00, 0x00]));
    // Diverted button event: software ID 0.
    assert!(!is_own_reply(&[0x11, 0x02, 0x08, 0x00, 0x00, 0x53, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    // Receiver link notification.
    assert!(!is_own_reply(&[0x10, 0x02, 0x41, 0x04, 0x61, 0x40, 0x00]));
}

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
fn mx_slider_bursts_keep_only_the_newest_dpi_and_smart_shift() {
    let smart_shift = |threshold| DeviceWrite::MxSmartShift {
        mode: MxWheelMode::Ratchet,
        enabled: true,
        threshold,
    };
    let mut pending = Vec::new();
    DeviceWrite::MxDpi(800).queue_into(&mut pending);
    smart_shift(10).queue_into(&mut pending);
    DeviceWrite::MxDpi(1600).queue_into(&mut pending);
    smart_shift(30).queue_into(&mut pending);
    assert_eq!(pending.len(), 2);
    assert!(matches!(pending[0], DeviceWrite::MxDpi(1600)));
    assert!(matches!(pending[1], DeviceWrite::MxSmartShift { threshold: 30, .. }));
}

#[test]
fn g_mouse_slider_bursts_keep_only_the_newest_dpi_rate_and_triggers() {
    let triggers = |actuation| DeviceWrite::GTriggers(TriggerSettings { actuation, ..TriggerSettings::default() });
    let mut pending = Vec::new();
    DeviceWrite::GDpi { dpi: 800, lod: 1 }.queue_into(&mut pending);
    DeviceWrite::GReportRate(500).queue_into(&mut pending);
    triggers(2).queue_into(&mut pending);
    DeviceWrite::MxDpi(1200).queue_into(&mut pending);
    DeviceWrite::GDpi { dpi: 1600, lod: 2 }.queue_into(&mut pending);
    DeviceWrite::GReportRate(1000).queue_into(&mut pending);
    triggers(5).queue_into(&mut pending);
    DeviceWrite::GDpi { dpi: 2400, lod: 2 }.queue_into(&mut pending);
    assert_eq!(pending.len(), 4);
    assert!(matches!(pending[0], DeviceWrite::MxDpi(1200)), "another device's write is left alone");
    assert!(matches!(pending[1], DeviceWrite::GReportRate(1000)));
    assert!(matches!(pending[2], DeviceWrite::GTriggers(TriggerSettings { actuation: 5, .. })));
    assert!(matches!(pending[3], DeviceWrite::GDpi { dpi: 2400, lod: 2 }));
}

#[test]
fn g_keyboard_lighting_writes_merge_into_one_that_sends_what_any_of_them_would() {
    let lighting = |brightness, effect, activity| DeviceWrite::GKeyboardLighting { brightness, effect, activity };
    let mut pending = Vec::new();
    // A brightness drag, the keyboard reporting itself idle, then more of the drag.
    lighting(true, false, None).queue_into(&mut pending);
    DeviceWrite::GReportRate(500).queue_into(&mut pending);
    lighting(false, true, Some(false)).queue_into(&mut pending);
    lighting(true, false, None).queue_into(&mut pending);
    assert_eq!(pending.len(), 2);
    assert!(matches!(pending[0], DeviceWrite::GReportRate(500)));
    assert!(matches!(
        pending[1],
        DeviceWrite::GKeyboardLighting { brightness: true, effect: true, activity: Some(false) }
    ));

    // Typed on again before it went out: the answer is to the newest event.
    lighting(false, true, Some(true)).queue_into(&mut pending);
    assert!(matches!(pending[1], DeviceWrite::GKeyboardLighting { activity: Some(true), .. }));

    // Drag ticks alone never restart the effect.
    let mut pending = Vec::new();
    lighting(true, false, None).queue_into(&mut pending);
    lighting(true, false, None).queue_into(&mut pending);
    assert!(matches!(
        pending[..],
        [DeviceWrite::GKeyboardLighting { brightness: true, effect: false, activity: None }]
    ));
}

fn mx_state() -> SessionState {
    SessionState::new(DeviceRuntime {
        mx: Some(MxLive::from_state(1, &default_accessories_snapshot().mx_master, false, false)),
        keyboard: None,
        g_mouse: None,
        g_keyboard: None,
    })
}

fn dpi_and_battery(state: &SessionState) -> (u16, Option<u8>) {
    let live = state.live();
    let mx = live.mx.as_ref().unwrap();
    (mx.dpi, mx.battery.percent)
}

#[test]
fn a_device_step_runs_unlocked_and_an_edit_made_during_it_lands_on_its_result() {
    let state = mx_state();
    state.with_device(|work| {
        // What the step learns from the device.
        let mx = work.mx.as_mut().unwrap();
        mx.dpi = 1750;
        mx.battery.percent = Some(85);
        // The lock is free: a setter and the snapshot get through on this same thread.
        state.edit(|live| live.mx.as_mut().unwrap().dpi = 2400);
        state.enqueue(DeviceWrite::MxDpi(2400));
        assert_eq!(dpi_and_battery(&state), (2400, None), "the edit, and nothing of the unfinished step");
    });
    assert_eq!(dpi_and_battery(&state), (2400, Some(85)), "the step's result with the edit on top");
    assert_eq!(state.lock().pending.len(), 1);
}

#[test]
fn an_edit_made_between_device_steps_is_not_run_again() {
    let state = mx_state();
    state.edit(|live| live.mx.as_mut().unwrap().dpi = 2400);
    state.with_device(|work| work.mx.as_mut().unwrap().dpi = 1000);
    assert_eq!(dpi_and_battery(&state).0, 1000);
}
