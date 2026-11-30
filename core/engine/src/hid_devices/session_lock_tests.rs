//! The manager's side of an input session must not wait for the session's device I/O: a setter,
//! the snapshot and retiring a session all return at once while the session thread is in the
//! middle of an exchange with a slow device. Run against real session threads on fake transports.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aeron_protocols::hidpp;
use aeron_protocols::logitech_keyboard::{self, BacklightEffect};
use aeron_protocols::models::AccessoryButtonAction;
use aeron_protocols::trace::{fixture, hex, Trace};
use hidapi::HidResult;

use super::{default_accessories_snapshot, ChangeHook, HidManager};
use crate::hid_input::{GMouseLive, KeyboardLive, MxLive};
use crate::hid_transport::replay::{Replay, Scripted};
use crate::hid_transport::HidTransport;
use crate::input_session::{DeviceRuntime, DeviceWrite, Interest, PathSession};

/// How long a setter or a snapshot may take. The slow device below takes six times this to
/// answer one request, and a session start makes several.
const PROMPT: Duration = Duration::from_millis(50);
const SLOW_REPLY: Duration = Duration::from_millis(300);
const PATH: &str = "test-path";

type WriteLog = Arc<Mutex<Vec<(&'static str, Vec<u8>)>>>;

/// A device that answers every request, after a delay, with the request's own header and no
/// payload: every feature lookup says "not supported".
struct SlowDevice {
    name: &'static str,
    reply_delay_ms: Arc<AtomicU64>,
    /// True while a request is waiting for its reply.
    mid_exchange: Arc<AtomicBool>,
    log: WriteLog,
    unanswered: Mutex<Option<Vec<u8>>>,
}

impl SlowDevice {
    fn new(name: &'static str, reply_delay: Duration, log: &WriteLog) -> Self {
        Self {
            name,
            reply_delay_ms: Arc::new(AtomicU64::new(reply_delay.as_millis() as u64)),
            mid_exchange: Arc::new(AtomicBool::new(false)),
            log: Arc::clone(log),
            unanswered: Mutex::new(None),
        }
    }
}

impl HidTransport for SlowDevice {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        self.log.lock().unwrap().push((self.name, data.to_vec()));
        *self.unanswered.lock().unwrap() = Some(data.to_vec());
        Ok(data.len())
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        // A poll: nothing arrives between requests.
        if timeout_ms == 0 {
            return Ok(0);
        }
        let Some(request) = self.unanswered.lock().unwrap().take() else {
            return Ok(0);
        };
        self.mid_exchange.store(true, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(self.reply_delay_ms.load(Ordering::SeqCst)));
        self.mid_exchange.store(false, Ordering::SeqCst);
        let n = request.len().min(buf.len());
        buf[..n].fill(0);
        buf[..4].copy_from_slice(&request[..4]);
        Ok(n)
    }

    fn send_feature_report(&self, _data: &[u8]) -> HidResult<()> {
        Ok(())
    }

    fn get_feature_report(&self, _buf: &mut [u8]) -> HidResult<usize> {
        Ok(0)
    }
}

/// A report handle on which the device never speaks.
struct QuietReports;

impl HidTransport for QuietReports {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        Ok(data.len())
    }

    fn read_timeout(&self, _buf: &mut [u8], _timeout_ms: i32) -> HidResult<usize> {
        thread::sleep(Duration::from_millis(10));
        Ok(0)
    }

    fn send_feature_report(&self, _data: &[u8]) -> HidResult<()> {
        Ok(())
    }

    fn get_feature_report(&self, _buf: &mut [u8]) -> HidResult<usize> {
        Ok(0)
    }
}

/// A recorded device that takes a moment over each reply, and counts the requests it has seen.
struct Unhurried {
    replay: Arc<Replay>,
    reply_delay: Duration,
    requests: Arc<AtomicUsize>,
}

