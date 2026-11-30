//! Button maps and scroll options, stored next to `preferences.json`.
//! Connection and battery stay live; only the choices the user made are written.
//!
//! Setters run under the HID lock and a slider calls one per tick, so `save` only hands the
//! settings to a debounced background saver. `flush` writes what is still waiting, before quitting.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use aeron_protocols::hidpp::MxWheelMode;
use aeron_protocols::logitech_g::TriggerSettings;
use aeron_protocols::logitech_keyboard::RgbLighting;
use aeron_protocols::models::{AccessoriesSnapshot, AccessoryButtonAction, MxMasterOptions};
use serde::{Deserialize, Serialize};

use crate::disk;
use crate::saver::DebouncedSaver;
use crate::sync::lock;

/// Which user choices were actually in the file. Absent fields stay device-owned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stored {
    pub mx_dpi: bool,
    pub mx_smart_shift: bool,
    pub g_dpi: bool,
    pub g_report_rate: bool,
    pub g_triggers: bool,
    pub g_lighting: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct AccessoryFile {
    /// 2 = device-owned values (DPI, wheel, rate, triggers, lighting) are written only after the user set them.
    /// Older files wrote them unconditionally, so their copies are ignored.
    version: u32,
    mx: Option<MxMasterOptions>,
    mx_dpi: Option<u16>,
    mx_wheel_mode: Option<MxWheelMode>,
    mx_smart_shift_enabled: Option<bool>,
    mx_smart_shift_threshold: Option<u8>,
    keyboard_key_actions: Vec<(u8, AccessoryButtonAction)>,
    keyboard_fn_inversion: Option<bool>,
    g_back: Option<AccessoryButtonAction>,
    g_forward: Option<AccessoryButtonAction>,
    g_saves_profile: Option<bool>,
    g_dpi: Option<u16>,
    g_report_rate_hz: Option<u16>,
    g_triggers: Option<TriggerSettings>,
    g_lighting: Option<RgbLighting>,
    g_brightness: Option<u16>,
    keychron_back: Option<AccessoryButtonAction>,
    keychron_forward: Option<AccessoryButtonAction>,
}

const FILE_VERSION: u32 = 2;

/// The user's accessory settings file. Unit tests have none, so a setter under test never writes
/// to the user's own; the tests of this module name their files.
fn path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    dirs::config_dir().map(|dir| dir.join("AeronTools").join("accessories.json"))
}

/// Applies the user's saved choices to `state` and says which device-owned values were saved.
pub fn apply(state: &mut AccessoriesSnapshot) -> Stored {
    path().map(|path| apply_from(&path, state)).unwrap_or_default()
}

/// `apply`, from the file at `path`. A file that can't be parsed is moved aside
/// (`accessories.json.corrupt`) rather than left for the next save to replace.
pub(crate) fn apply_from(path: &Path, state: &mut AccessoriesSnapshot) -> Stored {
    let Some(mut saved) = disk::read_json::<AccessoryFile>(path, "accessory settings") else {
        return Stored::default();
    };
    if saved.version < FILE_VERSION {
        saved.mx_dpi = None;
        saved.mx_wheel_mode = None;
        saved.mx_smart_shift_enabled = None;
        saved.mx_smart_shift_threshold = None;
        saved.g_dpi = None;
        saved.g_report_rate_hz = None;
        saved.g_triggers = None;
        saved.g_lighting = None;
        saved.g_brightness = None;
    }
    if let Some(mx) = saved.mx {
        state.mx_master.options = mx;
    }
    if let Some(dpi) = saved.mx_dpi {
        state.mx_master.dpi = dpi;
    }
    if let Some(mode) = saved.mx_wheel_mode {
        state.mx_master.wheel_mode = mode;
    }
    if let Some(enabled) = saved.mx_smart_shift_enabled {
        state.mx_master.smart_shift_enabled = enabled;
    }
    if let Some(threshold) = saved.mx_smart_shift_threshold {
        state.mx_master.smart_shift_threshold = threshold;
    }
    if !saved.keyboard_key_actions.is_empty() {
        state.mx_keyboard.key_actions = saved.keyboard_key_actions.into_iter().collect();
    }
    if let Some(standard) = saved.keyboard_fn_inversion {
        state.mx_keyboard.fn_inversion = Some(standard);
    }
    if let Some(back) = saved.g_back {
        state.logitech_g_mouse.back_button_action = back;
    }
    if let Some(forward) = saved.g_forward {
        state.logitech_g_mouse.forward_button_action = forward;
    }
    if let Some(saves) = saved.g_saves_profile {
        state.logitech_g_mouse.saves_to_onboard_profile = saves;
    }
    if let Some(back) = saved.keychron_back {
        state.keychron_m3_mini.back_button_action = back;
    }
    if let Some(forward) = saved.keychron_forward {
        state.keychron_m3_mini.forward_button_action = forward;
    }
    if let Some(dpi) = saved.g_dpi {
        state.logitech_g_mouse.dpi = dpi;
    }
    if let Some(hz) = saved.g_report_rate_hz {
        state.logitech_g_mouse.report_rate_hz = hz;
    }
    if let Some(triggers) = saved.g_triggers {
        state.logitech_g_mouse.triggers = Some(triggers);
    }
    if let Some(lighting) = saved.g_lighting {
        // Off was offered once; it is Fixed now.
        state.logitech_g_keyboard.lighting = lighting.offered();
    }
    if let Some(brightness) = saved.g_brightness {
        state.logitech_g_keyboard.brightness = brightness;
    }
    Stored {
        mx_dpi: saved.mx_dpi.is_some(),
        mx_smart_shift: saved.mx_wheel_mode.is_some()
            || saved.mx_smart_shift_enabled.is_some()
            || saved.mx_smart_shift_threshold.is_some(),
        g_dpi: saved.g_dpi.is_some(),
        g_report_rate: saved.g_report_rate_hz.is_some(),
        g_triggers: saved.g_triggers.is_some(),
        g_lighting: saved.g_lighting.is_some(),
    }
}

