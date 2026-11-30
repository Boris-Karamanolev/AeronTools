//! The session's request/reply logic against the recorded traffic in `core/protocols/fixtures`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aeron_protocols::hidpp::{self, MxWheelMode, CID_HAPTIC_PANEL_BUTTON, SOFTWARE_ID};
use aeron_protocols::logitech_g::{self, TriggerSettings};
use aeron_protocols::logitech_keyboard::{BacklightConfig, BacklightEffect};
use aeron_protocols::models::AccessoryButtonAction;
use aeron_protocols::trace::{fixture, Exchange, Incoming, Trace};

use super::apply::{apply, perform_write, send_control};
use super::discovery::{discover, resolve};
use super::exchange::exchange;
use super::g_profile::save_g_profile;
use super::session::{is_own_reply, note_link_event, start};
use super::{DeviceRuntime, DeviceWrite};
use crate::hid_devices::default_accessories_snapshot;
use crate::hid_input::{GMouseLive, KeyboardLive, MxLive};
use crate::hid_transport::replay::{Replay, Scripted};
use crate::hid_transport::HidTransport;

fn runtime() -> DeviceRuntime {
    DeviceRuntime {
        mx: None,
        keyboard: None,
        g_mouse: None,
        g_keyboard: None,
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
    assert_eq!(mx.battery.unified, Some(0x06));
    assert_eq!(mx.battery.legacy, None);
    assert_eq!(mx.features.smart, Some(0x0A));
    assert!(mx.features.smart_enhanced);
    assert_eq!(mx.battery.percent, Some(85));
    assert!(!mx.battery.is_charging);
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
    // The user chose the DPI and the report rate, and no trigger settings.
    mouse.dpi = 2400;
    mouse.report_rate_hz = 1000;
    mouse.reapply_dpi = true;
    mouse.reapply_rate = true;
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

/// The answer a device gives to a feature lookup: `index`, under the request's software ID.
fn feature_index_answer(request: &[u8], index: u8) -> Vec<u8> {
    let mut answer = request[..4].to_vec();
    answer.push(index);
    answer.resize(20, 0);
    answer
}

#[test]
fn a_late_answer_to_the_previous_lookup_is_not_taken_for_this_one() {
    // The mouse is dozing: it misses the deadline for the wheel lookup and answers it only after
    // the thumbwheel lookup has gone out. Both lookups are feature 0, function 0.
    let mut earlier: Option<Vec<u8>> = None;
    let device = Scripted::new(move |request: &[u8]| {
        let feature = u16::from_be_bytes([request[4], request[5]]);
        if feature == hidpp::FEATURE_HI_RES_WHEEL {
            earlier = Some(request.to_vec());
            return Vec::new();
        }
        let late = feature_index_answer(earlier.as_deref().expect("the wheel lookup came first"), 0x0B);
        vec![late, feature_index_answer(request, 0x0C)]
    });
    assert_eq!(resolve(&device, 1, hidpp::FEATURE_HI_RES_WHEEL), None, "no answer in time");
    assert_eq!(resolve(&device, 1, hidpp::FEATURE_THUMBWHEEL), Some(0x0C), "not the wheel's index");

    let writes = device.writes();
    let ids: Vec<u8> = writes.iter().map(|request| request[3] & 0x0F).collect();
    assert_ne!(ids[0], ids[1], "consecutive requests carry different software IDs");
    assert!(ids.iter().all(|id| (1..=15).contains(id)), "{ids:?}");
}

#[test]
fn every_request_goes_out_under_a_software_id_from_1_to_15_and_is_answered_as_built() {
    let device = Scripted::new(|request: &[u8]| vec![feature_index_answer(request, 0x06)]);
    let packet = hidpp::get_feature_index_packet(1, hidpp::FEATURE_UNIFIED_BATTERY);
    for _ in 0..40 {
        let reply = exchange(&device, &packet).unwrap();
        assert_eq!(reply[..5], [0x11, 0x01, 0x00, packet[3], 0x06]);
    }
    let ids: Vec<u8> = device.writes().iter().map(|request| request[3] & 0x0F).collect();
    assert!(ids.iter().all(|id| (1..=15).contains(id)), "never 0: {ids:?}");
    assert!(ids.windows(2).all(|pair| pair[0] != pair[1]), "{ids:?}");
    assert!((1..=15).all(|id| ids.contains(&id)), "{ids:?}");
}

#[test]
fn discovery_keeps_the_indices_it_knows_when_a_lookup_times_out() {
    let mut live = runtime();
    let mut mx = mx_master(1);
    mx.features.reprog = Some(0x08);
    mx.features.wheel = Some(0x0B);
    mx.features.thumb = Some(0x0C);
    mx.features.dpi = Some(0x09);
    mx.features.smart = Some(0x0A);
    mx.features.smart_enhanced = true;
    mx.battery.unified = Some(0x06);
    mx.dirty = false;
    live.mx = Some(mx);
    let mut keyboard = KeyboardLive::new(2, HashMap::new());
    keyboard.reprog = Some(0x09);
    keyboard.backlight_feature = Some(0x0E);
    keyboard.battery.unified = Some(0x07);
    keyboard.dirty = false;
    live.keyboard = Some(keyboard);
    let mut mouse = g502(3);
    mouse.spy = Some(0x0D);
    mouse.battery.legacy = Some(0x05);
    mouse.dirty = false;
    live.g_mouse = Some(mouse);

    // The receiver reports a link, discovery runs again, and nothing answers in time.
    let asleep = Scripted::new(|_: &[u8]| Vec::new());
    discover(&asleep, &mut live);
    assert!(asleep.writes().len() >= 12, "every lookup was tried");

    let mx = live.mx.as_ref().unwrap();
    assert_eq!(mx.features.reprog, Some(0x08));
    assert_eq!(mx.features.wheel, Some(0x0B), "or scroll events from the still-diverted wheel are dropped");
    assert_eq!(mx.features.thumb, Some(0x0C));
    assert_eq!(mx.features.dpi, Some(0x09));
    assert_eq!((mx.features.smart, mx.features.smart_enhanced), (Some(0x0A), true));
    assert_eq!((mx.battery.unified, mx.battery.legacy), (Some(0x06), None));
    assert!(!mx.dirty, "nothing was gained");
    let keyboard = live.keyboard.as_ref().unwrap();
    assert_eq!((keyboard.reprog, keyboard.backlight_feature, keyboard.battery.unified), (Some(0x09), Some(0x0E), Some(0x07)));
    assert!(!keyboard.dirty);
    let mouse = live.g_mouse.as_ref().unwrap();
    assert_eq!((mouse.spy, mouse.battery.legacy), (Some(0x0D), Some(0x05)));
    assert!(!mouse.dirty);
}

#[test]
fn discovery_still_takes_an_index_the_device_reports() {
    // Plain SmartShift is asked for only while no SmartShift index is known.
    let device = Scripted::new(|request: &[u8]| {
        let index = match u16::from_be_bytes([request[4], request[5]]) {
            hidpp::FEATURE_HI_RES_WHEEL => 0x0B,
            hidpp::FEATURE_SMART_SHIFT => 0x0A,
            _ => 0,
        };
        vec![feature_index_answer(request, index)]
    });
    let mut live = runtime();
    let mut mx = mx_master(1);
    mx.dirty = false;
    live.mx = Some(mx);
    discover(&device, &mut live);
    let mx = live.mx.as_ref().unwrap();
    assert_eq!((mx.features.wheel, mx.features.smart, mx.features.smart_enhanced), (Some(0x0B), Some(0x0A), false));
    assert!(mx.dirty, "a feature was gained, so the settings are applied again");
}

const G_ONBOARD_PROFILES: u8 = 0x0C;
const G_TRIGGERS: u8 = 0x0E;
/// What G HUB left in the profile for the two triggers.
const G_HUB_TRIGGER_BYTES: [u8; 6] = [0x0A, 0x04, 0x06, 0x0B, 0x05, 0x07];

/// The recorded G502 profile sector, with G HUB's own trigger settings in it.
fn g_hub_profile_sector() -> Vec<u8> {
    let recorded = fixture("g502_x_onboard_profile_save");
    let chunks: Vec<Vec<u8>> = logitech_g::sector_read_offsets(255)
        .into_iter()
        .map(|offset| {
            let read = hidpp::make_long_packet(1, G_ONBOARD_PROFILES, 5, SOFTWARE_ID, &logitech_g::read_memory_params(1, offset));
            recorded.reply_to(&read).unwrap()[4..20].to_vec()
        })
        .collect();
    let mut sector = logitech_g::assemble_sector(&chunks, 255).unwrap();
    sector[38..44].copy_from_slice(&G_HUB_TRIGGER_BYTES);
    let crc = logitech_g::profile_crc(&sector[..253]);
    sector[253..].copy_from_slice(&crc.to_be_bytes());
    sector
}

/// A LIGHTSPEED mouse with onboard profiles in format 08, and analog triggers if `has_triggers`.
/// It keeps its profile sector in `sector`, takes memory writes, and acknowledges everything else.
fn g_mouse_device(sector: &Arc<Mutex<Vec<u8>>>, has_triggers: bool) -> impl HidTransport {
    let sector = Arc::clone(sector);
    let mut incoming: Vec<u8> = Vec::new();
    Scripted::new(move |request: &[u8]| {
        let mut reply = request[..4].to_vec();
        match (request[2], request[3] >> 4) {
            (0x00, 0) => reply.push(match u16::from_be_bytes([request[4], request[5]]) {
                logitech_g::FEATURE_ONBOARD_PROFILES => G_ONBOARD_PROFILES,
                logitech_g::FEATURE_ANALOG_TRIGGERS if has_triggers => G_TRIGGERS,
                logitech_g::FEATURE_EXTENDED_DPI => 0x0A,
                logitech_g::FEATURE_EXTENDED_REPORT_RATE => 0x0B,
                _ => 0,
            }),
            // getOnboardProfilesInfo: format 08, 255-byte sectors.
            (G_ONBOARD_PROFILES, 0) => reply.extend([0x01, 0x08, 0x04, 0x05, 0x00, 0x10, 0x10, 0x00, 0xFF]),
            (G_ONBOARD_PROFILES, 5) => {
                let offset = u16::from_be_bytes([request[6], request[7]]) as usize;
                match (u16::from_be_bytes([request[4], request[5]]), offset) {
                    // The directory: sector 1 is the enabled profile.
                    (0, 0) => reply.extend([0x00, 0x01, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]),
                    (0, _) => reply.extend([0xFF; 16]),
                    _ => reply.extend_from_slice(&sector.lock().unwrap()[offset..offset + 16]),
                }
            }
            (G_ONBOARD_PROFILES, 6) => incoming.clear(),
            (G_ONBOARD_PROFILES, 7) => incoming.extend_from_slice(&request[4..20]),
            (G_ONBOARD_PROFILES, 8) => *sector.lock().unwrap() = incoming[..255].to_vec(),
            _ => {}
        }
        reply.resize(20, 0);
        vec![reply]
    })
}

/// A session's G mouse as a fresh start makes it: nothing chosen, side buttons to be saved.
fn fresh_g_mouse() -> GMouseLive {
    let mut mouse = GMouseLive::new(1, AccessoryButtonAction::SystemDefault, AccessoryButtonAction::SystemDefault);
    mouse.saves_profile = true;
    assert!(mouse.dirty && mouse.profile_dirty, "a new session applies and saves");
    assert!(!mouse.reapply_dpi && !mouse.reapply_rate && !mouse.reapply_triggers, "nothing is chosen yet");
    mouse
}

fn is_trigger_traffic(request: &[u8]) -> bool {
    let lookup = request[2] == 0x00 && request[4..6] == logitech_g::FEATURE_ANALOG_TRIGGERS.to_be_bytes();
    lookup || request[2] == G_TRIGGERS
}

#[test]
fn a_fresh_start_writes_no_triggers_and_leaves_the_profiles_dpi_rate_and_triggers_alone() {
    let original = g_hub_profile_sector();
    let sector = Arc::new(Mutex::new(original.clone()));
    let recording = Arc::new(Mutex::new(Vec::new()));
    let device = Recorded(g_mouse_device(&sector, true), Arc::clone(&recording));
    let mut live = runtime();
    live.g_mouse = Some(fresh_g_mouse());
    apply(&device, &mut live);

    let writes = recording.lock().unwrap();
    assert!(!writes.iter().any(|request| is_trigger_traffic(request)), "the triggers are G HUB's");
    assert!(!writes.iter().any(|request| matches!(request[2], 0x0A | 0x0B)), "so are the DPI and the report rate");
    assert!(writes.iter().any(|request| request[2] == G_ONBOARD_PROFILES && request[3] >> 4 == 7), "the bindings were saved");

    let saved = sector.lock().unwrap();
    assert!(logitech_g::has_valid_crc(&saved));
    assert_eq!(saved[38..44], G_HUB_TRIGGER_BYTES, "trigger bytes untouched");
    assert_eq!(saved[..38], original[..38], "report rate and DPI levels untouched");
    assert_eq!(saved[60..64], logitech_g::mouse_button_binding(logitech_g::SIDE_BUTTON_BACK), "back is a plain button again");
    assert!(!live.g_mouse.unwrap().profile_dirty);
}

#[test]
fn chosen_triggers_are_written_to_the_mouse_and_into_its_profile() {
    let sector = Arc::new(Mutex::new(g_hub_profile_sector()));
    let recording = Arc::new(Mutex::new(Vec::new()));
    let device = Recorded(g_mouse_device(&sector, true), Arc::clone(&recording));
    let mut live = runtime();
    let mut mouse = fresh_g_mouse();
    mouse.dirty = false;
    live.g_mouse = Some(mouse);
    let chosen = TriggerSettings { actuation: 3, rapid_trigger: 2, haptics: 1 };
    perform_write(&device, &mut live, DeviceWrite::GTriggers(chosen));
    assert!(live.g_mouse.as_ref().unwrap().reapply_triggers, "from now on they are re-applied");

    let params = [logitech_g::set_trigger_params(0, chosen), logitech_g::set_trigger_params(1, chosen)];
    let sent: Vec<Vec<u8>> = recording.lock().unwrap().iter().filter(|request| request[2] == G_TRIGGERS).map(|request| request[4..8].to_vec()).collect();
    assert_eq!(sent, params);

    // The next apply (the mouse linking up again) sends them again and saves the profile.
    recording.lock().unwrap().clear();
    live.g_mouse.as_mut().unwrap().dirty = true;
    apply(&device, &mut live);
    assert_eq!(recording.lock().unwrap().iter().filter(|request| request[2] == G_TRIGGERS).count(), 2);
    let saved = sector.lock().unwrap();
    assert!(logitech_g::has_valid_crc(&saved));
    assert_eq!(saved[38..41], params[0][1..4]);
    assert_eq!(saved[41..44], params[1][1..4]);
}

#[test]
fn chosen_triggers_stay_out_of_the_profile_of_a_mouse_without_triggers() {
    // Profile format 08 is shared by mice with no analog triggers; there the bytes aren't triggers.
    let sector = Arc::new(Mutex::new(g_hub_profile_sector()));
    let recording = Arc::new(Mutex::new(Vec::new()));
    let device = Recorded(g_mouse_device(&sector, false), Arc::clone(&recording));
    let mut live = runtime();
    let mut mouse = fresh_g_mouse();
    mouse.triggers = TriggerSettings { actuation: 3, rapid_trigger: 2, haptics: 1 };
    mouse.reapply_triggers = true;
    live.g_mouse = Some(mouse);
    apply(&device, &mut live);

    assert!(!recording.lock().unwrap().iter().any(|request| request[2] == G_TRIGGERS));
    let saved = sector.lock().unwrap();
    assert!(logitech_g::has_valid_crc(&saved));
    assert_eq!(saved[38..44], G_HUB_TRIGGER_BYTES);
    assert_eq!(saved[60..64], logitech_g::mouse_button_binding(logitech_g::SIDE_BUTTON_BACK), "the rest was saved");
}

#[test]
fn only_a_chosen_dpi_and_report_rate_go_into_the_profile() {
    let original = g_hub_profile_sector();
    let sector = Arc::new(Mutex::new(original.clone()));
    let device = g_mouse_device(&sector, true);
    let mut mouse = fresh_g_mouse();
    mouse.dpi = 3200;
    mouse.report_rate_hz = 500;
    mouse.reapply_dpi = true;
    assert!(save_g_profile(&device, &mouse));
    let saved = sector.lock().unwrap().clone();
    assert_eq!(saved[..2], original[..2], "the report rate wasn't chosen");
    let level = 4 + saved[2] as usize * 5;
    assert_eq!(u16::from_le_bytes([saved[level], saved[level + 1]]), 3200);

    mouse.reapply_rate = true;
    assert!(save_g_profile(&device, &mouse));
    let saved = sector.lock().unwrap();
    assert_eq!(saved[..2], [logitech_g::report_rate_index(500).unwrap(); 2]);
    assert_eq!(saved[38..44], G_HUB_TRIGGER_BYTES);
}

/// Keeps every write to the device behind it, so a test can read them after handing it over.
struct Recorded<T>(T, Arc<Mutex<Vec<Vec<u8>>>>);

impl<T: HidTransport> HidTransport for Recorded<T> {
    fn write(&self, data: &[u8]) -> hidapi::HidResult<usize> {
        self.1.lock().unwrap().push(data.to_vec());
        self.0.write(data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> hidapi::HidResult<usize> {
        self.0.read_timeout(buf, timeout_ms)
    }

    fn send_feature_report(&self, data: &[u8]) -> hidapi::HidResult<()> {
        self.0.send_feature_report(data)
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> hidapi::HidResult<usize> {
        self.0.get_feature_report(buf)
    }
}
