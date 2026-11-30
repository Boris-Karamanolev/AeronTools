//! Discovery against the recorded traffic in `core/protocols/fixtures`.

use aeron_protocols::trace::fixture;

use crate::hid_devices::*;
use crate::hid_transport::replay::Replay;

#[test]
fn bolt_scan_reads_the_mx_master_in_slot_1() {
    let replay = Replay::new(fixture("mx_master_3s_bolt_scan"));
    let mut manager = HidManager::for_tests();
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(&replay, hidpp::BOLT_RECEIVER_PRODUCT_ID, BusType::Usb, "bolt", "USB Receiver", None, &mut seen);
    replay.assert_done();

    assert!(seen.mx_master);
    assert!(!seen.mx_keyboard && !seen.logitech_g_mouse && !seen.logitech_g_keyboard);
    assert_eq!(manager.mx_master_path, Some(("bolt".to_string(), 1)));
    let mx = &manager.state.mx_master;
    assert!(mx.connected);
    assert_eq!(mx.name, "MX Master 3S");
    assert_eq!(mx.connection, Some(AccessoryConnection::LogiBolt));
    assert_eq!(mx.battery_percent, Some(85));
    assert!(!mx.is_charging);
    assert_eq!(mx.dpi, 1600);
    assert_eq!(mx.wheel_mode, MxWheelMode::Ratchet);
    assert!(mx.smart_shift_enabled);
    assert_eq!(mx.smart_shift_threshold, 10);
}

#[test]
fn lightspeed_scan_reads_the_g502_and_takes_host_mode() {
    let replay = Replay::new(fixture("g502_x_lightspeed_scan"));
    let mut manager = HidManager::for_tests();
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(&replay, 0xC547, BusType::Usb, "lightspeed", "USB Receiver", None, &mut seen);
    replay.assert_done();

    assert!(seen.logitech_g_mouse);
    assert_eq!(manager.logitech_g_mouse_path, Some(("lightspeed".to_string(), 1)));
    let mouse = &manager.state.logitech_g_mouse;
    assert!(mouse.connected);
    assert_eq!(mouse.name, "G502 X LIGHTSPEED");
    assert_eq!(mouse.connection, Some(AccessoryConnection::Lightspeed));
    assert_eq!(mouse.battery_percent, Some(64));
    assert!(mouse.is_charging);
    assert_eq!(mouse.dpi, 2400);
    assert_eq!(mouse.lift_off_distance, 2);
    assert_eq!(mouse.supported_report_rates, [125, 250, 500, 1000, 2000]);
    assert_eq!(mouse.report_rate_hz, 1000);
    assert_eq!(mouse.triggers, Some(TriggerSettings::default()));
    assert!(manager.g_mouse_primed);
    assert!(manager.g_mouse_hosted, "must be handed back on quit");
}

#[test]
fn a_sleeping_mouse_is_kept_from_its_pairing_record() {
    // Slot 1's pairing record answers, but the mouse itself doesn't: it is asleep.
    let mut trace = fixture("mx_master_3s_bolt_scan");
    trace.exchanges.truncate(2);
    let replay = Replay::new(trace);
    replay.then(aeron_protocols::trace::Trace::parse("> 11 01 00 0A 00 05 00*14\n").unwrap());
    for slot in 2..=6u8 {
        replay.then(
            aeron_protocols::trace::Trace::parse(&format!(
                "> 10 FF 83 B5 {:02X} 00 00\n< 10 FF 8F 83 B5 02 00\n",
                0x50 + slot
            ))
            .unwrap(),
        );
    }
    let mut manager = HidManager::for_tests();
    manager.state.mx_master.battery_percent = Some(40);
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(&replay, hidpp::BOLT_RECEIVER_PRODUCT_ID, BusType::Usb, "bolt", "USB Receiver", None, &mut seen);
    replay.assert_done();

    assert!(seen.mx_master);
    let mx = &manager.state.mx_master;
    assert!(mx.connected);
    assert_eq!(mx.name, "MX Master 3S");
    assert_eq!(mx.battery_percent, Some(40), "the last reading stays while it sleeps");
}

#[test]
fn requests_match_replies_on_device_feature_and_function() {
    let replay = Replay::new(
        aeron_protocols::trace::Trace::parse(
            "> 11 01 06 1A 00*16\n\
             < 11 02 06 1A 32 00*15\n\
             < 11 01 06 0A 00*16\n\
             < 11 01 06 1A 55 08 00*14\n\
             > 10 FF 83 B5 52 00 00\n\
             < 11 FF 83 B5 51 02 00*14\n\
             < 10 FF 8F 83 B5 02 00\n",
        )
        .unwrap(),
    );
    let reply = HidManager::hidpp_request(&replay, &hidpp::get_unified_battery_status_packet(1, 6)).unwrap();
    assert_eq!(reply[4], 0x55);
    // A long-register reply must be for the same sub-address; an error ends the wait.
    assert_eq!(HidManager::hidpp_short_request(&replay, &hidpp::receiver_register_read_packet(0x52, 0)), None);
    replay.assert_done();
}

/// The trigger writes for `triggers` on a mouse with Analog Triggers at index 14.
fn trigger_writes(triggers: TriggerSettings) -> aeron_protocols::trace::Trace {
    let hex = |params: [u8; 4]| aeron_protocols::trace::hex(&params);
    aeron_protocols::trace::Trace::parse(&format!(
        "> 11 01 00 0A 1B 0C 00*14\n< 11 01 00 0A 0E 00*15\n\
         > 11 01 0E 1A {} 00*12\n< 11 01 0E 1A 00*16\n\
         > 11 01 0E 1A {} 00*12\n< 11 01 0E 1A 00*16\n",
        hex(logitech_g::set_trigger_params(0, triggers)),
        hex(logitech_g::set_trigger_params(1, triggers)),
    ))
    .unwrap()
}

#[test]
fn priming_a_g_mouse_writes_triggers_only_once_the_user_chose_them() {
    // Nothing stored: host mode, and not one trigger byte. The replay fails on any other write.
    let host_mode = "> 11 01 00 0A 81 00*15\n< 11 01 00 0A 0C 00*15\n> 11 01 0C 1A 02 00*15\n< 11 01 0C 1A 00*16\n";
    let replay = Replay::new(aeron_protocols::trace::Trace::parse(host_mode).unwrap());
    let mut manager = HidManager::for_tests();
    manager.state.logitech_g_mouse.triggers = Some(TriggerSettings::default());
    manager.prime_g_mouse(&replay, 1);
    replay.assert_done();

    // Chosen and stored: written after host mode.
    let chosen = TriggerSettings { actuation: 3, rapid_trigger: 2, haptics: 1 };
    let replay = Replay::new(aeron_protocols::trace::Trace::parse(host_mode).unwrap());
    replay.then(trigger_writes(chosen));
    let mut manager = HidManager::for_tests();
    manager.state.logitech_g_mouse.triggers = Some(chosen);
    manager.stored.g_triggers = true;
    manager.prime_g_mouse(&replay, 1);
    replay.assert_done();
}
