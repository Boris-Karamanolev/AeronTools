//! End-to-end tests of `AeronCore` over a fake backend: the real watcher, preferences saver and
//! DDC/CI write queue, with no HID devices, no power assertion and no monitors.

use std::sync::mpsc;
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

use aeron_protocols::ddc::{vcp, VcpValue};
use aeron_protocols::models::{
    AppPreferences, ExternalDisplayInfo, GameModePolicy, GameModeState, ThermalSnapshot,
    WattageSnapshot,
};

use super::{now_ms, AeronCore};
use crate::ddc_queue::{DdcWriteQueue, Spacing};
use crate::disk::{self, testing::TempDir};
use crate::display_list::common_input_sources;
use crate::preferences;
use crate::saver::DEBOUNCE;
use crate::{DdcReader, DisplayList, PlatformBackend};

/// Long enough for another thread to act, on any machine. Only a failing test waits this long.
const SOON: Duration = Duration::from_secs(5);

/// The fake monitor's display id, and the maximum it reports for every VCP code.
const MONITOR: &str = "fake-1";
const MONITOR_MAX: u16 = 255;

/// What the engine asked the fake backend for.
#[derive(Debug, PartialEq)]
enum Asked {
    /// Keep-awake was held or released, at this time in epoch milliseconds.
    KeepAwake { active: bool, at_ms: u64 },
    /// The monitor's maximum was read through the write queue.
    ReadMax { vcp: u8, thread: ThreadId },
    Write { display: String, vcp: u8, value: u16 },
}

/// A backend with one DDC/CI monitor that nobody has read. Its writes go through the real write
/// queue to a fake transport. The sensors are never reached.
struct FakeBackend {
    displays: DisplayList,
    ddc_queue: DdcWriteQueue<String, ()>,
    asked: mpsc::Sender<Asked>,
}

impl FakeBackend {
    fn new(asked: mpsc::Sender<Asked>) -> Self {
        let (read_tx, write_tx) = (asked.clone(), asked.clone());
        let ddc_queue = DdcWriteQueue::new(
            Spacing::AfterEveryWrite(Duration::ZERO),
            move |_: &String, _: &(), vcp| {
                let _ = read_tx.send(Asked::ReadMax { vcp, thread: thread::current().id() });
                Some(MONITOR_MAX)
            },
            move |display: &String, _: &(), vcp, value| {
                let _ = write_tx.send(Asked::Write { display: display.clone(), vcp, value });
                (true, ())
            },
        );
        let mut displays = DisplayList::default();
        displays.push(ExternalDisplayInfo {
            id: MONITOR.into(),
            settings_key: "fake-monitor".into(),
            name: "Fake Monitor".into(),
            brightness: 0.75,
            volume: 0.5,
            is_muted: false,
            input_sources: common_input_sources(),
            current_input: None,
            has_hardware_control: true,
            is_builtin: false,
            is_enabled: true,
        });
        Self { displays, ddc_queue, asked }
    }
}

impl PlatformBackend for FakeBackend {
    fn platform_name(&self) -> &'static str {
        "fake"
    }
    fn refresh_displays(&mut self) {}
    fn displays(&self) -> &DisplayList {
        &self.displays
    }
    fn displays_mut(&mut self) -> &mut DisplayList {
        &mut self.displays
    }
    fn write_display_vcp(&mut self, display_id: &str, vcp: u8, value: u16) {
        self.ddc_queue.enqueue(display_id.to_string(), (), vcp, value);
    }
    fn write_display_level(&mut self, display_id: &str, vcp: u8, level: f32) {
        let range = self.displays.range(display_id, vcp);
        self.ddc_queue.enqueue_level(display_id.to_string(), (), vcp, level, range);
    }
    fn set_caffeine_active(&mut self, active: bool) -> Result<(), String> {
        let _ = self.asked.send(Asked::KeepAwake { active, at_ms: now_ms() });
        Ok(())
    }
    fn read_thermals(&self) -> ThermalSnapshot {
        unimplemented!()
    }
    fn read_wattage(&self) -> WattageSnapshot {
        unimplemented!()
    }
    fn read_game_mode(&self) -> GameModeState {
        unimplemented!()
    }
    fn set_game_mode_policy(&mut self, _policy: GameModePolicy) -> Result<GameModeState, String> {
        unimplemented!()
    }
    fn ddc_reader(&mut self, _display_id: &str) -> Option<Box<dyn DdcReader>> {
        Some(Box::new(FakeReader))
    }
}

struct FakeReader;

impl DdcReader for FakeReader {
    fn read(&self, _vcp: u8) -> Option<VcpValue> {
        Some(VcpValue { current: 51, max: MONITOR_MAX })
    }
    fn capabilities(&self) -> Option<String> {
        None
    }
}