impl HidTransport for Unhurried {
    fn write(&self, data: &[u8]) -> HidResult<usize> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.replay.write(data)
    }

    fn read_timeout(&self, buf: &mut [u8], timeout_ms: i32) -> HidResult<usize> {
        if timeout_ms != 0 {
            thread::sleep(self.reply_delay);
        }
        self.replay.read_timeout(buf, timeout_ms)
    }

    fn send_feature_report(&self, data: &[u8]) -> HidResult<()> {
        self.replay.send_feature_report(data)
    }

    fn get_feature_report(&self, buf: &mut [u8]) -> HidResult<usize> {
        self.replay.get_feature_report(buf)
    }
}

fn mx_runtime() -> DeviceRuntime {
    DeviceRuntime {
        mx: Some(MxLive::from_state(1, &default_accessories_snapshot().mx_master, false, false)),
        keyboard: None,
        g_mouse: None,
        g_keyboard: None,
    }
}

fn g_mouse_runtime() -> DeviceRuntime {
    DeviceRuntime {
        mx: None,
        keyboard: None,
        g_mouse: Some(GMouseLive::new(
            1,
            AccessoryButtonAction::SystemDefault,
            AccessoryButtonAction::SystemDefault,
        )),
        g_keyboard: None,
    }
}

fn mx_interest() -> Interest {
    Interest {
        mx: Some(1),
        ..Interest::default()
    }
}