/// Saves the user's choices shortly after, off the caller's thread: it's called under the HID lock,
/// once per slider tick. Device-owned values are written only once the user chose them (`stored`);
/// otherwise the device keeps its own.
pub fn save(state: &AccessoriesSnapshot, stored: &Stored) {
    user_saver().queue(file_of(state, stored));
}

/// Writes the settings still waiting to be saved. Call it before quitting.
pub(crate) fn flush() {
    if let Some(saver) = USER_SAVER.get() {
        saver.flush();
    }
}

static USER_SAVER: OnceLock<StoreSaver> = OnceLock::new();

/// The saver for the user's file, started by the first save.
fn user_saver() -> &'static StoreSaver {
    USER_SAVER.get_or_init(|| StoreSaver::start(path()))
}

/// Debounced background writer for one accessory settings file. It keeps the newest settings
/// handed to it; saves come one at a time, under the HID lock, so the newest is the latest.
pub(crate) struct StoreSaver {
    latest: Arc<Mutex<Option<AccessoryFile>>>,
    saver: DebouncedSaver,
}

impl StoreSaver {
    /// Starts a saver that writes to `path`, or nowhere.
    pub(crate) fn start(path: Option<PathBuf>) -> Self {
        let latest: Arc<Mutex<Option<AccessoryFile>>> = Arc::default();
        let to_write = Arc::clone(&latest);
        let saver = DebouncedSaver::start("aeron-accessory-saver", move || {
            // Cloned, so a setter never waits for the disk.
            let file = lock(&to_write).clone();
            if let (Some(path), Some(file)) = (&path, file) {
                disk::write_json(path, &file, "accessory settings");
            }
        });
        Self { latest, saver }
    }

    fn queue(&self, file: AccessoryFile) {
        *lock(&self.latest) = Some(file);
        self.saver.mark_dirty();
    }

    pub(crate) fn flush(&self) {
        self.saver.flush();
    }
}