/// An engine over the fake backend, with what it asked the backend for. It keeps its preferences
/// in a temporary directory and stops its threads when dropped.
struct TestEngine {
    core: AeronCore,
    asked: mpsc::Receiver<Asked>,
    dir: TempDir,
}

impl TestEngine {
    fn new() -> Self {
        Self::in_dir(TempDir::new())
    }

    fn in_dir(dir: TempDir) -> Self {
        let (asked_tx, asked) = mpsc::channel();
        let backend = Box::new(FakeBackend::new(asked_tx));
        let core = AeronCore::for_tests(backend, dir.file("preferences.json"));
        Self { core, asked, dir }
    }

    /// Stops this engine and starts another on the same preferences file.
    fn restarted(mut self) -> Self {
        self.core.prepare_for_termination();
        let dir = std::mem::replace(&mut self.dir, TempDir::new());
        Self::in_dir(dir)
    }

    fn next_asked(&self) -> Asked {
        self.asked.recv_timeout(SOON).expect("the backend is asked for something")
    }

    fn saved_preferences(&self) -> AppPreferences {
        preferences::load_from(Some(&self.dir.file("preferences.json")))
    }
}

impl Drop for TestEngine {
    fn drop(&mut self) {
        self.core.prepare_for_termination();
    }
}

#[test]
fn a_timed_keep_awake_ends_on_time_with_no_other_timed_job() {
    let engine = TestEngine::new();
    // No devices and no polling: the watcher sleeps with nothing due, as on an idle Mac.

    // What `set_keep_awake(true, Some(1))` does, except that the second started 850 ms ago.
    // Durations are whole seconds, and the test shouldn't take one.
    let state = {
        let mut guard = engine.core.inner.lock().unwrap();
        guard.keep_awake.start(now_ms() - 850, Some(1));
        AeronCore::apply_keep_awake(&mut guard).unwrap()
    };
    engine.core.nudge_watcher();
    let ends_at_ms = state.ends_at_ms.expect("a timed keep-awake");
    assert!(state.is_active && state.is_manual);
    assert!(matches!(engine.next_asked(), Asked::KeepAwake { active: true, .. }));

    // Nothing asks the engine for its state meanwhile: the watcher ends the timer by itself.
    let Asked::KeepAwake { active: false, at_ms: released_at_ms } = engine.next_asked() else {
        panic!("keep-awake is released next");
    };
    assert!(released_at_ms >= ends_at_ms, "released {} ms early", ends_at_ms - released_at_ms);
    let state = engine.core.keep_awake_state();
    assert!(!state.is_active && !state.is_manual);
    assert_eq!(state.ends_at_ms, None);
}

#[test]
fn preferences_round_trip_through_the_engine_and_its_file() {
    let engine = TestEngine::new();
    assert_eq!(engine.core.preferences(), AppPreferences::default());
    assert!(!engine.dir.file("preferences.json").exists());

    let mut prefs = AppPreferences {
        low_battery_threshold: 37,
        caffeine_on_power_adapter: true,
        ..AppPreferences::default()
    };
    prefs.monitor_settings.entry("some-monitor".into()).or_default().volume = Some(0.25);

    // Saved at once.
    engine.core.update_preferences(prefs.clone());
    assert_eq!(engine.core.preferences(), prefs);
    assert_eq!(engine.saved_preferences(), prefs);

    // Saved a little later; quitting writes what is still waiting.
    prefs.low_battery_threshold = 12;
    engine.core.set_preferences(prefs.clone());
    assert_eq!(engine.core.preferences(), prefs);
    let engine = engine.restarted();
    assert_eq!(engine.saved_preferences(), prefs);
    assert_eq!(engine.core.preferences(), prefs);
}

#[test]
fn a_level_write_is_scaled_to_the_maximum_the_monitor_reported() {
    let engine = TestEngine::new();
    let read = engine.core.read_display_vcp(MONITOR, vcp::BRIGHTNESS);
    assert_eq!(read, Some(VcpValue { current: 51, max: MONITOR_MAX }));

    engine.core.set_display_brightness(MONITOR, 0.5);
    // Half of 255, not of the default 100, and with no second read.
    assert_eq!(
        engine.next_asked(),
        Asked::Write { display: MONITOR.into(), vcp: vcp::BRIGHTNESS, value: 128 }
    );
}