/// Counts how often a session said its state changed: once when its start finishes, then once
/// per batch of writes.
fn counting_hook() -> (ChangeHook, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let hook_count = Arc::clone(&count);
    let hook: ChangeHook = Arc::new(move || {
        hook_count.fetch_add(1, Ordering::SeqCst);
    });
    (hook, count)
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn setters_and_the_snapshot_do_not_wait_for_a_device_exchange() {
    let log = WriteLog::default();
    let device = SlowDevice::new("mouse", SLOW_REPLY, &log);
    let mid_exchange = Arc::clone(&device.mid_exchange);
    let reply_delay_ms = Arc::clone(&device.reply_delay_ms);
    let (hook, changes) = counting_hook();
    let mut manager = HidManager::for_tests();
    manager.sessions.push(PathSession::spawn(
        PATH.into(),
        mx_interest(),
        device,
        QuietReports,
        mx_runtime(),
        Some(hook),
        Vec::new(),
    ));
    wait_until("the session is waiting for a reply", || mid_exchange.load(Ordering::SeqCst));

    // Half a second of slider drags, all of it inside the session's start: that one device step
    // is some eight requests at 300 ms each.
    let mut slowest = Duration::ZERO;
    let mut during_a_reply_wait = 0;
    let mut last_dpi = 0;
    for round in 0..20u16 {
        let dpi = 800 + 50 * round;
        last_dpi = dpi;
        let waiting = mid_exchange.load(Ordering::SeqCst);
        let began = Instant::now();
        manager.update_live(PATH, move |live| {
            if let Some(mx) = live.mx.as_mut() {
                mx.dpi = dpi;
                mx.reapply_dpi = true;
            }
        });
        manager.enqueue(PATH, DeviceWrite::MxDpi(dpi));
        let snapshot = manager.snapshot();
        let took = began.elapsed();
        if waiting && mid_exchange.load(Ordering::SeqCst) {
            during_a_reply_wait += 1;
        }
        slowest = slowest.max(took);
        assert!(took < PROMPT, "setter and snapshot took {took:?} behind a {SLOW_REPLY:?} exchange");
        assert_eq!(snapshot.mx_master.dpi, dpi, "the snapshot shows the setter's value at once");
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(changes.load(Ordering::SeqCst), 0, "the session's start was running throughout");
    assert!(during_a_reply_wait >= 10, "only {during_a_reply_wait} of 20 rounds ran mid-exchange");
    println!("slowest setter + enqueue + snapshot behind a {SLOW_REPLY:?} exchange: {slowest:?}");

    // Let the device answer at once, so the session finishes its start and the queued write.
    reply_delay_ms.store(0, Ordering::SeqCst);
    wait_until("the start and the queued writes are done", || changes.load(Ordering::SeqCst) >= 2);
    assert_eq!(manager.snapshot().mx_master.dpi, last_dpi, "the last drag survives the start's result");
    manager.shutdown();
}

#[test]
fn a_setter_during_session_start_changes_neither_its_requests_nor_their_order() {
    // The recorded start, then the one write the setter queues: SetSensorDpi on the feature index
    // the start discovered.
    let set_dpi = hidpp::set_sensor_dpi_packet(1, 0x09, 2400, 0);
    let replay = Replay::shared(fixture("mx_master_3s_session_start"));
    replay.then(Trace::parse(&format!("> {0}\n< {0}\n", hex(&set_dpi))).unwrap());
    let requests = Arc::new(AtomicUsize::new(0));
    let device = Unhurried {
        replay: Arc::clone(&replay),
        reply_delay: Duration::from_millis(10),
        requests: Arc::clone(&requests),
    };
    let (hook, changes) = counting_hook();
    let mut manager = HidManager::for_tests();
    manager.sessions.push(PathSession::spawn(
        PATH.into(),
        mx_interest(),
        device,
        QuietReports,
        mx_runtime(),
        Some(hook),
        Vec::new(),
    ));
    wait_until("the start is under way", || requests.load(Ordering::SeqCst) >= 3);

    let began = Instant::now();
    manager.update_live(PATH, |live| {
        if let Some(mx) = live.mx.as_mut() {
            mx.dpi = 2400;
            mx.reapply_dpi = true;
        }
    });
    manager.enqueue(PATH, DeviceWrite::MxDpi(2400));
    let during = manager.snapshot();
    assert!(began.elapsed() < PROMPT);
    assert_eq!(changes.load(Ordering::SeqCst), 0, "the setter ran while the start was in progress");
    assert_eq!(during.mx_master.dpi, 2400);
    assert_eq!(during.mx_master.battery_percent, None, "nothing of the unfinished start shows");

    wait_until("the start and the queued write are done", || changes.load(Ordering::SeqCst) >= 2);
    // Every recorded request was written, in the recorded order, and nothing else was.
    replay.assert_done();
    let after = manager.snapshot();
    assert_eq!(after.mx_master.battery_percent, Some(85), "the start's result is in");
    assert_eq!(after.mx_master.dpi, 2400, "the setter's value, not the 1750 the start read back");
    assert_eq!(after.mx_master.smart_shift_threshold, 15);
    // Stopping hands the device back with requests the recording doesn't have; nothing is
    // checked past this point.
    manager.shutdown();
}

#[test]
fn retiring_a_session_returns_at_once_and_its_successor_waits_for_it() {
    let log = WriteLog::default();
    let old_device = SlowDevice::new("old", SLOW_REPLY, &log);
    let old_mid_exchange = Arc::clone(&old_device.mid_exchange);
    let old_reply_delay_ms = Arc::clone(&old_device.reply_delay_ms);
    let interest = Interest {
        g_mouse: Some(1),
        ..Interest::default()
    };
    let old = PathSession::spawn(
        PATH.into(),
        interest,
        old_device,
        QuietReports,
        g_mouse_runtime(),
        None,
        Vec::new(),
    );
    wait_until("the old session is waiting for a reply", || old_mid_exchange.load(Ordering::SeqCst));

    let began = Instant::now();
    let old_thread = old.retire().expect("the session thread started");
    let took = began.elapsed();
    assert!(took < PROMPT, "retiring took {took:?} behind a {SLOW_REPLY:?} exchange");
    println!("retiring a session behind a {SLOW_REPLY:?} exchange: {took:?}");
    assert!(!old_thread.is_finished(), "the old session is still handing its device back");

    let new = PathSession::spawn(
        PATH.into(),
        interest,
        SlowDevice::new("new", Duration::ZERO, &log),
        QuietReports,
        g_mouse_runtime(),
        None,
        vec![old_thread],
    );
    thread::sleep(Duration::from_millis(100));
    assert!(
        log.lock().unwrap().iter().all(|(name, _)| *name == "old"),
        "the new session wrote before the old one had finished"
    );
    old_reply_delay_ms.store(0, Ordering::SeqCst);
    new.stop();

    let log = log.lock().unwrap();
    let last_old = log.iter().rposition(|(name, _)| *name == "old").expect("the old session wrote");
    let first_new = log.iter().position(|(name, _)| *name == "new").expect("the new session wrote");
    assert!(last_old < first_new, "the old session's hand-back ran into the new session's start");
}

const KEYBOARD_BACKLIGHT: u8 = 0x0E;
const KEYBOARD_CHANGE_HOST: u8 = 0x0F;
const KEYBOARD_FN_INVERSION: u8 = 0x10;

/// An MX keyboard as device 2. Its backlight is on, level 2, effect Contrast, and it is on host 2
/// with Fn inversion off. It takes every write without changing, and logs it.
fn mx_keyboard_device(log: &Arc<Mutex<Vec<Vec<u8>>>>) -> impl HidTransport + Send + 'static {
    let log = Arc::clone(log);
    Scripted::new(move |request: &[u8]| {
        log.lock().unwrap().push(request.to_vec());
        let mut reply = request[..4].to_vec();
        match (request[2], request[3] >> 4) {
            (0x00, 0) => reply.push(match u16::from_be_bytes([request[4], request[5]]) {
                logitech_keyboard::FEATURE_BACKLIGHT => KEYBOARD_BACKLIGHT,
                logitech_keyboard::FEATURE_CHANGE_HOST => KEYBOARD_CHANGE_HOST,
                logitech_keyboard::FEATURE_FN_INVERSION => KEYBOARD_FN_INVERSION,
                _ => 0,
            }),
            // Enabled, automatic brightness on, level 2, and its three timeouts.
            (KEYBOARD_BACKLIGHT, 0) => reply.extend([0x01, 0x08, 0x1C, 0x7D, 0x00, 0x02, 0x3C, 0x00, 0x06, 0x00, 0x3C, 0x00]),
            (KEYBOARD_BACKLIGHT, 2) => reply.extend([0x00, 0x00, 0x00, BacklightEffect::Contrast as u8]),
            // Three hosts, the third one current.
            (KEYBOARD_CHANGE_HOST, 0) => reply.extend([0x03, 0x02]),
            (KEYBOARD_FN_INVERSION, 0) => reply.extend([request[4], 0x00]),
            _ => {}
        }
        reply.resize(20, 0);
        vec![reply]
    })
}

/// A manager whose session on an MX keyboard has finished reading it.
fn manager_with_a_keyboard_session(log: &Arc<Mutex<Vec<Vec<u8>>>>) -> HidManager {
    let (hook, changes) = counting_hook();
    let mut manager = HidManager::for_tests();
    manager.mx_keyboard_path = Some((PATH.into(), 2));
    manager.sessions.push(PathSession::spawn(
        PATH.into(),
        Interest { keyboard: Some(2), ..Interest::default() },
        mx_keyboard_device(log),
        QuietReports,
        DeviceRuntime {
            mx: None,
            keyboard: Some(KeyboardLive::new(2, Default::default())),
            g_mouse: None,
            g_keyboard: None,
        },
        Some(hook),
        Vec::new(),
    ));
    wait_until("the session has read the keyboard", || changes.load(Ordering::SeqCst) >= 1);
    log.lock().unwrap().clear();
    manager
}

/// The parameters of the first logged request to `feature`, function `function`.
fn logged(log: &Arc<Mutex<Vec<Vec<u8>>>>, feature: u8, function: u8) -> Option<Vec<u8>> {
    let log = log.lock().unwrap();
    log.iter().find(|request| request[2] == feature && request[3] >> 4 == function).map(|request| request[4..].to_vec())
}

#[test]
fn a_backlight_change_is_judged_against_the_sessions_reading_not_the_last_scans() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut manager = manager_with_a_keyboard_session(&log);
    // What the last scan read, before the session took the path: level 4, breathing. Since then
    // the level was turned down to 2 on the keyboard itself and the effect changed to contrast.
    manager.state.mx_keyboard.backlight_enabled = true;
    manager.state.mx_keyboard.automatic_brightness = true;
    manager.state.mx_keyboard.battery_saving = false;
    manager.state.mx_keyboard.backlight_level = 4;
    manager.state.mx_keyboard.duration_seconds = 300;
    manager.state.mx_keyboard.backlight_effect = BacklightEffect::Breathing;
    let shown = manager.snapshot().mx_keyboard;
    assert_eq!((shown.backlight_level, shown.backlight_effect), (2, BacklightEffect::Contrast), "the UI shows the live values");

    // The user puts both back. That equals the stale scan state, and is a change all the same.
    manager.set_mx_keyboard_backlight(true, true, false, 4, shown.duration_seconds, BacklightEffect::Breathing);
    wait_until("the config and the effect are written", || {
        logged(&log, KEYBOARD_BACKLIGHT, 1).is_some() && logged(&log, KEYBOARD_BACKLIGHT, 3).is_some()
    });
    let config = logged(&log, KEYBOARD_BACKLIGHT, 1).unwrap();
    assert_eq!(config[3], 4, "the level asked for");
    assert_eq!(config[4..10], [0x3C, 0x00, 0x06, 0x00, 0x3C, 0x00], "the timeouts weren't touched");
    assert_eq!(logged(&log, KEYBOARD_BACKLIGHT, 3).unwrap()[0], BacklightEffect::Breathing as u8);
    manager.shutdown();
}

