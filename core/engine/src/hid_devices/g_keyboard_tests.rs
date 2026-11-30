//! A G keyboard, against a scripted G515 on a LIGHTSPEED receiver: its Game Mode key reaching the
//! snapshot through a real session thread, and a keyboard whose onboard profile keeps the
//! lighting being offered, and sent, no effect.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::hidpp;
use aeron_protocols::logitech_keyboard::{self, RgbEffect};
use hidapi::{BusType, HidResult};

use super::{ChangeHook, HidManager, ScanSeen};
use crate::hid_input::GKeyboardLive;
use crate::hid_transport::replay::Scripted;
use crate::hid_transport::HidTransport;
use crate::input_session::{DeviceRuntime, Interest, PathSession};

const PATH: &str = "lightspeed";
const LIGHTSPEED_RECEIVER: u16 = 0xC547;
/// The keyboard's slot on its receiver.
const KEYBOARD: u8 = 1;
const NAME: &[u8] = b"G515 LS TKL";

// Where the G515 keeps its features.
const DEVICE_NAME: u8 = 0x03;
const UNIFIED_BATTERY: u8 = 0x08;
const RGB_EFFECTS: u8 = 0x09;
const PER_KEY_LIGHTING: u8 = 0x0A;
const GAME_MODE: u8 = 0x0C;
const BRIGHTNESS: u8 = 0x0E;
const PROFILE_MANAGEMENT: u8 = 0x0F;

/// The effects the keyboard lists for its one zone, by slot.
const EFFECT_IDS: [u16; 5] = [0x0000, 0x0001, 0x000A, 0x0015, 0x0016];

/// A G515 as its command handle sees it. It answers as the real keyboard does, RGB Effects writes
/// included. `game_mode` is what its Game Mode key was last switched to.
fn g515(
    profile_management: bool,
    game_mode: Arc<AtomicBool>,
) -> Scripted<impl FnMut(&[u8]) -> Vec<Vec<u8>> + Send> {
    Scripted::new(move |request: &[u8]| {
        if request[0] != hidpp::LONG_REPORT_ID {
            // Receiver registers: this receiver keeps no pairing record the app reads.
            return match request[2] {
                0x83 => vec![vec![0x10, 0xFF, 0x8F, 0x83, request[3], 0x02, 0x00]],
                _ => vec![request.to_vec()],
            };
        }
        let function = request[3] >> 4;
        let payload: Vec<u8> = match (request[2], function) {
            (0x00, 0) => {
                let index = match u16::from_be_bytes([request[4], request[5]]) {
                    hidpp::FEATURE_DEVICE_NAME => DEVICE_NAME,
                    hidpp::FEATURE_UNIFIED_BATTERY => UNIFIED_BATTERY,
                    logitech_keyboard::FEATURE_RGB_EFFECTS => RGB_EFFECTS,
                    logitech_keyboard::FEATURE_GAME_MODE => GAME_MODE,
                    logitech_keyboard::FEATURE_BRIGHTNESS_CONTROL => BRIGHTNESS,
                    logitech_keyboard::FEATURE_PROFILE_MANAGEMENT if profile_management => PROFILE_MANAGEMENT,
                    _ => 0,
                };
                vec![index]
            }
            (DEVICE_NAME, 0) => vec![NAME.len() as u8],
            (DEVICE_NAME, 1) => NAME[request[4] as usize..].to_vec(),
            (DEVICE_NAME, 2) => vec![hidpp::DeviceKind::Keyboard as u8],
            // The zone's effect count, or one of its effects.
            (RGB_EFFECTS, 0) if request[5] == 0xFF => vec![0, 0, 0, 0, EFFECT_IDS.len() as u8],
            (RGB_EFFECTS, 0) => {
                let id = EFFECT_IDS[request[5] as usize].to_be_bytes();
                vec![0, request[5], id[0], id[1]]
            }
            (BRIGHTNESS, 0) => vec![0, 100],
            (BRIGHTNESS, 1) => vec![0, 60],
            (GAME_MODE, 2) => vec![game_mode.load(Ordering::SeqCst) as u8],
            // Everything else is acknowledged by echoing it, as the keyboard does.
            _ => request[4..].to_vec(),
        };
        let mut reply = vec![0u8; 20];
        reply[..4].copy_from_slice(&request[..4]);
        let n = payload.len().min(16);
        reply[4..4 + n].copy_from_slice(&payload[..n]);
        vec![reply]
    })
}

/// The feature requests written to `feature`, as `(function, parameters)`.
fn requests_to(writes: &[Vec<u8>], feature: u8) -> Vec<(u8, Vec<u8>)> {
    writes
        .iter()
        .filter(|write| write[0] == hidpp::LONG_REPORT_ID && write[2] == feature)
        .map(|write| (write[3] >> 4, write[4..].to_vec()))
        .collect()
}

