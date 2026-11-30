//! A G keyboard, against a scripted G515 on a LIGHTSPEED receiver: the effects it is offered and
//! sent, its Game Mode key reaching the snapshot through a real session thread, the session
//! putting the chosen lighting back whenever the keyboard falls back to its onboard lighting or is
//! typed on after a pause, and the one path the keyboard is kept on when it is also connected by
//! Bluetooth.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::hidpp;
use aeron_protocols::logitech_keyboard::{self, RgbColor, RgbEffect, RgbLighting};
use hidapi::{BusType, HidResult};

use super::{
    default_accessories_snapshot, g_keyboard_keys, ChangeHook, HidManager, KeyboardCollection, KeysPath, ScanSeen,
};
use crate::hid_input::{
    GKeyboardLive, GLighting, G_KEY_PAUSE, G_KEY_RESEND_GAP, G_LIGHTING_ANSWERS_PER_WINDOW, G_LIGHTING_ANSWER_QUIET,
    G_LIGHTING_ANSWER_WINDOW,
};
use crate::hid_transport::replay::Scripted;
use crate::hid_transport::HidTransport;
use crate::input_session::{DeviceRuntime, Interest, PathSession};

const PATH: &str = "lightspeed";
const LIGHTSPEED_RECEIVER: u16 = 0xC547;
/// The keyboard's slot on its receiver.
const KEYBOARD: u8 = 1;
/// The same keyboard connected by Bluetooth, where it answers as device 0xFF.
const BLUETOOTH: &str = "bluetooth";
const G515_BLUETOOTH: u16 = 0xB389;
const DIRECT: u8 = 0xFF;
const NAME: &[u8] = b"G515 LS TKL";

// Where the G515 keeps its features.
const DEVICE_NAME: u8 = 0x03;
const UNIFIED_BATTERY: u8 = 0x08;
const RGB_EFFECTS: u8 = 0x09;
const PER_KEY_LIGHTING: u8 = 0x0A;
const GAME_MODE: u8 = 0x0C;
const BRIGHTNESS: u8 = 0x0E;

/// The effects the keyboard lists for its one zone, by slot.
const EFFECT_IDS: [u16; 5] = [0x0000, 0x0001, 0x000A, 0x0015, 0x0016];