#[test]
fn the_first_write_to_an_unread_monitor_reads_its_maximum_off_the_callers_thread() {
    let engine = TestEngine::new();

    engine.core.set_display_volume(MONITOR, 0.2);
    let Asked::ReadMax { vcp: vcp::AUDIO_SPEAKER_VOLUME, thread: reader } = engine.next_asked() else {
        panic!("the maximum is read before the first write");
    };
    assert_ne!(reader, thread::current().id());
    assert_eq!(
        engine.next_asked(),
        Asked::Write { display: MONITOR.into(), vcp: vcp::AUDIO_SPEAKER_VOLUME, value: 51 }
    );

    // The engine now knows the maximum, so the next level is scaled on the way in.
    engine.core.set_display_volume(MONITOR, 1.0);
    assert_eq!(
        engine.next_asked(),
        Asked::Write { display: MONITOR.into(), vcp: vcp::AUDIO_SPEAKER_VOLUME, value: MONITOR_MAX }
    );

    // The level is the listed display's, and is remembered for the monitor.
    let guard = engine.core.inner.lock().unwrap();
    assert_eq!(guard.backend.displays().all()[0].volume, 1.0);
    assert_eq!(guard.preferences.monitor_settings["fake-monitor"].volume, Some(1.0));
}

#[test]
fn an_immediate_save_is_not_overwritten_by_an_older_debounced_one() {
    let engine = TestEngine::new();

    // Two changes queue a debounced save: a whole set of preferences, then a dragged slider.
    let older = AppPreferences { low_battery_threshold: 11, ..AppPreferences::default() };
    engine.core.set_preferences(older);
    engine.core.set_display_volume(MONITOR, 0.3);
    assert!(engine.core.prefs_saver.is_dirty());

    // Inside the debounce, newer preferences are saved at once.
    let newer = AppPreferences { low_battery_threshold: 22, ..AppPreferences::default() };
    engine.core.update_preferences(newer.clone());
    assert_eq!(engine.saved_preferences(), newer);
    assert!(!engine.core.prefs_saver.is_dirty(), "the older save is settled, not left waiting");

    // Long after the debounced save would have run, the file still holds the newer ones.
    thread::sleep(DEBOUNCE * 3);
    assert_eq!(engine.saved_preferences(), newer);
    assert_eq!(engine.core.preferences(), newer);
}

#[test]
fn a_debounced_save_writes_the_preferences_as_they_are_when_it_runs() {
    let engine = TestEngine::new();
    engine.core.set_preferences(AppPreferences { low_battery_threshold: 11, ..AppPreferences::default() });

    // The preferences move on before the save runs, as when another thread changes a level
    // between a change and its save being queued.
    engine.core.inner.lock().unwrap().preferences.low_battery_threshold = 33;

    let waited = Instant::now();
    while !engine.dir.file("preferences.json").exists() {
        assert!(waited.elapsed() < SOON, "the debounced save never ran");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(engine.saved_preferences().low_battery_threshold, 33);
    assert_eq!(engine.saved_preferences(), engine.core.preferences());
}

#[test]
fn levels_set_from_two_threads_are_all_in_the_saved_preferences() {
    let engine = TestEngine::new();
    thread::scope(|scope| {
        scope.spawn(|| {
            for step in 0..=50 {
                engine.core.set_display_volume(MONITOR, step as f32 / 50.0);
            }
        });
        scope.spawn(|| {
            for step in 0..=50 {
                engine.core.set_display_brightness(MONITOR, step as f32 / 50.0);
            }
        });
    });

    // Quitting writes what is waiting: the last level from each thread, whichever queued last.
    let engine = engine.restarted();
    let saved = engine.saved_preferences().monitor_settings["fake-monitor"].clone();
    assert_eq!((saved.brightness, saved.volume), (Some(1.0), Some(1.0)));
}

#[test]
fn corrupt_preferences_are_moved_aside_instead_of_being_overwritten() {
    let dir = TempDir::new();
    let garbage = br#"{"lowBatteryThreshold": 3"#;
    std::fs::write(dir.file("preferences.json"), garbage).unwrap();

    // The engine starts on the defaults, and the file is kept under another name.
    let engine = TestEngine::in_dir(dir);
    assert_eq!(engine.core.preferences(), AppPreferences::default());
    assert_eq!(engine.dir.file_names(), ["preferences.json.corrupt"]);

    // The next save doesn't touch it, and leaves no temporary file behind.
    let prefs = AppPreferences { low_battery_threshold: 44, ..AppPreferences::default() };
    engine.core.update_preferences(prefs.clone());
    assert_eq!(engine.saved_preferences(), prefs);
    assert_eq!(engine.dir.file_names(), ["preferences.json", "preferences.json.corrupt"]);
    let kept = disk::corrupt_path(&engine.dir.file("preferences.json"));
    assert_eq!(std::fs::read(kept).unwrap(), garbage);
}