/// Scans the receiver with lighting the user chose stored, so the scan also sends it.
fn scan(keyboard: &dyn HidTransport) -> HidManager {
    let mut manager = HidManager::for_tests();
    manager.stored.g_lighting = true;
    manager.state.logitech_g_keyboard.brightness = 40;
    manager.state.logitech_g_keyboard.lighting.effect = RgbEffect::Fixed;
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(keyboard, LIGHTSPEED_RECEIVER, BusType::Usb, PATH, "USB Receiver", None, &mut seen);
    assert!(seen.logitech_g_keyboard);
    assert_eq!(manager.logitech_g_keyboard_path, Some((PATH.to_string(), KEYBOARD)));
    manager
}

#[test]
fn a_keyboard_with_profile_management_is_offered_and_sent_no_effect() {
    let keyboard = g515(true, Arc::new(AtomicBool::new(true)));
    let manager = scan(&keyboard);

    let state = &manager.state.logitech_g_keyboard;
    assert_eq!(state.name, "G515 LS TKL");
    assert!(state.supported_effects.is_empty());
    assert_eq!(state.max_brightness, 100);
    assert!(state.game_mode_on);

    let writes = keyboard.writes();
    assert!(requests_to(&writes, RGB_EFFECTS).is_empty(), "no RGB Effects request at all");
    assert!(requests_to(&writes, PER_KEY_LIGHTING).is_empty());
    assert!(requests_to(&writes, PROFILE_MANAGEMENT).is_empty(), "Profile Management is never written");
    assert_eq!(
        requests_to(&writes, BRIGHTNESS).last().map(|(function, params)| (*function, params[..2].to_vec())),
        Some((2, vec![0, 40])),
        "the stored brightness is still sent"
    );
}

#[test]
fn a_keyboard_without_profile_management_keeps_its_effects() {
    let keyboard = g515(false, Arc::new(AtomicBool::new(false)));
    let manager = scan(&keyboard);

    let state = &manager.state.logitech_g_keyboard;
    assert_eq!(
        state.supported_effects,
        [RgbEffect::Off, RgbEffect::Fixed, RgbEffect::Breathing, RgbEffect::ColorCycle, RgbEffect::ColorWave]
    );
    assert!(!state.game_mode_on);
    let effect_writes = requests_to(&keyboard.writes(), RGB_EFFECTS);
    assert!(effect_writes.iter().any(|(function, _)| *function == 5), "host lighting control is taken");
    assert!(
        effect_writes.iter().any(|(function, params)| *function == 1 && params[..2] == [0, 1]),
        "the Fixed effect, at slot 1 of zone 0, is sent"
    );
}

#[test]
fn the_effects_come_back_for_a_keyboard_that_takes_them() {
    let mut manager = scan(&g515(true, Arc::new(AtomicBool::new(false))));
    assert!(manager.state.logitech_g_keyboard.supported_effects.is_empty());

    // That keyboard is unplugged, which the scan notes; another one is found later.
    manager.g_keyboard_onboard_lighting = false;
    let mut seen = ScanSeen::default();
    let other = g515(false, Arc::new(AtomicBool::new(false)));
    manager.probe_logitech_on(&other, LIGHTSPEED_RECEIVER, BusType::Usb, PATH, "USB Receiver", None, &mut seen);
    assert_eq!(manager.state.logitech_g_keyboard.supported_effects.len(), 5);
}

#[test]
fn a_g_keyboard_gets_a_listening_session_and_shares_its_paths_one() {
    let mut manager = scan(&g515(true, Arc::new(AtomicBool::new(false))));
    let listen = Interest { g_keyboard: Some(KEYBOARD), ..Interest::default() };
    assert!(!listen.owns_a_device());
    assert_eq!(manager.wanted_sessions(), [(PATH.to_string(), listen)]);

    // A mouse behind the same receiver: still one session, so one reader, for the path. Its
    // input is diverted only on macOS; elsewhere the session stays the keyboard's alone.
    manager.mx_master_path = Some((PATH.to_string(), 2));
    let shared = Interest { mx: cfg!(target_os = "macos").then_some(2), ..listen };
    assert_eq!(manager.wanted_sessions(), [(PATH.to_string(), shared)]);
}

/// A session's report handle: blocks like a real one, and hands over what the test sends.
struct Reports(Mutex<Receiver<Vec<u8>>>);