/// A G515 as its command handle sees it. It answers as the real keyboard does, RGB Effects writes
/// included. `game_mode` is what its Game Mode key was last switched to.
fn g515(game_mode: Arc<AtomicBool>) -> Scripted<impl FnMut(&[u8]) -> Vec<Vec<u8>> + Send> {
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

/// The keyboard's slot for each effect, as `EFFECT_IDS` lists them.
const FIXED_SLOT: u8 = 1;
const BREATHING_SLOT: u8 = 2;
const COLOR_WAVE_SLOT: u8 = 4;

/// What the keyboard sends when it has gone back to its onboard lighting, as recorded: function 1
/// of RGB Effects, software ID 0.
const LIGHTING_REQUEST: [u8; 5] = [0x11, KEYBOARD, RGB_EFFECTS, 0x10, 0x00];

fn chosen(effect: RgbEffect) -> GLighting {
    GLighting {
        brightness: 40,
        lighting: RgbLighting { effect, color: RgbColor { red: 0xFF, green: 0x20, blue: 0x00 }, speed: 5 },
    }
}

/// The lighting writes among `writes`: host control taken (function 5) and effects sent
/// (function 1), as `(function, parameters)` cut to their length.
fn lighting_writes(writes: &[Vec<u8>]) -> Vec<(u8, Vec<u8>)> {
    requests_to(writes, RGB_EFFECTS)
        .into_iter()
        .filter_map(|(function, params)| match function {
            5 => Some((5, params[..3].to_vec())),
            1 => Some((1, params[..13].to_vec())),
            _ => None,
        })
        .collect()
}

/// Taking host control, then `lighting` at the keyboard's `slot` for it: one answer.
fn answer(slot: u8, lighting: &RgbLighting) -> [(u8, Vec<u8>); 2] {
    [
        (5, logitech_keyboard::HOST_LIGHTING_CONTROL.to_vec()),
        (1, logitech_keyboard::set_rgb_effect_params(0, slot, lighting)),
    ]
}

/// The answer to the keyboard reporting it went idle: idle acknowledged, as G HUB does, then the
/// effect.
fn answer_idle(slot: u8, lighting: &RgbLighting) -> [(u8, Vec<u8>); 2] {
    [
        (5, logitech_keyboard::IDLE_LIGHTING_CONTROL.to_vec()),
        (1, logitech_keyboard::set_rgb_effect_params(0, slot, lighting)),
    ]
}

/// The brightness levels written, in order.
fn brightness_writes(writes: &[Vec<u8>]) -> Vec<u16> {
    requests_to(writes, BRIGHTNESS)
        .into_iter()
        .filter(|(function, _)| *function == 2)
        .map(|(_, params)| u16::from_be_bytes([params[0], params[1]]))
        .collect()
}

/// Scans the receiver with `effect` the user's stored choice, so the scan also sends it.
fn scan_with(keyboard: &dyn HidTransport, effect: RgbEffect) -> HidManager {
    let mut manager = HidManager::for_tests();
    manager.stored.g_lighting = true;
    manager.state.logitech_g_keyboard.brightness = 40;
    manager.state.logitech_g_keyboard.lighting.effect = effect;
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(keyboard, LIGHTSPEED_RECEIVER, BusType::Usb, PATH, "USB Receiver", None, &mut seen);
    assert!(seen.logitech_g_keyboard);
    assert_eq!(manager.logitech_g_keyboard_path, Some((PATH.to_string(), KEYBOARD)));
    manager
}

fn scan(keyboard: &dyn HidTransport) -> HidManager {
    scan_with(keyboard, RgbEffect::Fixed)
}

#[test]
fn a_g515_is_offered_its_effects_and_sent_the_chosen_one() {
    // Checked on a real G515 LIGHTSPEED: taking host control (0x8071 function 5) and sending a
    // cluster effect (function 1) changes its lighting, Profile Management (0x8101) or not.
    let keyboard = g515(Arc::new(AtomicBool::new(true)));
    let manager = scan(&keyboard);

    let state = &manager.state.logitech_g_keyboard;
    assert_eq!(state.name, "G515 LS TKL");
    assert_eq!(
        state.supported_effects,
        [RgbEffect::Fixed, RgbEffect::Breathing, RgbEffect::ColorCycle, RgbEffect::ColorWave]
    );
    assert_eq!(state.max_brightness, 100);
    assert!(state.game_mode_on);
    let writes = keyboard.writes();
    let lighting = manager.state.logitech_g_keyboard.lighting;
    assert_eq!(lighting_writes(&writes), answer(FIXED_SLOT, &lighting), "host control, then Fixed at slot 1");
    assert!(requests_to(&writes, PER_KEY_LIGHTING).is_empty());
    assert_eq!(brightness_writes(&writes), [40], "the stored brightness is sent");
}

#[test]
fn off_is_never_offered_and_an_old_stored_off_is_sent_as_fixed() {
    // The keyboard lists Off (slot 0); brightness turns the lighting off instead.
    assert!(!default_accessories_snapshot().logitech_g_keyboard.supported_effects.contains(&RgbEffect::Off));
    let keyboard = g515(Arc::new(AtomicBool::new(false)));
    let mut manager = scan_with(&keyboard, RgbEffect::Off);
    assert!(!manager.state.logitech_g_keyboard.supported_effects.contains(&RgbEffect::Off));
    let fixed = RgbLighting { effect: RgbEffect::Fixed, ..manager.state.logitech_g_keyboard.lighting };
    assert_eq!(lighting_writes(&keyboard.writes()), answer(FIXED_SLOT, &fixed));

    // Chosen by a client that still offers it, it is kept and shown as Fixed.
    manager.logitech_g_keyboard_path = None;
    manager.set_g_keyboard_lighting(40, RgbLighting { effect: RgbEffect::Off, ..fixed });
    assert_eq!(manager.state.logitech_g_keyboard.lighting, fixed);
}

#[test]
fn a_g_keyboard_gets_a_listening_session_and_shares_its_paths_one() {
    let mut manager = scan(&g515(Arc::new(AtomicBool::new(false))));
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

/// The session's command handle, which the test reads the writes of afterwards.
struct Shared<T>(Arc<T>);

impl<T: HidTransport> HidTransport for Shared<T> {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        self.0.write(data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        self.0.read_timeout(buf, timeout_ms)
    }

    fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
        self.0.send_feature_report(data)
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
        self.0.get_feature_report(buf)
    }
}

/// A manager with a session following the keyboard, once the session has started.
struct Listening {
    manager: HidManager,
    reports: Sender<Vec<u8>>,
    /// The keyboard collection's reports: key presses.
    keys: Sender<Vec<u8>>,
    /// How often the session asked for the snapshot to be published again.
    changes: Arc<AtomicUsize>,
    /// Every report the session wrote to the keyboard.
    writes: Box<dyn Fn() -> Vec<Vec<u8>>>,
}

impl Listening {
    fn start(game_mode: &Arc<AtomicBool>) -> Self {
        Self::start_with(game_mode, None)
    }

    /// With `chosen`, the user chose that lighting in the app before the session started.
    fn start_with(game_mode: &Arc<AtomicBool>, chosen: Option<GLighting>) -> Self {
        Self::start_on(PATH, KEYBOARD, game_mode, chosen, false)
    }

    /// On `path`, following the keyboard at `index`. `shares_hidpp` as for `watch_keys`.
    fn start_on(
        path: &str,
        index: u8,
        game_mode: &Arc<AtomicBool>,
        chosen: Option<GLighting>,
        shares_hidpp: bool,
    ) -> Self {
        let changes = Arc::new(AtomicUsize::new(0));
        let hook_changes = Arc::clone(&changes);
        let hook: ChangeHook = Arc::new(move || {
            hook_changes.fetch_add(1, Ordering::SeqCst);
        });
        let (reports, inbox) = mpsc::channel();
        let (keys, key_inbox) = mpsc::channel();
        let device = Arc::new(g515(Arc::clone(game_mode)));
        let read_device = Arc::clone(&device);
        let mut keyboard = GKeyboardLive::new(index);
        keyboard.chosen = chosen;
        let mut manager = HidManager::for_tests();
        manager.logitech_g_keyboard_path = Some((path.into(), index));
        if let Some(chosen) = chosen {
            manager.stored.g_lighting = true;
            manager.state.logitech_g_keyboard.brightness = chosen.brightness;
            manager.state.logitech_g_keyboard.lighting = chosen.lighting;
        }
        let session = PathSession::spawn(
            path.into(),
            Interest { g_keyboard: Some(index), ..Interest::default() },
            Shared(device),
            Reports(Mutex::new(inbox)),
            DeviceRuntime {
                mx: None,
                keyboard: None,
                g_mouse: None,
                g_keyboard: Some(keyboard),
            },
            Some(hook),
            Vec::new(),
        );
        session.watch_keys(Reports(Mutex::new(key_inbox)), shares_hidpp);
        manager.sessions.push(session);
        let writes = Box::new(move || read_device.writes());
        let listening = Self { manager, reports, keys, changes, writes };
        listening.wait_for_changes(1);
        listening
    }

    /// The session's lighting writes so far, once it has had time to act on what it was sent.
    fn lighting_writes(&self) -> Vec<(u8, Vec<u8>)> {
        thread::sleep(Duration::from_millis(50));
        lighting_writes(&(self.writes)())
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

    /// A key report from the keyboard collection, as a receiver's boot keyboard sends one: the
    /// session never looks at what it says.
    fn type_key(&self) {
        self.keys.send(vec![0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]).unwrap();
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

#[test]
fn a_burst_of_lighting_requests_is_answered_once_with_the_chosen_effect() {
    let wave = chosen(RgbEffect::ColorWave);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(wave));
    assert!(listening.lighting_writes().is_empty(), "the scan sends the lighting, not the session's start");

    // The keyboard reports going idle, again and again until answered.
    for _ in 0..5 {
        listening.send(LIGHTING_REQUEST);
    }
    listening.wait_for_changes(2);
    let once = answer_idle(COLOR_WAVE_SLOT, &wave.lighting);
    assert_eq!(listening.lighting_writes(), once);
    assert!(brightness_writes(&(listening.writes)()).is_empty(), "the brightness is the keyboard's to keep");

    // Still asking a while later: answered again, once.
    thread::sleep(G_LIGHTING_ANSWER_QUIET);
    listening.send(LIGHTING_REQUEST);
    listening.send(LIGHTING_REQUEST);
    listening.wait_for_changes(3);
    assert_eq!(listening.lighting_writes(), [once.clone(), once].concat());
}

#[test]
fn idle_is_acknowledged_and_a_key_press_after_it_takes_the_lighting_back() {
    // What G HUB does on a G515: idle (`… 10 00`) gets function 5 `01 03 03`; the key press that
    // ends it (`… 10 01`) gets function 5 `01 03 05`; each with the effect.
    let mut keyboard = GKeyboardLive::new(KEYBOARD);
    keyboard.rgb_feature = Some(RGB_EFFECTS);
    keyboard.chosen = Some(chosen(RgbEffect::Fixed));
    let start = std::time::Instant::now();
    let report = |activity: u8| {
        let mut report = vec![0u8; 20];
        report[..5].copy_from_slice(&[0x11, KEYBOARD, RGB_EFFECTS, 0x10, activity]);
        report
    };
    let idle = keyboard.handle_report(&report(0x00), start);
    assert!(idle.reapply_effect && idle.idle);
    // A key press 50 ms later is a change of state: answered at once, as active.
    let active = keyboard.handle_report(&report(0x01), start + Duration::from_millis(50));
    assert!(active.reapply_effect && !active.idle);
    // The same report again straight after is not.
    assert!(!keyboard.handle_report(&report(0x01), start + Duration::from_millis(60)).reapply_effect);
}

#[test]
fn a_keyboard_that_keeps_asking_is_answered_a_few_times_then_left() {
    // A G515 whose onboard profile keeps the lighting can ask after every answer. Answering each
    // time kept the app and the keyboard busy; a few answers a minute is the most it gets.
    let mut keyboard = GKeyboardLive::new(KEYBOARD);
    keyboard.rgb_feature = Some(RGB_EFFECTS);
    keyboard.game_mode_feature = Some(GAME_MODE);
    keyboard.chosen = Some(chosen(RgbEffect::Fixed));
    let start = std::time::Instant::now();
    let step = G_LIGHTING_ANSWER_QUIET + Duration::from_millis(100);
    let mut request = vec![0u8; 20];
    request[..5].copy_from_slice(&LIGHTING_REQUEST);
    let answered: Vec<bool> = (0..6u32)
        .map(|n| keyboard.handle_report(&request, start + step * n).reapply_effect)
        .collect();
    // The first report is a change of state, always answered; repeats of it are capped.
    let expected: Vec<bool> = (0..6).map(|n| n <= G_LIGHTING_ANSWERS_PER_WINDOW).collect();
    assert_eq!(answered, expected);

    // The Game Mode key still puts the lighting back.
    let mut game_mode_on = vec![0u8; 20];
    game_mode_on[..5].copy_from_slice(&[0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    assert!(keyboard.handle_report(&game_mode_on, start + step * 6).reapply_effect);

    // A minute on, the keyboard's requests are answered again.
    let later = start + step * 6 + G_LIGHTING_ANSWER_WINDOW;
    assert!(keyboard.handle_report(&request, later).reapply_effect);
}

#[test]
fn lighting_requests_go_unanswered_while_the_user_has_chosen_no_lighting() {
    let listening = Listening::start(&Arc::new(AtomicBool::new(false)));
    for _ in 0..3 {
        listening.send(LIGHTING_REQUEST);
    }
    // The Game Mode key, after them: the session has handled them once it has handled this.
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    listening.wait_for_changes(2);
    assert!(listening.lighting_writes().is_empty());
}

#[test]
fn timing_events_and_replies_are_not_lighting_requests() {
    let wave = chosen(RgbEffect::ColorWave);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(wave));
    // The function-0 timing event, as recorded.
    let mut timing = vec![0u8; 20];
    timing[..7].copy_from_slice(&[0x11, KEYBOARD, RGB_EFFECTS, 0x00, 0x00, 0x0B, 0xA0]);
    listening.reports.send(timing).unwrap();
    // The report handle's copies of the replies to this app's function 1 and function 5.
    listening.send([0x11, KEYBOARD, RGB_EFFECTS, 0x1B, 0x00]);
    listening.send([0x11, KEYBOARD, RGB_EFFECTS, 0x5B, 0x01]);
    // Another device's request.
    listening.send([0x11, KEYBOARD + 1, RGB_EFFECTS, 0x10, 0x00]);
    assert!(listening.lighting_writes().is_empty());
    assert_eq!(listening.changes(), 1, "only the session's start");

    // The keyboard's own request is still answered: none of those counted as one.
    listening.send(LIGHTING_REQUEST);
    listening.wait_for_changes(2);
    assert_eq!(listening.lighting_writes(), answer_idle(COLOR_WAVE_SLOT, &wave.lighting));
}

#[test]
fn a_game_mode_switch_puts_the_chosen_lighting_back() {
    let breathing = chosen(RgbEffect::Breathing);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(breathing));
    let once = answer(BREATHING_SLOT, &breathing.lighting);

    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    listening.wait_for_changes(2);
    assert!(listening.game_mode_on());
    assert_eq!(listening.lighting_writes(), once);

    // The keyboard going idle right after is a change of state: idle is acknowledged.
    listening.send(LIGHTING_REQUEST);
    listening.wait_for_changes(3);
    let idle_once = answer_idle(BREATHING_SLOT, &breathing.lighting);
    assert_eq!(listening.lighting_writes(), [once.clone(), idle_once.clone()].concat());

    // Every switch loads that mode's onboard lighting, however soon after the last.
    listening.send([0x11, KEYBOARD, GAME_MODE, 0x00, 0x00]);
    listening.wait_for_changes(4);
    assert!(!listening.game_mode_on());
    assert_eq!(listening.lighting_writes(), [once.clone(), idle_once, once].concat());
}

#[test]
fn a_keyboard_linking_up_again_gets_its_lighting_back() {
    let wave = chosen(RgbEffect::ColorWave);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(wave));
    listening.reports.send(vec![0x10, KEYBOARD, 0x41, 0x04, 0x21, 0x47, 0xC3]).unwrap();
    listening.wait_for_changes(2);
    assert_eq!(listening.lighting_writes(), answer(COLOR_WAVE_SLOT, &wave.lighting));
    assert_eq!(brightness_writes(&(listening.writes)()), [wave.brightness]);
}

#[test]
fn the_setter_sends_through_the_session_which_keeps_the_newest_lighting() {
    let mut listening = Listening::start(&Arc::new(AtomicBool::new(false)));
    let red = chosen(RgbEffect::Fixed).lighting;
    listening.manager.set_g_keyboard_lighting(30, red);
    assert!(listening.manager.stored.g_lighting, "kept for the next launch");
    listening.wait_for_changes(2);
    let red_once = answer(FIXED_SLOT, &red);
    assert_eq!(listening.lighting_writes(), red_once);
    assert_eq!(brightness_writes(&(listening.writes)()), [30]);

    // A brightness drag doesn't restart the effect.
    listening.manager.set_g_keyboard_lighting(35, red);
    listening.wait_for_changes(3);
    assert_eq!(listening.lighting_writes(), red_once);
    assert_eq!(brightness_writes(&(listening.writes)()), [30, 35]);

    // A new effect is sent, and it is what the keyboard gets when it asks.
    let wave = RgbLighting { effect: RgbEffect::ColorWave, ..red };
    listening.manager.set_g_keyboard_lighting(35, wave);
    listening.wait_for_changes(4);
    listening.send(LIGHTING_REQUEST);
    listening.wait_for_changes(5);
    let wave_once = answer(COLOR_WAVE_SLOT, &wave);
    let wave_idle = answer_idle(COLOR_WAVE_SLOT, &wave);
    assert_eq!(listening.lighting_writes(), [red_once, wave_once, wave_idle].concat());
}

#[test]
fn a_recorded_burst_is_answered_at_its_start_and_while_it_keeps_on() {
    // When the G515 asked, in a capture of the old app: about twice as long after each time,
    // until an answer stopped it.
    let at_ms = [0u64, 30, 91, 215, 467, 970, 1970, 3967];
    let mut keyboard = GKeyboardLive::new(KEYBOARD);
    keyboard.rgb_feature = Some(RGB_EFFECTS);
    keyboard.chosen = Some(chosen(RgbEffect::ColorWave));
    let start = Instant::now();
    let mut report = vec![0u8; 20];
    report[..5].copy_from_slice(&LIGHTING_REQUEST);
    let answered: Vec<u64> = at_ms
        .into_iter()
        .filter(|ms| keyboard.handle_report(&report, start + Duration::from_millis(*ms)).reapply_effect)
        .collect();
    // Answered at the start (a change of state) and while it keeps on, up to the cap on repeats.
    assert_eq!(answered, [0, 970, 1970, 3967]);
}

#[test]
fn a_key_after_a_pause_puts_the_chosen_lighting_back_once() {
    let wave = chosen(RgbEffect::ColorWave);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(wave));
    let once = answer(COLOR_WAVE_SLOT, &wave.lighting);

    // The first key the session sees: the keyboard was idle until then.
    listening.type_key();
    listening.wait_for_changes(2);
    assert_eq!(listening.lighting_writes(), once);
    assert!(brightness_writes(&(listening.writes)()).is_empty(), "the brightness is the keyboard's to keep");

    // Idle again, then typed on: one more, at the first key.
    thread::sleep(G_KEY_PAUSE + Duration::from_millis(100));
    for _ in 0..5 {
        listening.type_key();
    }
    listening.wait_for_changes(3);
    assert_eq!(listening.lighting_writes(), [once.clone(), once].concat());
    assert_eq!(listening.changes(), 3, "the start and the two sends");
}

#[test]
fn typing_on_sends_the_lighting_only_once() {
    let breathing = chosen(RgbEffect::Breathing);
    let listening = Listening::start_with(&Arc::new(AtomicBool::new(false)), Some(breathing));
    for _ in 0..40 {
        listening.type_key();
        thread::sleep(Duration::from_millis(5));
    }
    listening.wait_for_changes(2);
    assert_eq!(listening.lighting_writes(), answer(BREATHING_SLOT, &breathing.lighting));
    assert_eq!(listening.changes(), 2, "the start and one send");
}

#[test]
fn keys_send_nothing_while_the_user_has_chosen_no_lighting() {
    let listening = Listening::start(&Arc::new(AtomicBool::new(false)));
    for _ in 0..5 {
        listening.type_key();
    }
    assert!(listening.lighting_writes().is_empty());
    assert_eq!(listening.changes(), 1, "only the session's start");
}

#[test]
fn on_a_shared_bluetooth_path_only_key_reports_count_as_typing() {
    let wave = chosen(RgbEffect::ColorWave);
    let listening = Listening::start_on(BLUETOOTH, DIRECT, &Arc::new(AtomicBool::new(false)), Some(wave), true);
    // A HID++ event and a register reply, which the keyboard collection's handle also gets there.
    let mut battery = vec![0u8; 20];
    battery[..4].copy_from_slice(&[0x11, DIRECT, UNIFIED_BATTERY, 0x00]);
    listening.keys.send(battery).unwrap();
    listening.keys.send(vec![0x10, DIRECT, 0x81, 0x00, 0x00, 0x00, 0x00]).unwrap();
    assert!(listening.lighting_writes().is_empty());

    // A key report, under the keyboard's own report ID.
    listening.keys.send(vec![0x01, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00]).unwrap();
    listening.wait_for_changes(2);
    assert_eq!(listening.lighting_writes(), answer(COLOR_WAVE_SLOT, &wave.lighting));
}

#[test]
fn keys_send_the_lighting_at_the_first_key_after_a_pause_only() {
    let mut keyboard = GKeyboardLive::new(KEYBOARD);
    keyboard.game_mode_feature = Some(GAME_MODE);
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    assert!(!keyboard.key_activity(at(0)), "nothing chosen, nothing sent");

    keyboard.chosen = Some(chosen(RgbEffect::Fixed));
    let pause = G_KEY_PAUSE.as_millis() as u64;
    // Typing on since the key above, each key less than a pause after the last.
    let typing = [pause - 1, 2 * pause - 2, 2 * pause + 100];
    assert!(typing.iter().all(|ms| !keyboard.key_activity(at(*ms))));
    // A pause, then a key: sent, and not for the keys right after it.
    let back = 3 * pause + 200;
    assert!(keyboard.key_activity(at(back)));
    assert!(!keyboard.key_activity(at(back + 50)));

    // A Game Mode switch has just sent it: a key after a pause right after that doesn't again.
    let switched = back + 2 * pause;
    let mut report = vec![0u8; 20];
    report[..5].copy_from_slice(&[0x11, KEYBOARD, GAME_MODE, 0x00, 0x01]);
    assert!(keyboard.handle_report(&report, at(switched)).reapply_effect);
    let gap = G_KEY_RESEND_GAP.as_millis() as u64;
    assert!(!keyboard.key_activity(at(switched + gap - 1)));
    // Past the gap, a key after a pause sends it again.
    assert!(keyboard.key_activity(at(switched + gap + pause)));
}

#[test]
fn the_keyboard_collection_is_found_beside_the_hidpp_one() {
    let collection = |product_id, serial: &str, path: &str| KeyboardCollection {
        product_id,
        serial: serial.into(),
        path: path.into(),
    };
    // A receiver's keyboard interface: its own path, on the same receiver.
    let keyboards = [collection(0xC548, "", "bolt-keys"), collection(LIGHTSPEED_RECEIVER, "", "lightspeed-keys")];
    assert_eq!(
        g_keyboard_keys(PATH, LIGHTSPEED_RECEIVER, "", &keyboards),
        Some(KeysPath { path: "lightspeed-keys".into(), shares_hidpp: false })
    );
    // By Bluetooth, on the HID++ path itself.
    let keyboards = [collection(LIGHTSPEED_RECEIVER, "", "lightspeed-keys"), collection(G515_BLUETOOTH, "AB", BLUETOOTH)];
    assert_eq!(
        g_keyboard_keys(BLUETOOTH, G515_BLUETOOTH, "AB", &keyboards),
        Some(KeysPath { path: BLUETOOTH.into(), shares_hidpp: true })
    );
    // Another receiver of the same kind, or none at all.
    let other = [collection(LIGHTSPEED_RECEIVER, "2", "other-keys")];
    assert_eq!(g_keyboard_keys(PATH, LIGHTSPEED_RECEIVER, "1", &other), None);
    assert_eq!(g_keyboard_keys(PATH, LIGHTSPEED_RECEIVER, "", &[]), None);
}

/// A G515 that doesn't answer on this path: asleep, or switched to its other connection. Its
/// receiver keeps no pairing record the app reads.
fn silent() -> Scripted<impl FnMut(&[u8]) -> Vec<Vec<u8>> + Send> {
    Scripted::new(|request: &[u8]| {
        if request[0] != hidpp::LONG_REPORT_ID {
            return vec![vec![0x10, 0xFF, 0x8F, 0x83, request[3], 0x02, 0x00]];
        }
        Vec::new()
    })
}

/// Scans the receiver and the Bluetooth path as one device scan, in either order, and returns
/// where the keyboard is kept.
fn scan_both(
    manager: &mut HidManager,
    receiver: &dyn HidTransport,
    bluetooth: &dyn HidTransport,
    bluetooth_first: bool,
) -> Option<(String, u8)> {
    let mut paths = [
        (receiver, LIGHTSPEED_RECEIVER, BusType::Usb, PATH),
        (bluetooth, G515_BLUETOOTH, BusType::Bluetooth, BLUETOOTH),
    ];
    if bluetooth_first {
        paths.reverse();
    }
    manager.logitech_g_keyboard_path = None;
    let mut seen = ScanSeen::default();
    for (dev, pid, bus, path) in paths {
        manager.probe_logitech_on(dev, pid, bus, path, "", None, &mut seen);
    }
    assert!(seen.logitech_g_keyboard);
    manager.logitech_g_keyboard_path.clone()
}

#[test]
fn a_keyboard_on_its_receiver_and_bluetooth_is_kept_on_the_receiver_whatever_the_order() {
    for bluetooth_first in [false, true] {
        let mut manager = HidManager::for_tests();
        let receiver = g515(Arc::new(AtomicBool::new(false)));
        let bluetooth = g515(Arc::new(AtomicBool::new(false)));
        let kept = scan_both(&mut manager, &receiver, &bluetooth, bluetooth_first);
        assert_eq!(kept, Some((PATH.to_string(), KEYBOARD)), "Bluetooth scanned first: {bluetooth_first}");
        let connection = manager.state.logitech_g_keyboard.connection;
        assert_eq!(connection, Some(aeron_protocols::models::AccessoryConnection::Lightspeed));
        // The path it is kept on is read, after any it was seen on first; a worse one seen after
        // it isn't.
        assert!(!requests_to(&receiver.writes(), RGB_EFFECTS).is_empty());
        assert_eq!(requests_to(&bluetooth.writes(), RGB_EFFECTS).is_empty(), !bluetooth_first);
    }
}

#[test]
fn a_keyboard_followed_on_bluetooth_stays_there_while_both_answer() {
    let listening = Listening::start_on(BLUETOOTH, DIRECT, &Arc::new(AtomicBool::new(false)), None, true);
    let mut manager = listening.manager;
    let followed = [(BLUETOOTH.to_string(), Interest { g_keyboard: Some(DIRECT), ..Interest::default() })];
    for bluetooth_first in [false, true, false, true] {
        let receiver = g515(Arc::new(AtomicBool::new(false)));
        let bluetooth = g515(Arc::new(AtomicBool::new(false)));
        let kept = scan_both(&mut manager, &receiver, &bluetooth, bluetooth_first);
        assert_eq!(kept, Some((BLUETOOTH.to_string(), DIRECT)));
        assert_eq!(manager.wanted_sessions(), followed, "the session isn't moved");
    }
}

#[test]
fn a_followed_keyboard_moves_only_to_a_path_it_answers_on() {
    // Followed on the receiver, which it has stopped answering on.
    let listening = Listening::start(&Arc::new(AtomicBool::new(false)));
    let mut manager = listening.manager;
    // Not seen anywhere else: it stays where it is followed.
    let mut seen = ScanSeen::default();
    manager.probe_logitech_on(&silent(), LIGHTSPEED_RECEIVER, BusType::Usb, PATH, "", None, &mut seen);
    assert!(seen.logitech_g_keyboard);
    assert_eq!(manager.logitech_g_keyboard_path, Some((PATH.to_string(), KEYBOARD)));
    // Answering by Bluetooth: it is followed there instead, in either order.
    for bluetooth_first in [false, true] {
        let bluetooth = g515(Arc::new(AtomicBool::new(false)));
        let kept = scan_both(&mut manager, &silent(), &bluetooth, bluetooth_first);
        assert_eq!(kept, Some((BLUETOOTH.to_string(), DIRECT)));
    }
}