/// What is written for `state`.
fn file_of(state: &AccessoriesSnapshot, stored: &Stored) -> AccessoryFile {
    AccessoryFile {
        version: FILE_VERSION,
        mx: Some(state.mx_master.options.clone()),
        mx_dpi: stored.mx_dpi.then_some(state.mx_master.dpi),
        mx_wheel_mode: stored.mx_smart_shift.then_some(state.mx_master.wheel_mode),
        mx_smart_shift_enabled: stored.mx_smart_shift.then_some(state.mx_master.smart_shift_enabled),
        mx_smart_shift_threshold: stored.mx_smart_shift.then_some(state.mx_master.smart_shift_threshold),
        keyboard_key_actions: state
            .mx_keyboard
            .key_actions
            .iter()
            .map(|(position, action)| (*position, *action))
            .collect(),
        keyboard_fn_inversion: state.mx_keyboard.fn_inversion,
        g_back: Some(state.logitech_g_mouse.back_button_action),
        g_forward: Some(state.logitech_g_mouse.forward_button_action),
        g_saves_profile: Some(state.logitech_g_mouse.saves_to_onboard_profile),
        g_dpi: stored.g_dpi.then_some(state.logitech_g_mouse.dpi),
        g_report_rate_hz: stored.g_report_rate.then_some(state.logitech_g_mouse.report_rate_hz),
        g_triggers: state.logitech_g_mouse.triggers.filter(|_| stored.g_triggers),
        g_lighting: stored.g_lighting.then_some(state.logitech_g_keyboard.lighting),
        g_brightness: stored.g_lighting.then_some(state.logitech_g_keyboard.brightness),
        keychron_back: Some(state.keychron_m3_mini.back_button_action),
        keychron_forward: Some(state.keychron_m3_mini.forward_button_action),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread;

    use aeron_protocols::logitech_keyboard::RgbEffect;
    use aeron_protocols::models::MxThumbwheelAction;

    use super::*;
    use crate::disk::testing::TempDir;
    use crate::hid_devices::default_accessories_snapshot;
    use crate::saver::DEBOUNCE;

    /// A snapshot with the user's choices changed from the defaults, and everything stored.
    fn chosen() -> (AccessoriesSnapshot, Stored) {
        let mut state = default_accessories_snapshot();
        state.mx_master.options.scroll_speed_multiplier = 1.75;
        state.mx_master.options.thumbwheel_action = MxThumbwheelAction::Zoom;
        state.mx_master.dpi = 2400;
        state.mx_master.smart_shift_enabled = !state.mx_master.smart_shift_enabled;
        state.mx_master.smart_shift_threshold = 42;
        state.mx_keyboard.key_actions.insert(3, AccessoryButtonAction::MissionControl);
        state.mx_keyboard.fn_inversion = Some(true);
        state.logitech_g_mouse.back_button_action = AccessoryButtonAction::Copy;
        state.logitech_g_mouse.dpi = 3200;
        state.logitech_g_mouse.report_rate_hz = 2000;
        state.logitech_g_mouse.triggers = Some(TriggerSettings { actuation: 7, rapid_trigger: 2, haptics: 1 });
        state.logitech_g_keyboard.brightness = 60;
        state.keychron_m3_mini.forward_button_action = AccessoryButtonAction::Paste;
        let stored = Stored {
            mx_dpi: true,
            mx_smart_shift: true,
            g_dpi: true,
            g_report_rate: true,
            g_triggers: true,
            g_lighting: true,
        };
        (state, stored)
    }

    #[test]
    fn saved_choices_round_trip_through_the_file() {
        let dir = TempDir::new();
        let path = dir.file("accessories.json");
        let (state, stored) = chosen();
        let saver = StoreSaver::start(Some(path.clone()));
        saver.queue(file_of(&state, &stored));
        saver.flush();

        let mut loaded = default_accessories_snapshot();
        assert_eq!(apply_from(&path, &mut loaded), stored);
        assert_eq!(loaded, state);
        // Written by rename: nothing else is left in the directory.
        assert_eq!(dir.file_names(), ["accessories.json"]);
    }

    #[test]
    fn device_owned_values_the_user_never_set_are_not_written() {
        let dir = TempDir::new();
        let path = dir.file("accessories.json");
        let (state, _) = chosen();
        let saver = StoreSaver::start(Some(path.clone()));
        saver.queue(file_of(&state, &Stored::default()));
        saver.flush();

        let mut loaded = default_accessories_snapshot();
        assert_eq!(apply_from(&path, &mut loaded), Stored::default());
        assert_eq!(loaded.mx_master.options, state.mx_master.options);
        assert_eq!(loaded.mx_master.dpi, default_accessories_snapshot().mx_master.dpi);
        assert_eq!(loaded.logitech_g_mouse.triggers, default_accessories_snapshot().logitech_g_mouse.triggers);
    }

    #[test]
    fn a_dragged_slider_is_written_once_with_its_last_value() {
        let dir = TempDir::new();
        let path = dir.file("accessories.json");
        let saver = StoreSaver::start(Some(path.clone()));
        let (mut state, stored) = chosen();
        for dpi in (800..=1600).step_by(100) {
            state.mx_master.dpi = dpi;
            saver.queue(file_of(&state, &stored));
        }
        // Nothing reaches the disk on the caller's thread.
        assert!(!path.exists());

        thread::sleep(DEBOUNCE * 3);
        let mut loaded = default_accessories_snapshot();
        apply_from(&path, &mut loaded);
        assert_eq!(loaded.mx_master.dpi, 1600);
        assert_eq!(dir.file_names(), ["accessories.json"]);
    }

    #[test]
    fn a_saved_g_keyboard_off_loads_as_fixed() {
        let dir = TempDir::new();
        let path = dir.file("accessories.json");
        let saved = r#"{"version": 2, "g_lighting": {"effect": "off", "color": {"red": 1, "green": 2, "blue": 3}, "speed": 4}, "g_brightness": 0}"#;
        fs::write(&path, saved).unwrap();

        let mut state = default_accessories_snapshot();
        assert!(apply_from(&path, &mut state).g_lighting);
        let lighting = state.logitech_g_keyboard.lighting;
        assert_eq!(lighting.effect, RgbEffect::Fixed);
        assert_eq!((lighting.color.red, lighting.color.green, lighting.color.blue, lighting.speed), (1, 2, 3, 4));
        assert_eq!(state.logitech_g_keyboard.brightness, 0, "brightness is what turns it off");
    }

    #[test]
    fn a_corrupt_file_is_moved_aside_and_the_defaults_are_kept() {
        let dir = TempDir::new();
        let path = dir.file("accessories.json");
        let garbage = br#"{"version": 2, "mx_dpi": 12"#;
        fs::write(&path, garbage).unwrap();

        let mut state = default_accessories_snapshot();
        assert_eq!(apply_from(&path, &mut state), Stored::default());
        assert_eq!(state, default_accessories_snapshot());
        assert_eq!(dir.file_names(), ["accessories.json.corrupt"]);
        assert_eq!(fs::read(disk::corrupt_path(&path)).unwrap(), garbage);

        // The next save writes a new file beside the one that was kept.
        let saver = StoreSaver::start(Some(path.clone()));
        saver.queue(file_of(&state, &Stored::default()));
        saver.flush();
        assert_eq!(dir.file_names(), ["accessories.json", "accessories.json.corrupt"]);
        assert_eq!(fs::read(disk::corrupt_path(&path)).unwrap(), garbage);
    }

    #[test]
    fn a_missing_file_changes_nothing_and_a_saver_with_no_file_writes_nothing() {
        let dir = TempDir::new();
        let mut state = default_accessories_snapshot();
        assert_eq!(apply_from(&dir.file("accessories.json"), &mut state), Stored::default());
        assert_eq!(state, default_accessories_snapshot());

        let saver = StoreSaver::start(None);
        saver.queue(file_of(&state, &Stored::default()));
        saver.flush();
        assert!(dir.file_names().is_empty());
        // The tests' own engines save nowhere either.
        assert_eq!(path(), None);
    }

    #[test]
    fn a_saved_file_still_loads_its_mx_options() {
        let saved = r#"{
            "version": 2,
            "mx": {
                "standardVerticalScroll": false,
                "smoothScrolling": true,
                "scrollSpeedMultiplier": 1.5,
                "thumbwheelAction": "zoom",
                "invertThumbwheel": true,
                "middleButtonAction": "systemDefault",
                "backButtonAction": "navigateBack",
                "forwardButtonAction": "navigateForward",
                "gestureButtonAction": "missionControl",
                "modeShiftButtonAction": "toggleWheelMode",
                "hapticPanelButtonAction": "systemDefault",
                "gesturesEnabled": true,
                "gestureUpAction": "missionControl",
                "gestureDownAction": "appExpose",
                "gestureLeftAction": "spaceLeft",
                "gestureRightAction": "spaceRight",
                "savesToMouse": false
            },
            "mx_dpi": 1200,
            "keyboard_key_actions": [[3, "playPause"]]
        }"#;
        let file: AccessoryFile = serde_json::from_str(saved).unwrap();
        let mx = file.mx.clone().unwrap();
        assert_eq!(mx.scroll_speed_multiplier, 1.5);
        assert_eq!(mx.thumbwheel_action, MxThumbwheelAction::Zoom);
        assert!(!mx.saves_to_mouse);
        assert_eq!(file.mx_dpi, Some(1200));
        assert_eq!(file.g_dpi, None);

        // Written back, the options are the object the file held.
        let written = serde_json::to_value(&file).unwrap();
        let original: serde_json::Value = serde_json::from_str(saved).unwrap();
        assert_eq!(written["mx"], original["mx"]);
    }
}