impl HidTransport for Reports {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        Ok(data.len())
    }

    fn read_timeout(&self, buf: &mut [u8], _timeout_ms: i32) -> HidResult<usize> {
        match self.0.lock().unwrap().recv_timeout(Duration::from_millis(10)) {
            Ok(report) => {
                buf[..report.len()].copy_from_slice(&report);
                Ok(report.len())
            }
            Err(RecvTimeoutError::Timeout) => Ok(0),
            // The test is over; wait like a quiet device until the session is stopped.
            Err(RecvTimeoutError::Disconnected) => {
                thread::sleep(Duration::from_millis(10));
                Ok(0)
            }
        }
    }

    fn send_feature_report(&self, _data: &[u8]) -> HidResult<()> {
        Ok(())
    }

    fn get_feature_report(&self, _buf: &mut [u8]) -> HidResult<usize> {
        Ok(0)
    }
}

/// A manager with a listen-only session on the keyboard, once the session has started.
struct Listening {
    manager: HidManager,
    reports: Sender<Vec<u8>>,
    /// How often the session asked for the snapshot to be published again.
    changes: Arc<AtomicUsize>,
}

impl Listening {
    fn start(game_mode: &Arc<AtomicBool>) -> Self {
        let changes = Arc::new(AtomicUsize::new(0));
        let hook_changes = Arc::clone(&changes);
        let hook: ChangeHook = Arc::new(move || {
            hook_changes.fetch_add(1, Ordering::SeqCst);
        });
        let (reports, inbox) = mpsc::channel();
        let mut manager = HidManager::for_tests();
        manager.sessions.push(PathSession::spawn(
            PATH.into(),
            Interest { g_keyboard: Some(KEYBOARD), ..Interest::default() },
            g515(true, Arc::clone(game_mode)),
            Reports(Mutex::new(inbox)),
            DeviceRuntime {
                mx: None,
                keyboard: None,
                g_mouse: None,
                g_keyboard: Some(GKeyboardLive::new(KEYBOARD)),
            },
            Some(hook),
            Vec::new(),
        ));
        let listening = Self { manager, reports, changes };
        listening.wait_for_changes(1);
        listening
    }

    fn game_mode_on(&self) -> bool {
        self.manager.snapshot().logitech_g_keyboard.game_mode_on
    }

    fn changes(&self) -> usize {
        self.changes.load(Ordering::SeqCst)
    }

    /// A long HID++ report from the keyboard, starting with `head`.
    fn send(&self, head: [u8; 5]) {
        let mut report = vec![0u8; 20];
        report[..5].copy_from_slice(&head);
        self.reports.send(report).unwrap();
    }

    fn wait_for_changes(&self, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.changes() < count {
            assert!(Instant::now() < deadline, "timed out waiting for change {count}");
            thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn the_game_mode_key_reaches_the_snapshot_and_fires_the_change_hook() {
    let listening = Listening::start(&Arc::new(AtomicBool::new(false)));
    assert!(!listening.game_mode_on());
    assert_eq!(listening.changes(), 1, "the session's start");

    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    listening.wait_for_changes(2);
    assert!(listening.game_mode_on());

    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x00]);
    listening.wait_for_changes(3);
    assert!(!listening.game_mode_on());
}

#[test]
fn a_session_start_reads_a_press_made_before_it_listened() {
    let listening = Listening::start(&Arc::new(AtomicBool::new(true)));
    assert!(listening.game_mode_on());
}

#[test]
fn a_keyboard_linking_up_again_is_asked_for_its_game_mode() {
    let game_mode = Arc::new(AtomicBool::new(false));
    let listening = Listening::start(&game_mode);
    assert!(!listening.game_mode_on());

    // Switched while out of reach, so no notification arrived. Then the receiver says it is back.
    game_mode.store(true, Ordering::SeqCst);
    listening.reports.send(vec![0x10, KEYBOARD, 0x41, 0x04, 0x21, 0x47, 0xC3]).unwrap();
    listening.wait_for_changes(2);
    assert!(listening.game_mode_on());
}

#[test]
fn only_the_keyboards_own_notification_switches_game_mode() {
    let listening = Listening::start(&Arc::new(AtomicBool::new(false)));

    // The report handle's copy of the reply to this app's own getState, saying "on".
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x2A, 0x01]);
    // Function 0 answered to a host, another feature's notification, another device's.
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x0A, 0x01]);
    listening.send([0x11, KEYBOARD, BRIGHTNESS, 0x00, 0x01]);
    listening.send([0x11, KEYBOARD + 1, GAME_MODE, 0x00, 0x01]);
    // The key itself, after them: had any of the four counted, there would be more changes, and
    // this one, repeating the state they set, would not be one.
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x00]);
    listening.wait_for_changes(3);
    assert!(!listening.game_mode_on());
    thread::sleep(Duration::from_millis(50));
    assert_eq!(listening.changes(), 3, "the start, on and off");
}