#[test]
fn an_unchanged_backlight_is_not_written_again() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut manager = manager_with_a_keyboard_session(&log);
    // The same values the keyboard has; the scan state (the defaults) says otherwise.
    let timeout = manager.snapshot().mx_keyboard.duration_seconds;
    manager.set_mx_keyboard_backlight(true, true, false, 2, timeout, BacklightEffect::Contrast);
    // Something to wait for that a backlight write wouldn't be merged into: it is queued behind.
    manager.set_mx_keyboard_fn_inversion(true);
    wait_until("Fn inversion is written", || logged(&log, KEYBOARD_FN_INVERSION, 1).is_some());
    assert_eq!(logged(&log, KEYBOARD_BACKLIGHT, 1), None, "the config is as the keyboard has it");
    assert_eq!(logged(&log, KEYBOARD_BACKLIGHT, 3), None, "re-sending an effect restarts it");

    // A change of the level alone sends the config and still not the effect.
    manager.set_mx_keyboard_backlight(true, true, false, 5, timeout, BacklightEffect::Contrast);
    wait_until("the level change is written", || logged(&log, KEYBOARD_BACKLIGHT, 1).is_some());
    assert_eq!(logged(&log, KEYBOARD_BACKLIGHT, 1).unwrap()[3], 5);
    assert_eq!(logged(&log, KEYBOARD_BACKLIGHT, 3), None);
    manager.shutdown();
}

#[test]
fn fn_inversion_is_set_for_the_host_the_session_read() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut manager = manager_with_a_keyboard_session(&log);
    // The last scan saw the keyboard on its first host; it has been switched to the third since.
    manager.state.mx_keyboard.current_host = Some(0);
    assert_eq!(manager.snapshot().mx_keyboard.current_host, Some(2));
    manager.set_mx_keyboard_fn_inversion(true);
    wait_until("Fn inversion is written", || logged(&log, KEYBOARD_FN_INVERSION, 1).is_some());
    assert_eq!(logged(&log, KEYBOARD_FN_INVERSION, 1).unwrap()[..2], [2, 1], "host 2, standard function keys");
    manager.shutdown();
}
